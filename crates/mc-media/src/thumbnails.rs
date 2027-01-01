use std::path::{Path, PathBuf};

use image::{DynamicImage, imageops::FilterType};
use mc_core::{MediaKind, Result, is_gif_ext};
use tokio_util::sync::CancellationToken;

use crate::backend::MediaBackend;
use crate::image_ops::decode_image_normalized;

pub fn thumbnail_path(thumbs_dir: &Path, file_id: i64, mtime_ns: i64, size: u32) -> PathBuf {
    thumbs_dir.join(format!("{file_id}-{mtime_ns}-{size}.png"))
}

/// Lazily generate and cache a PNG thumbnail for an image or video (including animated GIFs).
#[allow(clippy::too_many_arguments)]
pub fn ensure_thumbnail(
    thumbs_dir: &Path,
    file_id: i64,
    mtime_ns: i64,
    path: &Path,
    kind: MediaKind,
    duration_ms: Option<u64>,
    size: u32,
    backend: &dyn MediaBackend,
) -> Result<PathBuf> {
    let out_path = thumbnail_path(thumbs_dir, file_id, mtime_ns, size);
    if out_path.is_file() {
        return Ok(out_path);
    }
    std::fs::create_dir_all(thumbs_dir)?;

    let thumb: DynamicImage = match kind {
        MediaKind::Image => {
            let rgb = decode_image_normalized(path, backend)?;
            DynamicImage::ImageRgb8(rgb).resize(size, size, FilterType::Triangle)
        }
        MediaKind::Video => {
            let t_ms = duration_ms.map(|d| d / 4).unwrap_or(0);
            let cancel = CancellationToken::new();
            let rgba =
                backend.extract_video_frame_rgba(path, t_ms, size, is_gif_ext(path), &cancel)?;
            DynamicImage::ImageRgba8(rgba).resize(size, size, FilterType::Triangle)
        }
    };

    thumb
        .save(&out_path)
        .map_err(|e| mc_core::McError::Media(format!("failed to save thumbnail: {e}")))?;
    Ok(out_path)
}
