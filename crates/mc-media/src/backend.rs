use std::path::{Path, PathBuf};
use std::time::Duration;

use image::RgbaImage;
use mc_core::{FfmpegState, McError, MediaMetadata, Result};
use tokio_util::sync::CancellationToken;

use crate::ffmpeg::run_command_bounded;

/// Abstract media backend so video analysis and FFmpeg image fallbacks are mockable in tests
/// and degrade gracefully when FFmpeg is absent.
pub trait MediaBackend: Send + Sync {
    fn status(&self) -> FfmpegState;
    fn is_available(&self) -> bool {
        self.status().available
    }
    fn probe_video(&self, path: &Path, cancel: &CancellationToken) -> Result<MediaMetadata>;
    fn extract_video_frame_gray32(
        &self,
        path: &Path,
        t_ms: u64,
        fast_keyframe: bool,
        is_gif: bool,
        cancel: &CancellationToken,
    ) -> Result<[u8; 1024]>;
    fn extract_video_frame_rgba(
        &self,
        path: &Path,
        t_ms: u64,
        max_edge: u32,
        is_gif: bool,
        cancel: &CancellationToken,
    ) -> Result<RgbaImage>;
    fn decode_fallback_image_rgba(&self, path: &Path) -> Result<RgbaImage>;
}

/// Backend used when FFmpeg/FFprobe is unavailable.
#[derive(Debug, Clone)]
pub struct UnavailableBackend {
    state: FfmpegState,
}

impl UnavailableBackend {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            state: FfmpegState::missing(message),
        }
    }

    pub fn from_state(state: FfmpegState) -> Self {
        Self { state }
    }
}

impl MediaBackend for UnavailableBackend {
    fn status(&self) -> FfmpegState {
        self.state.clone()
    }

    fn probe_video(&self, _path: &Path, _cancel: &CancellationToken) -> Result<MediaMetadata> {
        Err(McError::FfmpegUnavailable(
            self.state
                .message
                .clone()
                .unwrap_or_else(|| "FFmpeg not installed".to_string()),
        ))
    }

    fn extract_video_frame_gray32(
        &self,
        _path: &Path,
        _t_ms: u64,
        _fast_keyframe: bool,
        _is_gif: bool,
        _cancel: &CancellationToken,
    ) -> Result<[u8; 1024]> {
        Err(McError::FfmpegUnavailable(
            "Install FFmpeg to enable visual video matching".to_string(),
        ))
    }

    fn extract_video_frame_rgba(
        &self,
        _path: &Path,
        _t_ms: u64,
        _max_edge: u32,
        _is_gif: bool,
        _cancel: &CancellationToken,
    ) -> Result<RgbaImage> {
        Err(McError::FfmpegUnavailable(
            "Install FFmpeg to view video frames".to_string(),
        ))
    }

    fn decode_fallback_image_rgba(&self, _path: &Path) -> Result<RgbaImage> {
        Err(McError::FfmpegUnavailable(
            "Install FFmpeg to decode AVIF/HEIC images".to_string(),
        ))
    }
}

/// System-installed FFmpeg/FFprobe backend (never bundled or downloaded).
#[derive(Debug, Clone)]
pub struct FfmpegBackend {
    state: FfmpegState,
    ffmpeg_path: PathBuf,
    ffprobe_path: PathBuf,
    timeout: Duration,
}

impl FfmpegBackend {
    pub fn from_state(state: FfmpegState, timeout: Duration) -> Option<Self> {
        if !state.available {
            return None;
        }
        let ffmpeg_path = state.ffmpeg_path.clone()?;
        let ffprobe_path = state.ffprobe_path.clone()?;
        Some(Self {
            state,
            ffmpeg_path,
            ffprobe_path,
            timeout,
        })
    }

