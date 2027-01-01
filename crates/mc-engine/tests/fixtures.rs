use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use image::{RgbImage, codecs::jpeg::JpegEncoder};
use mc_catalog::Catalog;
use mc_core::{AppConfig, DetectionMode, GroupFilter, GroupSort, MediaKind};
use mc_engine::{Engine, ScanHandle};
use tempfile::TempDir;

fn synth_scene(w: u32, h: u32, variant: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let fx = x as f64 / w as f64;
        let fy = y as f64 / h as f64;
        match variant {
            0 => {
                let r = (255.0 * (0.5 + 0.5 * (fx * 10.0).sin() * (fy * 6.0).cos())) as u8;
                let g = (255.0 * (0.2 + 0.8 * fx * (1.0 - fy))) as u8;
                let b = (255.0 * (0.9 - 0.7 * fy)) as u8;
                image::Rgb([r, g, b])
            }
            1 => {
                // Same layout, completely different colors (should NOT match).
                let r = (255.0 * (1.0 - fx)) as u8;
                let g = (255.0 * (0.5 + 0.5 * (fx * 10.0).sin() * (fy * 6.0).cos())) as u8;
                let b = (255.0 * fy) as u8;
                image::Rgb([r, g, b])
            }
            _ => {
                // Completely unrelated checkerboard/stripes.
                let on = ((x / 16) + (y / 16)) % 2 == 0;
                if on {
                    image::Rgb([240, 40, 40])
                } else {
                    image::Rgb([20, 20, 220])
                }
            }
        }
    })
}

fn find_group_containing_pair(cat: &Catalog, name_a: &str, name_b: &str) -> bool {
    let groups = cat
        .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 200)
        .unwrap();
    for g in groups {
        let d = cat.get_group_detail(g.id).unwrap().unwrap();
        let names: HashSet<String> = d
            .members
            .iter()
            .map(|m| {
                Path::new(&m.file.path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        if names.contains(name_a) && names.contains(name_b) {
            return true;
        }
    }
    false
}

#[test]
fn image_fixture_corpus_balanced_precision_and_recall() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    let orig = synth_scene(320, 240, 0);
    let p_png = root.join("orig.png");
    orig.save(&p_png).unwrap();

    // JPEG q=60 re-encode
    let p_jpg = root.join("reencode_q60.jpg");
    {
        let mut f = std::fs::File::create(&p_jpg).unwrap();
        let mut enc = JpegEncoder::new_with_quality(&mut f, 60);
        enc.encode_image(&orig).unwrap();
    }

    // Resized 50%
    let p_small = root.join("resized_50.png");
    image::imageops::resize(&orig, 160, 120, image::imageops::FilterType::CatmullRom)
        .save(&p_small)
        .unwrap();

    // WebP re-encode
    let p_webp = root.join("reencode.webp");
    orig.save(&p_webp).unwrap();

    // Static single-frame GIF (treated as Image!)
    let p_static_gif = root.join("static.gif");
    orig.save(&p_static_gif).unwrap();

    // Same layout, different colors (must NOT match)
    let p_recolor = root.join("recolored.png");
    synth_scene(320, 240, 1).save(&p_recolor).unwrap();

    // Cropped image (different aspect ratio — must NOT match)
    let p_crop = root.join("cropped.png");
    image::imageops::crop_imm(&orig, 40, 40, 200, 200)
        .to_image()
        .save(&p_crop)
        .unwrap();

    // Unrelated image (must NOT match)
    let p_unrelated = root.join("unrelated.png");
    synth_scene(320, 240, 2).save(&p_unrelated).unwrap();

    // Exact copy
    let p_exact = root.join("orig_exact_copy.png");
    std::fs::copy(&p_png, &p_exact).unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(root).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::Balanced,
        ..Default::default()
    };
    let engine = Engine::new_auto(&cfg);
    let handle = ScanHandle::new();
    let _report = engine.run_scan(&cat, &cfg, &handle, None).unwrap();

    assert!(find_group_containing_pair(
        &cat,
        "orig.png",
        "orig_exact_copy.png"
    ));
    assert!(find_group_containing_pair(
        &cat,
        "orig.png",
        "reencode_q60.jpg"
    ));
    assert!(find_group_containing_pair(
        &cat,
        "orig.png",
        "resized_50.png"
    ));
    assert!(find_group_containing_pair(
        &cat,
        "orig.png",
        "reencode.webp"
    ));

    // False positives must be zero.
    assert!(!find_group_containing_pair(
        &cat,
        "orig.png",
        "recolored.png"
    ));
    assert!(!find_group_containing_pair(&cat, "orig.png", "cropped.png"));
    assert!(!find_group_containing_pair(
        &cat,
        "orig.png",
        "unrelated.png"
    ));

    // Static GIF must be cataloged as Image.
    let summary = cat.summary_stats().unwrap();
    assert_eq!(summary.video_files, 0);

    // Optional AVIF FFmpeg fallback check when encoder is available.
    if let Some(encoder) = avif_encoder() {
        let p_avif = root.join("reencode.avif");
        if run_ffmpeg(&[
            "-i",
            p_png.to_str().unwrap(),
            "-c:v",
            encoder,
            "-still-picture",
            "1",
            "-frames:v",
            "1",
            p_avif.to_str().unwrap(),
        ]) && p_avif.is_file()
        {
            let _ = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
            assert!(
                find_group_containing_pair(&cat, "orig.png", "reencode.avif"),
                "expected AVIF fallback copy to match orig.png"
            );
        }
    }
}

