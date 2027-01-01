#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use image::RgbImage;
use mc_catalog::Catalog;
use mc_core::{
    AppConfig, AppPaths, DetectionMode, GroupFilter, GroupSort, GroupTier, MediaKind, Result,
};
use mc_engine::{Engine, ScanHandle};
use mc_media::FfmpegDiscovery;
use mc_scan::platform::current_rss_bytes;

#[derive(Parser)]
#[command(
    name = "mediacompare-cli",
    about = "Headless MediaCompare CLI & benchmark driver"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    Exact,
    Balanced,
    Loose,
}

impl From<ModeArg> for DetectionMode {
    fn from(value: ModeArg) -> Self {
        match value {
            ModeArg::Exact => Self::ExactOnly,
            ModeArg::Balanced => Self::Balanced,
            ModeArg::Loose => Self::Loose,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum KindArg {
    Image,
    Video,
}

impl From<KindArg> for MediaKind {
    fn from(value: KindArg) -> Self {
        match value {
            KindArg::Image => Self::Image,
            KindArg::Video => Self::Video,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum TierArg {
    Exact,
    Visual,
    Mixed,
}

impl From<TierArg> for GroupTier {
    fn from(value: TierArg) -> Self {
        match value {
            TierArg::Exact => Self::Exact,
            TierArg::Visual => Self::Visual,
            TierArg::Mixed => Self::Mixed,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    Scan {
        paths: Vec<PathBuf>,
        #[arg(long, value_enum, default_value = "balanced")]
        mode: ModeArg,
        #[arg(long)]
        catalog: Option<PathBuf>,
        #[arg(long)]
        ffmpeg_dir: Option<PathBuf>,
        #[arg(long)]
        thorough: bool,
        #[arg(long)]
        json: bool,
    },
    Groups {
        #[arg(long)]
        catalog: Option<PathBuf>,
        #[arg(long, value_enum)]
        kind: Option<KindArg>,
        #[arg(long, value_enum)]
        tier: Option<TierArg>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    FfmpegCheck {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    GenerateSynthetic {
        out_dir: PathBuf,
        #[arg(long, default_value_t = 500)]
        files: usize,
        #[arg(long, default_value_t = 10)]
        target_mb: usize,
        #[arg(long, default_value_t = 0.3)]
        dup_ratio: f64,
    },
    Benchmark {
        dir: PathBuf,
        #[arg(long)]
        catalog: Option<PathBuf>,
        #[arg(long, value_enum, default_value = "balanced")]
        mode: ModeArg,
    },
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    if let Err(e) = run(Cli::parse()) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn resolve_catalog(override_path: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = override_path {
        Ok(p)
    } else {
        Ok(AppPaths::discover()?.catalog_db)
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Commands::Scan {
            paths,
            mode,
            catalog,
            ffmpeg_dir,
            thorough,
            json,
        } => {
            let db_path = resolve_catalog(catalog)?;
            let cat = Catalog::open(&db_path)?;
            for p in &paths {
                cat.add_source(p)?;
            }
            let mut cfg = AppConfig {
                mode: mode.into(),
                ..Default::default()
            };
            cfg.scan.thorough_rescan = thorough;
            cfg.ffmpeg.custom_dir = ffmpeg_dir;
            let engine = Engine::new_auto(&cfg);
            let handle = ScanHandle::new();
            let report = engine.run_scan(&cat, &cfg, &handle, None)?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report.summary).unwrap_or_default()
                );
            } else {
                println!(
                    "Scan finished in {:.2}s (bytes read: {} B, groups: {}, reclaimable: {} B, issues: {})",
                    report.elapsed.as_secs_f64(),
                    report.bytes_read_from_disk,
                    report.summary.total_groups,
                    report.summary.total_reclaimable_bytes,
                    report.summary.issue_count
                );
                if report.video_visual_skipped {
                    println!(
                        "Note: FFmpeg not found; visual video matching was skipped (exact matching still ran)."
                    );
                }
            }
            Ok(())
        }
        Commands::Groups {
            catalog,
            kind,
            tier,
            limit,
        } => {
            let db_path = resolve_catalog(catalog)?;
            let cat = Catalog::open(&db_path)?;
            let filter = GroupFilter {
                kind: kind.map(Into::into),
                tier: tier.map(Into::into),
                hide_zero_byte: false,
                ..Default::default()
            };
            let groups = cat.query_groups(&filter, GroupSort::ReclaimableDesc, 0, limit)?;
            for g in groups {
                println!(
                    "Group #{} [{}/{}] conf={} members={} total={}B reclaimable={}B",
                    g.id.0,
                    g.kind.as_str(),
                    g.tier.as_str(),
                    g.confidence,
                    g.member_count,
                    g.total_size,
                    g.reclaimable_size
                );
            }
            Ok(())
        }
        Commands::FfmpegCheck { dir } => {
            let state = FfmpegDiscovery::discover_blocking(dir.as_deref(), Duration::from_secs(5));
            println!(
                "{}",
                serde_json::to_string_pretty(&state).unwrap_or_default()
            );
            if !state.available {
                std::process::exit(2);
            }
            Ok(())
        }
        Commands::GenerateSynthetic {
            out_dir,
            files,
            target_mb,
            dup_ratio,
        } => generate_synthetic(&out_dir, files, target_mb, dup_ratio),
        Commands::Benchmark { dir, catalog, mode } => {
            let db_path = catalog.unwrap_or_else(|| dir.join(".mc_bench_catalog.db"));
            let cat = Catalog::open(&db_path)?;
            cat.add_source(&dir)?;
            let cfg = AppConfig {
                mode: mode.into(),
                ..Default::default()
            };
            let engine = Engine::new_auto(&cfg);
            let handle = ScanHandle::new();
            let report = engine.run_scan(&cat, &cfg, &handle, None)?;
            let secs = report.elapsed.as_secs_f64().max(0.0001);
            let mb_s = (report.bytes_read_from_disk as f64 / (1024.0 * 1024.0)) / secs;
            println!("=== MediaCompare Benchmark ===");
            println!("Files indexed:   {}", report.summary.total_files);
            println!("Groups found:    {}", report.summary.total_groups);
            println!("Elapsed:         {:.3}s", secs);
            println!(
                "Bytes read:      {} MiB",
                report.bytes_read_from_disk / (1024 * 1024)
            );
            println!("Throughput:      {:.2} MiB/s", mb_s);
            if let Some(rss) = current_rss_bytes() {
                println!("Process RSS:     {:.2} MiB", rss as f64 / (1024.0 * 1024.0));
            }
            for (stage, dur) in &report.stage_timings {
                println!("  stage {:<14} {:.3}s", stage, dur.as_secs_f64());
            }
            // Second pass: verify incremental rescan reads 0 bytes.
            let rescan = engine.run_scan(&cat, &cfg, &handle, None)?;
            println!(
                "Incremental rescan: {:.3}s, bytes read: {} B",
                rescan.elapsed.as_secs_f64(),
                rescan.bytes_read_from_disk
            );
            Ok(())
        }
    }
}

fn generate_synthetic(
    out_dir: &Path,
    files: usize,
    target_mb: usize,
    dup_ratio: f64,
) -> Result<()> {
    std::fs::create_dir_all(out_dir)?;
    let dup_count = ((files as f64) * dup_ratio.clamp(0.0, 0.9)).round() as usize;
    let unique_count = files.saturating_sub(dup_count).max(1);
    let _target_bytes = target_mb * 1024 * 1024;
    let img_dim = 128u32;

    let mut written_paths = Vec::with_capacity(files);
    for i in 0..unique_count {
        let sub = out_dir.join(format!("shard_{:02}", i % 16));
        std::fs::create_dir_all(&sub)?;
        let path = sub.join(format!("img_{i:05}.png"));
        let seed = i as u32;
        let img = RgbImage::from_fn(img_dim, img_dim, |x, y| {
            let r = ((x.wrapping_mul(seed.wrapping_add(3)) ^ y.wrapping_mul(7)) % 256) as u8;
            let g = ((y.wrapping_mul(seed.wrapping_add(5)) + x.wrapping_mul(11)) % 256) as u8;
            let b = ((x ^ y).wrapping_add(seed.wrapping_mul(17)) % 256) as u8;
            image::Rgb([r, g, b])
        });
        img.save(&path)
            .map_err(|e| mc_core::McError::Media(e.to_string()))?;
        written_paths.push(path);
    }

    for i in 0..dup_count {
        let src = &written_paths[i % written_paths.len()];
        let sub = out_dir.join(format!("dups_{:02}", i % 8));
        std::fs::create_dir_all(&sub)?;
        let dst = if i % 2 == 0 {
            let p = sub.join(format!("dup_exact_{i:05}.png"));
            std::fs::copy(src, &p)?;
            p
        } else {
            let p = sub.join(format!("dup_jpg_{i:05}.jpg"));
            let img = image::open(src).map_err(|e| mc_core::McError::Media(e.to_string()))?;
            let mut f = std::fs::File::create(&p)?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 80);
            enc.encode_image(&img)
                .map_err(|e| mc_core::McError::Media(e.to_string()))?;
            p
        };
        written_paths.push(dst);
    }

    println!(
        "Generated {} synthetic files ({} unique, {} duplicates) in {}",
        written_paths.len(),
        unique_count,
        dup_count,
        out_dir.display()
    );
    Ok(())
}
