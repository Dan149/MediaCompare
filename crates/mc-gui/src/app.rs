use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, bounded};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, image as img_widget, row, stack, text};
use iced::{Alignment, Element, Event, Length, Subscription, Task, Theme, event, time, window};
use mc_catalog::Catalog;
use mc_core::{
    AppConfig, AppPaths, CatalogSummary, DeletionMethod, DeletionRecord, DetectionMode,
    DuplicateGroup, EngineEvent, FfmpegState, FileId, GroupDetail, GroupFilter, GroupId, GroupSort,
    GroupTier, MediaKind, ScanIssue, ScanProgress, SourceId, SourceRoot, ThemeMode,
};
use mc_engine::pipeline::{clear_cache_dir, default_config_and_paths};
use mc_engine::{DeleteRequest, Engine, ScanHandle, delete_file_safe};
use mc_media::{
    MediaBackend, compare_images_pixel, decode_image_normalized, ensure_thumbnail,
    extract_cached_display_frame, generate_diff_heatmap, image_ops::rgb_to_rgba_vec,
};
use tokio_util::sync::CancellationToken;

use crate::theme::{banner_warn_style, card_style, resolve_theme};
use crate::views::compare_image::{ImageCompareMode, ImageCompareState};
use crate::views::compare_video::VideoCompareState;
use crate::views::delete_modal::PendingDelete;
use crate::views::{
    compare_image, compare_video, delete_modal, home, issues, results, scan, settings,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Scan,
    Results,
    CompareImage,
    CompareVideo,
    Issues,
    Settings,
}

#[derive(Debug, Clone)]
pub enum Message {
    Navigate(Screen),
    Tick,
    // Sources & scan
    PickSourceFolder,
    SourceFolderPicked(Option<PathBuf>),
    FolderDropped(PathBuf),
    RemoveSource(SourceId),
    SetDetectionMode(DetectionMode),
    StartScan,
    PauseScan,
    ResumeScan,
    CancelScan,
    // Results & filtering
    SearchChanged(String),
    SetFilterKind(Option<MediaKind>),
    SetFilterTier(Option<GroupTier>),
    ToggleHideZeroByte(bool),
    SetSort(GroupSort),
    SelectGroup(GroupId),
    ToggleMemberKeep(GroupId, FileId, bool),
    IgnorePair(GroupId, FileId, FileId),
    ThumbnailReady(i64, PathBuf),
    // Image compare
    OpenComparePair(GroupId, usize),
    CloseCompare,
    StepComparePair(i32),
    SetImageCompareMode(ImageCompareMode),
    ImageZoomChanged(f32),
    ImageOpacityChanged(f32),
    ImageCompareLoaded(Result<ImageComparePayload, String>),
    // Video compare
    VideoTimelineChanged(f32),
    VideoTimelineCommit(f32),
    VideoFramesLoaded(Result<VideoFramesPayload, String>),
    // Deletion
    RequestDelete {
        file_id: FileId,
        group_id: Option<GroupId>,
        path: String,
        size: u64,
        remaining_copies: usize,
    },
    ArmPermanentDelete,
    CancelDeleteModal,
    ConfirmDelete(DeletionMethod),
    DeleteFinished(Result<DeletionRecord, String>),
    // Issues & settings
    RescanFile(FileId),
    FfmpegDirChanged(String),
    BrowseFfmpegDir,
    FfmpegDirPicked(Option<PathBuf>),
    TestFfmpeg,
    ToggleFollowSymlinks(bool),
    ToggleThoroughRescan(bool),
    ToggleParanoidVerify(bool),
    ToggleBackgroundMode,
    SetTheme(ThemeMode),
    ClearCache,
    SaveSettings,
    DismissToast,
    GlobalEvent(Event),
}

#[derive(Debug, Clone)]
pub struct ImageComparePayload {
    pub handle_a: img_widget::Handle,
    pub handle_b: img_widget::Handle,
    pub handle_diff: img_widget::Handle,
    pub rgba_a: (u32, u32, Vec<u8>),
    pub rgba_b: (u32, u32, Vec<u8>),
    pub ssim: f64,
    pub rmse: f64,
}

#[derive(Debug, Clone)]
pub struct VideoFramesPayload {
    pub handle_a: Option<img_widget::Handle>,
    pub handle_b: Option<img_widget::Handle>,
    pub error: Option<String>,
}

