# MediaCompare

Local, privacy-first desktop application in Rust for finding exact and visual duplicate images
and videos in large libraries (300 GB+ / 1M+ files, with no hard upper limit).

## Features (v1)

- **Exact duplicates:** size → quick BLAKE3 signature (first/middle/last 64 KiB) → full
  streaming BLAKE3-256 hash funnel. Works for all files (including videos) without FFmpeg.
- **Visual image duplicates:** EXIF orientation normalization, alpha flattening, 64-bit DCT pHash,
  multi-index hashing (MIH) with pigeonhole recall guarantees, color histogram guard, and
  256 px RGB windowed SSIM + RMSE verification. Static single-frame GIFs are treated as images;
  AVIF and HEIC/HEIF decode via the optional system FFmpeg fallback.
- **Visual video & animated GIF duplicates:** video-only frame sampling (audio track is ignored),
  FFprobe metadata extraction, duration/aspect bucketing, temporal shift alignment, and
  leader-clustering cohesion checks to prevent transitive false-positive chaining.
- **Safe deletion:** explicit confirmation dialog, move-to-trash default (Windows forced-recycle
  `IFileOperation` with `FOFX_RECYCLEONDELETE`; FreeDesktop Trash on Linux), last-copy invariant,
  change/identity verification, symlink refusal, optional paranoid byte-verification, and
  persistent deletion log.
- **Offline & private:** zero runtime network calls, zero telemetry, FFmpeg is never bundled or
  auto-downloaded.

## Workspace Layout

| Crate | Purpose |
|---|---|
| `mc-core` | Domain types, config (TOML), paths, events, errors, GIF animation scanner |
| `mc-catalog` | SQLite catalog (WAL, migrations, batched upserts, pagination) |
| `mc-scan` | Parallel walker, OS file identity, HDD/SSD IO scheduling, BLAKE3 hasher |
| `mc-media` | FFmpeg discovery/validation, `MediaBackend`, pHash, RGB SSIM, thumbnails |
| `mc-match` | Multi-index hashing, video sequence matching, cohesion leader clustering |
| `mc-engine` | Pipeline orchestration, pause/resume/cancel, safe deletion subsystem |
| `mc-cli` | Headless CLI driver, synthetic generator, and benchmark runner |
| `mc-gui` | GPU-accelerated `iced` desktop application |

## Build & Test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check --workspace --target x86_64-pc-windows-gnu
```

See [docs/USER_GUIDE.md](docs/USER_GUIDE.md) for Windows setup, FFmpeg instructions, keyboard
shortcuts, and large-library performance tips.
