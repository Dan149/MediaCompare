use std::sync::Arc;

use image::RgbImage;
use mc_catalog::Catalog;
use mc_core::{
    AppConfig, DeletionMethod, DetectionMode, GroupFilter, GroupSort, McError, MediaKind,
};
use mc_engine::{DeleteRequest, Engine, ScanHandle, delete_file_safe};
use mc_media::UnavailableBackend;
use tempfile::TempDir;

#[test]
fn incremental_rescan_reads_zero_bytes() {
    let dir = TempDir::new().unwrap();
    let data = vec![0x42u8; 256 * 1024];
    std::fs::write(dir.path().join("a.mp4"), &data).unwrap();
    std::fs::write(dir.path().join("b.mp4"), &data).unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::ExactOnly,
        ..Default::default()
    };
    let engine = Engine::with_backend(Arc::new(UnavailableBackend::new("no ffmpeg")));
    let handle = ScanHandle::new();

    let r1 = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert!(r1.bytes_read_from_disk > 0);
    assert_eq!(r1.summary.exact_groups, 1);

    // Rescan with unchanged files -> 0 bytes read from disk!
    let r2 = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert_eq!(r2.bytes_read_from_disk, 0);
    assert_eq!(r2.summary.exact_groups, 1);
}

#[test]
fn corrupt_file_recorded_in_issues_without_aborting_scan() {
    let dir = TempDir::new().unwrap();
    let img = RgbImage::from_pixel(64, 64, image::Rgb([100, 150, 200]));
    img.save(dir.path().join("good1.png")).unwrap();
    std::fs::copy(dir.path().join("good1.png"), dir.path().join("good2.png")).unwrap();
    std::fs::write(dir.path().join("corrupt.png"), b"definitely not a png").unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig::default();
    let engine = Engine::with_backend(Arc::new(UnavailableBackend::new("no ffmpeg")));
    let handle = ScanHandle::new();

    let report = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert!(report.summary.exact_groups >= 1);
    assert!(report.summary.issue_count >= 1);
    let issues = cat.list_issues(0, 20).unwrap();
    assert!(issues.iter().any(|i| i.path.contains("corrupt.png")));
}

#[test]
fn ignored_pair_persists_across_rescans() {
    let dir = TempDir::new().unwrap();
    let data = b"duplicate payload for ignore test";
    std::fs::write(dir.path().join("x.mp4"), data).unwrap();
    std::fs::write(dir.path().join("y.mp4"), data).unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::ExactOnly,
        ..Default::default()
    };
    let engine = Engine::with_backend(Arc::new(UnavailableBackend::new("no ffmpeg")));
    let handle = ScanHandle::new();

    let r1 = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert_eq!(r1.summary.exact_groups, 1);

    let groups = cat
        .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 10)
        .unwrap();
    let detail = cat.get_group_detail(groups[0].id).unwrap().unwrap();
    let a = &detail.members[0].file;
    let b = &detail.members[1].file;
    cat.record_ignored_pair(&a.path_key, &b.path_key).unwrap();

    let r2 = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert_eq!(r2.summary.exact_groups, 0);
}

#[test]
fn graceful_degradation_when_ffmpeg_absent() {
    let dir = TempDir::new().unwrap();
    let vbytes = vec![0x77u8; 64 * 1024];
    std::fs::write(dir.path().join("v1.mp4"), &vbytes).unwrap();
    std::fs::write(dir.path().join("v2.mp4"), &vbytes).unwrap();
    let img = RgbImage::from_pixel(64, 64, image::Rgb([10, 200, 30]));
    img.save(dir.path().join("i1.png")).unwrap();
    std::fs::copy(dir.path().join("i1.png"), dir.path().join("i2.png")).unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig::default();
    let engine = Engine::with_backend(Arc::new(UnavailableBackend::new("missing")));
    let handle = ScanHandle::new();

    let report = engine.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert!(report.video_visual_skipped);
    assert!(report.summary.pending_video_visual == 2);
    // Exact dedupe for BOTH images and videos still worked without FFmpeg!
    let img_groups = cat
        .query_groups(
            &GroupFilter {
                kind: Some(MediaKind::Image),
                ..Default::default()
            },
            GroupSort::ReclaimableDesc,
            0,
            10,
        )
        .unwrap();
    let vid_groups = cat
        .query_groups(
            &GroupFilter {
                kind: Some(MediaKind::Video),
                ..Default::default()
            },
            GroupSort::ReclaimableDesc,
            0,
            10,
        )
        .unwrap();
    assert_eq!(img_groups.len(), 1);
    assert_eq!(vid_groups.len(), 1);
}

