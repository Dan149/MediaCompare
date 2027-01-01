#![deny(unsafe_code)]

#[cfg(windows)]
mod delete_windows;
pub mod deletion;
pub mod pipeline;

pub use deletion::{DeleteRequest, delete_file_safe};
pub use pipeline::{Engine, ScanHandle, ScanReport};
