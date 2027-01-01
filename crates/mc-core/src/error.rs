use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum McError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Database(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Media error: {0}")]
    Media(String),

    #[error("FFmpeg not available: {0}")]
    FfmpegUnavailable(String),

    #[error("FFmpeg command failed: {0}")]
    FfmpegFailed(String),

    #[error("Command timed out after {0}s")]
    Timeout(u64),

    #[error("Operation cancelled")]
    Cancelled,

    #[error("Cannot delete the last remaining copy in a group")]
    LastCopyInvariant,

    #[error("File changed on disk since the last scan; please rescan before deleting")]
    FileChangedSinceScan,

    #[error("Refusing to delete symlink or reparse point: {0}")]
    RefuseSymlink(String),

    #[error("Path is not inside a cataloged source: {0}")]
    PathOutsideSources(String),

    #[error("Recycle Bin / Trash failed: {0}")]
    TrashFailed(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Invalid path: {0}")]
    InvalidPath(PathBuf),
}

pub type Result<T> = std::result::Result<T, McError>;
