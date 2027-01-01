# MediaCompare User Guide

## Windows Installation

1. Run `MediaCompare-Setup-0.1.0.exe` (per-user installer; installs to
   `%LOCALAPPDATA%\Programs\MediaCompare`, no administrator privileges required).
2. Data and cache are stored in `%LOCALAPPDATA%\MediaCompare\` (`catalog.db`, `thumbs\`,
   `frames\`). Settings are stored in `%APPDATA%\MediaCompare\config.toml`.

## FFmpeg Setup (Optional — Required for Visual Video Matching & AVIF/HEIC)

MediaCompare never bundles or auto-downloads FFmpeg. Without FFmpeg:
- Exact byte-level deduplication works for **all** files (including videos).
- Visual matching works for JPEG, PNG, WebP, static GIF, BMP, and TIFF.

To enable visual video matching, animated GIF matching, and AVIF/HEIC image decoding on Windows:

```powershell
winget install Gyan.FFmpeg
```

Alternatively, download an FFmpeg build containing both `ffmpeg.exe` and `ffprobe.exe` and select
that folder in **Settings → FFmpeg → Browse…**, then click **Test**. Discovery order is:
1. Custom folder in Settings
2. Same folder as `mediacompare.exe`
3. `PATH`
4. Common Windows locations (WinGet, Chocolatey, Scoop, `%ProgramFiles%`)

## Keyboard Shortcuts

- `Ctrl+O`: Add source folder
- `Escape`: Close deletion modal or comparison view
- `Left` / `Right`: Navigate to previous / next pair inside the comparison view

## Deletion Safety & Restoring Files

- Deletion always requires confirmation and defaults to **Move to Trash**.
- On Windows, MediaCompare uses forced recycling (`FOFX_RECYCLEONDELETE`): if a file cannot be
  placed in the Recycle Bin (exceeds bin capacity, removable/network drive, recycling disabled, or
  file locked by another app), the operation **fails safely** and leaves the file untouched.
- To restore trashed files on Windows: open **File Explorer → Recycle Bin**.
- Permanent deletion requires clicking **Permanent delete…** and confirming a second prompt.
- MediaCompare prevents removing the last remaining copy in a duplicate group.

## Performance Tips for 300 GB+ / 1M+ File Libraries

- Enable **Low-priority background mode** while working in other apps.
- If Windows Defender real-time scanning throttles multi-hundred-GB reads, consider adding an
  exclusion for your media archive root folder.
- Use `mediacompare-cli benchmark <dir>` to measure stage throughput and incremental rescan
  zero-byte read behavior.
