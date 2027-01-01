use std::f64::consts::PI;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::OnceLock;

use fast_image_resize::images::Image as FirImage;
use fast_image_resize::{FilterType, PixelType, ResizeOptions, Resizer};
use image::{DynamicImage, GenericImageView, ImageReader, RgbImage, RgbaImage};
use mc_core::{McError, Result, is_ffmpeg_fallback_image_ext};

use crate::backend::MediaBackend;

const MAX_DECODE_DIM: u32 = 16_384;
const MID_GRAY: u8 = 128;

#[derive(Debug, Clone, Copy)]
pub struct PixelMetrics {
    pub ssim: f64,
    pub rmse: f64,
}

/// Decode an image safely with panic isolation, EXIF orientation normalization, and alpha
/// flattened onto mid-gray. AVIF and HEIC/HEIF delegate to the FFmpeg fallback backend.
pub fn decode_image_normalized(path: &Path, backend: &dyn MediaBackend) -> Result<RgbImage> {
    let rgba = if is_ffmpeg_fallback_image_ext(path) {
        backend.decode_fallback_image_rgba(path)?
    } else {
        let path_owned = path.to_path_buf();
        let decoded = std::panic::catch_unwind(move || -> Result<DynamicImage> {
            let reader = ImageReader::open(&path_owned)
                .map_err(|e| McError::Media(format!("open failed: {e}")))?
                .with_guessed_format()
                .map_err(|e| McError::Media(format!("format guess failed: {e}")))?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(MAX_DECODE_DIM);
            limits.max_image_height = Some(MAX_DECODE_DIM);
            limits.max_alloc = Some(512 * 1024 * 1024);
            let mut reader = reader;
            reader.limits(limits);
            reader
                .decode()
                .map_err(|e| McError::Media(format!("decode failed: {e}")))
        })
        .map_err(|_| McError::Media("image decoder panicked".to_string()))??;

        let oriented = apply_exif_orientation(path, decoded);
        oriented.to_rgba8()
    };

    Ok(flatten_alpha_to_rgb(&rgba))
}

fn flatten_alpha_to_rgb(rgba: &RgbaImage) -> RgbImage {
    let (w, h) = rgba.dimensions();
    let mut rgb = RgbImage::new(w, h);
    for (dst, src) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = u16::from(src[3]);
        if a == 255 {
            *dst = image::Rgb([src[0], src[1], src[2]]);
        } else {
            let inv = 255 - a;
            let r = (u16::from(src[0]) * a + u16::from(MID_GRAY) * inv) / 255;
            let g = (u16::from(src[1]) * a + u16::from(MID_GRAY) * inv) / 255;
            let b = (u16::from(src[2]) * a + u16::from(MID_GRAY) * inv) / 255;
            *dst = image::Rgb([r as u8, g as u8, b as u8]);
        }
    }
    rgb
}

fn apply_exif_orientation(path: &Path, img: DynamicImage) -> DynamicImage {
    let Ok(file) = File::open(path) else {
        return img;
    };
    let mut reader = BufReader::new(file);
    let Ok(exif_data) = exif::Reader::new().read_from_container(&mut reader) else {
        return img;
    };
    let Some(field) = exif_data.get_field(exif::Tag::Orientation, exif::In::PRIMARY) else {
        return img;
    };
    let Some(orient) = field.value.get_uint(0) else {
        return img;
    };
    match orient {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// Resize an RGB image to exact `(dst_w, dst_h)` using `fast_image_resize`.
fn resize_rgb(img: &RgbImage, dst_w: u32, dst_h: u32) -> Result<RgbImage> {
    let (sw, sh) = img.dimensions();
    if sw == dst_w && sh == dst_h {
        return Ok(img.clone());
    }
    let src = FirImage::from_vec_u8(sw, sh, img.as_raw().clone(), PixelType::U8x3)
        .map_err(|e| McError::Media(format!("resize src failed: {e}")))?;
    let mut dst = FirImage::new(dst_w.max(1), dst_h.max(1), PixelType::U8x3);
    let mut resizer = Resizer::new();
    let opts = ResizeOptions::new().resize_alg(fast_image_resize::ResizeAlg::Convolution(
        FilterType::CatmullRom,
    ));
    resizer
        .resize(&src, &mut dst, &opts)
        .map_err(|e| McError::Media(format!("resize failed: {e}")))?;
    RgbImage::from_raw(dst_w.max(1), dst_h.max(1), dst.into_vec())
        .ok_or_else(|| McError::Media("resized buffer mismatch".to_string()))
}

fn dct_cos_table() -> &'static [[f64; 32]; 9] {
    static TABLE: OnceLock<[[f64; 32]; 9]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [[0.0f64; 32]; 9];
        for (u, row) in t.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = ((2.0 * x as f64 + 1.0) * u as f64 * PI / 64.0).cos();
            }
        }
        t
    })
}