pub struct MediaCompareApp {
    screen: Screen,
    config: AppConfig,
    paths: AppPaths,
    catalog: Option<Catalog>,
    backend: Arc<dyn MediaBackend>,
    ffmpeg: FfmpegState,
    ffmpeg_dir_input: String,
    sources: Vec<SourceRoot>,
    summary: CatalogSummary,
    progress: ScanProgress,
    scanning: bool,
    scan_handle: Option<ScanHandle>,
    event_rx: Option<Receiver<EngineEvent>>,
    filter: GroupFilter,
    sort: GroupSort,
    search_input: String,
    groups: Vec<DuplicateGroup>,
    selected_group: Option<GroupId>,
    group_detail: Option<GroupDetail>,
    thumbs: HashMap<i64, PathBuf>,
    thumbs_in_flight: HashMap<i64, bool>,
    issues: Vec<ScanIssue>,
    deletions: Vec<DeletionRecord>,
    image_compare: Option<ImageCompareState>,
    video_compare: Option<VideoCompareState>,
    pending_delete: Option<PendingDelete>,
    toast: Option<String>,
}

impl MediaCompareApp {
    pub fn new() -> (Self, Task<Message>) {
        let (config, paths) = default_config_and_paths().unwrap_or_else(|_| {
            let tmp = std::env::temp_dir().join("mediacompare_fallback");
            let paths = AppPaths {
                config_file: tmp.join("config.toml"),
                data_dir: tmp.clone(),
                catalog_db: tmp.join("catalog.db"),
                thumbs_dir: tmp.join("thumbs"),
                frames_dir: tmp.join("frames"),
            };
            let _ = paths.ensure_dirs();
            (AppConfig::default(), paths)
        });
        let catalog = Catalog::open(&paths.catalog_db).ok();
        let engine = Engine::new_auto(&config);
        let ffmpeg = engine.ffmpeg_status();
        let backend = engine.backend();
        let ffmpeg_dir_input = config
            .ffmpeg
            .custom_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        let filter = GroupFilter {
            hide_zero_byte: config.ui.hide_zero_byte,
            ..Default::default()
        };

        let mut app = Self {
            screen: Screen::Home,
            config,
            paths,
            catalog,
            backend,
            ffmpeg,
            ffmpeg_dir_input,
            sources: Vec::new(),
            summary: CatalogSummary::default(),
            progress: ScanProgress::default(),
            scanning: false,
            scan_handle: None,
            event_rx: None,
            filter,
            sort: GroupSort::ReclaimableDesc,
            search_input: String::new(),
            groups: Vec::new(),
            selected_group: None,
            group_detail: None,
            thumbs: HashMap::new(),
            thumbs_in_flight: HashMap::new(),
            issues: Vec::new(),
            deletions: Vec::new(),
            image_compare: None,
            video_compare: None,
            pending_delete: None,
            toast: None,
        };
        app.reload_all();
        (app, Task::none())
    }

    pub fn title(&self) -> String {
        "MediaCompare".to_string()
    }

