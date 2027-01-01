use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use mc_core::{McError, Result};
use tokio_util::sync::CancellationToken;

use crate::platform::open_read_sequential;

/// 64 KiB sample window used by the quick signature.
pub const QUICK_HASH_CHUNK_SIZE: u64 = 64 * 1024;
/// 2 MiB streaming buffer size for full BLAKE3 hashing.
pub const FULL_HASH_BUF_SIZE: usize = 2 * 1024 * 1024;

/// Tracks total content bytes read from disk across scan stages.
#[derive(Debug, Default, Clone)]
pub struct IoStats {
    bytes_read: Arc<AtomicU64>,
}

impl IoStats {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_bytes(&self, n: u64) {
        self.bytes_read.fetch_add(n, Ordering::Relaxed);
    }

    pub fn total_bytes_read(&self) -> u64 {
        self.bytes_read.load(Ordering::Relaxed)
    }

    pub fn reset(&self) {
        self.bytes_read.store(0, Ordering::Relaxed);
    }
}

/// Compute quick signature: `BLAKE3(size_le_bytes || first 64 KiB || middle 64 KiB || last 64 KiB)`.
/// Reads only those ranges and never scans the full file.
pub fn compute_quick_hash(path: &Path, size: u64, stats: &IoStats) -> Result<[u8; 32]> {
    let mut file = open_read_sequential(path)?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());

    if size == 0 {
        return Ok(*hasher.finalize().as_bytes());
    }

    let mut buf = vec![0u8; QUICK_HASH_CHUNK_SIZE as usize];
    if size <= QUICK_HASH_CHUNK_SIZE {
        let read = read_up_to(&mut file, &mut buf[..size as usize])?;
        stats.add_bytes(read as u64);
        hasher.update(&buf[..read]);
        return Ok(*hasher.finalize().as_bytes());
    }

    // First 64 KiB
    let r1 = read_up_to(&mut file, &mut buf)?;
    stats.add_bytes(r1 as u64);
    hasher.update(&buf[..r1]);

    // Middle 64 KiB
    let mid_off = (size / 2).saturating_sub(QUICK_HASH_CHUNK_SIZE / 2);
    file.seek(SeekFrom::Start(mid_off))?;
    let r2 = read_up_to(&mut file, &mut buf)?;
    stats.add_bytes(r2 as u64);
    hasher.update(&buf[..r2]);

    // Last 64 KiB
    let end_off = size.saturating_sub(QUICK_HASH_CHUNK_SIZE);
    file.seek(SeekFrom::Start(end_off))?;
    let r3 = read_up_to(&mut file, &mut buf)?;
    stats.add_bytes(r3 as u64);
    hasher.update(&buf[..r3]);

    Ok(*hasher.finalize().as_bytes())
}

/// Compute full streaming BLAKE3-256 hash using large buffered reads (no mmap).
/// Respects cooperative pause and cancellation between chunks.
pub fn compute_full_hash(
    path: &Path,
    stats: &IoStats,
    cancel: &CancellationToken,
    paused: &AtomicBool,
    mut on_bytes: impl FnMut(u64),
) -> Result<[u8; 32]> {
    let mut file = open_read_sequential(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; FULL_HASH_BUF_SIZE];

    loop {
        if cancel.is_cancelled() {
            return Err(McError::Cancelled);
        }
        while paused.load(Ordering::Relaxed) {
            if cancel.is_cancelled() {
                return Err(McError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        let n64 = n as u64;
        stats.add_bytes(n64);
        on_bytes(n64);
    }

    Ok(*hasher.finalize().as_bytes())
}

/// Byte-for-byte comparison for optional `paranoid_verify` deletion safety checks.
pub fn verify_bytes_equal(
    path_a: &Path,
    path_b: &Path,
    cancel: &CancellationToken,
) -> Result<bool> {
    let mut fa = open_read_sequential(path_a)?;
    let mut fb = open_read_sequential(path_b)?;
    let len_a = fa.metadata()?.len();
    let len_b = fb.metadata()?.len();
    if len_a != len_b {
        return Ok(false);
    }
    let mut ba = vec![0u8; FULL_HASH_BUF_SIZE];
    let mut bb = vec![0u8; FULL_HASH_BUF_SIZE];
    loop {
        if cancel.is_cancelled() {
            return Err(McError::Cancelled);
        }
        let na = read_up_to(&mut fa, &mut ba)?;
        let nb = read_up_to(&mut fb, &mut bb)?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

fn read_up_to(file: &mut impl Read, buf: &mut [u8]) -> Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match file.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[test]
    fn quick_hash_reads_bounded_bytes_on_large_file() {
        let dir = TempDir::new().unwrap();
        let p = dir.path().join("big.bin");
        let size = 5 * 1024 * 1024u64;
        let mut f = std::fs::File::create(&p).unwrap();
        f.write_all(&vec![0xABu8; size as usize]).unwrap();

        let stats = IoStats::new();
        let q1 = compute_quick_hash(&p, size, &stats).unwrap();
        assert!(stats.total_bytes_read() <= 3 * QUICK_HASH_CHUNK_SIZE);
        assert_eq!(stats.total_bytes_read(), 3 * QUICK_HASH_CHUNK_SIZE);

        // Verify deterministic golden vector calculation.
        let mut hasher = blake3::Hasher::new();
        hasher.update(&size.to_le_bytes());
        hasher.update(&vec![0xABu8; (3 * QUICK_HASH_CHUNK_SIZE) as usize]);
        assert_eq!(q1, *hasher.finalize().as_bytes());
    }

    #[test]
    fn full_hash_matches_blake3_golden() {
        let dir = TempDir::new().unwrap();
        let p = dir.path().join("hello.bin");
        let data = b"MediaCompare deterministic hashing vector";
        std::fs::write(&p, data).unwrap();
        let stats = IoStats::new();
        let cancel = CancellationToken::new();
        let paused = AtomicBool::new(false);
        let h = compute_full_hash(&p, &stats, &cancel, &paused, |_| {}).unwrap();
        assert_eq!(h, *blake3::hash(data).as_bytes());
        assert_eq!(stats.total_bytes_read(), data.len() as u64);
    }

    #[test]
    fn hardlink_shares_identity() {
        let dir = TempDir::new().unwrap();
        let a = dir.path().join("a.jpg");
        let b = dir.path().join("b.jpg");
        std::fs::write(&a, b"data").unwrap();
        std::fs::hard_link(&a, &b).unwrap();
        let ida = crate::platform::file_identity(&a).unwrap();
        let idb = crate::platform::file_identity(&b).unwrap();
        assert_eq!(ida, idb);
        assert!(!ida.is_empty());
    }
}
