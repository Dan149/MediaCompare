# MediaCompare — Project Description & Technical Requirements

**Status:** Draft v0.2 (initial requirements + clarifications)
**Date:** 2027-01-01
**Language:** Rust
**End-user platform:** Windows 10/11 (x86_64) — primary target; performance and UX optimized for Windows
**Development & automated testing:** Linux; Windows-specific validation and the 300 GB soak test run on Windows

---

## 1. Overview

MediaCompare is a local, privacy-first desktop application that finds duplicate media files in
large libraries (tens of thousands to millions of files, 300 GB and beyond, with **no hard upper
limit**). It compares **images against images** and **videos against videos** — never across the
two kinds — and reports groups of files that represent the same content.

"Same content" is detected on two levels:

1. **Exact duplicates** — files that are byte-for-byte identical (cryptographic hash).
2. **Visual duplicates** — files that show the same picture or video content but differ in
   encoding, container, resolution, compression quality, or metadata (perceptual hashing,
   frame similarity, and optional pixel-level verification).

Results are presented as a list of **clone groups**. For any group the user can open a
**frame-comparison view** to visually validate that the files really are the same content, and
can then **choose which copy to delete**, while keeping at least one copy. Deletion defaults to
moving files to the OS trash (the Windows Recycle Bin on the target platform) so it can be
undone.

The application is a native Rust program with a modern GPU-accelerated GUI. The scanning and
matching engine is a reusable library with no GUI dependency, so it can also be driven headlessly
(CLI/tests). The end-user build targets Windows 10/11; development and the automated test suite
run on Linux (§6.9).

---

## 2. Goals and Non-Goals

### 2.1 Goals

- **G1 — Find real duplicates reliably.** Exact duplicates with cryptographic certainty; visual
  duplicates (re-encoded, resized, remuxed, metadata-stripped) with high recall and controlled
  false positives.
- **G2 — Scale to huge libraries.** 300 GB+ and 1M+ files must be routine; no cap on library size,
  file size (64-bit offsets everywhere), or file count. Memory use stays bounded and independent
  of library size.
- **G3 — Be fast.** Never read more bytes than necessary: size and cheap partial hashes gate the
  expensive stages; unchanged files are not re-hashed on rescan; full file content is read at most
  once per scan pass.
- **G4 — Let the user verify before deleting.** Side-by-side frame comparison with similarity
  metrics for images and videos, so a deletion decision is always evidence-based.
- **G5 — Delete safely.** Explicit confirmation, move-to-trash default, never delete the last copy
  in a group, clear feedback on reclaimed space.
- **G6 — Modern, responsive GUI.** GPU-rendered UI that stays fluid while scanning millions of
  files; results stream in incrementally.
- **G7 — Private by design.** Fully offline: no network access, no telemetry, no accounts.
- **G8 — Optimized for Windows.** Windows 10/11 is the end-user platform: native file identity,
  long-path support, Recycle Bin integration, background-friendly IO scheduling, and a Windows
  installer are first-class requirements (§6.9).

### 2.2 Non-Goals (v1)

- Audio-file deduplication, audio fingerprinting, and cross-kind comparison (image vs. video).
  Video visual matching is **video-only**: the audio track is ignored for matching and only
  affects exact byte-level hashing.
- Photo editing, tagging, album management, or media library management.
- Duplicate detection *inside* a single video (e.g., repeated scenes).
- Cloud storage backends or network sync.
- Detecting crops, rotations beyond container orientation, or partial/trimmed-content overlap
  as "the same content" (trimmed videos and cropped images are reported as low-confidence or not
  matched — see §6.3).
- Live video playback/editing inside the app (v1 compares extracted frames; playback is a
  possible future addition).
- macOS support (not a target platform in v1; core crates stay portable, but only Linux and
  Windows are built and tested).

---

## 3. Terminology

| Term | Meaning |
|---|---|
| **Library / Source** | A folder tree the user added to be scanned. |
| **Group** | A set of files judged to have the same content. A group has a confidence tier: `exact`, `visual`, or `mixed` (contains both exact and visually-equivalent members). |
| **Exact pair** | Two files with identical byte content (same full cryptographic hash). |
| **Visual pair** | Two files judged to show the same content despite different bytes. |
| **Confidence score** | Normalized 0–100 score shown per pair (100 = byte-identical; < 100 derived from perceptual similarity). |
| **Candidate pair** | A pair cheap enough to be worth an expensive comparison. |
| **Validation** | User inspection of a pair in the frame-comparison view; user can mark a pair as "not a duplicate" (ignored in future scans). |
| **File identity** | OS-level identity of a file, used for hard-link and change detection: on Windows volume serial + file index; on Linux `st_dev` + `st_ino`. |

---

## 4. User Workflows

1. **Add & scan** — User adds one or more folders (or drags them onto the window), picks a
   detection mode (`Exact only`, `Balanced` (default), `Loose`), and starts the scan. Progress,
   throughput, ETA, and errors are shown live; scanning can be paused, cancelled, and resumed
   later. Visual video analysis needs a system-installed FFmpeg; the app checks for it up front
   and shows guided setup if it is missing (video exact-duplicate detection still works without
   it — FR-9).
2. **Review results** — Results stream in as groups: thumbnail strip, number of files, total and
   reclaimable size, confidence badge. Groups are sortable (reclaimable space, file count, kind,
   confidence) and filterable (images / videos, exact / visual, path, min size, etc.).
3. **Validate** — Selecting a group shows its members in a table (path, size, dimensions,
   duration, codec, resolution, hash prefix, match status). "Compare" opens the comparison view:
   - **Images:** side-by-side with synchronized zoom/pan, overlay/blend slider, difference
     heat-map, metrics (dimensions, aspect ratio, pHash Hamming distance, SSIM).
   - **Videos:** two aligned frame viewers with a timeline slider, jump buttons to
     most-similar / least-similar sampled frames, per-sample similarity chart, metadata diff
     (duration, resolution, fps, codec, container), and a similarity verdict.
