use std::path::Path;

use mc_core::{MediaMetadata, Result, VideoSample, is_gif_ext};
use tokio_util::sync::CancellationToken;

use crate::backend::MediaBackend;
use crate::image_ops::compute_dct_phash_from_gray32;

/// Probe video metadata (including animated GIFs) via the configured `MediaBackend`.
pub fn probe_video(
    path: &Path,
    backend: &dyn MediaBackend,
    cancel: &CancellationToken,
) -> Result<MediaMetadata> {
    backend.probe_video(path, cancel)
}

/// Compute evenly spaced sample timestamps across 5%–95% of video duration.
/// Tiny videos (< 2 s) use `min(k, max(4, floor(duration_sec * 2)))` samples.
pub fn sample_timestamps(duration_ms: u64, k: usize) -> Vec<u64> {
    let k = k.max(1);
    if duration_ms == 0 {
        return vec![0];
    }
    let count = if duration_ms < 2000 {
        let secs = (duration_ms as f64) / 1000.0;
        let tiny = (secs * 2.0).floor() as usize;
        k.min(tiny.max(4))
    } else {
        k
    };
    let d = duration_ms as f64;
    let start = 0.05 * d;
    let span = 0.90 * d;
    (0..count)
        .map(|i| {
            let t = start + span * ((i as f64 + 0.5) / count as f64);
            t.round().clamp(0.0, (duration_ms.saturating_sub(1)) as f64) as u64
        })
        .collect()
}

/// Extract K frame signatures (video stream only; audio is ignored) using the `MediaBackend`.
pub fn extract_video_samples(
    path: &Path,
    meta: &MediaMetadata,
    k: usize,
    fast_keyframe: bool,
    backend: &dyn MediaBackend,
    cancel: &CancellationToken,
) -> Result<Vec<VideoSample>> {
    let duration_ms = meta.duration_ms.unwrap_or(0);
    let timestamps = sample_timestamps(duration_ms, k);
    let is_gif = is_gif_ext(path) || meta.container.as_deref() == Some("gif");
    let mut samples = Vec::with_capacity(timestamps.len());

    for (idx, t_ms) in timestamps.into_iter().enumerate() {
        if cancel.is_cancelled() {
            return Err(mc_core::McError::Cancelled);
        }
        let gray = backend.extract_video_frame_gray32(path, t_ms, fast_keyframe, is_gif, cancel)?;
        let phash = compute_dct_phash_from_gray32(&gray);
        samples.push(VideoSample {
            idx: idx as u32,
            t_ms,
            phash,
        });
    }
    Ok(samples)
}

/// Extract a display frame for the video comparator, caching it on disk under `frames_dir`.
#[allow(clippy::too_many_arguments)]
pub fn extract_cached_display_frame(
    frames_dir: &Path,
    file_id: i64,
    mtime_ns: i64,
    path: &Path,
    t_ms: u64,
    max_edge: u32,
    backend: &dyn MediaBackend,
    cancel: &CancellationToken,
) -> Result<(u32, u32, Vec<u8>)> {
    let bucket_ms = (t_ms / 100) * 100;
    let cache_path = frames_dir.join(format!("{file_id}-{mtime_ns}-{bucket_ms}-{max_edge}.png"));
    if cache_path.is_file()
        && let Ok(img) = image::open(&cache_path)
    {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        return Ok((w, h, rgba.into_raw()));
    }

    let is_gif = is_gif_ext(path);
    let rgba = backend.extract_video_frame_rgba(path, t_ms, max_edge, is_gif, cancel)?;
    let _ = std::fs::create_dir_all(frames_dir);
    let _ = rgba.save(&cache_path);
    let (w, h) = rgba.dimensions();
    Ok((w, h, rgba.into_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_timestamps_normal_and_tiny() {
        let normal = sample_timestamps(10_000, 16);
        assert_eq!(normal.len(), 16);
        assert!(normal[0] > 500 && normal[0] < 1500);
        assert!(normal[15] > 8500 && normal[15] < 9500);

        let tiny = sample_timestamps(1000, 16);
        assert_eq!(tiny.len(), 4);

        let zero = sample_timestamps(0, 16);
        assert_eq!(zero, vec![0]);
    }
}
