use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::types::{CatalogSummary, DeletionRecord, GroupId, MediaKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanStage {
    Idle,
    Discovering,
    QuickHashing,
    FullHashing,
    ExactGrouping,
    ImageIndexing,
    VideoIndexing,
    Matching,
    Done,
    Cancelled,
}

impl ScanStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Discovering => "Discovering files",
            Self::QuickHashing => "Quick hashing",
            Self::FullHashing => "Full hashing",
            Self::ExactGrouping => "Grouping exact duplicates",
            Self::ImageIndexing => "Analyzing images",
            Self::VideoIndexing => "Analyzing videos & animated GIFs",
            Self::Matching => "Matching & grouping visual duplicates",
            Self::Done => "Completed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub stage: ScanStage,
    pub files_total: u64,
    pub files_done: u64,
    pub bytes_processed: u64,
    pub throughput_bps: f64,
    pub elapsed_secs: f64,
    pub eta_secs: Option<f64>,
    pub paused: bool,
    pub exact_groups: u64,
    pub visual_groups: u64,
    pub issues: u64,
    pub video_visual_skipped: bool,
}

impl Default for ScanProgress {
    fn default() -> Self {
        Self {
            stage: ScanStage::Idle,
            files_total: 0,
            files_done: 0,
            bytes_processed: 0,
            throughput_bps: 0.0,
            elapsed_secs: 0.0,
            eta_secs: None,
            paused: false,
            exact_groups: 0,
            visual_groups: 0,
            issues: 0,
            video_visual_skipped: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfmpegState {
    pub available: bool,
    pub ffmpeg_path: Option<PathBuf>,
    pub ffprobe_path: Option<PathBuf>,
    pub version: Option<String>,
    pub source_step: Option<String>,
    pub message: Option<String>,
}

impl FfmpegState {
    pub fn missing(message: impl Into<String>) -> Self {
        Self {
            available: false,
            ffmpeg_path: None,
            ffprobe_path: None,
            version: None,
            source_step: None,
            message: Some(message.into()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EngineEvent {
    Progress(ScanProgress),
    GroupsUpdated {
        kind: Option<MediaKind>,
        summary: CatalogSummary,
    },
    ScanFinished {
        cancelled: bool,
        summary: CatalogSummary,
        bytes_read_from_disk: u64,
        video_visual_skipped: bool,
    },
    ScanError(String),
    FfmpegStatusChanged(FfmpegState),
    DeletionCompleted {
        group_id: Option<GroupId>,
        record: DeletionRecord,
        summary: CatalogSummary,
    },
    CacheCleared(u64),
}