4. **Decide & delete** — For each member the user can mark **Keep** or **Delete**. Deletion always
   requires confirmation showing what will be removed and how much space is reclaimed; default is
   *Move to Trash* (Windows Recycle Bin). After deletion the group updates or disappears and the
   reclaimed-space total is updated.
5. **Rescan** — Re-scanning a source skips unchanged files (same size, mtime, and file identity),
   hashes only new/changed files, and re-evaluates only affected candidate groups.

---

## 5. Functional Requirements

### FR-1 Library scanning & catalog

- **FR-1.1** Add/remove source folders; sources are persisted across sessions.
- **FR-1.2** Recursively discover files with supported extensions (or content sniffing where
  cheap) using a parallel directory walker.
- **FR-1.3** Do not follow symlinks by default (configurable). Detect hard links via the OS file
  identity (Windows: volume serial + file ID; Linux: device + inode) and mark them as *hardlink
  copies* (they do not reclaim space).
- **FR-1.4** Persist all file metadata and computed hashes in a local catalog (SQLite, §6.4) so
  scans are incremental and resumable after cancel, crash, or app restart.
- **FR-1.5** Skip files that are unreadable/permission-denied/corrupt without aborting the scan;
  record the error and surface it in an "Issues" list.
- **FR-1.6** Handle files being added, modified, or removed between scans (change detection via
  size, mtime, and file identity; a "thorough rescan" option ignores mtime and re-hashes
  everything).
- **FR-1.7** Exclude user-configurable glob patterns (e.g. `**/.thumbnails/**`, `**/node_modules/**`,
  `$RECYCLE.BIN`, `System Volume Information`), with sensible defaults for OS-generated
  thumbnail/cache folders.
- **FR-1.8** Progress reporting: current stage, files and bytes processed, throughput, elapsed
  time, ETA; emitted at a UI-friendly rate (throttled, e.g. ≤ 10 updates/s) rather than per file.

### FR-2 Exact duplicate detection

- **FR-2.1** Group by exact file size (64-bit); only files sharing a size with ≥ 1 other file
  proceed.
- **FR-2.2** Compute a **quick signature** (BLAKE3 over size + first 64 KiB + middle 64 KiB +
  last 64 KiB, reading only those ranges); only quick-signature collisions proceed.
- **FR-2.3** Compute the **full hash** (streaming BLAKE3-256 over the whole file); files with equal
  full hashes form exact groups (confidence 100).
- **FR-2.4** Zero-byte files may be grouped as exact duplicates; the UI provides a filter to hide
  them (hidden by default in the reclaimable-space totals).
- **FR-2.5** The full hash is computed only for files that are still candidates after 2.1–2.2,
  and each file is read at most once for hashing.
- **FR-2.6** Exact detection applies to **all** files, including videos, and works without FFmpeg
  installed.

### FR-3 Visual duplicate detection (images)

Supported formats (v1): JPEG, PNG, WebP, static GIF, BMP, and TIFF decoded natively in Rust;
AVIF and HEIC/HEIF decoded via the system FFmpeg fallback (FR-9). **Static single-frame GIFs are
treated as images; animated GIFs (multiple frames) are classified and matched as videos** (FR-4).

- **FR-3.1** For every supported image, normalize orientation (EXIF), composite transparency onto
  a neutral background, and compute a **perceptual signature**: 64-bit DCT pHash on a 32×32
  grayscale image, plus normalized dimensions/aspect ratio.
- **FR-3.2** Candidate pairs: aspect ratio within 2% (after orientation) and pHash Hamming distance
  ≤ threshold for the selected mode (Balanced: ≤ 6, Loose: ≤ 12, configurable).
- **FR-3.3** Candidate pairs are verified with a **pixel-level similarity score** (SSIM / normalized
  RMSE on both images normalized to a common 256 px long edge). Pairs passing verification are
  edges in the visual similarity graph.
- **FR-3.4** Images with very different dimensions may still match if they pass 3.2–3.3 (resized
  copies). Images whose aspect ratio differs are not matched (crop detection is out of scope for
  v1).

### FR-4 Visual duplicate detection (videos)

Supported containers/codecs (v1, via a system-installed FFmpeg, never bundled — see FR-9):
MP4, MKV, MOV, WebM, AVI, M4V, MPEG-TS/PS, WMV, and **animated GIFs** (multi-frame GIFs).

**Video-only matching:** visual video comparison uses the video stream only. The audio track is
ignored for visual matching and does not need to be decoded; it only affects exact byte-level
hashing (two files with different audio are still visual duplicates if the sampled video frames
match).

- **FR-4.1** Probe each video with FFprobe: container, duration, resolution, rotation, fps,
  codecs, bitrate.
- **FR-4.2** Compute a **frame signature**: extract `K` frames (default 16, range 8–32) at evenly
  spaced relative positions across 5%–95% of the duration, with rotation applied and normalized
  to a small grayscale image; compute a 64-bit pHash per sampled frame. Store `(index, timestamp,
  phash)` in the catalog.
- **FR-4.3** Candidate pairs require duration within ±2% or ±1 s (whichever is larger) and
  matching aspect ratio within 2%.
- **FR-4.4** Sequence similarity between candidates: fraction of aligned samples whose pHash
  Hamming distance ≤ threshold (Balanced: ≤ 8, Loose: ≤ 14), plus median distance. Optionally
  evaluate small temporal shifts (± 2 sample positions) and use the best alignment.
- **FR-4.5** A pair matches if the aligned match fraction ≥ 0.85 (Balanced) / ≥ 0.70 (Loose) and
  the median distance ≤ threshold. Remuxes and re-encodes of the same video match with high
  scores; trimmed or re-ordered videos do not (reported as not matched).
- **FR-4.6** Frame extraction runs out-of-process (FFmpeg) or in a bounded worker pool and is
  cancellable; extraction cost is bounded by K samples per video, not by full-length decode where
  avoidable.
