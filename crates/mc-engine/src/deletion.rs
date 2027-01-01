use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use mc_catalog::Catalog;
use mc_core::{
    DeletionMethod, DeletionOutcome, DeletionRecord, FileId, GroupId, McError, Result,
    normalize_path_key, to_windows_verbatim_path,
};
use mc_scan::{canonicalize_for_catalog, file_identity, verify_bytes_equal};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct DeleteRequest {
    pub file_id: FileId,
    pub group_id: Option<GroupId>,
    pub method: DeletionMethod,
    pub paranoid_verify: bool,
    pub owner_hwnd: Option<isize>,
}

/// Safely delete a cataloged file with all FR-7 and §6.8 safety checks:
/// - Last-copy invariant when operating within a group
/// - Must belong to a cataloged source
/// - Refuses symlinks / reparse points
/// - Verifies `(size, mtime_ns, file_identity)` has not changed since last scan
/// - Optional byte-for-byte `paranoid_verify` against a remaining exact copy
/// - Move-to-trash uses forced-recycle `IFileOperation` on Windows and FreeDesktop Trash on Linux
/// - Always logs outcome and updates catalog in one transaction
pub fn delete_file_safe(catalog: &Catalog, req: &DeleteRequest) -> Result<DeletionRecord> {
    let file = catalog
        .get_file(req.file_id)?
        .ok_or_else(|| McError::NotFound(format!("file id {} not in catalog", req.file_id.0)))?;

    // FR-7.3: Never delete the last remaining copy in a group context.
    let groups = catalog.find_groups_for_file(req.file_id)?;
    if let Some(gid) = req.group_id {
        if catalog.active_group_member_count(gid)? <= 1 {
            return Err(McError::LastCopyInvariant);
        }
    } else {
        for &gid in &groups {
            if catalog.active_group_member_count(gid)? <= 1 {
                return Err(McError::LastCopyInvariant);
            }
        }
    }

    let raw_path = PathBuf::from(&file.path);
    let path_key = normalize_path_key(&raw_path);
    if !catalog.is_path_in_sources(&path_key)? {
        return Err(McError::PathOutsideSources(file.path.clone()));
    }

    // Check symlink/existence before touching disk.
    let fs_path = to_windows_verbatim_path(&raw_path);
    let sym_meta = match std::fs::symlink_metadata(&fs_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return catalog.record_deletion_and_update_catalog(
                file.id,
                &file.path,
                file.size,
                req.method,
                &DeletionOutcome::AlreadyGone,
            );
        }
        Err(e) => return Err(e.into()),
    };

    if sym_meta.file_type().is_symlink() {
        return Err(McError::RefuseSymlink(file.path.clone()));
    }

    // Verify canonical path is still inside sources.
    if let Ok(canon) = canonicalize_for_catalog(&raw_path) {
        let canon_key = normalize_path_key(&canon);
        if !catalog.is_path_in_sources(&canon_key)? {
            return Err(McError::PathOutsideSources(file.path.clone()));
        }
    }

    // Verify file metadata & identity match the catalog entry.
    let cur_size = sym_meta.len();
    let cur_mtime = sym_meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    let cur_id = file_identity(&raw_path)?;
    let id_mismatch = !file.identity.is_empty() && cur_id != file.identity;
    if cur_size != file.size || cur_mtime != file.mtime_ns || id_mismatch {
        return Err(McError::FileChangedSinceScan);
    }

    // Optional paranoid byte-by-byte verification against another exact member.
    if req.paranoid_verify
        && let Some(gid) = req.group_id.or_else(|| groups.first().copied())
        && let Some(detail) = catalog.get_group_detail(gid)?
    {
        let exact_peer = detail.pairs.iter().find_map(|p| {
            if !p.is_exact {
                return None;
            }
            if p.file_a == file.id {
                Some(p.file_b)
            } else if p.file_b == file.id {
                Some(p.file_a)
            } else {
                None
            }
        });
        if let Some(peer_id) = exact_peer
            && let Some(peer) = catalog.get_file(peer_id)?
        {
            let cancel = CancellationToken::new();
            let peer_path = PathBuf::from(&peer.path);
            if !verify_bytes_equal(&raw_path, &peer_path, &cancel)? {
                return Err(McError::FileChangedSinceScan);
            }
        }
    }

    let op_res = match req.method {
        DeletionMethod::Trash => move_to_trash(&raw_path, req.owner_hwnd),
        DeletionMethod::Permanent => std::fs::remove_file(&fs_path).map_err(McError::from),
    };

    match op_res {
        Ok(()) => catalog.record_deletion_and_update_catalog(
            file.id,
            &file.path,
            file.size,
            req.method,
            &DeletionOutcome::Deleted,
        ),
        Err(e) => {
            let outcome = DeletionOutcome::Failed(e.to_string());
            let _ = catalog.record_deletion_and_update_catalog(
                file.id, &file.path, file.size, req.method, &outcome,
            );
            Err(e)
        }
    }
}

#[cfg(windows)]
fn move_to_trash(path: &std::path::Path, hwnd: Option<isize>) -> Result<()> {
    crate::delete_windows::move_to_recycle_bin(path, hwnd)
}

#[cfg(not(windows))]
fn move_to_trash(path: &std::path::Path, _hwnd: Option<isize>) -> Result<()> {
    trash::delete(path).map_err(|e| {
        McError::TrashFailed(format!(
            "Failed to move file to Trash ({e}). The file was left untouched."
        ))
    })
}
