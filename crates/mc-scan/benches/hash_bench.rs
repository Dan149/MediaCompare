use std::io::Write;
use std::sync::atomic::AtomicBool;

use criterion::{Criterion, black_box, criterion_group, criterion_main};
use mc_scan::{IoStats, compute_full_hash, compute_quick_hash};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

fn bench_hashing(c: &mut Criterion) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("sample.bin");
    let size = 16 * 1024 * 1024u64;
    let mut f = std::fs::File::create(&path).unwrap();
    let chunk = vec![0x5Au8; 1024 * 1024];
    for _ in 0..16 {
        f.write_all(&chunk).unwrap();
    }
    f.flush().unwrap();

    c.bench_function("quick_hash_16mb", |b| {
        let stats = IoStats::new();
        b.iter(|| {
            black_box(compute_quick_hash(&path, size, &stats).unwrap());
        });
    });

    c.bench_function("full_hash_16mb", |b| {
        let stats = IoStats::new();
        let cancel = CancellationToken::new();
        let paused = AtomicBool::new(false);
        b.iter(|| {
            black_box(compute_full_hash(&path, &stats, &cancel, &paused, |_| {}).unwrap());
        });
    });
}

criterion_group!(benches, bench_hashing);
criterion_main!(benches);
