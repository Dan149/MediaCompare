use std::fs::File;
use std::path::{Path, PathBuf};

use mc_core::{FileIdentity, IoConcurrency, Result};

#[cfg(unix)]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use linux as imp;
#[cfg(windows)]
use windows as imp;

/// Obtain the OS file identity (`(st_dev, st_ino)` on Unix; volume serial + file index on Windows).
pub fn file_identity(path: &Path) -> Result<FileIdentity> {
    imp::file_identity(path)
}

/// Open a file read-only with sequential-scan and non-exclusive sharing hints.
pub fn open_read_sequential(path: &Path) -> Result<File> {
    imp::open_read_sequential(path)
}

/// Canonicalize a path for catalog deduplication (handles Windows verbatim / long paths).
pub fn canonicalize_for_catalog(path: &Path) -> Result<PathBuf> {
    imp::canonicalize_for_catalog(path)
}

/// Detect whether the volume backing `path` is rotational (HDD).
pub fn is_rotational_volume(path: &Path) -> Option<bool> {
    imp::is_rotational_volume(path)
}

/// Toggle process background/low-priority mode for CPU and I/O scheduling.
pub fn set_background_priority(enabled: bool) {
    imp::set_background_priority(enabled);
}

/// Return the recommended I/O worker count for a volume based on configuration and rotational hint.
pub fn recommended_io_concurrency(path: &Path, setting: IoConcurrency) -> usize {
    match setting {
        IoConcurrency::Fixed(n) => n.max(1),
        IoConcurrency::Auto => {
            if is_rotational_volume(path).unwrap_or(false) {
                2
            } else {
                let cores = std::thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(4);
                cores.clamp(2, 8)
            }
        }
    }
}

/// Return the current process's peak resident set size (RSS) in bytes when supported.
pub fn current_rss_bytes() -> Option<u64> {
    imp::current_rss_bytes()
}
