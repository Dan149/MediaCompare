use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use mc_core::{FileIdentity, Result};

pub fn file_identity(path: &Path) -> Result<FileIdentity> {
    let meta = fs::symlink_metadata(path)?;
    Ok(FileIdentity {
        vol_id: meta.dev().to_le_bytes().to_vec(),
        file_id: meta.ino().to_le_bytes().to_vec(),
    })
}

pub fn open_read_sequential(path: &Path) -> Result<File> {
    Ok(File::open(path)?)
}

pub fn canonicalize_for_catalog(path: &Path) -> Result<PathBuf> {
    Ok(fs::canonicalize(path)?)
}

pub fn is_rotational_volume(path: &Path) -> Option<bool> {
    let meta = fs::metadata(path).ok()?;
    let dev = meta.dev();
    let major = libc::major(dev);
    let minor = libc::minor(dev);
    let sys_path = format!("/sys/dev/block/{major}:{minor}/queue/rotational");
    if let Ok(content) = fs::read_to_string(&sys_path) {
        return parse_rotational(&content);
    }
    // Partitions often inherit queue/rotational from their parent block device.
    let link = fs::read_link(format!("/sys/dev/block/{major}:{minor}")).ok()?;
    let parent = link.parent()?.join("queue/rotational");
    let full = if parent.is_absolute() {
        parent
    } else {
        Path::new("/sys/dev/block").join(parent)
    };
    fs::read_to_string(full)
        .ok()
        .and_then(|c| parse_rotational(&c))
}

fn parse_rotational(s: &str) -> Option<bool> {
    match s.trim() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

#[allow(unsafe_code)]
pub fn set_background_priority(enabled: bool) {
    // SAFETY: setpriority on PRIO_PROCESS with who=0 sets the current process's niceness.
    unsafe {
        let prio = if enabled { 15 } else { 0 };
        let _ = libc::setpriority(libc::PRIO_PROCESS, 0, prio);
    }
}

pub fn current_rss_bytes() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}
