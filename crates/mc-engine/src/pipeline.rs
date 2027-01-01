use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::Sender;
use mc_catalog::{Catalog, GroupInsert, GroupMemberInsert, NewFileRecord, PairInsert};
use mc_core::{
    AppConfig, CatalogSummary, DetectionMode, EngineEvent, FfmpegState, FileId, McError, MediaFile,
    MediaKind, PairScore, Result, ScanProgress, ScanStage,
};
use mc_match::{
    BuiltGroup, ImageEntry, MultiIndexHash, VideoEntry, build_groups, candidate_video_pairs,
    compare_video_sequences,
};
use mc_media::{
    FfmpegBackend, FfmpegDiscovery, MediaBackend, UnavailableBackend, color_hist_distance,
    compare_images_pixel, compute_image_signature, decode_image_normalized, extract_video_samples,
    image_confidence_score, probe_video,
};
use mc_scan::{
    IoStats, WalkOptions, compute_full_hash, compute_quick_hash, recommended_io_concurrency,
    set_background_priority, walk_sources,
};
use rayon::prelude::*;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct ScanHandle {
    cancel: CancellationToken,
    paused: Arc<AtomicBool>,
}

impl ScanHandle {
    pub fn new() -> Self {
        Self {
            cancel: CancellationToken::new(),
            paused: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub fn token(&self) -> &CancellationToken {
        &self.cancel
    }

    pub fn paused_flag(&self) -> &AtomicBool {
        &self.paused
    }
}

impl Default for ScanHandle {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct ScanReport {
    pub cancelled: bool,
    pub summary: CatalogSummary,
    pub bytes_read_from_disk: u64,
    pub video_visual_skipped: bool,
    pub elapsed: Duration,
    pub stage_timings: Vec<(String, Duration)>,
}

pub struct Engine {
    backend: Arc<dyn MediaBackend>,
    io_stats: IoStats,
}

impl Engine {
    pub fn new_auto(config: &AppConfig) -> Self {
        let timeout = Duration::from_secs(config.ffmpeg.timeout_secs.max(5));
        let state =
            FfmpegDiscovery::discover_blocking(config.ffmpeg.custom_dir.as_deref(), timeout);
        let backend: Arc<dyn MediaBackend> =
            if let Some(ff) = FfmpegBackend::from_state(state.clone(), timeout) {
                Arc::new(ff)
            } else {
                Arc::new(UnavailableBackend::from_state(state))
            };
        Self {
            backend,
            io_stats: IoStats::new(),
        }
    }

    pub fn with_backend(backend: Arc<dyn MediaBackend>) -> Self {
        Self {
            backend,
            io_stats: IoStats::new(),
        }
    }

    pub fn io_stats(&self) -> IoStats {
        self.io_stats.clone()
    }

    pub fn backend(&self) -> Arc<dyn MediaBackend> {
        Arc::clone(&self.backend)
    }

    pub fn ffmpeg_status(&self) -> FfmpegState {
        self.backend.status()
    }

    pub fn refresh_ffmpeg(&mut self, config: &AppConfig) -> FfmpegState {
        let timeout = Duration::from_secs(config.ffmpeg.timeout_secs.max(5));
        let state =
            FfmpegDiscovery::discover_blocking(config.ffmpeg.custom_dir.as_deref(), timeout);
        self.backend = if let Some(ff) = FfmpegBackend::from_state(state.clone(), timeout) {
            Arc::new(ff)
        } else {
            Arc::new(UnavailableBackend::from_state(state.clone()))
        };
        state
    }

    /// Run a complete scan pipeline over all cataloged sources.
    pub fn run_scan(
        &self,
        catalog: &Catalog,
        config: &AppConfig,
        handle: &ScanHandle,
        events: Option<&Sender<EngineEvent>>,
    ) -> Result<ScanReport> {
        let start = Instant::now();
        self.io_stats.reset();
        let mut stage_timings = Vec::new();

        if config.resources.background_mode {
            set_background_priority(true);
        }

        let mut progress = ScanProgress::default();
        let mut last_emit = Instant::now() - Duration::from_secs(1);
        let emit = |prog: &ScanProgress, last: &mut Instant, force: bool| {
            if let Some(tx) = events
                && (force || last.elapsed() >= Duration::from_millis(100))
            {
                let mut p = prog.clone();
                p.elapsed_secs = start.elapsed().as_secs_f64();
                p.paused = handle.is_paused();
                if p.elapsed_secs > 0.05 {
                    p.throughput_bps = (self.io_stats.total_bytes_read() as f64) / p.elapsed_secs;
                }
                if p.files_total > 0 && p.files_done > 0 && p.files_done < p.files_total {
                    let rate = p.files_done as f64 / p.elapsed_secs.max(0.01);
                    if rate > 0.0 {
                        p.eta_secs = Some((p.files_total - p.files_done) as f64 / rate);
                    }
                } else {
                    p.eta_secs = None;
                }
                let _ = tx.try_send(EngineEvent::Progress(p));
                *last = Instant::now();
            }
        };

        let result = self.run_scan_inner(
            catalog,
            config,
            handle,
            events,
            &mut progress,
            &mut last_emit,
            &emit,
            &mut stage_timings,
        );

        if config.resources.background_mode {
            set_background_priority(false);
        }

        let cancelled = matches!(result, Err(McError::Cancelled)) || handle.is_cancelled();
        if let Err(ref e) = result
            && !matches!(e, McError::Cancelled)
        {
            if let Some(tx) = events {
                let _ = tx.send(EngineEvent::ScanError(e.to_string()));
            }
            return Err(McError::Database(e.to_string()));
        }

        let summary = catalog.summary_stats()?;
        progress.stage = if cancelled {
            ScanStage::Cancelled
        } else {
            ScanStage::Done
        };
        progress.exact_groups = summary.exact_groups;
        progress.visual_groups = summary.visual_groups + summary.mixed_groups;
        progress.issues = summary.issue_count;
        emit(&progress, &mut last_emit, true);

        let report = ScanReport {
            cancelled,
            summary: summary.clone(),
            bytes_read_from_disk: self.io_stats.total_bytes_read(),
            video_visual_skipped: progress.video_visual_skipped,
            elapsed: start.elapsed(),
            stage_timings,
        };
        if let Some(tx) = events {
            let _ = tx.send(EngineEvent::ScanFinished {
                cancelled,
                summary,
                bytes_read_from_disk: report.bytes_read_from_disk,
                video_visual_skipped: report.video_visual_skipped,
            });
        }
        Ok(report)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_scan_inner(
        &self,
        catalog: &Catalog,
        config: &AppConfig,
        handle: &ScanHandle,
        events: Option<&Sender<EngineEvent>>,
        progress: &mut ScanProgress,
        last_emit: &mut Instant,
        emit: &impl Fn(&ScanProgress, &mut Instant, bool),
        stage_timings: &mut Vec<(String, Duration)>,
    ) -> Result<()> {
        let sources = catalog.list_sources()?;
        if sources.is_empty() {
            return Ok(());
        }
        let source_pairs: Vec<_> = sources.iter().map(|s| (s.id, s.root.clone())).collect();
        let scan_ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        // ---- Stage 1: Discover files & upsert into catalog ----
        let t0 = Instant::now();
        progress.stage = ScanStage::Discovering;
        progress.files_done = 0;
        progress.files_total = 0;
        emit(progress, last_emit, true);

        let walk_opts = WalkOptions {
            follow_symlinks: config.scan.follow_symlinks,
            exclude_globs: config.scan.exclude_globs.clone(),
        };
        let mut batch: Vec<NewFileRecord> = Vec::with_capacity(512);
        let mut issues = 0u64;
        let (discovered, _walk_errs) = walk_sources(
            &source_pairs,
            &walk_opts,
            handle.token(),
            |df| {
                batch.push(NewFileRecord {
                    source_id: df.source_id,
                    path: df.path,
                    path_key: df.path_key,
                    size: df.size,
                    mtime_ns: df.mtime_ns,
                    identity: df.identity,
                    kind: df.kind,
                    scanned_at: scan_ts,
                });
                progress.files_done += 1;
                if batch.len() >= 512 {
                    let _ = catalog.upsert_files_batch(&batch, config.scan.thorough_rescan);
                    batch.clear();
                    emit(progress, last_emit, false);
                }
            },
            |err| {
                issues += 1;
                let _ = catalog.record_scan_issue(err.source_id, &err.path, err.kind, &err.error);
            },
        )?;
        progress.issues = issues;
        if !batch.is_empty() {
            catalog.upsert_files_batch(&batch, config.scan.thorough_rescan)?;
        }
        for s in &sources {
            let _ = catalog.mark_unseen_missing(s.id, scan_ts);
            let _ = catalog.mark_source_scanned(s.id, scan_ts);
        }
        progress.files_total = discovered;
        stage_timings.push(("discover".to_string(), t0.elapsed()));
        check_cancel_pause(handle)?;

        // ---- Stage 2: Quick hash on size collisions ----
        let t0 = Instant::now();
        let need_quick = catalog.size_collision_files_needing_quick_hash()?;
        progress.stage = ScanStage::QuickHashing;
        progress.files_total = need_quick.len() as u64;
        progress.files_done = 0;
        emit(progress, last_emit, true);

        let io_threads = sources
            .first()
            .map(|s| recommended_io_concurrency(&s.root, config.resources.io_concurrency))
            .unwrap_or(4);
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(io_threads.max(1))
            .build()
            .map_err(|e| McError::Media(format!("failed to build IO pool: {e}")))?;

        let quick_out: Mutex<Vec<(FileId, [u8; 32])>> = Mutex::new(Vec::new());
        let quick_errs: Mutex<Vec<(FileId, String)>> = Mutex::new(Vec::new());
        let stats = self.io_stats.clone();
        pool.install(|| {
            need_quick.par_iter().for_each(|mf| {
                if handle.is_cancelled() {
                    return;
                }
                while handle.is_paused() && !handle.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                match compute_quick_hash(Path::new(&mf.path), mf.size, &stats) {
                    Ok(qh) => quick_out.lock().unwrap().push((mf.id, qh)),
                    Err(e) => quick_errs.lock().unwrap().push((mf.id, e.to_string())),
                }
            });
        });
        check_cancel_pause(handle)?;
        catalog.store_quick_hashes_batch(&quick_out.into_inner().unwrap())?;
        for (fid, err) in quick_errs.into_inner().unwrap() {
            let _ = catalog.mark_file_error(fid, &err);
        }
        progress.files_done = progress.files_total;
        stage_timings.push(("quick_hash".to_string(), t0.elapsed()));

        // ---- Stage 3: Full hash on quick-hash collisions ----
        let t0 = Instant::now();
        let need_full = catalog.quick_hash_collision_files_needing_full_hash()?;
        progress.stage = ScanStage::FullHashing;
        progress.files_total = need_full.len() as u64;
        progress.files_done = 0;
        emit(progress, last_emit, true);

        let full_out: Mutex<Vec<(FileId, [u8; 32])>> = Mutex::new(Vec::new());
        let full_errs: Mutex<Vec<(FileId, String)>> = Mutex::new(Vec::new());
        let stats_full = self.io_stats.clone();
        pool.install(|| {
            need_full.par_iter().for_each(|mf| {
                if handle.is_cancelled() {
                    return;
                }
                match compute_full_hash(
                    Path::new(&mf.path),
                    &stats_full,
                    handle.token(),
                    handle.paused_flag(),
                    |_| {},
                ) {
                    Ok(fh) => full_out.lock().unwrap().push((mf.id, fh)),
                    Err(McError::Cancelled) => {}
                    Err(e) => full_errs.lock().unwrap().push((mf.id, e.to_string())),
                }
            });
        });
        check_cancel_pause(handle)?;
        catalog.store_full_hashes_batch(&full_out.into_inner().unwrap())?;
        for (fid, err) in full_errs.into_inner().unwrap() {
            let _ = catalog.mark_file_error(fid, &err);
        }
        progress.files_done = progress.files_total;
        stage_timings.push(("full_hash".to_string(), t0.elapsed()));

        // ---- Stage 4: Exact grouping (streamed immediately to UI) ----
        let t0 = Instant::now();
        progress.stage = ScanStage::ExactGrouping;
        emit(progress, last_emit, true);

        let ignored = catalog.ignored_pairs_set()?;
        let exact_img_groups = build_exact_groups(catalog, MediaKind::Image, &ignored)?;
        let exact_vid_groups = build_exact_groups(catalog, MediaKind::Video, &ignored)?;
        catalog.replace_groups_for_kind(MediaKind::Image, &built_to_inserts(&exact_img_groups))?;
        catalog.replace_groups_for_kind(MediaKind::Video, &built_to_inserts(&exact_vid_groups))?;

        let mid_summary = catalog.summary_stats()?;
        progress.exact_groups = mid_summary.exact_groups;
        if let Some(tx) = events {
            let _ = tx.try_send(EngineEvent::GroupsUpdated {
                kind: None,
                summary: mid_summary,
            });
        }
        stage_timings.push(("exact_group".to_string(), t0.elapsed()));

        if config.mode == DetectionMode::ExactOnly {
            return Ok(());
        }

        // ---- Stage 5: Visual image indexing ----
        let t0 = Instant::now();
        let need_imgs = catalog.files_needing_image_hash()?;
        progress.stage = ScanStage::ImageIndexing;
        progress.files_total = need_imgs.len() as u64;
        progress.files_done = 0;
        emit(progress, last_emit, true);

        let cpu_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(config.resources.worker_threads.max(1))
            .build()
            .map_err(|e| McError::Media(format!("failed to build CPU pool: {e}")))?;

        let backend_img = Arc::clone(&self.backend);
        let img_results: Vec<_> = cpu_pool.install(|| {
            need_imgs
                .par_iter()
                .filter_map(|mf| {
                    if handle.is_cancelled() {
                        return None;
                    }
                    while handle.is_paused() && !handle.is_cancelled() {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    let res = decode_image_normalized(Path::new(&mf.path), backend_img.as_ref())
                        .and_then(|rgb| {
                            let (w, h) = rgb.dimensions();
                            let (phash, hist) = compute_image_signature(&rgb)?;
                            Ok((w, h, phash, hist))
                        });
                    Some((mf.id, res))
                })
                .collect()
        });
        check_cancel_pause(handle)?;
        for (fid, res) in img_results {
            progress.files_done += 1;
            match res {
                Ok((w, h, phash, hist)) => {
                    catalog.store_image_signature(fid, w, h, phash, &hist)?;
                }
                Err(McError::FfmpegUnavailable(_)) => {
                    // Leave AVIF/HEIC queued for when FFmpeg is configured.
                }
                Err(e) => {
                    let _ = catalog.mark_file_error(fid, &e.to_string());
                }
            }
            emit(progress, last_emit, false);
        }
        stage_timings.push(("image_index".to_string(), t0.elapsed()));

        // ---- Stage 6: Visual video & animated-GIF indexing ----
        let t0 = Instant::now();
        let need_vids = catalog.files_needing_video_samples()?;
        if !need_vids.is_empty() {
            let ff_state = self.backend.status();
            if !ff_state.available {
                progress.video_visual_skipped = true;
                if let Some(tx) = events {
                    let _ = tx.try_send(EngineEvent::FfmpegStatusChanged(ff_state));
                }
            } else {
                progress.stage = ScanStage::VideoIndexing;
                progress.files_total = need_vids.len() as u64;
                progress.files_done = 0;
                emit(progress, last_emit, true);

                let vt = config.active_video_thresholds();
                let backend_vid = Arc::clone(&self.backend);
                let vid_pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(config.resources.ffmpeg_concurrency.max(1))
                    .build()
                    .map_err(|e| McError::Media(format!("failed to build video pool: {e}")))?;

                let vid_results: Vec<_> = vid_pool.install(|| {
                    need_vids
                        .par_iter()
                        .filter_map(|mf| {
                            if handle.is_cancelled() {
                                return None;
                            }
                            while handle.is_paused() && !handle.is_cancelled() {
                                std::thread::sleep(Duration::from_millis(50));
                            }
                            let path = Path::new(&mf.path);
                            let res = probe_video(path, backend_vid.as_ref(), handle.token())
                                .and_then(|meta| {
                                    let samples = extract_video_samples(
                                        path,
                                        &meta,
                                        vt.sample_count,
                                        vt.fast_keyframe_seek,
                                        backend_vid.as_ref(),
                                        handle.token(),
                                    )?;
                                    Ok((meta, samples))
                                });
                            Some((mf.id, res))
                        })
                        .collect()
                });
                check_cancel_pause(handle)?;
                for (fid, res) in vid_results {
                    progress.files_done += 1;
                    match res {
                        Ok((meta, samples)) => {
                            catalog.store_video_signature(fid, &meta, &samples)?;
                        }
                        Err(McError::Cancelled) => return Err(McError::Cancelled),
                        Err(e) => {
                            let _ = catalog.mark_file_error(fid, &e.to_string());
                        }
                    }
                    emit(progress, last_emit, false);
                }
            }
        }
        stage_timings.push(("video_index".to_string(), t0.elapsed()));

        // ---- Stage 7: Visual matching & combined grouping ----
        let t0 = Instant::now();
        progress.stage = ScanStage::Matching;
        emit(progress, last_emit, true);

        let img_groups = build_combined_image_groups(
            catalog,
            config,
            self.backend.as_ref(),
            &ignored,
            &cpu_pool,
            handle,
        )?;
        catalog.replace_groups_for_kind(MediaKind::Image, &built_to_inserts(&img_groups))?;
        if let Some(tx) = events {
            let summary = catalog.summary_stats()?;
            let _ = tx.try_send(EngineEvent::GroupsUpdated {
                kind: Some(MediaKind::Image),
                summary,
            });
        }

        if self.backend.is_available() {
            let vid_groups = build_combined_video_groups(catalog, config, &ignored)?;
            catalog.replace_groups_for_kind(MediaKind::Video, &built_to_inserts(&vid_groups))?;
            if let Some(tx) = events {
                let summary = catalog.summary_stats()?;
                let _ = tx.try_send(EngineEvent::GroupsUpdated {
                    kind: Some(MediaKind::Video),
                    summary,
                });
            }
        }
        stage_timings.push(("match_group".to_string(), t0.elapsed()));

        Ok(())
    }
}

fn check_cancel_pause(handle: &ScanHandle) -> Result<()> {
    if handle.is_cancelled() {
        return Err(McError::Cancelled);
    }
    while handle.is_paused() {
        if handle.is_cancelled() {
            return Err(McError::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

fn exact_edges_from_map(
    map: &HashMap<[u8; 32], Vec<MediaFile>>,
) -> (Vec<MediaFile>, Vec<PairScore>) {
    let mut files = Vec::new();
    let mut edges = Vec::new();
    for members in map.values() {
        if members.len() < 2 {
            continue;
        }
        files.extend(members.iter().cloned());
        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                edges.push(PairScore {
                    file_a: members[i].id,
                    file_b: members[j].id,
                    confidence: 100,
                    is_exact: true,
                    phash_distance: Some(0),
                    ssim: Some(1.0),
                    rmse: Some(0.0),
                    video_match_fraction: None,
                    video_median_distance: None,
                    video_shift: None,
                });
            }
        }
    }
    (files, edges)
}

fn build_exact_groups(
    catalog: &Catalog,
    kind: MediaKind,
    ignored: &HashSet<(String, String)>,
) -> Result<Vec<BuiltGroup>> {
    let map = catalog.exact_hash_map(kind)?;
    let (files, edges) = exact_edges_from_map(&map);
    Ok(build_groups(kind, &files, &edges, &[], ignored))
}

fn build_combined_image_groups(
    catalog: &Catalog,
    config: &AppConfig,
    backend: &dyn MediaBackend,
    ignored: &HashSet<(String, String)>,
    cpu_pool: &rayon::ThreadPool,
    handle: &ScanHandle,
) -> Result<Vec<BuiltGroup>> {
    let exact_map = catalog.exact_hash_map(MediaKind::Image)?;
    let (mut files, exact_edges) = exact_edges_from_map(&exact_map);
    let mut known_ids: HashSet<FileId> = files.iter().map(|f| f.id).collect();

    let indexed = catalog.all_indexed_images()?;
    let it = config.active_image_thresholds();

    let mut mih = MultiIndexHash::new(it.phash_max_distance);
    let mut idx_map: HashMap<FileId, usize> = HashMap::new();
    for (i, img) in indexed.iter().enumerate() {
        idx_map.insert(img.file.id, i);
        if known_ids.insert(img.file.id) {
            files.push(img.file.clone());
        }
        mih.insert(ImageEntry {
            file_id: img.file.id,
            phash: img.phash,
            aspect_ratio: img.file.meta.aspect_ratio().unwrap_or(0.0),
        });
    }

    let exact_pair_set: HashSet<(FileId, FileId)> = exact_edges
        .iter()
        .map(|e| (e.file_a.min(e.file_b), e.file_a.max(e.file_b)))
        .collect();

    let candidates: Vec<_> = mih
        .find_all_pairs(it.aspect_ratio_tolerance)
        .into_iter()
        .filter(|(a, b, _)| {
            let key = ((*a).min(*b), (*a).max(*b));
            if exact_pair_set.contains(&key) {
                return false;
            }
            let (Some(&ia), Some(&ib)) = (idx_map.get(a), idx_map.get(b)) else {
                return false;
            };
            if let (Some(ha), Some(hb)) = (&indexed[ia].color_hist, &indexed[ib].color_hist)
                && color_hist_distance(ha, hb) > it.max_color_distance
            {
                return false;
            }
            true
        })
        .collect();

    let visual_edges: Vec<PairScore> = cpu_pool.install(|| {
        candidates
            .par_iter()
            .filter_map(|&(fa, fb, dist)| {
                if handle.is_cancelled() {
                    return None;
                }
                let ia = &indexed[*idx_map.get(&fa)?];
                let ib = &indexed[*idx_map.get(&fb)?];
                let rgb_a = decode_image_normalized(Path::new(&ia.file.path), backend).ok()?;
                let rgb_b = decode_image_normalized(Path::new(&ib.file.path), backend).ok()?;
                let metrics = compare_images_pixel(&rgb_a, &rgb_b).ok()?;
                if metrics.ssim >= it.min_ssim && metrics.rmse <= it.max_rmse {
                    Some(PairScore {
                        file_a: fa,
                        file_b: fb,
                        confidence: image_confidence_score(metrics.ssim, dist),
                        is_exact: false,
                        phash_distance: Some(dist),
                        ssim: Some(metrics.ssim),
                        rmse: Some(metrics.rmse),
                        video_match_fraction: None,
                        video_median_distance: None,
                        video_shift: None,
                    })
                } else {
                    None
                }
            })
            .collect()
    });
    check_cancel_pause(handle)?;

    Ok(build_groups(
        MediaKind::Image,
        &files,
        &exact_edges,
        &visual_edges,
        ignored,
    ))
}

fn build_combined_video_groups(
    catalog: &Catalog,
    config: &AppConfig,
    ignored: &HashSet<(String, String)>,
) -> Result<Vec<BuiltGroup>> {
    let exact_map = catalog.exact_hash_map(MediaKind::Video)?;
    let (mut files, exact_edges) = exact_edges_from_map(&exact_map);
    let mut known_ids: HashSet<FileId> = files.iter().map(|f| f.id).collect();

    let indexed = catalog.all_indexed_videos_with_samples()?;
    let vt = config.active_video_thresholds();

    let entries: Vec<VideoEntry> = indexed
        .iter()
        .map(|v| {
            if known_ids.insert(v.file.id) {
                files.push(v.file.clone());
            }
            VideoEntry {
                file_id: v.file.id,
                duration_ms: v.file.meta.duration_ms.unwrap_or(0),
                aspect_ratio: v.file.meta.aspect_ratio().unwrap_or(0.0),
                samples: v.samples.clone(),
            }
        })
        .collect();

    let exact_pair_set: HashSet<(FileId, FileId)> = exact_edges
        .iter()
        .map(|e| (e.file_a.min(e.file_b), e.file_a.max(e.file_b)))
        .collect();

    let candidates = candidate_video_pairs(&entries, &vt);
    let mut visual_edges = Vec::new();
    for (i, j) in candidates {
        let ea = &entries[i];
        let eb = &entries[j];
        let key = (ea.file_id.min(eb.file_id), ea.file_id.max(eb.file_id));
        if exact_pair_set.contains(&key) {
            continue;
        }
        if let Some(m) = compare_video_sequences(&ea.samples, &eb.samples, &vt) {
            visual_edges.push(PairScore {
                file_a: ea.file_id,
                file_b: eb.file_id,
                confidence: m.confidence,
                is_exact: false,
                phash_distance: Some(m.median_distance.round() as u32),
                ssim: None,
                rmse: None,
                video_match_fraction: Some(m.match_fraction),
                video_median_distance: Some(m.median_distance),
                video_shift: Some(m.best_shift),
            });
        }
    }

    Ok(build_groups(
        MediaKind::Video,
        &files,
        &exact_edges,
        &visual_edges,
        ignored,
    ))
}

fn built_to_inserts(groups: &[BuiltGroup]) -> Vec<GroupInsert> {
    groups
        .iter()
        .map(|g| {
            let preview = g
                .members
                .iter()
                .find(|m| m.suggested_keep)
                .or_else(|| g.members.first());
            GroupInsert {
                kind: g.kind,
                tier: g.tier,
                confidence: g.confidence,
                total_size: g.total_size,
                reclaimable_size: g.reclaimable_size,
                has_zero_byte: g.has_zero_byte,
                preview_file_id: preview.map(|m| m.file.id),
                preview_path: preview.map(|m| m.file.path.clone()),
                preview_mtime_ns: preview.map(|m| m.file.mtime_ns),
                members: g
                    .members
                    .iter()
                    .map(|m| GroupMemberInsert {
                        file_id: m.file.id,
                        keep: m.suggested_keep,
                        suggested_keep: m.suggested_keep,
                        is_hardlink: m.is_hardlink,
                    })
                    .collect(),
                pairs: g
                    .pairs
                    .iter()
                    .map(|s| PairInsert { score: s.clone() })
                    .collect(),
            }
        })
        .collect()
}

pub fn clear_cache_dir(dir: &Path) -> Result<u64> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut freed = 0u64;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Ok(m) = p.metadata() {
                freed = freed.saturating_add(m.len());
            }
            let _ = std::fs::remove_file(&p);
        }
    }
    Ok(freed)
}

pub fn default_config_and_paths() -> Result<(AppConfig, mc_core::AppPaths)> {
    let paths = mc_core::AppPaths::discover()?;
    paths.ensure_dirs()?;
    let config = AppConfig::load_or_default(&paths.config_file)?;
    Ok((config, paths))
}

#[allow(dead_code)]
fn _assert_send_sync() {
    fn check<T: Send + Sync>() {}
    check::<ScanHandle>();
    let _ = PathBuf::new();
}