/// Compute 64-bit DCT pHash from a 32×32 grayscale buffer.
/// Uses the 8×8 AC coefficients `(1..9, 1..9)` compared against their median.
pub fn compute_dct_phash_from_gray32(gray: &[u8; 1024]) -> u64 {
    let cos = dct_cos_table();
    let mut temp = [0.0f64; 9 * 32];
    // 1-D DCT along rows
    for y in 0..32 {
        let row_off = y * 32;
        for u in 1..9 {
            let mut sum = 0.0f64;
            for x in 0..32 {
                sum += f64::from(gray[row_off + x]) * cos[u][x];
            }
            temp[u * 32 + y] = sum;
        }
    }
    // 1-D DCT along columns for (u, v) in 1..9 x 1..9
    let mut ac = [0.0f64; 64];
    for u in 1..9 {
        for v in 1..9 {
            let mut sum = 0.0f64;
            for y in 0..32 {
                sum += temp[u * 32 + y] * cos[v][y];
            }
            ac[(u - 1) * 8 + (v - 1)] = sum;
        }
    }
    let mut sorted = ac;
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = (sorted[31] + sorted[32]) * 0.5;
    let mut hash = 0u64;
    for (i, &val) in ac.iter().enumerate() {
        if val > median {
            hash |= 1u64 << i;
        }
    }
    hash
}

/// Compute both 64-bit DCT pHash and a compact 48-byte normalized RGB color histogram.
pub fn compute_image_signature(img: &RgbImage) -> Result<(u64, [u8; 48])> {
    let small = resize_rgb(img, 32, 32)?;
    let mut gray = [0u8; 1024];
    for (i, p) in small.pixels().enumerate() {
        let l = 0.299 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.114 * f64::from(p[2]);
        gray[i] = l.round().clamp(0.0, 255.0) as u8;
    }
    let phash = compute_dct_phash_from_gray32(&gray);
    let hist = compute_color_histogram(&small);
    Ok((phash, hist))
}

/// 16 bins × 3 RGB channels, quantized to `0..=255`.
pub fn compute_color_histogram(img: &RgbImage) -> [u8; 48] {
    let mut counts = [0u32; 48];
    let total = (img.width() * img.height()).max(1);
    for p in img.pixels() {
        counts[(p[0] as usize) / 16] += 1;
        counts[16 + (p[1] as usize) / 16] += 1;
        counts[32 + (p[2] as usize) / 16] += 1;
    }
    let mut out = [0u8; 48];
    for i in 0..48 {
        out[i] = ((u64::from(counts[i]) * 255) / u64::from(total)).min(255) as u8;
    }
    out
}

/// L1 normalized distance in `[0.0, 1.0]` between two 48-byte RGB color histograms.
pub fn color_hist_distance(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != 48 || b.len() != 48 {
        return 0.0;
    }
    let mut diff = 0u64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff += u64::from(x.abs_diff(y));
    }
    // Max total L1 across 3 histograms each summing to ~255 is 3 * 2 * 255 = 1530.
    (diff as f64 / 1530.0).clamp(0.0, 1.0)
}

