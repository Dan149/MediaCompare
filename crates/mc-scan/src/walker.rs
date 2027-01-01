use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use globset::{Glob, GlobSet, GlobSetBuilder};
use jwalk::WalkDir;
use mc_core::{
    FileIdentity, McError, MediaKind, Result, SourceId, classify_extension, display_path,
    is_animated_gif_path, is_gif_ext, normalize_path_key,
};
use tokio_util::sync::CancellationToken;

use crate::platform::{canonicalize_for_catalog, file_identity};

#[derive(Debug, Clone)]
pub struct DiscoveredFile {
    pub source_id: SourceId,
    pub path: String,
    pub path_key: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub identity: FileIdentity,
    pub kind: MediaKind,
    pub scanned_at: i64,
}

#[derive(Debug, Clone)]
pub struct WalkError {
    pub source_id: SourceId,
    pub path: PathBuf,
    pub kind: MediaKind,
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct WalkOptions {
    pub follow_symlinks: bool,
    pub exclude_globs: Vec<String>,
}

fn compile_excludes(globs: &[String]) -> Result<GlobSet> {
    let mut builder = GlobSetBuilder::new();
    for g in globs {
        let glob = Glob::new(g)
            .map_err(|e| McError::Config(format!("invalid exclude glob '{g}': {e}")))?;
        builder.add(glob);
    }
    builder
        .build()
        .map_err(|e| McError::Config(format!("failed to compile exclude globs: {e}")))
}

fn system_time_to_ns(t: std::io::Result<SystemTime>) -> i64 {
    t.ok()
        .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0)
}

/// Walk all source directories in order, deduplicating overlapping canonical paths so each file
/// belongs to its first-added source. Invokes `on_file` for every supported media file and
/// `on_error` for unreadable/problematic entries.
pub fn walk_sources(
    sources: &[(SourceId, PathBuf)],
    opts: &WalkOptions,
    cancel: &CancellationToken,
    mut on_file: impl FnMut(DiscoveredFile),
    mut on_error: impl FnMut(WalkError),
) -> Result<(u64, u64)> {
    let excludes = compile_excludes(&opts.exclude_globs)?;
    let mut seen_paths: HashSet<String> = HashSet::new();
    let scanned_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut discovered_count = 0u64;
    let mut error_count = 0u64;

    for (source_id, root) in sources {
        if cancel.is_cancelled() {
            return Err(McError::Cancelled);
        }
        let walker = WalkDir::new(root)
            .follow_links(opts.follow_symlinks)
            .skip_hidden(false)
            .process_read_dir(|_depth, _path, _state, children| {
                // Keep iteration order deterministic and let caller handle filtering.
                children.retain(|res| res.is_ok() || res.is_err());
            });

        for entry_res in walker {
            if cancel.is_cancelled() {
                return Err(McError::Cancelled);
            }
            let entry = match entry_res {
                Ok(e) => e,
                Err(e) => {
                    let err_path = e
                        .path()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| root.clone());
                    let kind = classify_extension(&err_path).unwrap_or(MediaKind::Image);
                    on_error(WalkError {
                        source_id: *source_id,
                        path: err_path,
                        kind,
                        error: e.to_string(),
                    });
                    error_count += 1;
                    continue;
                }
            };

            let path = entry.path();
            if excludes.is_match(&path) {
                continue;
            }
            let ftype = entry.file_type();
            if ftype.is_symlink() && !opts.follow_symlinks {
                continue;
            }
            if !ftype.is_file() {
                continue;
            }

            let Some(mut kind) = classify_extension(&path) else {
                continue;
            };

            let canon = canonicalize_for_catalog(&path).unwrap_or_else(|_| path.clone());
            let path_key = normalize_path_key(&canon);
            if !seen_paths.insert(path_key.clone()) {
                continue;
            }

            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(e) => {
                    on_error(WalkError {
                        source_id: *source_id,
                        path,
                        kind,
                        error: e.to_string(),
                    });
                    error_count += 1;
                    continue;
                }
            };

            // Upgrade animated GIFs (>1 frame) to MediaKind::Video; keep static GIFs as Image.
            if is_gif_ext(&path) {
                match is_animated_gif_path(&canon) {
                    Ok(true) => kind = MediaKind::Video,
                    Ok(false) => kind = MediaKind::Image,
                    Err(e) => {
                        on_error(WalkError {
                            source_id: *source_id,
                            path,
                            kind,
                            error: format!("failed to inspect GIF header: {e}"),
                        });
                        error_count += 1;
                        continue;
                    }
                }
            }

            let identity = match file_identity(&canon) {
                Ok(id) => id,
                Err(e) => {
                    on_error(WalkError {
                        source_id: *source_id,
                        path,
                        kind,
                        error: format!("failed to read file identity: {e}"),
                    });
                    error_count += 1;
                    continue;
                }
            };

            on_file(DiscoveredFile {
                source_id: *source_id,
                path: display_path(&canon),
                path_key,
                size: meta.len(),
                mtime_ns: system_time_to_ns(meta.modified()),
                identity,
                kind,
                scanned_at,
            });
            discovered_count += 1;
        }
    }

    Ok((discovered_count, error_count))
}