- **FR-4.7** Video visual matching requires a configured FFmpeg (§FR-9). Without it, videos are
  still cataloged and participate in exact matching; their visual stage is skipped and queued for
  when FFmpeg becomes available.

### FR-5 Grouping & results

- **FR-5.1** Build a graph over files: exact edges (full-hash equality) and visual edges
  (verified pairs). Connected components become groups.
- **FR-5.2** **Cohesion check:** if any pair inside a component is below the match threshold
  (transitive chaining, e.g. A≈B and B≈C but A≉C), split the component by leader clustering
  (highest-degree/most-connected member is the representative) and mark the resulting groups with
  their lowest pair score so no group is presented with false certainty.
- **FR-5.3** Each group exposes: kind (image/video), tier (exact/visual/mixed), member list,
  pair confidence scores, total size, reclaimable size (`total − size of largest/suggested keep`),
  and a suggested keep (highest resolution, then highest bitrate/size, preferring non-transcoded
  files). The suggestion is advisory only.
- **FR-5.4** Candidate search must not be O(n²) over the whole library. Images use multi-index
  hashing (band-splitting of the 64-bit pHash with pigeonhole guarantees for the active
  threshold); videos are bucketed by quantized duration and aspect ratio before sequence
  comparison.
- **FR-5.5** Results are streamed to the UI as soon as groups are complete; scans remain
  incremental (partial results while hashing continues).
- **FR-5.6** Users can mark a pair or file as "not a duplicate" (ignored); ignored pairs are
  persisted and excluded from future grouping.

### FR-6 Frame comparison & validation

- **FR-6.1** Selecting any pair in a group opens the comparison view; image pairs and video pairs
  use dedicated views.
- **FR-6.2** Image view: side-by-side rendering with synchronized zoom/pan and fit-to-window;
  overlay mode with opacity slider; difference heat-map; metrics panel (dimensions, file size,
  aspect ratio, pHash distance, SSIM/pixel score, confidence score). Static GIFs show their frame;
  animated GIFs open in the video comparison view.
- **FR-6.3** Video view: two frame viewers showing frames at the same relative timeline position
  (and independent scrubbing), jump-to-sample controls marking most/least similar samples,
  per-sample similarity chart, and metadata comparison. Frames are extracted on demand and cached
  in memory/disk for smooth scrubbing. Only video frames are compared; audio is not used.
- **FR-6.4** Validation runs asynchronously; the UI shows a spinner/placeholder and never blocks.
  If a file is unreadable or changed since the scan, show a clear error and offer "rescan file".
- **FR-6.5** The comparison view must be usable full-width/maximized and with keyboard
  navigation (next/previous pair, close).

### FR-7 Deletion

- **FR-7.1** Deletion is always an explicit action on a specific file selected by the user (per
  file in the group table or from the comparison view), followed by a confirmation dialog that
  shows: file name/path, thumbnail, size, remaining copies in the group, and space to reclaim.
- **FR-7.2** Default deletion method is **Move to Trash** (Windows Recycle Bin on the target
  platform; FreeDesktop Trash on Linux dev builds). On Windows this is a **forced recycle**:
  items the Recycle Bin cannot accept (too large for the bin, removable/network drive, recycling
  disabled) fail with an explicit error instead of being permanently deleted silently (§6.8).
  Permanent delete is an explicit secondary choice requiring an additional confirmation
  ("This cannot be undone").
- **FR-7.3** Invariant: a group operation may never remove the last remaining copy of content.
  If only one file remains, delete is disabled in the group context with an explanation. (Files
  can still be removed outside a group context only via a separate, clearly labelled permanent
  action.)
- **FR-7.4** After deletion, the catalog and group are updated immediately: the group is
  dissolved if it drops below two members; reclaimed-space totals adjust; a toast/log entry
  records what was removed, how, and when. If moved to trash, a hint explains how to restore it
  (on Windows: File Explorer → Recycle Bin).
- **FR-7.5** Deletion runs off the UI thread; filesystem errors (file locked by another process,
  read-only file/volume, missing file) are reported per file and never silently swallowed. If
  trashing fails, the file is left untouched, the error is shown, and permanent delete is offered
  only through the explicit secondary confirmation of FR-7.2.
- **FR-7.6** Deletion log persisted in the catalog (path, size, timestamp, method, outcome).

### FR-8 Settings & controls

- **FR-8.1** Detection mode presets (`Exact only`, `Balanced`, `Loose`) plus advanced overrides
  for thresholds and sample counts.
- **FR-8.2** Resource controls: worker thread count (default: physical cores), IO concurrency
  (default `auto`: inferred per volume, reduced for rotational disks), low-priority/background
  mode, pause/resume.
- **FR-8.3** UI theme (light/dark/system), thumbnail quality, cache location and "clear cache".
- **FR-8.4** Settings stored as a human-readable config file (TOML) in the OS config directory
  (`%APPDATA%\MediaCompare\config.toml` on Windows).

### FR-9 FFmpeg setup (external dependency, never bundled)

- **FR-9.1** FFmpeg and FFprobe are **not bundled or redistributed** with MediaCompare and are
  never downloaded automatically. Video visual analysis (probing, frame extraction) requires a
  user-provided FFmpeg installation.
- **FR-9.2** Discovery order: (1) explicit FFmpeg folder/path configured in Settings; (2)
  `ffmpeg.exe` and `ffprobe.exe` in the same folder as the MediaCompare executable (portable
  install); (3) `PATH`; (4) common Windows install locations (e.g. WinGet links directory,
  Chocolatey/Scoop shims, `%ProgramFiles%` subfolders, a folder remembered from earlier setup).
  Both executables must be found in the same step/location.
- **FR-9.3** Validate the pair by running `ffmpeg -version` and `ffprobe -version` (both must be
  runnable; parse and show the version). The Settings screen shows the active paths, detected
  version, a "Test" button, and a "Browse…" picker.
- **FR-9.4** First-run check: if FFmpeg is missing, show a non-blocking setup panel with plain
  Windows instructions (e.g. install via `winget install Gyan.FFmpeg` or any FFmpeg build, or
  download from ffmpeg.org and point MediaCompare at the folder containing `ffmpeg.exe` and
  `ffprobe.exe`). The app itself never accesses the network.