    pub fn theme(&self) -> Theme {
        resolve_theme(self.config.ui.theme)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let ticks = if self.scanning {
            time::every(Duration::from_millis(120)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        let events = event::listen().map(Message::GlobalEvent);
        Subscription::batch([ticks, events])
    }

    fn reload_all(&mut self) {
        if let Some(cat) = &self.catalog {
            self.sources = cat.list_sources().unwrap_or_default();
            self.summary = cat.summary_stats().unwrap_or_default();
            self.groups = cat
                .query_groups(&self.filter, self.sort, 0, 200)
                .unwrap_or_default();
            self.issues = cat.list_issues(0, 200).unwrap_or_default();
            self.deletions = cat.list_deletions(0, 200).unwrap_or_default();
            if let Some(gid) = self.selected_group {
                self.group_detail = cat.get_group_detail(gid).ok().flatten();
                if self.group_detail.is_none() {
                    self.selected_group = None;
                }
            }
        }
    }

    fn queue_visible_thumbnails(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let active_paths = self
            .paths
            .with_cache_override(self.config.ui.cache_dir.as_deref());
        let thumb_size = self.config.ui.thumbnail_size.clamp(96, 256);

        let mut requests = Vec::new();
        for g in self.groups.iter().take(40) {
            if let (Some(fid), Some(path), Some(mtime)) = (
                g.preview_file_id,
                g.preview_path.clone(),
                g.preview_mtime_ns,
            ) {
                requests.push((fid.0, path, mtime, g.kind, None));
            }
        }
        if let Some(detail) = &self.group_detail {
            for m in &detail.members {
                requests.push((
                    m.file.id.0,
                    m.file.path.clone(),
                    m.file.mtime_ns,
                    m.file.kind,
                    m.file.meta.duration_ms,
                ));
            }
        }

        for (fid, path, mtime, kind, dur) in requests {
            if self.thumbs.contains_key(&fid) || self.thumbs_in_flight.contains_key(&fid) {
                continue;
            }
            self.thumbs_in_flight.insert(fid, true);
            let tdir = active_paths.thumbs_dir.clone();
            let backend = Arc::clone(&self.backend);
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        ensure_thumbnail(
                            &tdir,
                            fid,
                            mtime,
                            &PathBuf::from(path),
                            kind,
                            dur,
                            thumb_size,
                            backend.as_ref(),
                        )
                        .ok()
                    })
                    .await
                    .ok()
                    .flatten()
                    .map(|p| (fid, p))
                },
                |opt| match opt {
                    Some((id, p)) => Message::ThumbnailReady(id, p),
                    None => Message::Tick,
                },
            ));
        }

        if tasks.is_empty() {
            Task::none()
        } else {
            Task::batch(tasks)
        }
    }

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Navigate(screen) => {
                self.screen = screen;
                if matches!(screen, Screen::Results | Screen::Issues | Screen::Home) {
                    self.reload_all();
                }
                if screen == Screen::Results {
                    return self.queue_visible_thumbnails();
                }
            }
            Message::Tick => {
                let mut refreshed = false;
                let mut finished = false;
                if let Some(rx) = &self.event_rx {
                    while let Ok(ev) = rx.try_recv() {
                        match ev {
                            EngineEvent::Progress(p) => self.progress = p,
                            EngineEvent::GroupsUpdated { summary, .. } => {
                                self.summary = summary;
                                refreshed = true;
                            }
                            EngineEvent::ScanFinished {
                                cancelled,
                                summary,
                                bytes_read_from_disk,
                                video_visual_skipped,
                            } => {
                                self.summary = summary;
                                self.scanning = false;
                                finished = true;
                                self.toast = Some(if cancelled {
                                    "Scan cancelled".to_string()
                                } else if video_visual_skipped {
                                    format!(
                                        "Scan complete (read {} B). FFmpeg missing: visual video matching skipped.",
                                        bytes_read_from_disk
                                    )
                                } else {
                                    format!(
                                        "Scan complete ({} groups found)",
                                        self.summary.total_groups
                                    )
                                });
                            }
                            EngineEvent::ScanError(e) => {
                                self.scanning = false;
                                finished = true;
                                self.toast = Some(format!("Scan error: {e}"));
                            }
                            EngineEvent::FfmpegStatusChanged(st) => {
                                self.ffmpeg = st;
                            }
                            EngineEvent::DeletionCompleted { .. } => {
                                refreshed = true;
                            }
                            EngineEvent::CacheCleared(freed) => {
                                self.toast = Some(format!("Cleared {freed} B from cache"));
                            }
                        }
                    }
                }
                if finished {
                    self.event_rx = None;
                    self.scan_handle = None;
                    self.reload_all();
                    return self.queue_visible_thumbnails();
                }
                if refreshed {
                    self.reload_all();
                    return self.queue_visible_thumbnails();
                }
            }
            Message::PickSourceFolder => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    Message::SourceFolderPicked,
                );
            }
            Message::SourceFolderPicked(Some(path)) | Message::FolderDropped(path) => {
                if path.is_dir()
                    && let Some(cat) = &self.catalog
                {
                    match cat.add_source(&path) {
                        Ok(_) => {
                            self.sources = cat.list_sources().unwrap_or_default();
                            self.toast = Some(format!("Added source: {}", path.display()));
                        }
                        Err(e) => self.toast = Some(format!("Failed to add folder: {e}")),
                    }
                }
            }
            Message::SourceFolderPicked(None) => {}
            Message::RemoveSource(sid) => {
                if let Some(cat) = &self.catalog {
                    let _ = cat.remove_source(sid);
                    self.reload_all();
                }
            }
            Message::SetDetectionMode(mode) => {
                self.config.mode = mode;
                let _ = self.config.save(&self.paths.config_file);
            }
            Message::StartScan => {
                if self.scanning {
                    return Task::none();
                }
                let db_path = self.paths.catalog_db.clone();
                let cfg = self.config.clone();
                let handle = ScanHandle::new();
                let handle_worker = handle.clone();
                let (tx, rx) = bounded(128);
                self.scanning = true;
                self.scan_handle = Some(handle);
                self.event_rx = Some(rx);
                self.screen = Screen::Scan;
                self.progress = ScanProgress::default();
                std::thread::spawn(move || {
                    let Ok(cat) = Catalog::open(&db_path) else {
                        let _ = tx.send(EngineEvent::ScanError(
                            "Could not open catalog database".to_string(),
                        ));
                        return;
                    };
                    let engine = Engine::new_auto(&cfg);
                    let _ = engine.run_scan(&cat, &cfg, &handle_worker, Some(&tx));
                });
            }
            Message::PauseScan => {
                if let Some(h) = &self.scan_handle {
                    h.pause();
                    self.progress.paused = true;
                }
            }
            Message::ResumeScan => {
                if let Some(h) = &self.scan_handle {
                    h.resume();
                    self.progress.paused = false;
                }
            }
            Message::CancelScan => {
                if let Some(h) = &self.scan_handle {
                    h.cancel();
                }
            }
            Message::SearchChanged(s) => {
                self.search_input = s.clone();
                self.filter.search = if s.trim().is_empty() { None } else { Some(s) };
                self.reload_all();
                return self.queue_visible_thumbnails();
            }
            Message::SetFilterKind(kind) => {
                self.filter.kind = kind;
                self.reload_all();
                return self.queue_visible_thumbnails();
            }
            Message::SetFilterTier(tier) => {
                self.filter.tier = tier;
                self.reload_all();
                return self.queue_visible_thumbnails();
            }
            Message::ToggleHideZeroByte(hide) => {
                self.filter.hide_zero_byte = hide;
                self.config.ui.hide_zero_byte = hide;
                self.reload_all();
            }
            Message::SetSort(sort) => {
                self.sort = sort;
                self.reload_all();
            }
            Message::SelectGroup(gid) => {
                self.selected_group = Some(gid);
                if let Some(cat) = &self.catalog {
                    self.group_detail = cat.get_group_detail(gid).ok().flatten();
                }
                return self.queue_visible_thumbnails();
            }
            Message::ToggleMemberKeep(gid, fid, keep) => {
                if let Some(cat) = &self.catalog {
                    let _ = cat.set_member_keep(gid, fid, keep);
                    self.group_detail = cat.get_group_detail(gid).ok().flatten();
                }
            }
            Message::IgnorePair(gid, fa, fb) => {
                if let Some(cat) = &self.catalog
                    && let (Ok(Some(a)), Ok(Some(b))) = (cat.get_file(fa), cat.get_file(fb))
                {
                    let _ = cat.record_ignored_pair(&a.path_key, &b.path_key);
                    self.toast = Some(
                        "Pair marked as not a duplicate (excluded on next rescan)".to_string(),
                    );
                    self.group_detail = cat.get_group_detail(gid).ok().flatten();
                    self.screen = Screen::Results;
                    self.image_compare = None;
                    self.video_compare = None;
                }
            }
            Message::ThumbnailReady(fid, path) => {
                self.thumbs.insert(fid, path);
                self.thumbs_in_flight.remove(&fid);
            }
            Message::OpenComparePair(gid, pair_idx) => {
                return self.open_compare_pair(gid, pair_idx);
            }
            Message::CloseCompare => {
                self.screen = Screen::Results;
                self.image_compare = None;
                self.video_compare = None;
            }
            Message::StepComparePair(delta) => {
                if let Some(st) = &self.image_compare {
                    let next = (st.pair_index as i32 + delta)
                        .clamp(0, st.pair_count.saturating_sub(1) as i32)
                        as usize;
                    return self.open_compare_pair(st.group_id, next);
                }
                if let Some(st) = &self.video_compare {
                    let next = (st.pair_index as i32 + delta)
                        .clamp(0, st.pair_count.saturating_sub(1) as i32)
                        as usize;
                    return self.open_compare_pair(st.group_id, next);
                }
            }
            Message::SetImageCompareMode(mode) => {
                if let Some(st) = &mut self.image_compare {
                    st.mode = mode;
                }
            }
            Message::ImageZoomChanged(z) => {
                if let Some(st) = &mut self.image_compare {
                    st.zoom = z;
                }
            }
            Message::ImageOpacityChanged(op) => {
                if let Some(st) = &mut self.image_compare {
                    st.opacity = op;
                    if let (Some((wa, ha, ra)), Some((wb, hb, rb))) = (&st.rgba_a, &st.rgba_b)
                        && wa == wb
                        && ha == hb
                    {
                        let blended = blend_rgba(ra, rb, op);
                        st.handle_overlay = Some(img_widget::Handle::from_rgba(*wa, *ha, blended));
                    }
                }
            }
            Message::ImageCompareLoaded(res) => {
                if let Some(st) = &mut self.image_compare {
                    st.loading = false;
                    match res {
                        Ok(p) => {
                            let overlay = if p.rgba_a.0 == p.rgba_b.0 && p.rgba_a.1 == p.rgba_b.1 {
                                let blended = blend_rgba(&p.rgba_a.2, &p.rgba_b.2, st.opacity);
                                Some(img_widget::Handle::from_rgba(
                                    p.rgba_a.0, p.rgba_a.1, blended,
                                ))
                            } else {
                                Some(p.handle_a.clone())
                            };
                            st.handle_a = Some(p.handle_a);
                            st.handle_b = Some(p.handle_b);
                            st.handle_diff = Some(p.handle_diff);
                            st.handle_overlay = overlay;
                            st.rgba_a = Some(p.rgba_a);
                            st.rgba_b = Some(p.rgba_b);
                            st.computed_ssim = Some(p.ssim);
                            st.computed_rmse = Some(p.rmse);
                            st.error = None;
                        }
                        Err(e) => st.error = Some(e),
                    }
                }
            }
            Message::VideoTimelineChanged(pos) => {
                if let Some(st) = &mut self.video_compare {
                    st.timeline_pos = pos;
                }
            }
            Message::VideoTimelineCommit(pos) => {
                if let Some(st) = &mut self.video_compare {
                    st.timeline_pos = pos;
                    st.loading = true;
                    return self.load_video_frames_task();
                }
            }
            Message::VideoFramesLoaded(res) => {
                if let Some(st) = &mut self.video_compare {
                    st.loading = false;
                    match res {
                        Ok(p) => {
                            st.frame_a = p.handle_a;
                            st.frame_b = p.handle_b;
                            st.error = p.error;
                        }
                        Err(e) => st.error = Some(e),
                    }
                }
            }
            Message::RequestDelete {
                file_id,
                group_id,
                path,
                size,
                remaining_copies,
            } => {
                let thumb = self.thumbs.get(&file_id.0).cloned();
                self.pending_delete = Some(PendingDelete {
                    file_id,
                    group_id,
                    path,
                    size,
                    remaining_copies,
                    thumb,
                    permanent_confirm_stage: false,
                });
            }
            Message::ArmPermanentDelete => {
                if let Some(p) = &mut self.pending_delete {
                    p.permanent_confirm_stage = true;
                }
            }
            Message::CancelDeleteModal => {
                self.pending_delete = None;
            }
            Message::ConfirmDelete(method) => {
                let Some(pending) = self.pending_delete.take() else {
                    return Task::none();
                };
                let db_path = self.paths.catalog_db.clone();
                let paranoid = self.config.scan.paranoid_verify;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let cat = Catalog::open(&db_path).map_err(|e| e.to_string())?;
                            let rec = delete_file_safe(
                                &cat,
                                &DeleteRequest {
                                    file_id: pending.file_id,
                                    group_id: pending.group_id,
                                    method,
                                    paranoid_verify: paranoid,
                                    owner_hwnd: None,
                                },
                            )
                            .map_err(|e| e.to_string())?;
                            Ok(rec)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Message::DeleteFinished,
                );
            }
            Message::DeleteFinished(res) => {
                match res {
                    Ok(rec) => {
                        let restore_hint = if rec.method == "trash" {
                            if cfg!(windows) {
                                " (restore via File Explorer → Recycle Bin)"
                            } else {
                                " (restore via Trash)"
                            }
                        } else {
                            ""
                        };
                        self.toast = Some(format!("{}: {}{}", rec.outcome, rec.path, restore_hint));
                    }
                    Err(e) => {
                        self.toast = Some(format!("Delete failed: {e}"));
                    }
                }
                self.reload_all();
                if matches!(self.screen, Screen::CompareImage | Screen::CompareVideo) {
                    self.screen = Screen::Results;
                    self.image_compare = None;
                    self.video_compare = None;
                }
                return self.queue_visible_thumbnails();
            }
            Message::RescanFile(fid) => {
                if let Some(cat) = &self.catalog {
                    let _ = cat.mark_file_pending_for_rescan(fid);
                    self.toast = Some("File queued for rescan. Run Scan to refresh.".to_string());
                }
            }
            Message::FfmpegDirChanged(s) => {
                self.ffmpeg_dir_input = s;
            }
            Message::BrowseFfmpegDir => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    Message::FfmpegDirPicked,
                );
            }
            Message::FfmpegDirPicked(Some(p)) => {
                self.ffmpeg_dir_input = p.display().to_string();
                self.config.ffmpeg.custom_dir = Some(p);
                let _ = self.config.save(&self.paths.config_file);
                self.refresh_ffmpeg();
            }
            Message::FfmpegDirPicked(None) => {}
            Message::TestFfmpeg => {
                let trimmed = self.ffmpeg_dir_input.trim();
                self.config.ffmpeg.custom_dir = if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                };
                self.refresh_ffmpeg();
                self.toast = Some(if self.ffmpeg.available {
                    format!(
                        "FFmpeg OK: {}",
                        self.ffmpeg.version.as_deref().unwrap_or("detected")
                    )
                } else {
                    "FFmpeg not found at configured path".to_string()
                });
            }
            Message::ToggleFollowSymlinks(v) => self.config.scan.follow_symlinks = v,
            Message::ToggleThoroughRescan(v) => self.config.scan.thorough_rescan = v,
            Message::ToggleParanoidVerify(v) => self.config.scan.paranoid_verify = v,
            Message::ToggleBackgroundMode => {
                self.config.resources.background_mode = !self.config.resources.background_mode;
            }
            Message::SetTheme(t) => self.config.ui.theme = t,
            Message::ClearCache => {
                let p = self
                    .paths
                    .with_cache_override(self.config.ui.cache_dir.as_deref());
                let f1 = clear_cache_dir(&p.thumbs_dir).unwrap_or(0);
                let f2 = clear_cache_dir(&p.frames_dir).unwrap_or(0);
                self.thumbs.clear();
                self.toast = Some(format!(
                    "Cleared {} bytes from thumbnail/frame cache",
                    f1 + f2
                ));
            }
            Message::SaveSettings => match self.config.save(&self.paths.config_file) {
                Ok(()) => self.toast = Some("Settings saved".to_string()),
                Err(e) => self.toast = Some(format!("Save failed: {e}")),
            },
            Message::DismissToast => {
                self.toast = None;
            }
            Message::GlobalEvent(ev) => match ev {
                Event::Window(window::Event::FileDropped(path)) => {
                    return self.update(Message::FolderDropped(path));
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                    if modifiers.control() && matches!(key.as_ref(), Key::Character("o" | "O")) {
                        return self.update(Message::PickSourceFolder);
                    }
                    match key {
                        Key::Named(Named::Escape) => {
                            if self.pending_delete.is_some() {
                                self.pending_delete = None;
                            } else if matches!(
                                self.screen,
                                Screen::CompareImage | Screen::CompareVideo
                            ) {
                                return self.update(Message::CloseCompare);
                            }
                        }
                        Key::Named(Named::ArrowLeft)
                            if matches!(
                                self.screen,
                                Screen::CompareImage | Screen::CompareVideo
                            ) =>
                        {
                            return self.update(Message::StepComparePair(-1));
                        }
                        Key::Named(Named::ArrowRight)
                            if matches!(
                                self.screen,
                                Screen::CompareImage | Screen::CompareVideo
                            ) =>
                        {
                            return self.update(Message::StepComparePair(1));
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
        }
        Task::none()
    }

    fn refresh_ffmpeg(&mut self) {
        let engine = Engine::new_auto(&self.config);
        self.ffmpeg = engine.ffmpeg_status();
        self.backend = engine.backend();
    }

    fn open_compare_pair(&mut self, gid: GroupId, pair_idx: usize) -> Task<Message> {
        let Some(cat) = &self.catalog else {
            return Task::none();
        };
        let Ok(Some(detail)) = cat.get_group_detail(gid) else {
            return Task::none();
        };
        if detail.pairs.is_empty() || detail.members.len() < 2 {
            return Task::none();
        }
        let idx = pair_idx.min(detail.pairs.len() - 1);
        let score = detail.pairs[idx].clone();
        let Some(ma) = detail.members.iter().find(|m| m.file.id == score.file_a) else {
            return Task::none();
        };
        let Some(mb) = detail.members.iter().find(|m| m.file.id == score.file_b) else {
            return Task::none();
        };
        let file_a = ma.file.clone();
        let file_b = mb.file.clone();
        let remaining_copies = detail.members.len().saturating_sub(1);

        if detail.group.kind == MediaKind::Image {
            let st = ImageCompareState {
                group_id: gid,
                pair_index: idx,
                pair_count: detail.pairs.len(),
                file_a: file_a.clone(),
                file_b: file_b.clone(),
                score,
                mode: ImageCompareMode::SideBySide,
                zoom: 1.0,
                opacity: 0.5,
                loading: true,
                error: None,
                handle_a: None,
                handle_b: None,
                handle_diff: None,
                handle_overlay: None,
                rgba_a: None,
                rgba_b: None,
                computed_ssim: None,
                computed_rmse: None,
                remaining_copies,
            };
            self.image_compare = Some(st);
            self.screen = Screen::CompareImage;
            let backend = Arc::clone(&self.backend);
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let a =
                            decode_image_normalized(&PathBuf::from(&file_a.path), backend.as_ref())
                                .map_err(|e| e.to_string())?;
                        let b =
                            decode_image_normalized(&PathBuf::from(&file_b.path), backend.as_ref())
                                .map_err(|e| e.to_string())?;
                        let metrics = compare_images_pixel(&a, &b).map_err(|e| e.to_string())?;
                        let (wa, ha, ra) = rgb_to_rgba_vec(&a, 960).map_err(|e| e.to_string())?;
                        let (wb, hb, rb) = rgb_to_rgba_vec(&b, 960).map_err(|e| e.to_string())?;
                        let (wd, hd, rd) =
                            generate_diff_heatmap(&a, &b, 640).map_err(|e| e.to_string())?;
                        let overlay_a = rgb_to_rgba_vec(&a, 640).map_err(|e| e.to_string())?;
                        let overlay_b = rgb_to_rgba_vec(&b, 640).map_err(|e| e.to_string())?;
                        Ok(ImageComparePayload {
                            handle_a: img_widget::Handle::from_rgba(wa, ha, ra),
                            handle_b: img_widget::Handle::from_rgba(wb, hb, rb),
                            handle_diff: img_widget::Handle::from_rgba(wd, hd, rd),
                            rgba_a: overlay_a,
                            rgba_b: overlay_b,
                            ssim: metrics.ssim,
                            rmse: metrics.rmse,
                        })
                    })
                    .await
                    .map_err(|e| e.to_string())?
                },
                Message::ImageCompareLoaded,
            )
        } else {
            let samples_a = cat.get_video_samples(file_a.id).unwrap_or_default();
            let samples_b = cat.get_video_samples(file_b.id).unwrap_or_default();
            let shift = score.video_shift.unwrap_or(0);
            let mut distances = Vec::new();
            for (i, sa) in samples_a.iter().enumerate() {
                let j = i as i32 + shift;
                if j >= 0 && (j as usize) < samples_b.len() {
                    distances.push((sa.phash ^ samples_b[j as usize].phash).count_ones());
                }
            }
            let st = VideoCompareState {
                group_id: gid,
                pair_index: idx,
                pair_count: detail.pairs.len(),
                file_a,
                file_b,
                score,
                samples_a,
                samples_b,
                sample_distances: distances,
                timeline_pos: 0.25,
                loading: true,
                error: None,
                frame_a: None,
                frame_b: None,
                remaining_copies,
            };
            self.video_compare = Some(st);
            self.screen = Screen::CompareVideo;
            self.load_video_frames_task()
        }
    }

    fn load_video_frames_task(&self) -> Task<Message> {
        let Some(st) = &self.video_compare else {
            return Task::none();
        };
        let fa = st.file_a.clone();
        let fb = st.file_b.clone();
        let pos = st.timeline_pos;
        let frames_dir = self
            .paths
            .with_cache_override(self.config.ui.cache_dir.as_deref())
            .frames_dir;
        let backend = Arc::clone(&self.backend);

        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let cancel = CancellationToken::new();
                    let ta = (fa.meta.duration_ms.unwrap_or(0) as f32 * pos) as u64;
                    let tb = (fb.meta.duration_ms.unwrap_or(0) as f32 * pos) as u64;
                    let res_a = extract_cached_display_frame(
                        &frames_dir,
                        fa.id.0,
                        fa.mtime_ns,
                        &PathBuf::from(&fa.path),
                        ta,
                        720,
                        backend.as_ref(),
                        &cancel,
                    );
                    let res_b = extract_cached_display_frame(
                        &frames_dir,
                        fb.id.0,
                        fb.mtime_ns,
                        &PathBuf::from(&fb.path),
                        tb,
                        720,
                        backend.as_ref(),
                        &cancel,
                    );
                    let error = res_a
                        .as_ref()
                        .err()
                        .or_else(|| res_b.as_ref().err())
                        .map(ToString::to_string);
                    Ok(VideoFramesPayload {
                        handle_a: res_a
                            .ok()
                            .map(|(w, h, r)| img_widget::Handle::from_rgba(w, h, r)),
                        handle_b: res_b
                            .ok()
                            .map(|(w, h, r)| img_widget::Handle::from_rgba(w, h, r)),
                        error,
                    })
                })
                .await
                .map_err(|e| e.to_string())?
            },
            Message::VideoFramesLoaded,
        )
    }

    pub fn view(&self) -> Element<'_, Message> {
        let nav = container(
            row![
                text("MediaCompare").size(16),
                Space::with_width(Length::Fixed(18.0)),
                nav_btn(self.screen, Screen::Home, "Sources"),
                nav_btn(
                    self.screen,
                    Screen::Scan,
                    if self.scanning { "Scan ●" } else { "Scan" }
                ),
                nav_btn(
                    self.screen,
                    Screen::Results,
                    &format!("Results ({})", self.summary.total_groups)
                ),
                nav_btn(
                    self.screen,
                    Screen::Issues,
                    &format!("Issues ({})", self.summary.issue_count)
                ),
                nav_btn(self.screen, Screen::Settings, "Settings"),
                Space::with_width(Length::Fill),
                text(if self.ffmpeg.available {
                    "FFmpeg: OK"
                } else {
                    "FFmpeg: Missing"
                })
                .size(12),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 16])
        .width(Length::Fill)
        .style(card_style);

        let body: Element<'_, Message> = match self.screen {
            Screen::Home => home::view(
                &self.sources,
                &self.config,
                &self.summary,
                &self.ffmpeg,
                self.scanning,
            ),
            Screen::Scan => scan::view(
                &self.progress,
                self.scanning,
                self.config.resources.background_mode,
            ),
            Screen::Results => results::view(
                &self.summary,
                &self.groups,
                self.selected_group,
                self.group_detail.as_ref(),
                &self.filter,
                self.sort,
                &self.search_input,
                &self.thumbs,
            ),
            Screen::CompareImage => match &self.image_compare {
                Some(st) => compare_image::view(st),
                None => results::view(
                    &self.summary,
                    &self.groups,
                    self.selected_group,
                    self.group_detail.as_ref(),
                    &self.filter,
                    self.sort,
                    &self.search_input,
                    &self.thumbs,
                ),
            },
            Screen::CompareVideo => match &self.video_compare {
                Some(st) => compare_video::view(st),
                None => results::view(
                    &self.summary,
                    &self.groups,
                    self.selected_group,
                    self.group_detail.as_ref(),
                    &self.filter,
                    self.sort,
                    &self.search_input,
                    &self.thumbs,
                ),
            },
            Screen::Issues => issues::view(&self.issues, &self.deletions),
            Screen::Settings => settings::view(
                &self.config,
                &self.paths,
                &self.ffmpeg,
                &self.ffmpeg_dir_input,
            ),
        };

        let toast_bar: Element<'_, Message> = if let Some(msg) = &self.toast {
            container(
                row![
                    text(msg).size(12).width(Length::Fill),
                    button(text("Dismiss")).on_press(Message::DismissToast),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([6, 14])
            .width(Length::Fill)
            .style(banner_warn_style)
            .into()
        } else {
            Space::with_height(0).into()
        };

        let base: Element<'_, Message> = column![nav, body, toast_bar]
            .height(Length::Fill)
            .width(Length::Fill)
            .into();

        if let Some(pending) = &self.pending_delete {
            stack![base, delete_modal::view(pending)].into()
        } else {
            base
        }
    }
}

fn blend_rgba(a: &[u8], b: &[u8], opacity: f32) -> Vec<u8> {
    let t = opacity.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    a.iter()
        .zip(b.iter())
        .map(|(&pa, &pb)| (f32::from(pa) * inv + f32::from(pb) * t).round() as u8)
        .collect()
}

fn nav_btn<'a>(active: Screen, target: Screen, label: &str) -> Element<'a, Message> {
    let text_lbl = if active == target {
        format!("[{label}]")
    } else {
        label.to_string()
    };
    button(text(text_lbl))
        .on_press(Message::Navigate(target))
        .into()
}
