use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mc_core::{
    CatalogSummary, DeletionMethod, DeletionOutcome, DeletionRecord, DuplicateGroup, FileId,
    FileIdentity, FileStatus, GroupDetail, GroupFilter, GroupId, GroupMember, GroupSort, GroupTier,
    IgnoredPair, McError, MediaFile, MediaKind, MediaMetadata, PairScore, Result, ScanIssue,
    SourceId, SourceRoot, VideoSample, normalize_path_key,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::migrations::run_migrations;

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn db_err(e: rusqlite::Error) -> McError {
    McError::Database(e.to_string())
}

fn hex_prefix(bytes: &[u8], n: usize) -> String {
    let take = bytes.len().min(n);
    let mut s = String::with_capacity(take * 2);
    for b in &bytes[..take] {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

#[derive(Debug, Clone)]
pub struct NewFileRecord {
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
pub struct IndexedImage {
    pub file: MediaFile,
    pub phash: u64,
    pub color_hist: Option<Vec<u8>>,
    pub full_hash: Option<[u8; 32]>,
}

#[derive(Debug, Clone)]
pub struct IndexedVideo {
    pub file: MediaFile,
    pub samples: Vec<VideoSample>,
    pub full_hash: Option<[u8; 32]>,
}

#[derive(Debug, Clone)]
pub struct GroupMemberInsert {
    pub file_id: FileId,
    pub keep: bool,
    pub suggested_keep: bool,
    pub is_hardlink: bool,
}

#[derive(Debug, Clone)]
pub struct PairInsert {
    pub score: PairScore,
}

#[derive(Debug, Clone)]
pub struct GroupInsert {
    pub kind: MediaKind,
    pub tier: GroupTier,
    pub confidence: u8,
    pub total_size: u64,
    pub reclaimable_size: u64,
    pub has_zero_byte: bool,
    pub preview_file_id: Option<FileId>,
    pub preview_path: Option<String>,
    pub preview_mtime_ns: Option<i64>,
    pub members: Vec<GroupMemberInsert>,
    pub pairs: Vec<PairInsert>,
}

pub struct Catalog {
    conn: Connection,
}

impl Catalog {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut conn = Connection::open(path).map_err(db_err)?;
        configure_connection(&conn)?;
        run_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        let mut conn = Connection::open_in_memory().map_err(db_err)?;
        configure_connection(&conn)?;
        run_migrations(&mut conn)?;
        Ok(Self { conn })
    }

    // ---- Sources ----

    pub fn add_source(&self, root: &Path) -> Result<SourceRoot> {
        let root_str = mc_core::display_path(root);
        let root_key = normalize_path_key(root);
        let now = now_unix();
        self.conn
            .execute(
                "INSERT OR IGNORE INTO sources (root, root_key, added_at) VALUES (?1, ?2, ?3)",
                params![root_str, root_key, now],
            )
            .map_err(db_err)?;
        self.conn
            .query_row(
                "SELECT id, root, root_key, added_at, last_scan_at FROM sources WHERE root_key = ?1",
                params![root_key],
                |row| {
                    Ok(SourceRoot {
                        id: SourceId(row.get(0)?),
                        root: PathBuf::from(row.get::<_, String>(1)?),
                        root_key: row.get(2)?,
                        added_at: row.get(3)?,
                        last_scan_at: row.get(4)?,
                    })
                },
            )
            .map_err(db_err)
    }

    pub fn remove_source(&self, source_id: SourceId) -> Result<()> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute("DELETE FROM sources WHERE id = ?1", params![source_id.0])
            .map_err(db_err)?;
        prune_empty_or_singleton_groups(&tx)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn list_sources(&self) -> Result<Vec<SourceRoot>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, root, root_key, added_at, last_scan_at FROM sources ORDER BY id")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(SourceRoot {
                    id: SourceId(row.get(0)?),
                    root: PathBuf::from(row.get::<_, String>(1)?),
                    root_key: row.get(2)?,
                    added_at: row.get(3)?,
                    last_scan_at: row.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn mark_source_scanned(&self, source_id: SourceId, at: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE sources SET last_scan_at = ?1 WHERE id = ?2",
                params![at, source_id.0],
            )
            .map_err(db_err)?;
        Ok(())
    }

    // ---- File discovery & change detection ----

    /// Upsert a batch of discovered files. Returns `(inserted_or_changed_count, unchanged_count)`.
    pub fn upsert_files_batch(
        &self,
        records: &[NewFileRecord],
        thorough_rescan: bool,
    ) -> Result<(usize, usize)> {
        if records.is_empty() {
            return Ok((0, 0));
        }
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let mut changed = 0usize;
        let mut unchanged = 0usize;

        {
            let mut select_stmt = tx
                .prepare_cached(
                    "SELECT id, size, mtime_ns, vol_id, file_id, kind, status
                     FROM files WHERE source_id = ?1 AND path_key = ?2",
                )
                .map_err(db_err)?;
            let mut insert_stmt = tx
                .prepare_cached(
                    "INSERT INTO files (
                        source_id, path, path_key, size, mtime_ns, vol_id, file_id,
                        kind, status, first_seen_at, last_scanned_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9, ?9)",
                )
                .map_err(db_err)?;
            let mut update_unchanged = tx
                .prepare_cached(
                    "UPDATE files SET path = ?1, last_scanned_at = ?2,
                        status = CASE WHEN status = 'missing' THEN 'pending' ELSE status END
                     WHERE id = ?3",
                )
                .map_err(db_err)?;
            let mut update_changed = tx
                .prepare_cached(
                    "UPDATE files SET path = ?1, size = ?2, mtime_ns = ?3, vol_id = ?4,
                        file_id = ?5, kind = ?6, width = NULL, height = NULL, duration_ms = NULL,
                        fps = NULL, codec = NULL, container = NULL, bitrate = NULL,
                        status = 'pending', error = NULL, last_scanned_at = ?7
                     WHERE id = ?8",
                )
                .map_err(db_err)?;
            let mut clear_hashes = tx
                .prepare_cached("DELETE FROM hashes WHERE file_id = ?1")
                .map_err(db_err)?;
            let mut clear_samples = tx
                .prepare_cached("DELETE FROM media_samples WHERE file_id = ?1")
                .map_err(db_err)?;

            for rec in records {
                #[allow(clippy::type_complexity)]
                let existing: Option<(
                    i64,
                    i64,
                    i64,
                    Vec<u8>,
                    Vec<u8>,
                    String,
                    String,
                )> = select_stmt
                    .query_row(params![rec.source_id.0, rec.path_key], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                            row.get(5)?,
                            row.get(6)?,
                        ))
                    })
                    .optional()
                    .map_err(db_err)?;

                match existing {
                    None => {
                        insert_stmt
                            .execute(params![
                                rec.source_id.0,
                                rec.path,
                                rec.path_key,
                                rec.size as i64,
                                rec.mtime_ns,
                                rec.identity.vol_id,
                                rec.identity.file_id,
                                rec.kind.as_str(),
                                rec.scanned_at,
                            ])
                            .map_err(db_err)?;
                        changed += 1;
                    }
                    Some((id, old_size, old_mtime, old_vol, old_fid, old_kind, old_status)) => {
                        let identity_same = (rec.identity.is_empty() && old_vol.is_empty())
                            || (old_vol == rec.identity.vol_id && old_fid == rec.identity.file_id);
                        let is_same = !thorough_rescan
                            && old_size == rec.size as i64
                            && old_mtime == rec.mtime_ns
                            && old_kind == rec.kind.as_str()
                            && identity_same
                            && old_status != "missing"
                            && old_status != "error";
                        if is_same {
                            update_unchanged
                                .execute(params![rec.path, rec.scanned_at, id])
                                .map_err(db_err)?;
                            unchanged += 1;
                        } else {
                            update_changed
                                .execute(params![
                                    rec.path,
                                    rec.size as i64,
                                    rec.mtime_ns,
                                    rec.identity.vol_id,
                                    rec.identity.file_id,
                                    rec.kind.as_str(),
                                    rec.scanned_at,
                                    id,
                                ])
                                .map_err(db_err)?;
                            clear_hashes.execute(params![id]).map_err(db_err)?;
                            clear_samples.execute(params![id]).map_err(db_err)?;
                            changed += 1;
                        }
                    }
                }
            }
        }

        tx.commit().map_err(db_err)?;
        Ok((changed, unchanged))
    }

    pub fn mark_unseen_missing(&self, source_id: SourceId, scan_timestamp: i64) -> Result<usize> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        let count = tx
            .execute(
                "DELETE FROM files WHERE source_id = ?1 AND last_scanned_at < ?2",
                params![source_id.0, scan_timestamp],
            )
            .map_err(db_err)?;
        if count > 0 {
            prune_empty_or_singleton_groups(&tx)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(count)
    }

    pub fn get_file(&self, file_id: FileId) -> Result<Option<MediaFile>> {
        self.conn
            .query_row(
                "SELECT id, source_id, path, path_key, size, mtime_ns, vol_id, file_id,
                        kind, width, height, duration_ms, fps, codec, container, bitrate,
                        status, error, first_seen_at, last_scanned_at
                 FROM files WHERE id = ?1",
                params![file_id.0],
                row_to_media_file,
            )
            .optional()
            .map_err(db_err)
    }

    pub fn mark_file_error(&self, file_id: FileId, error: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE files SET status = 'error', error = ?1 WHERE id = ?2",
                params![error, file_id.0],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn mark_file_pending_for_rescan(&self, file_id: FileId) -> Result<()> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE files SET status = 'pending', error = NULL WHERE id = ?1",
            params![file_id.0],
        )
        .map_err(db_err)?;
        tx.execute("DELETE FROM hashes WHERE file_id = ?1", params![file_id.0])
            .map_err(db_err)?;
        tx.execute(
            "DELETE FROM media_samples WHERE file_id = ?1",
            params![file_id.0],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn record_scan_issue(
        &self,
        source_id: SourceId,
        path: &Path,
        kind: MediaKind,
        err: &str,
    ) -> Result<()> {
        let now = now_unix();
        let path_str = mc_core::display_path(path);
        let path_key = normalize_path_key(path);
        self.conn
            .execute(
                "INSERT INTO files (
                    source_id, path, path_key, size, mtime_ns, kind, status, error,
                    first_seen_at, last_scanned_at
                 ) VALUES (?1, ?2, ?3, 0, 0, ?4, 'error', ?5, ?6, ?6)
                 ON CONFLICT(source_id, path_key) DO UPDATE SET
                    status = 'error', error = excluded.error, last_scanned_at = excluded.last_scanned_at",
                params![source_id.0, path_str, path_key, kind.as_str(), err, now],
            )
            .map_err(db_err)?;
        Ok(())
    }

    // ---- Exact hash stages ----

    pub fn size_collision_files_needing_quick_hash(&self) -> Result<Vec<MediaFile>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at
                 FROM files f
                 LEFT JOIN hashes h ON h.file_id = f.id
                 WHERE f.status NOT IN ('error', 'missing')
                   AND h.quick_hash IS NULL
                   AND EXISTS (
                       SELECT 1 FROM files f2
                       WHERE f2.size = f.size AND f2.kind = f.kind
                         AND f2.id != f.id
                         AND f2.status NOT IN ('error', 'missing')
                   )
                 ORDER BY f.size DESC, f.id",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([], row_to_media_file).map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn store_quick_hashes_batch(&self, items: &[(FileId, [u8; 32])]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let now = now_unix();
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO hashes (file_id, quick_hash, computed_at)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(file_id) DO UPDATE SET
                        quick_hash = excluded.quick_hash, computed_at = excluded.computed_at",
                )
                .map_err(db_err)?;
            for (fid, qh) in items {
                stmt.execute(params![fid.0, &qh[..], now]).map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn quick_hash_collision_files_needing_full_hash(&self) -> Result<Vec<MediaFile>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at
                 FROM files f
                 JOIN hashes h ON h.file_id = f.id
                 WHERE f.status NOT IN ('error', 'missing')
                   AND h.quick_hash IS NOT NULL
                   AND h.full_hash IS NULL
                   AND EXISTS (
                       SELECT 1 FROM hashes h2
                       JOIN files f2 ON f2.id = h2.file_id
                       WHERE h2.quick_hash = h.quick_hash
                         AND f2.size = f.size AND f2.kind = f.kind
                         AND f2.id != f.id
                         AND f2.status NOT IN ('error', 'missing')
                   )
                 ORDER BY f.size DESC, f.id",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([], row_to_media_file).map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn store_full_hashes_batch(&self, items: &[(FileId, [u8; 32])]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let now = now_unix();
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO hashes (file_id, full_hash, computed_at)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(file_id) DO UPDATE SET
                        full_hash = excluded.full_hash, computed_at = excluded.computed_at",
                )
                .map_err(db_err)?;
            let mut upd_status = tx
                .prepare_cached(
                    "UPDATE files SET status = CASE WHEN status = 'pending' THEN 'hashed' ELSE status END
                     WHERE id = ?1",
                )
                .map_err(db_err)?;
            for (fid, fh) in items {
                stmt.execute(params![fid.0, &fh[..], now]).map_err(db_err)?;
                upd_status.execute(params![fid.0]).map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn exact_hash_map(&self, kind: MediaKind) -> Result<HashMap<[u8; 32], Vec<MediaFile>>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at, h.full_hash
                 FROM files f
                 JOIN hashes h ON h.file_id = f.id
                 WHERE f.kind = ?1 AND f.status NOT IN ('error', 'missing')
                   AND h.full_hash IS NOT NULL
                   AND h.full_hash IN (
                       SELECT h2.full_hash FROM hashes h2
                       JOIN files f2 ON f2.id = h2.file_id
                       WHERE f2.kind = ?1 AND f2.status NOT IN ('error', 'missing')
                         AND h2.full_hash IS NOT NULL
                       GROUP BY h2.full_hash HAVING COUNT(*) > 1
                   )
                 ORDER BY h.full_hash, f.id",
            )
            .map_err(db_err)?;
        let mut map: HashMap<[u8; 32], Vec<MediaFile>> = HashMap::new();
        let rows = stmt
            .query_map(params![kind.as_str()], |row| {
                let mf = row_to_media_file(row)?;
                let fh_vec: Vec<u8> = row.get(20)?;
                Ok((mf, fh_vec))
            })
            .map_err(db_err)?;
        for r in rows {
            let (mf, fh_vec) = r.map_err(db_err)?;
            if fh_vec.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&fh_vec);
                map.entry(arr).or_default().push(mf);
            }
        }
        Ok(map)
    }

    // ---- Visual indexing stages ----

    pub fn files_needing_image_hash(&self) -> Result<Vec<MediaFile>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at
                 FROM files f
                 LEFT JOIN hashes h ON h.file_id = f.id
                 WHERE f.kind = 'image' AND f.status NOT IN ('error', 'missing')
                   AND h.phash IS NULL
                 ORDER BY f.id",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([], row_to_media_file).map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn store_image_signature(
        &self,
        file_id: FileId,
        width: u32,
        height: u32,
        phash: u64,
        color_hist: &[u8],
    ) -> Result<()> {
        let now = now_unix();
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE files SET width = ?1, height = ?2, status = 'indexed', error = NULL WHERE id = ?3",
            params![width as i64, height as i64, file_id.0],
        )
        .map_err(db_err)?;
        tx.execute(
            "INSERT INTO hashes (file_id, phash, color_hist, computed_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(file_id) DO UPDATE SET
                phash = excluded.phash, color_hist = excluded.color_hist, computed_at = excluded.computed_at",
            params![file_id.0, phash as i64, color_hist, now],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn files_needing_video_samples(&self) -> Result<Vec<MediaFile>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at
                 FROM files f
                 WHERE f.kind = 'video' AND f.status NOT IN ('error', 'missing', 'indexed')
                 ORDER BY f.id",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([], row_to_media_file).map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn store_video_signature(
        &self,
        file_id: FileId,
        meta: &MediaMetadata,
        samples: &[VideoSample],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE files SET width = ?1, height = ?2, duration_ms = ?3, fps = ?4,
                codec = ?5, container = ?6, bitrate = ?7, status = 'indexed', error = NULL
             WHERE id = ?8",
            params![
                meta.width.map(i64::from),
                meta.height.map(i64::from),
                meta.duration_ms.map(|d| d as i64),
                meta.fps,
                meta.codec,
                meta.container,
                meta.bitrate.map(|b| b as i64),
                file_id.0,
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "DELETE FROM media_samples WHERE file_id = ?1",
            params![file_id.0],
        )
        .map_err(db_err)?;
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO media_samples (file_id, idx, t_ms, phash) VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(db_err)?;
            for s in samples {
                stmt.execute(params![
                    file_id.0,
                    s.idx as i64,
                    s.t_ms as i64,
                    s.phash as i64
                ])
                .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn all_indexed_images(&self) -> Result<Vec<IndexedImage>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at,
                        h.phash, h.color_hist, h.full_hash
                 FROM files f
                 JOIN hashes h ON h.file_id = f.id
                 WHERE f.kind = 'image' AND f.status = 'indexed' AND h.phash IS NOT NULL
                 ORDER BY f.id",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                let file = row_to_media_file(row)?;
                let phash: i64 = row.get(20)?;
                let color_hist: Option<Vec<u8>> = row.get(21)?;
                let full_hash_vec: Option<Vec<u8>> = row.get(22)?;
                let full_hash = full_hash_vec.and_then(|v| {
                    if v.len() == 32 {
                        let mut a = [0u8; 32];
                        a.copy_from_slice(&v);
                        Some(a)
                    } else {
                        None
                    }
                });
                Ok(IndexedImage {
                    file,
                    phash: phash as u64,
                    color_hist,
                    full_hash,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn all_indexed_videos_with_samples(&self) -> Result<Vec<IndexedVideo>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at, h.full_hash
                 FROM files f
                 LEFT JOIN hashes h ON h.file_id = f.id
                 WHERE f.kind = 'video' AND f.status = 'indexed'
                 ORDER BY f.id",
            )
            .map_err(db_err)?;
        let files: Vec<(MediaFile, Option<[u8; 32]>)> = stmt
            .query_map([], |row| {
                let file = row_to_media_file(row)?;
                let full_hash_vec: Option<Vec<u8>> = row.get(20)?;
                let full_hash = full_hash_vec.and_then(|v| {
                    if v.len() == 32 {
                        let mut a = [0u8; 32];
                        a.copy_from_slice(&v);
                        Some(a)
                    } else {
                        None
                    }
                });
                Ok((file, full_hash))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;

        let mut samples_stmt = self
            .conn
            .prepare("SELECT file_id, idx, t_ms, phash FROM media_samples ORDER BY file_id, idx")
            .map_err(db_err)?;
        let mut sample_map: HashMap<i64, Vec<VideoSample>> = HashMap::new();
        let srows = samples_stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    VideoSample {
                        idx: row.get::<_, i64>(1)? as u32,
                        t_ms: row.get::<_, i64>(2)? as u64,
                        phash: row.get::<_, i64>(3)? as u64,
                    },
                ))
            })
            .map_err(db_err)?;
        for sr in srows {
            let (fid, s) = sr.map_err(db_err)?;
            sample_map.entry(fid).or_default().push(s);
        }

        Ok(files
            .into_iter()
            .map(|(file, full_hash)| {
                let samples = sample_map.remove(&file.id.0).unwrap_or_default();
                IndexedVideo {
                    file,
                    samples,
                    full_hash,
                }
            })
            .collect())
    }

    pub fn get_video_samples(&self, file_id: FileId) -> Result<Vec<VideoSample>> {
        let mut stmt = self
            .conn
            .prepare("SELECT idx, t_ms, phash FROM media_samples WHERE file_id = ?1 ORDER BY idx")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![file_id.0], |row| {
                Ok(VideoSample {
                    idx: row.get::<_, i64>(0)? as u32,
                    t_ms: row.get::<_, i64>(1)? as u64,
                    phash: row.get::<_, i64>(2)? as u64,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    // ---- Groups ----

    pub fn replace_groups_for_kind(&self, kind: MediaKind, groups: &[GroupInsert]) -> Result<()> {
        let now = now_unix();
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute("DELETE FROM groups WHERE kind = ?1", params![kind.as_str()])
            .map_err(db_err)?;
        insert_groups_in_tx(&tx, groups, now)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn query_groups(
        &self,
        filter: &GroupFilter,
        sort: GroupSort,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<DuplicateGroup>> {
        let mut sql = String::from(
            "SELECT g.id, g.kind, g.tier, g.confidence, g.member_count, g.total_size,
                    g.reclaimable_size, g.has_zero_byte, g.preview_file_id,
                    g.preview_path, g.preview_mtime_ns, g.created_at
             FROM groups g WHERE 1=1",
        );
        let mut bind_vals: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(kind) = filter.kind {
            sql.push_str(" AND g.kind = ?");
            bind_vals.push(kind.as_str().to_string().into());
        }
        if let Some(tier) = filter.tier {
            sql.push_str(" AND g.tier = ?");
            bind_vals.push(tier.as_str().to_string().into());
        }
        if filter.hide_zero_byte {
            sql.push_str(" AND g.has_zero_byte = 0");
        }
        if let Some(min_size) = filter.min_size
            && min_size > 0
        {
            sql.push_str(" AND g.total_size >= ?");
            bind_vals.push((min_size as i64).into());
        }
        if let Some(search) = &filter.search {
            let trimmed = search.trim();
            if !trimmed.is_empty() {
                sql.push_str(
                    " AND EXISTS (
                        SELECT 1 FROM group_members gm
                        JOIN files f ON f.id = gm.file_id
                        WHERE gm.group_id = g.id AND LOWER(f.path) LIKE LOWER(?)
                     )",
                );
                bind_vals.push(format!("%{trimmed}%").into());
            }
        }
        sql.push_str(match sort {
            GroupSort::ReclaimableDesc => {
                " ORDER BY g.reclaimable_size DESC, g.total_size DESC, g.id ASC"
            }
            GroupSort::SizeDesc => " ORDER BY g.total_size DESC, g.id ASC",
            GroupSort::CountDesc => {
                " ORDER BY g.member_count DESC, g.reclaimable_size DESC, g.id ASC"
            }
            GroupSort::ConfidenceDesc => {
                " ORDER BY g.confidence DESC, g.reclaimable_size DESC, g.id ASC"
            }
            GroupSort::ConfidenceAsc => {
                " ORDER BY g.confidence ASC, g.reclaimable_size DESC, g.id ASC"
            }
            GroupSort::Kind => " ORDER BY g.kind ASC, g.reclaimable_size DESC, g.id ASC",
        });
        sql.push_str(" LIMIT ? OFFSET ?");
        bind_vals.push((limit as i64).into());
        bind_vals.push((offset as i64).into());

        let mut stmt = self.conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), row_to_group)
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn get_group_detail(&self, group_id: GroupId) -> Result<Option<GroupDetail>> {
        let Some(group) = self
            .conn
            .query_row(
                "SELECT id, kind, tier, confidence, member_count, total_size,
                        reclaimable_size, has_zero_byte, preview_file_id,
                        preview_path, preview_mtime_ns, created_at
                 FROM groups WHERE id = ?1",
                params![group_id.0],
                row_to_group,
            )
            .optional()
            .map_err(db_err)?
        else {
            return Ok(None);
        };

        let mut mstmt = self
            .conn
            .prepare(
                "SELECT f.id, f.source_id, f.path, f.path_key, f.size, f.mtime_ns,
                        f.vol_id, f.file_id, f.kind, f.width, f.height, f.duration_ms,
                        f.fps, f.codec, f.container, f.bitrate, f.status, f.error,
                        f.first_seen_at, f.last_scanned_at,
                        gm.keep, gm.suggested_keep, gm.ignored, gm.is_hardlink,
                        h.full_hash, h.phash
                 FROM group_members gm
                 JOIN files f ON f.id = gm.file_id
                 LEFT JOIN hashes h ON h.file_id = f.id
                 WHERE gm.group_id = ?1
                 ORDER BY gm.suggested_keep DESC, f.size DESC, f.path ASC",
            )
            .map_err(db_err)?;
        let members = mstmt
            .query_map(params![group_id.0], |row| {
                let file = row_to_media_file(row)?;
                let keep = row.get::<_, i64>(20)? != 0;
                let suggested_keep = row.get::<_, i64>(21)? != 0;
                let ignored = row.get::<_, i64>(22)? != 0;
                let is_hardlink = row.get::<_, i64>(23)? != 0;
                let full_hash_vec: Option<Vec<u8>> = row.get(24)?;
                let phash: Option<i64> = row.get(25)?;
                Ok(GroupMember {
                    file,
                    keep,
                    suggested_keep,
                    ignored,
                    is_hardlink,
                    full_hash_prefix: full_hash_vec.map(|v| hex_prefix(&v, 6)),
                    phash: phash.map(|p| p as u64),
                })
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;

        let mut pstmt = self
            .conn
            .prepare(
                "SELECT file_a, file_b, confidence, is_exact, phash_distance, ssim, rmse,
                        video_match_fraction, video_median_distance, video_shift
                 FROM group_pairs WHERE group_id = ?1 ORDER BY confidence ASC, file_a, file_b",
            )
            .map_err(db_err)?;
        let pairs = pstmt
            .query_map(params![group_id.0], |row| {
                Ok(PairScore {
                    file_a: FileId(row.get(0)?),
                    file_b: FileId(row.get(1)?),
                    confidence: row.get::<_, i64>(2)? as u8,
                    is_exact: row.get::<_, i64>(3)? != 0,
                    phash_distance: row.get::<_, Option<i64>>(4)?.map(|v| v as u32),
                    ssim: row.get(5)?,
                    rmse: row.get(6)?,
                    video_match_fraction: row.get(7)?,
                    video_median_distance: row.get(8)?,
                    video_shift: row.get(9)?,
                })
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;

        Ok(Some(GroupDetail {
            group,
            members,
            pairs,
        }))
    }

    pub fn set_member_keep(&self, group_id: GroupId, file_id: FileId, keep: bool) -> Result<()> {
        self.conn
            .execute(
                "UPDATE group_members SET keep = ?1 WHERE group_id = ?2 AND file_id = ?3",
                params![i64::from(keep), group_id.0, file_id.0],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn active_group_member_count(&self, group_id: GroupId) -> Result<usize> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM group_members WHERE group_id = ?1",
                params![group_id.0],
                |row| row.get(0),
            )
            .map_err(db_err)?;
        Ok(count as usize)
    }

    pub fn find_groups_for_file(&self, file_id: FileId) -> Result<Vec<GroupId>> {
        let mut stmt = self
            .conn
            .prepare("SELECT group_id FROM group_members WHERE file_id = ?1")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![file_id.0], |row| Ok(GroupId(row.get(0)?)))
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    // ---- Ignored pairs ----

    pub fn record_ignored_pair(&self, path_key_a: &str, path_key_b: &str) -> Result<()> {
        let (a, b) = canonical_pair(path_key_a, path_key_b);
        let now = now_unix();
        self.conn
            .execute(
                "INSERT OR REPLACE INTO ignored_pairs (a, b, at) VALUES (?1, ?2, ?3)",
                params![a, b, now],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn remove_ignored_pair(&self, path_key_a: &str, path_key_b: &str) -> Result<()> {
        let (a, b) = canonical_pair(path_key_a, path_key_b);
        self.conn
            .execute(
                "DELETE FROM ignored_pairs WHERE a = ?1 AND b = ?2",
                params![a, b],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn ignored_pairs_set(&self) -> Result<HashSet<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT a, b FROM ignored_pairs")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<HashSet<_>, _>>()
            .map_err(db_err)
    }

    pub fn list_ignored_pairs(&self) -> Result<Vec<IgnoredPair>> {
        let mut stmt = self
            .conn
            .prepare("SELECT a, b, at FROM ignored_pairs ORDER BY at DESC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(IgnoredPair {
                    path_key_a: row.get(0)?,
                    path_key_b: row.get(1)?,
                    at: row.get(2)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    // ---- Deletions ----

    pub fn record_deletion_and_update_catalog(
        &self,
        file_id: FileId,
        path: &str,
        size: u64,
        method: DeletionMethod,
        outcome: &DeletionOutcome,
    ) -> Result<DeletionRecord> {
        let now = now_unix();
        let outcome_str = outcome.as_str();
        let tx = self.conn.unchecked_transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO deletions (path, size, method, outcome, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![path, size as i64, method.as_str(), outcome_str, now],
        )
        .map_err(db_err)?;
        let id = tx.last_insert_rowid();

        if matches!(
            outcome,
            DeletionOutcome::Deleted | DeletionOutcome::AlreadyGone
        ) {
            let mut affected_stmt = tx
                .prepare("SELECT group_id FROM group_members WHERE file_id = ?1")
                .map_err(db_err)?;
            let affected: Vec<i64> = affected_stmt
                .query_map(params![file_id.0], |row| row.get(0))
                .map_err(db_err)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(db_err)?;
            drop(affected_stmt);

            tx.execute("DELETE FROM files WHERE id = ?1", params![file_id.0])
                .map_err(db_err)?;

            for gid in affected {
                recompute_group_after_member_removed(&tx, gid)?;
            }
        }

        tx.commit().map_err(db_err)?;
        Ok(DeletionRecord {
            id,
            path: path.to_string(),
            size,
            method: method.as_str().to_string(),
            outcome: outcome_str,
            at: now,
        })
    }

    pub fn list_deletions(&self, offset: usize, limit: usize) -> Result<Vec<DeletionRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, path, size, method, outcome, at FROM deletions
                 ORDER BY at DESC, id DESC LIMIT ?1 OFFSET ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![limit as i64, offset as i64], |row| {
                Ok(DeletionRecord {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    size: row.get::<_, i64>(2)? as u64,
                    method: row.get(3)?,
                    outcome: row.get(4)?,
                    at: row.get(5)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    // ---- Issues & summary ----

    pub fn list_issues(&self, offset: usize, limit: usize) -> Result<Vec<ScanIssue>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, path, kind, COALESCE(error, 'unknown error'), last_scanned_at
                 FROM files WHERE status = 'error'
                 ORDER BY last_scanned_at DESC, id DESC LIMIT ?1 OFFSET ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![limit as i64, offset as i64], |row| {
                let kind_str: String = row.get(2)?;
                Ok(ScanIssue {
                    file_id: FileId(row.get(0)?),
                    path: row.get(1)?,
                    kind: MediaKind::parse(&kind_str).unwrap_or(MediaKind::Image),
                    error: row.get(3)?,
                    last_scanned_at: row.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    }

    pub fn summary_stats(&self) -> Result<CatalogSummary> {
        let total_files: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .map_err(db_err)?;
        let image_files: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM files WHERE kind = 'image'", [], |r| {
                r.get(0)
            })
            .map_err(db_err)?;
        let video_files: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM files WHERE kind = 'video'", [], |r| {
                r.get(0)
            })
            .map_err(db_err)?;
        let pending_video_visual: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM files WHERE kind = 'video' AND status NOT IN ('indexed', 'error', 'missing')",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let total_groups: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM groups", [], |r| r.get(0))
            .map_err(db_err)?;
        let exact_groups: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM groups WHERE tier = 'exact'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let visual_groups: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM groups WHERE tier = 'visual'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mixed_groups: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM groups WHERE tier = 'mixed'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let total_reclaimable_bytes: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(reclaimable_size), 0) FROM groups WHERE has_zero_byte = 0",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let issue_count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM files WHERE status = 'error'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let reclaimed_bytes_total: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(SUM(size), 0) FROM deletions WHERE outcome = 'deleted'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;

        Ok(CatalogSummary {
            total_files: total_files as u64,
            image_files: image_files as u64,
            video_files: video_files as u64,
            pending_video_visual: pending_video_visual as u64,
            total_groups: total_groups as u64,
            exact_groups: exact_groups as u64,
            visual_groups: visual_groups as u64,
            mixed_groups: mixed_groups as u64,
            total_reclaimable_bytes: total_reclaimable_bytes as u64,
            issue_count: issue_count as u64,
            reclaimed_bytes_total: reclaimed_bytes_total as u64,
        })
    }

    pub fn is_path_in_sources(&self, path_key: &str) -> Result<bool> {
        let sources = self.list_sources()?;
        Ok(sources.iter().any(|s| {
            path_key == s.root_key
                || path_key.starts_with(&format!(
                    "{}{}",
                    s.root_key,
                    if cfg!(windows) { '\\' } else { '/' }
                ))
        }))
    }
}

fn configure_connection(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(db_err)
}

fn canonical_pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

fn insert_groups_in_tx(
    tx: &rusqlite::Transaction<'_>,
    groups: &[GroupInsert],
    now: i64,
) -> Result<()> {
    let mut ins_group = tx
        .prepare_cached(
            "INSERT INTO groups (
                kind, tier, confidence, member_count, total_size, reclaimable_size,
                has_zero_byte, preview_file_id, preview_path, preview_mtime_ns, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .map_err(db_err)?;
    let mut ins_member = tx
        .prepare_cached(
            "INSERT INTO group_members (group_id, file_id, keep, suggested_keep, is_hardlink)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(db_err)?;
    let mut ins_pair = tx
        .prepare_cached(
            "INSERT OR IGNORE INTO group_pairs (
                group_id, file_a, file_b, confidence, is_exact, phash_distance, ssim, rmse,
                video_match_fraction, video_median_distance, video_shift
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .map_err(db_err)?;

    for g in groups {
        ins_group
            .execute(params![
                g.kind.as_str(),
                g.tier.as_str(),
                i64::from(g.confidence),
                g.members.len() as i64,
                g.total_size as i64,
                g.reclaimable_size as i64,
                i64::from(g.has_zero_byte),
                g.preview_file_id.map(|id| id.0),
                g.preview_path,
                g.preview_mtime_ns,
                now,
            ])
            .map_err(db_err)?;
        let gid = tx.last_insert_rowid();
        for m in &g.members {
            ins_member
                .execute(params![
                    gid,
                    m.file_id.0,
                    i64::from(m.keep),
                    i64::from(m.suggested_keep),
                    i64::from(m.is_hardlink),
                ])
                .map_err(db_err)?;
        }
        for p in &g.pairs {
            let s = &p.score;
            let (a, b) = if s.file_a <= s.file_b {
                (s.file_a.0, s.file_b.0)
            } else {
                (s.file_b.0, s.file_a.0)
            };
            ins_pair
                .execute(params![
                    gid,
                    a,
                    b,
                    i64::from(s.confidence),
                    i64::from(s.is_exact),
                    s.phash_distance.map(i64::from),
                    s.ssim,
                    s.rmse,
                    s.video_match_fraction,
                    s.video_median_distance,
                    s.video_shift,
                ])
                .map_err(db_err)?;
        }
    }
    Ok(())
}

fn prune_empty_or_singleton_groups(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    tx.execute(
        "DELETE FROM groups WHERE (SELECT COUNT(*) FROM group_members gm WHERE gm.group_id = groups.id) < 2",
        [],
    )
    .map_err(db_err)?;
    Ok(())
}

fn recompute_group_after_member_removed(tx: &rusqlite::Transaction<'_>, gid: i64) -> Result<()> {
    let mut stmt = tx
        .prepare(
            "SELECT f.id, f.size, f.path, f.mtime_ns, gm.is_hardlink, gm.suggested_keep
             FROM group_members gm JOIN files f ON f.id = gm.file_id
             WHERE gm.group_id = ?1",
        )
        .map_err(db_err)?;
    let rows: Vec<(i64, i64, String, i64, i64, i64)> = stmt
        .query_map(params![gid], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .map_err(db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db_err)?;
    drop(stmt);

    if rows.len() < 2 {
        tx.execute("DELETE FROM groups WHERE id = ?1", params![gid])
            .map_err(db_err)?;
        return Ok(());
    }

    let total_size: u64 = rows.iter().map(|r| r.1.max(0) as u64).sum();
    let keep_row = rows
        .iter()
        .find(|r| r.5 != 0)
        .or_else(|| rows.iter().max_by_key(|r| r.1))
        .unwrap();
    let keep_size = keep_row.1.max(0) as u64;
    let unique_non_hardlink_sum: u64 = rows
        .iter()
        .filter(|r| r.4 == 0)
        .map(|r| r.1.max(0) as u64)
        .sum();
    let reclaimable = if rows.iter().any(|r| r.1 == 0) {
        0
    } else {
        unique_non_hardlink_sum.saturating_sub(keep_size)
    };
    let min_conf: i64 = tx
        .query_row(
            "SELECT COALESCE(MIN(confidence), 100) FROM group_pairs WHERE group_id = ?1",
            params![gid],
            |r| r.get(0),
        )
        .map_err(db_err)?;

    tx.execute(
        "UPDATE groups SET member_count = ?1, total_size = ?2, reclaimable_size = ?3,
            confidence = ?4, preview_file_id = ?5, preview_path = ?6, preview_mtime_ns = ?7
         WHERE id = ?8",
        params![
            rows.len() as i64,
            total_size as i64,
            reclaimable as i64,
            min_conf,
            keep_row.0,
            keep_row.2,
            keep_row.3,
            gid,
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

fn row_to_media_file(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaFile> {
    let kind_str: String = row.get(8)?;
    let status_str: String = row.get(16)?;
    Ok(MediaFile {
        id: FileId(row.get(0)?),
        source_id: SourceId(row.get(1)?),
        path: row.get(2)?,
        path_key: row.get(3)?,
        size: row.get::<_, i64>(4)?.max(0) as u64,
        mtime_ns: row.get(5)?,
        identity: FileIdentity {
            vol_id: row.get(6)?,
            file_id: row.get(7)?,
        },
        kind: MediaKind::parse(&kind_str).unwrap_or(MediaKind::Image),
        meta: MediaMetadata {
            width: row.get::<_, Option<i64>>(9)?.map(|v| v as u32),
            height: row.get::<_, Option<i64>>(10)?.map(|v| v as u32),
            duration_ms: row.get::<_, Option<i64>>(11)?.map(|v| v as u64),
            fps: row.get(12)?,
            codec: row.get(13)?,
            container: row.get(14)?,
            bitrate: row.get::<_, Option<i64>>(15)?.map(|v| v as u64),
        },
        status: FileStatus::parse(&status_str).unwrap_or(FileStatus::Pending),
        error: row.get(17)?,
        first_seen_at: row.get(18)?,
        last_scanned_at: row.get(19)?,
    })
}

fn row_to_group(row: &rusqlite::Row<'_>) -> rusqlite::Result<DuplicateGroup> {
    let kind_str: String = row.get(1)?;
    let tier_str: String = row.get(2)?;
    Ok(DuplicateGroup {
        id: GroupId(row.get(0)?),
        kind: MediaKind::parse(&kind_str).unwrap_or(MediaKind::Image),
        tier: GroupTier::parse(&tier_str).unwrap_or(GroupTier::Exact),
        confidence: row.get::<_, i64>(3)? as u8,
        member_count: row.get::<_, i64>(4)? as u32,
        total_size: row.get::<_, i64>(5)?.max(0) as u64,
        reclaimable_size: row.get::<_, i64>(6)?.max(0) as u64,
        has_zero_byte: row.get::<_, i64>(7)? != 0,
        preview_file_id: row.get::<_, Option<i64>>(8)?.map(FileId),
        preview_path: row.get(9)?,
        preview_mtime_ns: row.get(10)?,
        created_at: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_file(source_id: SourceId, path: &str, size: u64, mtime: i64, ino: u8) -> NewFileRecord {
        NewFileRecord {
            source_id,
            path: path.to_string(),
            path_key: path.to_string(),
            size,
            mtime_ns: mtime,
            identity: FileIdentity {
                vol_id: vec![1],
                file_id: vec![ino],
            },
            kind: MediaKind::Image,
            scanned_at: 100,
        }
    }

    #[test]
    fn crud_incremental_and_deletion_dissolves_group() {
        let cat = Catalog::open_in_memory().unwrap();
        let src = cat.add_source(Path::new("/tmp/photos")).unwrap();
        let files = vec![
            mk_file(src.id, "/tmp/photos/a.jpg", 1024, 10, 1),
            mk_file(src.id, "/tmp/photos/b.jpg", 1024, 10, 2),
        ];
        assert_eq!(cat.upsert_files_batch(&files, false).unwrap(), (2, 0));
        assert_eq!(cat.upsert_files_batch(&files, false).unwrap(), (0, 2));

        let colliding = cat.size_collision_files_needing_quick_hash().unwrap();
        assert_eq!(colliding.len(), 2);
        let qh = [7u8; 32];
        cat.store_quick_hashes_batch(&[(colliding[0].id, qh), (colliding[1].id, qh)])
            .unwrap();
        let need_full = cat.quick_hash_collision_files_needing_full_hash().unwrap();
        assert_eq!(need_full.len(), 2);
        let fh = [9u8; 32];
        cat.store_full_hashes_batch(&[(colliding[0].id, fh), (colliding[1].id, fh)])
            .unwrap();

        let exact = cat.exact_hash_map(MediaKind::Image).unwrap();
        assert_eq!(exact.get(&fh).unwrap().len(), 2);

        cat.replace_groups_for_kind(
            MediaKind::Image,
            &[GroupInsert {
                kind: MediaKind::Image,
                tier: GroupTier::Exact,
                confidence: 100,
                total_size: 2048,
                reclaimable_size: 1024,
                has_zero_byte: false,
                preview_file_id: Some(colliding[0].id),
                preview_path: Some(colliding[0].path.clone()),
                preview_mtime_ns: Some(10),
                members: vec![
                    GroupMemberInsert {
                        file_id: colliding[0].id,
                        keep: true,
                        suggested_keep: true,
                        is_hardlink: false,
                    },
                    GroupMemberInsert {
                        file_id: colliding[1].id,
                        keep: false,
                        suggested_keep: false,
                        is_hardlink: false,
                    },
                ],
                pairs: vec![PairInsert {
                    score: PairScore {
                        file_a: colliding[0].id,
                        file_b: colliding[1].id,
                        confidence: 100,
                        is_exact: true,
                        phash_distance: None,
                        ssim: None,
                        rmse: None,
                        video_match_fraction: None,
                        video_median_distance: None,
                        video_shift: None,
                    },
                }],
            }],
        )
        .unwrap();

        let groups = cat
            .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 50)
            .unwrap();
        assert_eq!(groups.len(), 1);
        let detail = cat.get_group_detail(groups[0].id).unwrap().unwrap();
        assert_eq!(detail.members.len(), 2);

        cat.record_deletion_and_update_catalog(
            colliding[1].id,
            &colliding[1].path,
            1024,
            DeletionMethod::Trash,
            &DeletionOutcome::Deleted,
        )
        .unwrap();

        let groups_after = cat
            .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 50)
            .unwrap();
        assert!(groups_after.is_empty());
        assert_eq!(cat.list_deletions(0, 10).unwrap().len(), 1);

        cat.record_ignored_pair("b", "a").unwrap();
        assert!(
            cat.ignored_pairs_set()
                .unwrap()
                .contains(&("a".to_string(), "b".to_string()))
        );
    }
}