- **FR-9.5** Without FFmpeg: image matching and exact (byte-level) duplicate detection for all
  files — including videos — keep working. Video visual matching is disabled and the UI states
  why ("Install FFmpeg to enable visual video matching"); affected video files are queued
  automatically once a valid FFmpeg is configured.
- **FR-9.6** FFmpeg is invoked with fixed argument arrays (never through a shell, no shell
  interpolation), bounded concurrency, per-call timeouts, and kill-on-cancel. A missing, slow, or
  crashing FFmpeg marks the affected videos as errored; it never crashes the app.

---

## 6. Technical Design

### 6.1 Language, stack, and workspace layout

- **Rust**, latest stable toolchain, 2024 edition; `unsafe` only where justified and documented
  (denied by default at crate level via `#![forbid(unsafe_code)]` unless a specific module opts
  out).
- **Async runtime:** Tokio for orchestration, cancellation, and channels; **Rayon** (or
  dedicated worker pools) for CPU-bound hashing and decoding. Blocking file I/O never runs on the
  UI thread or the async reactor.
- **Cargo workspace** with a strict core/UI separation (the core must compile and be fully
  testable without any GUI dependency):

  | Crate | Responsibility |
  |---|---|
  | `mc-core` | Domain types, IDs, config, error types, progress/event model, deterministic ordering. |
  | `mc-catalog` | SQLite persistence, schema migrations, batched writes, queries. |
  | `mc-scan` | Directory walking, file identity/change detection, hashing pipeline (quick/full BLAKE3). |
  | `mc-media` | FFmpeg discovery/validation, media probing, image decode/normalize, video frame extraction, thumbnails, pHash, SSIM. |
  | `mc-match` | Candidate indexing (multi-index hashing, buckets), pair verification, grouping, scoring. |
  | `mc-engine` | Pipeline orchestration, stage scheduling, cancellation, events, rescan logic, deletion ops. |
  | `mc-gui` | `iced` desktop application (views, widgets, subscriptions, background task bridge). |
  | `mc-cli` | Optional headless driver for scans/exports and benchmarking. |

- **Key crates (initial selection):** `tokio`, `rayon`, `blake3`, `rusqlite` (bundled SQLite, WAL),
  `image` + `fast_image_resize`, direct FFmpeg/FFprobe process management via `tokio::process`
  (no bundled or auto-downloaded binaries), `windows` (Win32 APIs for file identity, Recycle Bin
  `IFileOperation`, storage seek-penalty query, background priority — Windows builds only),
  `trash` (Linux dev/test builds), `directories`, `serde`/`toml`, `thiserror`, `tracing`,
  `crossbeam-channel`, `iced` (wgpu backend), `rfd` for native dialogs. Versions are pinned in
  `Cargo.lock`; additions require justification (binary size, maintenance, license).

### 6.2 Processing pipeline

Stages run concurrently with **bounded queues** (backpressure) so memory stays flat:

```
Walk/Stat ──► Catalog ──► [size groups] ──► Quick hash ──► [quick groups] ──► Full hash ──► Exact groups
                  │
                  └──► Media probe ──► Image pHash ─┐
                                       Video frames ─┴─► Perceptual index ──► Candidate pairs ──► Verification ──► Visual edges ──► Grouping ──► UI
```

- Exact-duplicate stages are scheduled first (cheap, high value) and stream exact groups to the
  UI while perceptual analysis continues.
- The visual pass applies to **all** supported images and videos regardless of file size, because
  re-encoded copies differ in size and would never reach the exact stages.
- Each stage is idempotent and writes its result keyed by file identity
  `(path, size, mtime_ns, file identity)`; interrupted scans resume at the first missing
  computation.
- If FFmpeg is unavailable, the video visual stages are skipped: videos stay in the catalog and
  still take part in exact matching, and their visual work is queued once FFmpeg is configured
  (FR-9.5).
- Per-file errors move the file to an `error` state with a reason and do not stop the pipeline.

### 6.3 Matching algorithms (details)

**Exact (images and videos, identical rules):**
`quick_hash = BLAKE3(size_le_bytes || first 64 KiB || middle 64 KiB || last 64 KiB)`;
`full_hash = BLAKE3-256(entire file)`. Equal full hashes ⇒ identical content (256-bit collision
resistance is treated as sufficient; optional "paranoid verify" byte-compare can be enabled for
deletion confirmation at the cost of extra reads).

**Images:**
- Normalize: EXIF orientation → sRGB → flatten alpha onto mid-gray → downscale to 32×32 gray via
  a high-quality filter → 2-D DCT → take top-left 8×8 AC coefficients (excluding DC) → 64-bit
  pHash by comparison with the median.
- Guard: aspect ratio within 2% after orientation; optional mean-luminance/color-histogram
  distance to reduce false positives between same-layout different-color images.
- Verify: resize both to 256 px long edge (same aspect), compute SSIM and normalized RMSE;
  Balanced pass thresholds (initial: SSIM ≥ 0.90, configurable with the mode).

**Videos (video stream only — audio is ignored, includes animated GIFs: all frames analyzed):**
- Timestamps `t_i = 0.05·D + (0.90·D)·(i + 0.5)/K` for `i = 0..K`, `K = 16` default.
- Each frame: apply rotation, letterbox/stretch to square, convert to gray, 32×32 pHash.
- Sequence score: for the active alignment (0 or best of ±2 sample shifts) compute
  `match_fraction = count(d_i ≤ T_frame) / K`, `median_d = median(d_i)`.
- Classification (Balanced): duration tolerance ±2% or ±1 s, aspect ratio ±2%,
  `match_fraction ≥ 0.85`, `median_d ≤ 8`. Loose: ±5% or ±2 s, `match_fraction ≥ 0.70`,
  `median_d ≤ 14`.
