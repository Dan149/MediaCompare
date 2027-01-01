use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct FileId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GroupId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Video,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "image" => Some(Self::Image),
            "video" => Some(Self::Video),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupTier {
    Exact,
    Visual,
    Mixed,
}

impl GroupTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Visual => "visual",
            Self::Mixed => "mixed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "exact" => Some(Self::Exact),
            "visual" => Some(Self::Visual),
            "mixed" => Some(Self::Mixed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Pending,
    Hashed,
    Indexed,
    Error,
    Missing,
}

impl FileStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Hashed => "hashed",
            Self::Indexed => "indexed",
            Self::Error => "error",
            Self::Missing => "missing",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "hashed" => Some(Self::Hashed),
            "indexed" => Some(Self::Indexed),
            "error" => Some(Self::Error),
            "missing" => Some(Self::Missing),
            _ => None,
        }
    }
}

/// OS-level file identity used for hard-link detection and change detection.
/// On Windows: volume serial number + 64/128-bit file index.
/// On Linux: `st_dev` + `st_ino`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct FileIdentity {
    pub vol_id: Vec<u8>,
    pub file_id: Vec<u8>,
}

impl FileIdentity {
    pub fn is_empty(&self) -> bool {
        self.vol_id.is_empty() || self.file_id.is_empty()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    pub fps: Option<f64>,
    pub codec: Option<String>,
    pub container: Option<String>,
    pub bitrate: Option<u64>,
}

impl MediaMetadata {
    pub fn aspect_ratio(&self) -> Option<f64> {
        let (w, h) = (self.width?, self.height?);
        if h == 0 {
            None
        } else {
            Some(f64::from(w) / f64::from(h))
        }
    }

    pub fn pixel_count(&self) -> u64 {
        u64::from(self.width.unwrap_or(0)) * u64::from(self.height.unwrap_or(0))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFile {
    pub id: FileId,
    pub source_id: SourceId,
    pub path: String,
    pub path_key: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub identity: FileIdentity,
    pub kind: MediaKind,
    pub meta: MediaMetadata,
    pub status: FileStatus,
    pub error: Option<String>,
    pub first_seen_at: i64,
    pub last_scanned_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileHashes {
    pub file_id: FileId,
    pub quick_hash: Option<[u8; 32]>,
    pub full_hash: Option<[u8; 32]>,
    pub phash: Option<u64>,
    pub color_hist: Option<Vec<u8>>,
    pub computed_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoSample {
    pub idx: u32,
    pub t_ms: u64,
    pub phash: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairScore {
    pub file_a: FileId,
    pub file_b: FileId,
    /// Normalized 0..=100 confidence score (100 = byte-identical exact duplicate).
    pub confidence: u8,
    pub is_exact: bool,
    pub phash_distance: Option<u32>,
    pub ssim: Option<f64>,
    pub rmse: Option<f64>,
    pub video_match_fraction: Option<f64>,
    pub video_median_distance: Option<f64>,
    pub video_shift: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupMember {
    pub file: MediaFile,
    pub keep: bool,
    pub suggested_keep: bool,
    pub ignored: bool,
    pub is_hardlink: bool,
    pub full_hash_prefix: Option<String>,
    pub phash: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub id: GroupId,
    pub kind: MediaKind,
    pub tier: GroupTier,
    pub confidence: u8,
    pub member_count: u32,
    pub total_size: u64,
    pub reclaimable_size: u64,
    pub has_zero_byte: bool,
    pub preview_file_id: Option<FileId>,
    pub preview_path: Option<String>,
    pub preview_mtime_ns: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupDetail {
    pub group: DuplicateGroup,
    pub members: Vec<GroupMember>,
    pub pairs: Vec<PairScore>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeletionMethod {
    Trash,
    Permanent,
}

impl DeletionMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trash => "trash",
            Self::Permanent => "permanent",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeletionOutcome {
    Deleted,
    AlreadyGone,
    Failed(String),
}

impl DeletionOutcome {
    pub fn as_str(&self) -> String {
        match self {
            Self::Deleted => "deleted".to_string(),
            Self::AlreadyGone => "already_gone".to_string(),
            Self::Failed(msg) => format!("failed: {msg}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletionRecord {
    pub id: i64,
    pub path: String,
    pub size: u64,
    pub method: String,
    pub outcome: String,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanIssue {
    pub file_id: FileId,
    pub path: String,
    pub kind: MediaKind,
    pub error: String,
    pub last_scanned_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceRoot {
    pub id: SourceId,
    pub root: PathBuf,
    pub root_key: String,
    pub added_at: i64,
    pub last_scan_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IgnoredPair {
    pub path_key_a: String,
    pub path_key_b: String,
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupSort {
    #[default]
    ReclaimableDesc,
    SizeDesc,
    CountDesc,
    ConfidenceDesc,
    ConfidenceAsc,
    Kind,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GroupFilter {
    pub kind: Option<MediaKind>,
    pub tier: Option<GroupTier>,
    pub search: Option<String>,
    pub min_size: Option<u64>,
    pub hide_zero_byte: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CatalogSummary {
    pub total_files: u64,
    pub image_files: u64,
    pub video_files: u64,
    pub pending_video_visual: u64,
    pub total_groups: u64,
    pub exact_groups: u64,
    pub visual_groups: u64,
    pub mixed_groups: u64,
    pub total_reclaimable_bytes: u64,
    pub issue_count: u64,
    pub reclaimed_bytes_total: u64,
}