#[test]
fn deletion_safety_checks_and_permanent_delete() {
    let dir = TempDir::new().unwrap();
    let p1 = dir.path().join("keep.mp4");
    let p2 = dir.path().join("drop.mp4");
    std::fs::write(&p1, b"identical-content-12345").unwrap();
    std::fs::write(&p2, b"identical-content-12345").unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::ExactOnly,
        ..Default::default()
    };
    let engine = Engine::with_backend(Arc::new(UnavailableBackend::new("missing")));
    let handle = ScanHandle::new();
    engine.run_scan(&cat, &cfg, &handle, None).unwrap();

    let groups = cat
        .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 10)
        .unwrap();
    let detail = cat.get_group_detail(groups[0].id).unwrap().unwrap();
    let drop_member = detail
        .members
        .iter()
        .find(|m| m.file.path.ends_with("drop.mp4"))
        .unwrap();

    // Modify file after scan -> must refuse deletion with FileChangedSinceScan.
    std::fs::write(&p2, b"changed-content-999999999").unwrap();
    let err = delete_file_safe(
        &cat,
        &DeleteRequest {
            file_id: drop_member.file.id,
            group_id: Some(groups[0].id),
            method: DeletionMethod::Permanent,
            paranoid_verify: false,
            owner_hwnd: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err, McError::FileChangedSinceScan));

    // Restore original content and rescan so metadata matches.
    std::fs::write(&p2, b"identical-content-12345").unwrap();
    let cfg_thorough = AppConfig {
        mode: DetectionMode::ExactOnly,
        scan: mc_core::ScanConfig {
            thorough_rescan: true,
            ..Default::default()
        },
        ..Default::default()
    };
    engine.run_scan(&cat, &cfg_thorough, &handle, None).unwrap();
    let groups2 = cat
        .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 10)
        .unwrap();
    let detail2 = cat.get_group_detail(groups2[0].id).unwrap().unwrap();
    let drop2 = detail2
        .members
        .iter()
        .find(|m| m.file.path.ends_with("drop.mp4"))
        .unwrap();

    let rec = delete_file_safe(
        &cat,
        &DeleteRequest {
            file_id: drop2.file.id,
            group_id: Some(groups2[0].id),
            method: DeletionMethod::Permanent,
            paranoid_verify: true,
            owner_hwnd: None,
        },
    )
    .unwrap();
    assert_eq!(rec.outcome, "deleted");
    assert!(!p2.exists());
    assert!(p1.exists());
    // Group dissolved after dropping below 2 members.
    assert!(
        cat.query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn cancel_and_resume_completes_cleanly() {
    let dir = TempDir::new().unwrap();
    let data = vec![0x33u8; 128 * 1024];
    std::fs::write(dir.path().join("r1.mp4"), &data).unwrap();
    std::fs::write(dir.path().join("r2.mp4"), &data).unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::ExactOnly,
        ..Default::default()
    };
    let engine = Engine::with_backend(Arc::new(UnavailableBackend::new("missing")));

    let cancelled_handle = ScanHandle::new();
    cancelled_handle.cancel();
    let r1 = engine
        .run_scan(&cat, &cfg, &cancelled_handle, None)
        .unwrap();
    assert!(r1.cancelled);

    let fresh_handle = ScanHandle::new();
    let r2 = engine.run_scan(&cat, &cfg, &fresh_handle, None).unwrap();
    assert!(!r2.cancelled);
    assert_eq!(r2.summary.exact_groups, 1);
}