fn avif_encoder() -> Option<&'static str> {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    if txt.contains("libaom-av1") {
        Some("libaom-av1")
    } else if txt.contains("libsvtav1") {
        Some("libsvtav1")
    } else {
        None
    }
}

fn has_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn run_ffmpeg(args: &[&str]) -> bool {
    Command::new("ffmpeg")
        .args(["-y", "-v", "error"])
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn video_and_animated_gif_fixture_corpus_video_only() {
    if !has_ffmpeg() {
        eprintln!("skipping video fixture test: ffmpeg not installed");
        return;
    }
    let dir = TempDir::new().unwrap();
    let root = dir.path();

    let v_orig = root.join("orig.mp4");
    let v_remux = root.join("remux.mkv");
    let v_reenc = root.join("reenc_resized.mp4");
    let v_diff_audio = root.join("same_video_diff_audio.mp4");
    let v_same_audio_diff_video = root.join("diff_video_same_audio.mp4");
    let g_anim_a = root.join("anim_a.gif");
    let g_anim_b = root.join("anim_b.gif");

    // Generate 4s base video (testsrc) with 440Hz sine audio.
    assert!(run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=duration=4:size=320x240:rate=15",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=4",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        v_orig.to_str().unwrap(),
    ]));

    // Remux MP4 -> MKV
    assert!(run_ffmpeg(&[
        "-i",
        v_orig.to_str().unwrap(),
        "-c",
        "copy",
        v_remux.to_str().unwrap(),
    ]));

    // Re-encode & resize 50%
    assert!(run_ffmpeg(&[
        "-i",
        v_orig.to_str().unwrap(),
        "-vf",
        "scale=160:120",
        "-c:v",
        "libx264",
        "-crf",
        "28",
        "-pix_fmt",
        "yuv420p",
        "-an",
        v_reenc.to_str().unwrap(),
    ]));

    // SAME video frames, DIFFERENT audio track (880Hz sine) — MUST match!
    assert!(run_ffmpeg(&[
        "-i",
        v_orig.to_str().unwrap(),
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=4",
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c:v",
        "copy",
        "-c:a",
        "aac",
        "-shortest",
        v_diff_audio.to_str().unwrap(),
    ]));

    // DIFFERENT video frames (smptebars), SAME audio track (440Hz from orig) — MUST NOT match!
    assert!(run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "smptebars=duration=4:size=320x240:rate=15",
        "-i",
        v_orig.to_str().unwrap(),
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "copy",
        "-shortest",
        v_same_audio_diff_video.to_str().unwrap(),
    ]));

    // Animated GIFs (multi-frame -> classified as Video!)
    assert!(run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=duration=3:size=160x120:rate=6",
        g_anim_a.to_str().unwrap(),
    ]));
    assert!(run_ffmpeg(&[
        "-i",
        g_anim_a.to_str().unwrap(),
        "-vf",
        "scale=120:90",
        g_anim_b.to_str().unwrap(),
    ]));

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(root).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::Balanced,
        ..Default::default()
    };
    let engine = Engine::new_auto(&cfg);
    let handle = ScanHandle::new();
    let report = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert!(!report.video_visual_skipped);

    // Every file including animated GIFs should be Video.
    let summary = cat.summary_stats().unwrap();
    assert_eq!(summary.image_files, 0);
    assert_eq!(summary.video_files, 7);

    assert!(find_group_containing_pair(&cat, "orig.mp4", "remux.mkv"));
    assert!(find_group_containing_pair(
        &cat,
        "orig.mp4",
        "reenc_resized.mp4"
    ));
    assert!(find_group_containing_pair(
        &cat,
        "orig.mp4",
        "same_video_diff_audio.mp4"
    ));
    assert!(!find_group_containing_pair(
        &cat,
        "orig.mp4",
        "diff_video_same_audio.mp4"
    ));
    assert!(find_group_containing_pair(&cat, "anim_a.gif", "anim_b.gif"));

    let vid_groups = cat
        .query_groups(
            &GroupFilter {
                kind: Some(MediaKind::Video),
                ..Default::default()
            },
            GroupSort::ReclaimableDesc,
            0,
            50,
        )
        .unwrap();
    assert!(!vid_groups.is_empty());
}