- Known behavior: remux and re-encode match with near-zero distances; fps/resolution changes
  still match; trimmed/re-ordered/picture-in-picture variants do not and are surfaced only if
  thresholds are deliberately loosened. Files with identical video frames but different audio
  tracks match as visual duplicates.
- Frame extraction: FFmpeg with accurate seek per sample in worker processes (`-ss <t> -i <file>
  -frames:v 1 -vf ... -f rawvideo pipe:1`, no audio output) with hard timeouts and kill-on-cancel;
  K is small and fixed so cost is bounded. Keyframe-only fast mode is available via settings for
  slow volumes.

**Grouping & confidence:** see FR-5.1–5.3. Pair confidence = 100 for exact pairs; for visual
pairs a monotone mapping of verification score (and median pHash distance for videos) into
0–99, always < 100. Group confidence = minimum pair confidence inside the group.

### 6.4 Catalog (SQLite) and filesystem layout

Stored in the user's local app-data directory. Windows is the end-user platform:

```
%LOCALAPPDATA%\MediaCompare\         catalog.db, thumbs\, frames\   (data + cache; local, not roamed)
%APPDATA%\MediaCompare\config.toml   settings
```

Linux dev-machine equivalents: `~/.local/share/mediacompare/` and
`~/.config/mediacompare/config.toml`.

```
catalog.db          SQLite (WAL, foreign_keys, synchronous=NORMAL), schema versioned by migrations
thumbs/             cached thumbnails (content-addressed, e.g. <file_id>-<mtime>.webp)
frames/             optional cached sampled frames for the video comparator
```

Indicative schema (migrations own the final details):

```sql
files(id INTEGER PK, source_id, path TEXT, path_key TEXT, size INTEGER, mtime_ns INTEGER,
      vol_id BLOB, file_id BLOB,
      kind TEXT CHECK(kind IN ('image','video')), width, height, duration_ms, fps, codec, container,
      status TEXT, error TEXT, first_seen_at, last_scanned_at, UNIQUE(source_id, path_key));
hashes(file_id INTEGER PK, quick_hash BLOB, full_hash BLOB, phash INTEGER, computed_at);
media_samples(file_id INTEGER, idx INTEGER, t_ms INTEGER, phash INTEGER, PRIMARY KEY(file_id, idx));
groups(id INTEGER PK, kind TEXT, tier TEXT, confidence INTEGER, created_at);
group_members(group_id, file_id, keep INTEGER DEFAULT 0, ignored INTEGER DEFAULT 0, PRIMARY KEY(group_id, file_id));
deletions(id INTEGER PK, path TEXT, size INTEGER, method TEXT, outcome TEXT, at INTEGER);
ignored_pairs(a TEXT, b TEXT, at INTEGER, PRIMARY KEY(a, b));
sources(id INTEGER PK, root TEXT, added_at, last_scan_at);
```

- `vol_id` + `file_id` store the platform **file identity** used for hard-link and change
  detection: on Windows the volume serial number plus the file index (64-bit on NTFS, 128-bit on
  ReFS) from `GetFileInformationByHandleEx`; on Linux `st_dev` + `st_ino`. `path_key` is the
  normalized path (case-folded on Windows) carrying the uniqueness constraint.
- All writes are batched in transactions from a single writer task; reads use separate
  connections. The UI never touches SQLite directly.
- Catalog size is bounded by files × fixed-width rows; hashes are fixed 32-byte BLOBs. Millions of
  rows are expected and handled by indexes (`files(size)`, `hashes(quick_hash)`,
  `hashes(full_hash)`) and SQL-side grouping/bucketing so no stage needs to load the full library
  into memory. Candidate matching loads only the hash arrays for one bucket at a time.
- Thumbnails are generated lazily (on result display) on a background pool and cached on disk.
- Catalog corruption/loss is non-fatal: the DB can be rebuilt by rescanning; schema migrations are
  transactional and forward-only.

### 6.5 Media backend

- FFmpeg/FFprobe (system-installed, never bundled — FR-9) are used for video probing, frame
  extraction, and image formats delegated to the FFmpeg fallback (AVIF and HEIC/HEIF). The backend
  is behind a `MediaBackend` trait so it is mockable in tests and degrades cleanly when FFmpeg is
  absent.
- Discovery and validation run at startup and whenever settings change (FR-9). Without a working
  FFmpeg pair, only the video visual stages are disabled — cataloging, exact matching for all
  files, and all image matching continue to work, and pending video work resumes when FFmpeg is
  configured.
- Image decoding and video frame parsing treat files as untrusted input: all decode calls run in
  worker threads/processes with bounded output sizes, timeouts, and panic isolation (a panic or
  crash in a decoder marks the file as errored, not the app). FFmpeg is launched with argument
  arrays, never through a shell, with a per-call timeout.

### 6.6 Concurrency, performance, and resource model

- **Bounded memory:** every inter-stage queue has a fixed capacity; decoded frames are streamed
  and dropped immediately after hashing; no stage retains per-file payloads in memory. Target
  steady-state footprint ≤ 512 MiB working set (pipeline + caches, excluding OS file cache) with
  default settings, independent of library size.
- **I/O scheduling:** hashing workers read via large buffered reads (1–4 MiB) and never memory-map
  media files (avoids page-cache thrash and truncated-file faults). Concurrency defaults to
  `auto`: high on SSDs, 1–2 on rotational volumes (detected on Windows via the storage
  seek-penalty property, on Linux via `/sys/block/<dev>/queue/rotational`; overridable).
- **CPU:** full hashing uses BLAKE3's multi-threaded implementation; hashing, image decoding, and
  SSIM run in Rayon pools sized to physical cores; the UI thread does only rendering and event
  handling.
- **Background mode:** optional low-priority mode lowers CPU and I/O priority on Windows
  (`PROCESS_MODE_BACKGROUND_BEGIN` / EcoQoS and background I/O priority via the `windows` crate)
  and via `nice`/`ionice` on Linux, so a long scan does not starve interactive work.
