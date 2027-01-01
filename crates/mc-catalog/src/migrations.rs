use mc_core::{McError, Result};
use rusqlite::Connection;

const LATEST_VERSION: i64 = 1;

pub fn run_migrations(conn: &mut Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| McError::Database(format!("failed to ensure schema_version: {e}")))?;

    let current: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )
        .map_err(|e| McError::Database(format!("failed to read schema_version: {e}")))?;

    if current < 1 {
        let tx = conn
            .transaction()
            .map_err(|e| McError::Database(format!("failed to start migration v1: {e}")))?;
        tx.execute_batch(MIGRATION_V1)
            .map_err(|e| McError::Database(format!("failed to apply migration v1: {e}")))?;
        tx.execute(
            "INSERT INTO schema_version (version, applied_at) VALUES (1, strftime('%s','now'))",
            [],
        )
        .map_err(|e| McError::Database(format!("failed to record migration v1: {e}")))?;
        tx.commit()
            .map_err(|e| McError::Database(format!("failed to commit migration v1: {e}")))?;
    }

    let _ = LATEST_VERSION;
    Ok(())
}

const MIGRATION_V1: &str = r#"
CREATE TABLE sources (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    root TEXT NOT NULL,
    root_key TEXT NOT NULL UNIQUE,
    added_at INTEGER NOT NULL,
    last_scan_at INTEGER
);

CREATE TABLE files (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    path_key TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime_ns INTEGER NOT NULL,
    vol_id BLOB NOT NULL DEFAULT X'',
    file_id BLOB NOT NULL DEFAULT X'',
    kind TEXT NOT NULL CHECK(kind IN ('image', 'video')),
    width INTEGER,
    height INTEGER,
    duration_ms INTEGER,
    fps REAL,
    codec TEXT,
    container TEXT,
    bitrate INTEGER,
    status TEXT NOT NULL DEFAULT 'pending',
    error TEXT,
    first_seen_at INTEGER NOT NULL,
    last_scanned_at INTEGER NOT NULL,
    UNIQUE(source_id, path_key)
);

CREATE INDEX idx_files_size ON files(size);
CREATE INDEX idx_files_path_key ON files(path_key);
CREATE INDEX idx_files_kind_status ON files(kind, status);
CREATE INDEX idx_files_identity ON files(vol_id, file_id);
CREATE INDEX idx_files_source_scanned ON files(source_id, last_scanned_at);

CREATE TABLE hashes (
    file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    quick_hash BLOB,
    full_hash BLOB,
    phash INTEGER,
    color_hist BLOB,
    computed_at INTEGER NOT NULL
);

CREATE INDEX idx_hashes_quick ON hashes(quick_hash) WHERE quick_hash IS NOT NULL;
CREATE INDEX idx_hashes_full ON hashes(full_hash) WHERE full_hash IS NOT NULL;
CREATE INDEX idx_hashes_phash ON hashes(phash) WHERE phash IS NOT NULL;

CREATE TABLE media_samples (
    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    idx INTEGER NOT NULL,
    t_ms INTEGER NOT NULL,
    phash INTEGER NOT NULL,
    PRIMARY KEY(file_id, idx)
);

CREATE TABLE groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK(kind IN ('image', 'video')),
    tier TEXT NOT NULL CHECK(tier IN ('exact', 'visual', 'mixed')),
    confidence INTEGER NOT NULL,
    member_count INTEGER NOT NULL,
    total_size INTEGER NOT NULL,
    reclaimable_size INTEGER NOT NULL,
    has_zero_byte INTEGER NOT NULL DEFAULT 0,
    preview_file_id INTEGER,
    preview_path TEXT,
    preview_mtime_ns INTEGER,
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_groups_reclaimable ON groups(reclaimable_size DESC);
CREATE INDEX idx_groups_confidence ON groups(confidence DESC);
CREATE INDEX idx_groups_kind_tier ON groups(kind, tier);

CREATE TABLE group_members (
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    keep INTEGER NOT NULL DEFAULT 0,
    suggested_keep INTEGER NOT NULL DEFAULT 0,
    ignored INTEGER NOT NULL DEFAULT 0,
    is_hardlink INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(group_id, file_id)
);

CREATE INDEX idx_group_members_file ON group_members(file_id);

CREATE TABLE group_pairs (
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    file_a INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    file_b INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    confidence INTEGER NOT NULL,
    is_exact INTEGER NOT NULL DEFAULT 0,
    phash_distance INTEGER,
    ssim REAL,
    rmse REAL,
    video_match_fraction REAL,
    video_median_distance REAL,
    video_shift INTEGER,
    PRIMARY KEY(group_id, file_a, file_b)
);

CREATE TABLE deletions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    method TEXT NOT NULL,
    outcome TEXT NOT NULL,
    at INTEGER NOT NULL
);

CREATE TABLE ignored_pairs (
    a TEXT NOT NULL,
    b TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY(a, b)
);
"#;
