#![forbid(unsafe_code)]

pub mod backend;
pub mod ffmpeg;
pub mod image_ops;
pub mod thumbnails;
pub mod video_ops;

pub use backend::{FfmpegBackend, MediaBackend, UnavailableBackend};
pub use ffmpeg::{FfmpegDiscovery, validate_pair};
pub use image_ops::{
    PixelMetrics, color_hist_distance, compare_images_pixel, compute_color_histogram,
    compute_dct_phash_from_gray32, compute_image_signature, decode_image_normalized,
    generate_diff_heatmap, image_confidence_score,
};
pub use thumbnails::{ensure_thumbnail, thumbnail_path};
pub use video_ops::{
    extract_cached_display_frame, extract_video_samples, probe_video, sample_timestamps,
};