/// Resize both images to a common 256 px long edge and compute RGB windowed SSIM and normalized RMSE.
pub fn compare_images_pixel(a: &RgbImage, b: &RgbImage) -> Result<PixelMetrics> {
    let (aw, ah) = a.dimensions();
    let max_dim = aw.max(ah).max(1);
    let scale = (256.0 / f64::from(max_dim)).min(1.0);
    let target_w = (f64::from(aw) * scale).round().max(8.0) as u32;
    let target_h = (f64::from(ah) * scale).round().max(8.0) as u32;

    let ra = resize_rgb(a, target_w, target_h)?;
    let rb = resize_rgb(b, target_w, target_h)?;

    let mut sq_err = 0.0f64;
    let raw_a = ra.as_raw();
    let raw_b = rb.as_raw();
    for (&xa, &xb) in raw_a.iter().zip(raw_b.iter()) {
        let d = (f64::from(xa) - f64::from(xb)) / 255.0;
        sq_err += d * d;
    }
    let rmse = (sq_err / raw_a.len().max(1) as f64).sqrt();
    let ssim = compute_rgb_ssim(&ra, &rb);
    Ok(PixelMetrics { ssim, rmse })
}

fn compute_rgb_ssim(a: &RgbImage, b: &RgbImage) -> f64 {
    let (w, h) = a.dimensions();
    let win = 8u32;
    let step = 4u32;
    let c1 = (0.01f64 * 255.0).powi(2);
    let c2 = (0.03f64 * 255.0).powi(2);

    let mut sum_ssim = 0.0f64;
    let mut windows = 0u64;

    for ch in 0..3usize {
        let mut y = 0u32;
        while y + win <= h {
            let mut x = 0u32;
            while x + win <= w {
                let mut mx = 0.0f64;
                let mut my = 0.0f64;
                let n = f64::from(win * win);
                for dy in 0..win {
                    for dx in 0..win {
                        mx += f64::from(a.get_pixel(x + dx, y + dy)[ch]);
                        my += f64::from(b.get_pixel(x + dx, y + dy)[ch]);
                    }
                }
                mx /= n;
                my /= n;
                let mut vx = 0.0f64;
                let mut vy = 0.0f64;
                let mut cxy = 0.0f64;
                for dy in 0..win {
                    for dx in 0..win {
                        let ax = f64::from(a.get_pixel(x + dx, y + dy)[ch]) - mx;
                        let by = f64::from(b.get_pixel(x + dx, y + dy)[ch]) - my;
                        vx += ax * ax;
                        vy += by * by;
                        cxy += ax * by;
                    }
                }
                vx /= n;
                vy /= n;
                cxy /= n;
                let num = (2.0 * mx * my + c1) * (2.0 * cxy + c2);
                let den = (mx * mx + my * my + c1) * (vx + vy + c2);
                if den > 0.0 {
                    sum_ssim += num / den;
                    windows += 1;
                }
                x += step;
            }
            y += step;
        }
    }

    if windows == 0 {
        1.0
    } else {
        (sum_ssim / windows as f64).clamp(-1.0, 1.0)
    }
}

/// Map visual image verification score into `1..=99` (always `< 100`, strictly monotone with SSIM).
pub fn image_confidence_score(ssim: f64, phash_dist: u32) -> u8 {
    let ssim_clamped = ssim.clamp(0.0, 1.0);
    let dist_penalty = f64::from(phash_dist.min(20)) * 0.5;
    let raw = (ssim_clamped * 99.0 - dist_penalty).round();
    raw.clamp(1.0, 99.0) as u8
}

/// Generate a colored RGBA difference heat-map for the image comparator.
pub fn generate_diff_heatmap(
    a: &RgbImage,
    b: &RgbImage,
    max_edge: u32,
) -> Result<(u32, u32, Vec<u8>)> {
    let (aw, ah) = a.dimensions();
    let max_dim = aw.max(ah).max(1);
    let scale = (f64::from(max_edge) / f64::from(max_dim)).min(1.0);
    let tw = (f64::from(aw) * scale).round().max(1.0) as u32;
    let th = (f64::from(ah) * scale).round().max(1.0) as u32;
    let ra = resize_rgb(a, tw, th)?;
    let rb = resize_rgb(b, tw, th)?;
    let mut out = vec![0u8; (tw * th * 4) as usize];
    for (i, (pa, pb)) in ra.pixels().zip(rb.pixels()).enumerate() {
        let dr = pa[0].abs_diff(pb[0]) as u32;
        let dg = pa[1].abs_diff(pb[1]) as u32;
        let db = pa[2].abs_diff(pb[2]) as u32;
        let mag = ((dr + dg + db) as f64 / (3.0 * 255.0))
            .powf(0.6)
            .clamp(0.0, 1.0);
        // Blue/dark (identical) -> yellow -> bright red (different)
        let r = (mag * 2.0).clamp(0.0, 1.0);
        let g = (if mag < 0.5 {
            mag * 2.0
        } else {
            (1.0 - mag) * 2.0
        })
        .clamp(0.0, 1.0);
        let bl = (1.0 - mag * 2.0).clamp(0.0, 1.0) * 0.5;
        let o = i * 4;
        out[o] = (r * 255.0) as u8;
        out[o + 1] = (g * 255.0) as u8;
        out[o + 2] = (bl * 255.0) as u8;
        out[o + 3] = 255;
    }
    Ok((tw, th, out))
}

