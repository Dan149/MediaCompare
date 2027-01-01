use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::error::{McError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionMode {
    ExactOnly,
    #[default]
    Balanced,
    Loose,
}

impl DetectionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExactOnly => "exact_only",
            Self::Balanced => "balanced",
            Self::Loose => "loose",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ExactOnly => "Exact only",
            Self::Balanced => "Balanced",
            Self::Loose => "Loose",
        }
    }

    pub fn image_thresholds(self) -> ImageThresholds {
        match self {
            Self::ExactOnly | Self::Balanced => ImageThresholds::balanced(),
            Self::Loose => ImageThresholds::loose(),
        }
    }

    pub fn video_thresholds(self) -> VideoThresholds {
        match self {
            Self::ExactOnly | Self::Balanced => VideoThresholds::balanced(),
            Self::Loose => VideoThresholds::loose(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ImageThresholds {
    pub phash_max_distance: u32,
    pub aspect_ratio_tolerance: f64,
    pub min_ssim: f64,
    pub max_rmse: f64,
    pub max_color_distance: f64,
}

impl ImageThresholds {
    pub fn balanced() -> Self {
        Self {
            phash_max_distance: 6,
            aspect_ratio_tolerance: 0.02,
            min_ssim: 0.88,
            max_rmse: 0.14,
            max_color_distance: 0.28,
        }
    }

    pub fn loose() -> Self {
        Self {
            phash_max_distance: 12,
            aspect_ratio_tolerance: 0.02,
            min_ssim: 0.72,
            max_rmse: 0.26,
            max_color_distance: 0.45,
        }
    }
}

impl Default for ImageThresholds {
    fn default() -> Self {
        Self::balanced()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct VideoThresholds {
    pub sample_count: usize,
    pub phash_max_distance: u32,
    pub match_fraction_min: f64,
    pub median_distance_max: f64,
    pub duration_rel_tolerance: f64,
    pub duration_abs_tolerance_ms: u64,
    pub aspect_ratio_tolerance: f64,
    pub max_temporal_shift: i32,
    pub fast_keyframe_seek: bool,
}

impl VideoThresholds {
    pub fn balanced() -> Self {
        Self {
            sample_count: 16,
            phash_max_distance: 8,
            match_fraction_min: 0.85,
            median_distance_max: 8.0,
            duration_rel_tolerance: 0.02,
            duration_abs_tolerance_ms: 1000,
            aspect_ratio_tolerance: 0.02,
            max_temporal_shift: 2,
            fast_keyframe_seek: false,
        }
    }

    pub fn loose() -> Self {
        Self {
            sample_count: 16,
            phash_max_distance: 14,
            match_fraction_min: 0.70,
            median_distance_max: 14.0,
            duration_rel_tolerance: 0.05,
            duration_abs_tolerance_ms: 2000,
            aspect_ratio_tolerance: 0.02,
            max_temporal_shift: 2,
            fast_keyframe_seek: false,
        }
    }
}

impl Default for VideoThresholds {
    fn default() -> Self {
        Self::balanced()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IoConcurrency {
    #[default]
    Auto,
    Fixed(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceConfig {
    pub worker_threads: usize,
    pub io_concurrency: IoConcurrency,
    pub background_mode: bool,
    pub queue_capacity: usize,
    pub ffmpeg_concurrency: usize,
}

impl Default for ResourceConfig {
    fn default() -> Self {
        let cores = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(4);
        Self {
            worker_threads: cores.max(1),
            io_concurrency: IoConcurrency::Auto,
            background_mode: false,
            queue_capacity: 512,
            ffmpeg_concurrency: (cores / 2).clamp(1, 4),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    DarkRed,
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::DarkRed => "Crimson Dark",
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "System",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    pub theme: ThemeMode,
    pub thumbnail_size: u32,
    pub hide_zero_byte: bool,
    pub cache_dir: Option<PathBuf>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::DarkRed,
            thumbnail_size: 160,
            hide_zero_byte: true,
            cache_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanConfig {
    pub follow_symlinks: bool,
    pub exclude_globs: Vec<String>,
    pub thorough_rescan: bool,
    pub paranoid_verify: bool,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            follow_symlinks: false,
            exclude_globs: default_exclude_globs(),
            thorough_rescan: false,
            paranoid_verify: false,
        }
    }
}

pub fn default_exclude_globs() -> Vec<String> {
    vec![
        "**/.thumbnails/**".to_string(),
        "**/node_modules/**".to_string(),
        "**/$RECYCLE.BIN/**".to_string(),
        "**/System Volume Information/**".to_string(),
        "**/.Trash/**".to_string(),
        "**/.Trash-*/**".to_string(),
        "**/Thumbs.db".to_string(),
        "**/.DS_Store".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FfmpegConfig {
    pub custom_dir: Option<PathBuf>,
    pub timeout_secs: u64,
}

impl Default for FfmpegConfig {
    fn default() -> Self {
        Self {
            custom_dir: None,
            timeout_secs: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    pub mode: DetectionMode,
    pub use_custom_thresholds: bool,
    pub image_thresholds: ImageThresholds,
    pub video_thresholds: VideoThresholds,
    pub resources: ResourceConfig,
    pub ui: UiConfig,
    pub scan: ScanConfig,
    pub ffmpeg: FfmpegConfig,
}

impl AppConfig {
    pub fn active_image_thresholds(&self) -> ImageThresholds {
        if self.use_custom_thresholds {
            self.image_thresholds
        } else {
            self.mode.image_thresholds()
        }
    }

    pub fn active_video_thresholds(&self) -> VideoThresholds {
        if self.use_custom_thresholds {
            let mut vt = self.video_thresholds;
            vt.sample_count = vt.sample_count.clamp(8, 32);
            vt
        } else {
            let mut vt = self.mode.video_thresholds();
            vt.fast_keyframe_seek = self.video_thresholds.fast_keyframe_seek;
            vt
        }
    }

    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)?;
        toml::from_str(&raw).map_err(|e| McError::Config(format!("failed to parse config: {e}")))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let raw = toml::to_string_pretty(self)
            .map_err(|e| McError::Config(format!("failed to serialize config: {e}")))?;
        std::fs::write(path, raw)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub catalog_db: PathBuf,
    pub thumbs_dir: PathBuf,
    pub frames_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let proj = directories::ProjectDirs::from("", "", "MediaCompare")
            .ok_or_else(|| McError::Config("could not resolve OS app directories".to_string()))?;
        let data_dir = proj.data_local_dir().to_path_buf();
        let config_file = proj.config_dir().join("config.toml");
        Ok(Self {
            catalog_db: data_dir.join("catalog.db"),
            thumbs_dir: data_dir.join("thumbs"),
            frames_dir: data_dir.join("frames"),
            config_file,
            data_dir,
        })
    }

    pub fn with_cache_override(&self, cache_dir: Option<&Path>) -> Self {
        let base = cache_dir.unwrap_or(&self.data_dir);
        Self {
            config_file: self.config_file.clone(),
            data_dir: self.data_dir.clone(),
            catalog_db: self.catalog_db.clone(),
            thumbs_dir: base.join("thumbs"),
            frames_dir: base.join("frames"),
        }
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        if let Some(parent) = self.config_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.thumbs_dir)?;
        std::fs::create_dir_all(&self.frames_dir)?;
        Ok(())
    }
}