- **Cancellation:** every long-running stage checks a cooperative cancellation token between
  chunks/frames, so cancel/pause takes effect promptly (target ≤ 2 s) without corrupting catalog
  state.
- **Throughput expectations:** full-hash throughput should be I/O-bound on NVMe/SSD (BLAKE3
  exceeds typical disk bandwidth) and CPU-utilizing on HDD arrays; metadata-only rescans of an
  unchanged 300 GB library require no content reads and are bounded by directory traversal and
  metadata-query cost. These are validated by benchmarks on Windows (§9), not assumed.

### 6.7 GUI architecture

- **Framework:** `iced` (latest stable, wgpu renderer) — pure Rust, GPU-accelerated, Elm-style
  message/update architecture, built-in support for async subscriptions and virtualized
  (`lazy`) lists for large result sets. On Windows, wgpu renders through DX12 (with Vulkan/GL
  fallback); Linux dev builds use Vulkan/GL. Chosen over `egui` (immediate-mode; fine for tools
  but weaker for a polished, accessible app UI) and `Slint`/`Tauri` (extra DSL or webview runtime,
  less "single Rust binary"). This decision can be revisited at M0 if `iced` blocks the design.
- **Structure:** MVI-style — immutable-ish view state, `Message` enum, pure `update`, and
  `Subscription`s bridging engine events and background commands through channels. The engine is
  owned by a background task; the UI sends commands (start/pause/cancel scan, request comparison
  frames, delete file) and receives throttled, typed events. No blocking I/O or hashing in
  `update`.
- **Screens:** (1) Sources/Home with drop zones and recent scans; (2) Scan progress; (3) Results
  (group list + detail panel); (4) Comparison view (image/video); (5) Issues (unreadable files,
  backend problems); (6) Settings (including FFmpeg status/setup, FR-9); (7) Deletion confirmation
  modal + activity toast/log.
- **Scale in UI:** result lists are virtualized (`lazy`); items load incrementally; thumbnails
  are fetched asynchronously with placeholders; searching/filtering is debounced and performed
  against catalog queries, not in-memory full lists.
- **Look & feel:** responsive layout with resizable panes, light/dark/system theme, consistent
  spacing/typography, keyboard shortcuts (`Ctrl+O` add folder, `Space` keep/ignore, `Delete`
  delete selection, arrows navigate pairs/groups), drag-and-drop folders, native file dialogs via
  `rfd`. Per-monitor DPI awareness (provided by `iced`/`winit`).
- **Target:** 60 fps interaction during active scanning; UI remains usable on 1M-file catalogs.

### 6.8 Deletion subsystem

- **Windows (end-user path):** "Move to Trash" uses the shell's `IFileOperation` (via the
  `windows` crate) with `FOF_ALLOWUNDO`, silent/no-confirmation flags, and
  `FOFX_RECYCLEONDELETE`, owned by the MediaCompare window. This **forces recycling**: if Windows
  cannot put the item in the Recycle Bin (file larger than the bin's capacity for that drive,
  removable or network drive, recycling disabled), the operation fails instead of silently
  deleting the file permanently. Permanent delete is a separate code path without the undo flag
  and requires the extra confirmation of FR-7.2. Windows has no programmatic "restore from
  Recycle Bin" API; the UI tells the user to restore via File Explorer → Recycle Bin.
- **Linux (dev/test):** FreeDesktop Trash via the `trash` crate.
- Runs on a blocking worker; the outcome is reported per file. A file locked by another process
  (Windows sharing violation) fails with a clear error and is never retried silently.
- Safety checks before deletion: canonicalize and confirm the path is inside a known source or
  catalog entry; refuse to act on a path whose `(size, mtime, file identity)` changed after the
  scan unless the user refreshes it; refuse if it would remove the last member of a group
  (FR-7.3); never follow symlinks/reparse points for deletion targets.
- DB updates (remove file/hashes/samples/group membership, write deletion log) occur in the same
  logical operation and are applied even if the file was already missing (logged as
  `already_gone`).

### 6.9 Windows as the end-user platform (Linux for development)

Windows 10/11 (x86_64) is the product's target OS and the platform that receives end-user
packaging and performance tuning. Linux is where development and the automated test suite run.
Core crates remain portable, but Windows behavior is the reference for file handling, deletion,
and performance:

- **File identity:** volume serial + file index (64-bit NTFS, 128-bit ReFS) via the Win32 API for
  hard-link and change detection. Linux dev builds use `(st_dev, st_ino)` behind the same
  `FileIdentity` type.
- **Paths:** long-path aware (manifest `longPathAware`; verbatim `\\?\` / `\\?\UNC\` prefixes
  used internally, normal paths shown in the UI; canonicalization via
  `GetFinalPathNameByHandleW`). Drive letters and UNC paths, case-insensitive comparisons, and
  paths longer than 260 characters must work end-to-end (scan, hash, compare, delete).
- **Reading files:** open with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` and
  `FILE_FLAG_SEQUENTIAL_SCAN`, so files open in other applications remain readable and sequential
  prefetching is enabled; never require exclusive access.
- **Enumeration:** wide-character directory APIs through the standard library/walker; verify
  per-entry metadata cost on Windows in the M1 1M-file benchmark.
- **I/O scheduling & background mode:** rotational vs. SSD detected via
  `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceSeekPenaltyProperty`); low-priority mode uses
  `PROCESS_MODE_BACKGROUND_BEGIN` / EcoQoS and low I/O priority (Linux: `nice`/`ionice`), so scans
  yield to the user's foreground work.
- **Antivirus note:** real-time scanning can throttle multi-hundred-GB reads; the docs recommend
  a Defender folder exclusion for large media roots if throughput is poor. MediaCompare itself
  never writes executables or unpacks archives, keeping heuristic triggers low.
- **Packaging:** per-user Windows NSIS-based EXE installer (`installer/mediacompare.nsi`) with
  Start-menu entry, uninstaller, and icon/version metadata. Catalog and cache in
  `%LOCALAPPDATA%\MediaCompare`, config in `%APPDATA%\MediaCompare`. FFmpeg is discovered on the
  machine, never shipped (FR-9).