#[test]
fn last_copy_invariant_rejects_singleton_delete() {
    use mc_catalog::{GroupInsert, GroupMemberInsert, NewFileRecord};
    use mc_core::{FileIdentity, GroupTier, PairScore};

    let dir = TempDir::new().unwrap();
    let p = dir.path().join("only.mp4");
    std::fs::write(&p, b"only-remaining-copy").unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    let src = cat.add_source(dir.path()).unwrap();
    let key = mc_core::normalize_path_key(&p);
    cat.upsert_files_batch(
        &[NewFileRecord {
            source_id: src.id,
            path: p.display().to_string(),
            path_key: key,
            size: 19,
            mtime_ns: 0,
            identity: FileIdentity::default(),
            kind: MediaKind::Video,
            scanned_at: 1,
        }],
        false,
    )
    .unwrap();
    let f = cat.files_needing_video_samples().unwrap().pop().unwrap();
    cat.replace_groups_for_kind(
        MediaKind::Video,
        &[GroupInsert {
            kind: MediaKind::Video,
            tier: GroupTier::Exact,
            confidence: 100,
            total_size: 19,
            reclaimable_size: 0,
            has_zero_byte: false,
            preview_file_id: Some(f.id),
            preview_path: Some(f.path.clone()),
            preview_mtime_ns: Some(0),
            members: vec![GroupMemberInsert {
                file_id: f.id,
                keep: true,
                suggested_keep: true,
                is_hardlink: false,
            }],
            pairs: vec![mc_catalog::PairInsert {
                score: PairScore {
                    file_a: f.id,
                    file_b: f.id,
                    confidence: 100,
                    is_exact: true,
                    phash_distance: None,
                    ssim: None,
                    rmse: None,
                    video_match_fraction: None,
                    video_median_distance: None,
                    video_shift: None,
                },
            }],
        }],
    )
    .unwrap();
    let g = cat
        .query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 10)
        .unwrap()
        .pop()
        .unwrap();

    let err = delete_file_safe(
        &cat,
        &DeleteRequest {
            file_id: f.id,
            group_id: Some(g.id),
            method: DeletionMethod::Permanent,
            paranoid_verify: false,
            owner_hwnd: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err, McError::LastCopyInvariant));
    assert!(p.exists());
}

#[test]
fn ffmpeg_absent_then_available_auto_resumes_videos() {
    let has_ff = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !has_ff {
        eprintln!("skipping auto-resume test: ffmpeg not installed");
        return;
    }

    let dir = TempDir::new().unwrap();
    let v1 = dir.path().join("auto_a.mp4");
    let v2 = dir.path().join("auto_b.mkv");
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=3:size=160x120:rate=10",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                v1.to_str().unwrap(),
            ])
            .status()
            .is_ok_and(|s| s.success())
    );
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-i",
                v1.to_str().unwrap(),
                "-c",
                "copy",
                v2.to_str().unwrap(),
            ])
            .status()
            .is_ok_and(|s| s.success())
    );

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(dir.path()).unwrap();
    let cfg = AppConfig {
        mode: DetectionMode::Balanced,
        ..Default::default()
    };
    let handle = ScanHandle::new();

    // First scan without FFmpeg: videos stay pending for visual stage.
    let no_ff = Engine::with_backend(Arc::new(UnavailableBackend::new("missing")));
    let r1 = no_ff.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert!(r1.video_visual_skipped);
    assert_eq!(r1.summary.pending_video_visual, 2);

    // Second scan with FFmpeg available: automatically indexes and matches them!
    let with_ff = Engine::new_auto(&cfg);
    let r2 = with_ff.run_scan(&cat, &cfg, &handle, None).unwrap();
    assert!(!r2.video_visual_skipped);
    assert_eq!(r2.summary.pending_video_visual, 0);
    assert!(r2.summary.visual_groups + r2.summary.mixed_groups >= 1);
}
