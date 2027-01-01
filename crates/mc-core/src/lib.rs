#![forbid(unsafe_code)]

pub mod classify;
pub mod config;
pub mod error;
pub mod events;
pub mod path;
pub mod types;

pub use classify::{
    classify_extension, is_animated_gif, is_animated_gif_path, is_ffmpeg_fallback_image_ext,
    is_gif_ext, is_supported_image_ext, is_supported_video_ext,
};
pub use config::{
    AppConfig, AppPaths, DetectionMode, FfmpegConfig, ImageThresholds, IoConcurrency,
    ResourceConfig, ScanConfig, ThemeMode, UiConfig, VideoThresholds,
};
pub use error::{McError, Result};
pub use events::{EngineEvent, FfmpegState, ScanProgress, ScanStage};
pub use path::{display_path, normalize_path_key, strip_verbatim_prefix, to_windows_verbatim_path};
pub use types::{
    CatalogSummary, DeletionMethod, DeletionOutcome, DeletionRecord, DuplicateGroup, FileHashes,
    FileId, FileIdentity, FileStatus, GroupDetail, GroupFilter, GroupId, GroupMember, GroupSort,
    GroupTier, IgnoredPair, MediaFile, MediaKind, MediaMetadata, PairScore, ScanIssue, SourceId,
    SourceRoot, VideoSample,
};