- **Validation:** the 300 GB / 1M-file soak test and final performance numbers are measured on
  Windows hardware (NVMe and HDD). Windows-specific behavior (Recycle Bin, long paths, file
  identity, share modes, installer smoke test) gets a Windows test pass at each milestone;
  day-to-day development and the automated suite (unit, fixture, integration, benches) run on
  Linux.

---

## 7. Non-Functional Requirements

| ID | Requirement |
|---|---|
| NFR-1 | **Scale:** no hard limits on library size, file count, or file size (64-bit file sizes/offsets). Must be validated at ≥ 300 GB and ≥ 1M files **on Windows**, and designed so 10× that only increases time, not memory. |
| NFR-2 | **Memory:** steady-state working set ≤ 512 MiB with default settings regardless of library size; peak bounded by queue capacities and the largest single decoded frame/thumbnail. |
| NFR-3 | **Performance:** no full content read for files with unique size; each byte read at most once per hashing stage; unchanged files skipped on rescan; perceptual work bounded per file (K frames for videos, single decode for images). |
| NFR-4 | **Responsiveness:** UI ≥ 60 fps during scanning; pause/cancel acknowledged ≤ 2 s; comparison frames appear within 1–2 s for typical files after request. |
| NFR-5 | **Reliability:** crash-safe catalog (SQLite WAL + transactions); scans resumable; decoder/FFmpeg failures isolated; no silent data loss. |
| NFR-6 | **Safety:** source files are opened read-only; the only mutation is user-confirmed deletion; move-to-trash default with forced recycling on Windows; last-copy invariant; deletion log. |
| NFR-7 | **Privacy:** zero network traffic at runtime (no update checks, telemetry, crash reporting, or FFmpeg auto-download); all data stays local. |
| NFR-8 | **Target platform:** Windows 10/11 (x86_64) is the supported end-user platform and the optimization target (Windows file APIs, Recycle Bin, long paths, background priority, packaging). Linux is the development and automated-test platform; automated tests must pass on Linux. macOS is not supported in v1. |
| NFR-9 | **Maintainability:** core crates have no GUI dependency; `cargo fmt`, `clippy -D warnings`, documented public APIs; schema migrations versioned. |
| NFR-10 | **Accessibility/UX:** keyboard-operable core flows, visible focus, sufficient contrast in both themes, clear error and empty states. |

---

## 8. Edge Cases and Policies

- **Hard links:** detected via file identity `(vol_id, file_id)`; shown as "same file on disk
  (hard link)" rather than reclaimable duplicates; deleting one link does not delete the others.
- **Symlinks / reparse points:** skipped by default (not followed, not deleted).
- **Empty files:** grouped as exact duplicates, excluded from reclaimable-space totals, hidden by
  a default filter.
- **Zero-duration / tiny videos (< 2 s):** sample `min(K, max(4, floor(duration×2)))` frames;
  duration tolerance handling as per FR-4.3.
- **Corrupt or partially readable media:** recorded as `error`, excluded from matching, listed in
  Issues; thumbnail/frame requests show an error state instead of crashing.
- **Files changed or deleted during a scan:** detected by file-identity re-check before commit;
  stale results are discarded and the file is re-queued or marked missing.
- **Same file reachable via overlapping sources:** deduplicated by canonical path; a file belongs
  to one source (first added) to avoid double counting. Windows path comparisons are
  case-insensitive; drive letters and UNC paths are normalized.
- **Network/removable volumes:** allowed (UNC paths supported on Windows), with a warning for
  network locations; if a volume disappears mid-scan, affected files are marked missing and the
  scan continues or pauses cleanly. Files on volumes without a Recycle Bin cannot be trashed and
  are handled per the forced-recycle rule below.
- **Windows long paths (> 260 characters):** must work end-to-end via verbatim paths (§6.9),
  including scanning, hashing, comparison, and deletion. Non-UTF-8 names on Linux are passed
  through `OsString` and rendered safely.
- **Windows Recycle Bin cannot accept a file** (exceeds the drive's bin capacity, removable or
  network drive, recycling disabled): trashing fails with an explicit error and the file is left
  untouched; permanent deletion is offered only through the separate explicit confirmation
  (FR-7.2, §6.8). The app never silently falls back to permanent delete.
- **File locked by another process (Windows sharing violation) on delete:** error reported per
  file, file left untouched; reading such files still works because of the share modes in §6.9.
