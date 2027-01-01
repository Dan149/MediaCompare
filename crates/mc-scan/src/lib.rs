#![deny(unsafe_code)]

pub mod hasher;
pub mod platform;
pub mod walker;

pub use hasher::{
    FULL_HASH_BUF_SIZE, IoStats, QUICK_HASH_CHUNK_SIZE, compute_full_hash, compute_quick_hash,
    verify_bytes_equal,
};
pub use platform::{
    canonicalize_for_catalog, file_identity, is_rotational_volume, open_read_sequential,
    recommended_io_concurrency, set_background_priority,
};
pub use walker::{DiscoveredFile, WalkError, WalkOptions, walk_sources};
