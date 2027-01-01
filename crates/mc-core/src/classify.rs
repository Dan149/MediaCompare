use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

use crate::types::MediaKind;

pub const NATIVE_IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"];
pub const FFMPEG_IMAGE_EXTS: &[&str] = &["avif", "heic", "heif"];
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "avi", "m4v", "ts", "mts", "m2ts", "mpg", "mpeg", "wmv",
];

fn lower_ext(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
}

pub fn is_gif_ext(path: &Path) -> bool {
    lower_ext(path).as_deref() == Some("gif")
}

pub fn is_ffmpeg_fallback_image_ext(path: &Path) -> bool {
    lower_ext(path)
        .as_deref()
        .is_some_and(|e| FFMPEG_IMAGE_EXTS.contains(&e))
}

pub fn is_supported_image_ext(path: &Path) -> bool {
    lower_ext(path)
        .as_deref()
        .is_some_and(|e| NATIVE_IMAGE_EXTS.contains(&e) || FFMPEG_IMAGE_EXTS.contains(&e))
}

pub fn is_supported_video_ext(path: &Path) -> bool {
    lower_ext(path)
        .as_deref()
        .is_some_and(|e| VIDEO_EXTS.contains(&e))
}

/// Classify a path by extension only (GIFs return `Some(MediaKind::Image)`; call
/// [`is_animated_gif_path`] to upgrade multi-frame GIFs to `MediaKind::Video`).
pub fn classify_extension(path: &Path) -> Option<MediaKind> {
    let ext = lower_ext(path)?;
    if NATIVE_IMAGE_EXTS.contains(&ext.as_str())
        || FFMPEG_IMAGE_EXTS.contains(&ext.as_str())
        || ext == "gif"
    {
        Some(MediaKind::Image)
    } else if VIDEO_EXTS.contains(&ext.as_str()) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

/// Fast header-and-block GIF scanner that checks whether a GIF has more than one frame.
/// Stops as soon as a second image descriptor (`0x2C`) is found without decoding pixels.
pub fn is_animated_gif<R: Read>(mut reader: R) -> io::Result<bool> {
    let mut header = [0u8; 13];
    if reader.read_exact(&mut header).is_err() {
        return Ok(false);
    }
    if &header[0..6] != b"GIF87a" && &header[0..6] != b"GIF89a" {
        return Ok(false);
    }
    let packed = header[10];
    if (packed & 0x80) != 0 {
        let gct_size = 3usize * (1usize << ((packed & 0x07) + 1));
        skip_bytes(&mut reader, gct_size)?;
    }

    let mut frame_count = 0usize;
    let mut buf1 = [0u8; 1];
    loop {
        match reader.read(&mut buf1) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
        match buf1[0] {
            0x3B => break, // trailer
            0x2C => {
                // Image descriptor: 9 bytes
                frame_count += 1;
                if frame_count >= 2 {
                    return Ok(true);
                }
                let mut desc = [0u8; 9];
                if reader.read_exact(&mut desc).is_err() {
                    break;
                }
                let local_packed = desc[8];
                if (local_packed & 0x80) != 0 {
                    let lct_size = 3usize * (1usize << ((local_packed & 0x07) + 1));
                    if skip_bytes(&mut reader, lct_size).is_err() {
                        break;
                    }
                }
                // LZW minimum code size byte
                let mut min_code = [0u8; 1];
                if reader.read_exact(&mut min_code).is_err() {
                    break;
                }
                if skip_sub_blocks(&mut reader).is_err() {
                    break;
                }
            }
            0x21 => {
                // Extension block: label byte + sub-blocks
                let mut label = [0u8; 1];
                if reader.read_exact(&mut label).is_err() {
                    break;
                }
                if skip_sub_blocks(&mut reader).is_err() {
                    break;
                }
            }
            _ => {
                // Malformed padding or unexpected byte: stop scanning conservatively.
                break;
            }
        }
    }
    Ok(false)
}

pub fn is_animated_gif_path(path: &Path) -> io::Result<bool> {
    let f = File::open(path)?;
    is_animated_gif(BufReader::with_capacity(8192, f))
}

fn skip_bytes<R: Read>(reader: &mut R, mut count: usize) -> io::Result<()> {
    let mut discard = [0u8; 1024];
    while count > 0 {
        let to_read = count.min(discard.len());
        let n = reader.read(&mut discard[..to_read])?;
        if n == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        count -= n;
    }
    Ok(())
}

fn skip_sub_blocks<R: Read>(reader: &mut R) -> io::Result<()> {
    let mut len_buf = [0u8; 1];
    loop {
        reader.read_exact(&mut len_buf)?;
        let len = len_buf[0] as usize;
        if len == 0 {
            return Ok(());
        }
        skip_bytes(reader, len)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, DetectionMode};
    use crate::path::{
        normalize_path_key_str, strip_verbatim_prefix, to_windows_verbatim_path_str,
    };
    use std::io::Cursor;

    fn make_gif(frames: usize) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"GIF89a");
        out.extend_from_slice(&1u16.to_le_bytes()); // w
        out.extend_from_slice(&1u16.to_le_bytes()); // h
        out.push(0x00); // no GCT
        out.push(0x00); // bg
        out.push(0x00); // aspect
        for _ in 0..frames {
            // GCE extension
            out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 0x05, 0x00, 0x00, 0x00]);
            // Image descriptor
            out.push(0x2C);
            out.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0, 0]);
            out.push(0x02); // LZW min code size
            out.push(0x02); // sub-block length
            out.extend_from_slice(&[0x4C, 0x01]);
            out.push(0x00); // block terminator
        }
        out.push(0x3B);
        out
    }

    #[test]
    fn gif_animation_detection() {
        assert!(!is_animated_gif(Cursor::new(make_gif(1))).unwrap());
        assert!(is_animated_gif(Cursor::new(make_gif(2))).unwrap());
        assert!(is_animated_gif(Cursor::new(make_gif(5))).unwrap());
        assert!(!is_animated_gif(Cursor::new(b"not a gif")).unwrap());
    }

    #[test]
    fn extension_classification() {
        assert_eq!(
            classify_extension(Path::new("photo.JPG")),
            Some(MediaKind::Image)
        );
        assert_eq!(
            classify_extension(Path::new("pic.avif")),
            Some(MediaKind::Image)
        );
        assert!(is_ffmpeg_fallback_image_ext(Path::new("pic.HEIC")));
        assert!(!is_ffmpeg_fallback_image_ext(Path::new("pic.png")));
        assert_eq!(
            classify_extension(Path::new("clip.MKV")),
            Some(MediaKind::Video)
        );
        assert_eq!(
            classify_extension(Path::new("anim.gif")),
            Some(MediaKind::Image)
        );
        assert_eq!(classify_extension(Path::new("doc.pdf")), None);
    }

    #[test]
    fn path_normalization_windows_and_unix() {
        assert_eq!(
            normalize_path_key_str(r"\\?\C:\Photos\Sub/", true),
            r"c:\photos\sub"
        );
        assert_eq!(
            strip_verbatim_prefix(r"\\?\UNC\server\share\dir\file.jpg"),
            r"\\server\share\dir\file.jpg"
        );
        assert_eq!(
            to_windows_verbatim_path_str(r"\\server\share\a\b.jpg"),
            std::path::PathBuf::from(r"\\?\UNC\server\share\a\b.jpg")
        );
        assert_eq!(
            to_windows_verbatim_path_str(r"C:\very\long\path.jpg"),
            std::path::PathBuf::from(r"\\?\C:\very\long\path.jpg")
        );
        assert_eq!(
            normalize_path_key_str("/home/User/Photos/", false),
            "/home/User/Photos"
        );
    }

    #[test]
    fn config_toml_roundtrip() {
        let mut cfg = AppConfig {
            mode: DetectionMode::Loose,
            ..Default::default()
        };
        cfg.scan.follow_symlinks = true;
        let tmp = std::env::temp_dir().join("mc_core_cfg_test.toml");
        cfg.save(&tmp).unwrap();
        let loaded = AppConfig::load_or_default(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(loaded.mode, DetectionMode::Loose);
        assert!(loaded.scan.follow_symlinks);
    }
}