- **Filename collisions in trash, permission errors, read-only files:** handled per file and
  reported; no partial-delete ambiguity (each file's outcome is logged).
- **Large video files (multi-GB):** streamed/seeking only; never loaded whole; 64-bit offsets.
- **Missing or broken FFmpeg:** video visual stages are skipped/disabled with a clear in-app state
  and automatic retry once a valid FFmpeg is configured; exact matching and image features are
  unaffected (FR-9.5). FFmpeg processes are always killed after timeouts or cancellation.
- **User-ignored pairs:** persisted; excluded from grouping on all future scans.

---

## 9. Testing and Benchmarks

- **Unit tests:** quick/full hash values (golden vectors), pHash stability on resized/recompressed
  fixtures, SSIM scoring, multi-index candidate search (property test: recall equals brute force
  for distances up to threshold), video sequence alignment, leader clustering/cohesion split,
  catalog CRUD + migrations, deletion invariant logic, FFmpeg path discovery/validation logic
  (with fake executables).
- **Fixture corpus (generated, checked in via scripts, not large binaries):** images
  (original, JPEG q=60, resized 50%, re-encoded WebP, metadata-only change, different image with
  same layout/colors, crop, static GIF, AVIF via FFmpeg) and videos (original, remux, H.264→H.265
  re-encode, animated GIF,
  resolution change, fps change, rotation metadata, 1 s trim, unrelated video, **same video
  frames with a different audio track**, **different video with the same audio track**) with
  expected pair labels. Recall/precision targets: **Balanced mode: 100% of re-encoded/remuxed/
  resized fixtures matched, 0 false positives on unrelated fixtures**; video pairs are judged on
  video content only, and the same-audio/different-video fixture must **not** match. Loose mode
  reports the expected extra pairs.
- **Integration tests:** temp-dir scans, cancel/resume, incremental rescan (asserts zero content
  reads for unchanged files via instrumentation), unreadable files, corrupt files, "not a
  duplicate" persistence, graceful degradation with FFmpeg absent (fake/missing binaries), and
  FFmpeg present (fixture generation tools). Linux: trash round-trip in a sandboxed trash
  directory.
- **Platform split:** development and the automated suite (unit, fixture, integration, Criterion
  benches) run on **Linux**. **Windows** receives a validation pass at each milestone: file
  identity (NTFS/ReFS), long paths > 260 chars, open-file sharing modes, forced-recycle
  Recycle Bin (including an item too large for the bin failing without permanent deletion,
  restore via Explorer), and installer smoke test. The 300 GB+ / 1M-file soak test and final
  performance benchmarks run on **Windows** hardware (NVMe and HDD).
- **Benchmarks:** Criterion benches for quick/full hash throughput and image pHash/SSIM; a
  synthetic library generator (N files, target total GB, configurable duplicate ratio) driving
  the engine end-to-end; assertions/telemetry for working-set ceiling and stage throughput;
  soak test at 300 GB+ and 1M+ files on the Windows bench machine.
- **CI:** Linux: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, GUI smoke
  build, `cargo deny` for licenses/advisories. Windows job: keeps the `x86_64-pc-windows-msvc`
  build compiling and produces the installer for milestone validation.

---

## 10. Milestones

| Milestone | Scope | Exit criteria |
|---|---|---|
| **M0 — Foundations** | Workspace and crate skeleton, core types/config/events, catalog with migrations, `iced` shell window, Linux CI + Windows build job. | Builds and automated tests pass on Linux; Windows build compiles and opens the empty window (Windows validation pass); catalog round-trips. |
| **M1 — Scan & exact dedupe** | Walker (long-path and file-identity aware), change detection, quick/full BLAKE3 pipeline, exact groups, scan progress/pause/cancel/resume, basic results list. | Exact groups correct on fixtures; rescan skips unchanged files; cancel/resume works; memory bounded; 1M-file enumeration benchmark on Windows recorded. |
| **M2 — Images, visual matching & comparator** | Image pHash + normalization + SSIM verification (including static GIF handling and AVIF/HEIC FFmpeg fallback), multi-index candidate search, grouping/cohesion, image comparison view (side-by-side, overlay, diff, metrics), thumbnails. | Fixture precision/recall targets met for images; comparator works and stays responsive. |
| **M3 — Video matching & frame comparator** | System FFmpeg discovery/validation + setup UI (FR-9), probing, frame sampling & signatures, video-only sequence matching, video comparison view with timeline and sample chart. | Fixture targets met for videos (audio ignored, video-only); app behaves correctly with FFmpeg absent (graceful degradation) and present; frame extraction cancellable/bounded; comparator works. |
| **M4 — Deletion & safety** | Windows Recycle Bin via forced-recycle `IFileOperation`, Linux trash for dev builds, confirmation modal, keep/delete state, last-copy invariant, group updates, reclaimed-space totals, deletion log/restore hint, ignored pairs. | All FR-7 behaviors verified, including error paths (locked file, file too large for Recycle Bin, missing file); Windows validation pass covers Recycle Bin behavior. |
| **M5 — Windows hardening & release** | Benchmarks, Windows 300 GB / 1M-file soak test (NVMe + HDD), Windows IO/background-mode tuning, settings UI, themes, keyboard shortcuts, Windows installer, docs. | NFR targets met on Windows; installer produced; Linux dev/test suite green; user guide written. |

---

## 11. Future Considerations (post-v1)

- Audio fingerprinting / audio-track matching for videos (v1 is deliberately video-only).
- Crop/rotation-invariant matching and partial/trimmed video overlap detection.
- Live video playback and synchronized side-by-side playback.
- Batch "keep best, trash the rest" with per-group review preview.
- Exportable reports (CSV/JSON) and CLI automation recipes.
- Network/remote sources and multi-user catalogs.
- macOS support.

---

## 12. Decisions and Open Questions

**Decided:**
- **Video matching is video-only in v1.** The audio track is ignored for visual video matching
  (FR-4) and does not need to be decoded; audio fingerprinting is post-v1.
- **FFmpeg is never bundled or auto-downloaded.** Users provide a system FFmpeg/FFprobe; the app
  discovers, validates, and guides setup (FR-9). Exact-byte dedupe for all files and all image
  features work without it.
- **Animated GIFs are videos; static GIFs are images.** Multi-frame GIFs are classified and
  analyzed as videos (all sampled frames via FFmpeg). Single-frame GIFs are classified, matched,
  and thumbnailed as images (FR-3, FR-4).
- **AVIF and HEIC/HEIF decode via FFmpeg fallback.** Native Rust `image` decoding handles JPEG,
  PNG, WebP, static GIF, BMP, and TIFF; AVIF and HEIC/HEIF use the system FFmpeg backend when
  available.
- **Windows installer:** per-user NSIS EXE installer (`installer/mediacompare.nsi`).
- **Platforms:** Windows 10/11 (x86_64) is the end-user target and optimization focus (§6.9).
  Development and automated testing run on Linux; Windows-specific validation and the
  300 GB+ / 1M-file soak test run on Windows. macOS is out of scope for v1.
- **GUI framework:** `iced` — revisit only if it blocks M0–M2 goals.
- **Exact matching:** BLAKE3 with size + quick-hash funnel; no byte-by-byte verification by
  default.
- **Default mode:** `Balanced`. **Default deletion:** move to trash — Windows Recycle Bin via
  forced-recycle `IFileOperation` (never a silent permanent delete), FreeDesktop Trash on Linux
  dev builds.

**Open:** none at this time.
