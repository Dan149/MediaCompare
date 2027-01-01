#![cfg(target_os = "linux")]

use std::sync::Arc;

use mc_catalog::Catalog;
use mc_core::{AppConfig, DeletionMethod, DetectionMode, GroupFilter, GroupSort};
use mc_engine::{DeleteRequest, Engine, ScanHandle, delete_file_safe};
use mc_media::UnavailableBackend;
use tempfile::TempDir;

#[test]
fn linux_trash_roundtrip_in_sandboxed_xdg_data_home() {
    let xdg_dir = TempDir::new().unwrap();
    // Separate integration test binary ensures single-threaded env var mutation is safe.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("XDG_DATA_HOME", xdg_dir.path());
    }

    let media_dir = TempDir::new().unwrap();
    let keep = media_dir.path().join("keep.mp4");
    let drop_file = media_dir.path().join("trash_me.mp4");
    std::fs::write(&keep, b"trash-roundtrip-content-bytes").unwrap();
    std::fs::write(&drop_file, b"trash-roundtrip-content-bytes").unwrap();

    let cat = Catalog::open_in_memory().unwrap();
    cat.add_source(media_dir.path()).unwrap();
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
    assert_eq!(groups.len(), 1);
    let detail = cat.get_group_detail(groups[0].id).unwrap().unwrap();
    let target = detail
        .members
        .iter()
        .find(|m| m.file.path.ends_with("trash_me.mp4"))
        .unwrap();

    let rec = delete_file_safe(
        &cat,
        &DeleteRequest {
            file_id: target.file.id,
            group_id: Some(groups[0].id),
            method: DeletionMethod::Trash,
            paranoid_verify: false,
            owner_hwnd: None,
        },
    )
    .unwrap();
    assert_eq!(rec.outcome, "deleted");
    assert!(!drop_file.exists());
    assert!(keep.exists());

    // Confirm file actually landed in the sandboxed FreeDesktop Trash directory.
    let trash_files = xdg_dir.path().join("Trash").join("files");
    assert!(trash_files.is_dir(), "expected Trash/files directory");
    let trashed_count = std::fs::read_dir(&trash_files).unwrap().count();
    assert!(trashed_count >= 1, "expected trashed file in Trash/files");

    // Group dissolved after dropping below 2 members.
    assert!(
        cat.query_groups(&GroupFilter::default(), GroupSort::ReclaimableDesc, 0, 10)
            .unwrap()
            .is_empty()
    );
}