    fn run_sync(
        &self,
        exe: &Path,
        args: &[String],
        max_stdout: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<u8>> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| McError::Media(format!("failed to create ffmpeg runtime: {e}")))?;
        let (out, _err) = rt.block_on(run_command_bounded(
            exe,
            args,
            self.timeout,
            max_stdout,
            cancel,
        ))?;
        Ok(out)
    }

    fn seek_args(
        path: &Path,
        t_ms: u64,
        output_seek: bool,
        fast_keyframe: bool,
        vf: &str,
        extra: &[&str],
    ) -> Vec<String> {
        let t_str = format!("{:.3}", (t_ms as f64) / 1000.0);
        let path_str = path.to_string_lossy().into_owned();
        let mut args = vec!["-v".to_string(), "error".to_string()];
        if output_seek {
            args.extend(["-i".to_string(), path_str, "-ss".to_string(), t_str]);
        } else {
            if fast_keyframe {
                args.push("-noaccurate_seek".to_string());
            }
            args.extend(["-ss".to_string(), t_str, "-i".to_string(), path_str]);
        }
        args.extend([
            "-an".to_string(),
            "-sn".to_string(),
            "-dn".to_string(),
            "-frames:v".to_string(),
            "1".to_string(),
            "-vf".to_string(),
            vf.to_string(),
        ]);
        for e in extra {
            args.push((*e).to_string());
        }
        args.push("pipe:1".to_string());
        args
    }
}

impl MediaBackend for FfmpegBackend {
    fn status(&self) -> FfmpegState {
        self.state.clone()
    }

    fn probe_video(&self, path: &Path, cancel: &CancellationToken) -> Result<MediaMetadata> {
        let args = vec![
            "-v".to_string(),
            "error".to_string(),
            "-print_format".to_string(),
            "json".to_string(),
            "-show_format".to_string(),
            "-show_streams".to_string(),
            path.to_string_lossy().into_owned(),
        ];
        let out = self.run_sync(&self.ffprobe_path, &args, 4 * 1024 * 1024, cancel)?;
        parse_ffprobe_json(&out)
    }

    fn extract_video_frame_gray32(
        &self,
        path: &Path,
        t_ms: u64,
        fast_keyframe: bool,
        is_gif: bool,
        cancel: &CancellationToken,
    ) -> Result<[u8; 1024]> {
        let vf = "scale=32:32:flags=area,format=gray";
        let extra = ["-f", "rawvideo", "-pix_fmt", "gray"];
        let primary_args = Self::seek_args(path, t_ms, is_gif, fast_keyframe, vf, &extra);
        let out = match self.run_sync(&self.ffmpeg_path, &primary_args, 64 * 1024, cancel) {
            Ok(bytes) if bytes.len() >= 1024 => bytes,
            Ok(_) | Err(_) if !is_gif && !cancel.is_cancelled() => {
                // Fallback to output-seeking when input-seek lands past EOF or on quirky demuxers.
                let fb_args = Self::seek_args(path, t_ms, true, false, vf, &extra);
                self.run_sync(&self.ffmpeg_path, &fb_args, 64 * 1024, cancel)?
            }
            Err(e) => return Err(e),
            Ok(bytes) => bytes,
        };
        if out.len() < 1024 {
            return Err(McError::Media(format!(
                "short rawvideo frame output: {} bytes",
                out.len()
            )));
        }
        let mut arr = [0u8; 1024];
        arr.copy_from_slice(&out[..1024]);
        Ok(arr)
    }