pub fn rgb_to_rgba_vec(img: &RgbImage, max_edge: u32) -> Result<(u32, u32, Vec<u8>)> {
    let (w, h) = img.dimensions();
    let max_dim = w.max(h).max(1);
    let scale = (f64::from(max_edge) / f64::from(max_dim)).min(1.0);
    let tw = (f64::from(w) * scale).round().max(1.0) as u32;
    let th = (f64::from(h) * scale).round().max(1.0) as u32;
    let r = resize_rgb(img, tw, th)?;
    let rgba = DynamicImage::ImageRgb8(r).to_rgba8();
    Ok((tw, th, rgba.into_raw()))
}

pub fn ensure_rgba_dimensions(img: &DynamicImage) -> (u32, u32) {
    img.dimensions()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::UnavailableBackend;
    use tempfile::TempDir;

    fn synth_pattern(w: u32, h: u32, swap_colors: bool) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            let fx = x as f64 / w as f64;
            let fy = y as f64 / h as f64;
            let r = (255.0 * (0.5 + 0.5 * (fx * 12.0).sin() * (fy * 8.0).cos())) as u8;
            let g = (255.0 * fx) as u8;
            let b = (255.0 * (1.0 - fy)) as u8;
            if swap_colors {
                image::Rgb([b, 255 - g, r])
            } else {
                image::Rgb([r, g, b])
            }
        })
    }

    #[test]
    fn phash_stable_under_resize_and_jpeg_recompress() {
        let dir = TempDir::new().unwrap();
        let orig = synth_pattern(256, 192, false);
        let p_png = dir.path().join("orig.png");
        let p_jpg = dir.path().join("q60.jpg");
        let p_small = dir.path().join("half.png");
        orig.save(&p_png).unwrap();
        {
            let mut out = std::fs::File::create(&p_jpg).unwrap();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 60);
            enc.encode_image(&orig).unwrap();
        }
        image::imageops::resize(&orig, 128, 96, image::imageops::FilterType::CatmullRom)
            .save(&p_small)
            .unwrap();

        let backend = UnavailableBackend::new("no ffmpeg");
        let i_png = decode_image_normalized(&p_png, &backend).unwrap();
        let i_jpg = decode_image_normalized(&p_jpg, &backend).unwrap();
        let i_small = decode_image_normalized(&p_small, &backend).unwrap();

        let (h1, c1) = compute_image_signature(&i_png).unwrap();
        let (h2, c2) = compute_image_signature(&i_jpg).unwrap();
        let (h3, _c3) = compute_image_signature(&i_small).unwrap();

        assert!((h1 ^ h2).count_ones() <= 4);
        assert!((h1 ^ h3).count_ones() <= 4);
        assert!(color_hist_distance(&c1, &c2) < 0.1);

        let m_jpg = compare_images_pixel(&i_png, &i_jpg).unwrap();
        assert!(m_jpg.ssim > 0.90, "expected high ssim, got {}", m_jpg.ssim);

        let swapped = synth_pattern(256, 192, true);
        let m_swap = compare_images_pixel(&i_png, &swapped).unwrap();
        assert!(m_swap.ssim < 0.70, "expected low ssim, got {}", m_swap.ssim);
        assert!(image_confidence_score(0.99, 0) < 100);
    }
}