    fn extract_video_frame_rgba(
        &self,
        path: &Path,
        t_ms: u64,
        max_edge: u32,
        is_gif: bool,
        cancel: &CancellationToken,
    ) -> Result<RgbaImage> {
        let vf = format!(
            "scale='if(gte(iw,ih),min({max_edge},iw),-2)':'if(gte(iw,ih),-2,min({max_edge},ih))'"
        );
        let extra = ["-f", "image2pipe", "-vcodec", "png"];
        let args = Self::seek_args(path, t_ms, is_gif, false, &vf, &extra);
        let bytes = match self.run_sync(&self.ffmpeg_path, &args, 32 * 1024 * 1024, cancel) {
            Ok(b) if !b.is_empty() => b,
            _ if !is_gif && !cancel.is_cancelled() => {
                let fb = Self::seek_args(path, t_ms, true, false, &vf, &extra);
                self.run_sync(&self.ffmpeg_path, &fb, 32 * 1024 * 1024, cancel)?
            }
            Err(e) => return Err(e),
            Ok(b) => b,
        };
        if bytes.is_empty() {
            return Err(McError::Media("empty frame output from ffmpeg".to_string()));
        }
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|e| McError::Media(format!("failed to decode ffmpeg frame PNG: {e}")))?;
        Ok(img.to_rgba8())
    }

    fn decode_fallback_image_rgba(&self, path: &Path) -> Result<RgbaImage> {
        let cancel = CancellationToken::new();
        let args = vec![
            "-v".to_string(),
            "error".to_string(),
            "-i".to_string(),
            path.to_string_lossy().into_owned(),
            "-frames:v".to_string(),
            "1".to_string(),
            "-f".to_string(),
            "image2pipe".to_string(),
            "-vcodec".to_string(),
            "png".to_string(),
            "pipe:1".to_string(),
        ];
        let bytes = self.run_sync(&self.ffmpeg_path, &args, 64 * 1024 * 1024, &cancel)?;
        let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .map_err(|e| McError::Media(format!("failed to decode fallback image PNG: {e}")))?;
        Ok(img.to_rgba8())
    }
}

fn parse_ffprobe_json(bytes: &[u8]) -> Result<MediaMetadata> {
    let v: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| McError::Media(format!("invalid ffprobe JSON: {e}")))?;

    let format = v.get("format");
    let streams = v.get("streams").and_then(|s| s.as_array());
    let video_stream = streams.and_then(|arr| {
        arr.iter()
            .find(|s| s.get("codec_type").and_then(|t| t.as_str()) == Some("video"))
    });

    let Some(vs) = video_stream else {
        return Err(McError::Media("no video stream found".to_string()));
    };

    let mut width = vs.get("width").and_then(|x| x.as_u64()).map(|x| x as u32);
    let mut height = vs.get("height").and_then(|x| x.as_u64()).map(|x| x as u32);

    // Check rotation tags and side data so rotated videos compare with display orientation.
    let mut rotation = vs
        .get("tags")
        .and_then(|t| t.get("rotate"))
        .and_then(|r| r.as_str())
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0);
    if rotation == 0
        && let Some(side_data) = vs.get("side_data_list").and_then(|s| s.as_array())
    {
        for sd in side_data {
            if let Some(rot) = sd.get("rotation").and_then(|r| r.as_i64()) {
                rotation = rot as i32;
                break;
            }
        }
    }
    if rotation.abs() % 180 == 90 {
        std::mem::swap(&mut width, &mut height);
    }

    let fps = vs
        .get("avg_frame_rate")
        .or_else(|| vs.get("r_frame_rate"))
        .and_then(|x| x.as_str())
        .and_then(parse_ratio);

    let duration_sec = vs
        .get("duration")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            format
                .and_then(|f| f.get("duration"))
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse::<f64>().ok())
        });
    let duration_ms = duration_sec
        .filter(|d| d.is_finite() && *d >= 0.0)
        .map(|d| (d * 1000.0).round() as u64);

    let bitrate = vs
        .get("bit_rate")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| {
            format
                .and_then(|f| f.get("bit_rate"))
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse::<u64>().ok())
        });

    let codec = vs
        .get("codec_name")
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let container = format
        .and_then(|f| f.get("format_name"))
        .and_then(|x| x.as_str())
        .map(|s| s.split(',').next().unwrap_or(s).to_string());

    Ok(MediaMetadata {
        width,
        height,
        duration_ms,
        fps,
        codec,
        container,
        bitrate,
    })
}

fn parse_ratio(s: &str) -> Option<f64> {
    if let Some((a, b)) = s.split_once('/') {
        let num = a.parse::<f64>().ok()?;
        let den = b.parse::<f64>().ok()?;
        if den > 0.0 { Some(num / den) } else { None }
    } else {
        s.parse::<f64>().ok()
    }
}
