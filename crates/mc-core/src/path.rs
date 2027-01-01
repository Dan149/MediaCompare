use std::path::{Path, PathBuf};

/// Render a path lossily for UI display, stripping Windows verbatim prefixes (`\\?\` / `\\?\UNC\`).
pub fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    strip_verbatim_prefix(&s)
}

/// Remove Windows verbatim prefixes (`\\?\` and `\\?\UNC\`) for human-readable display.
pub fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(rest) = raw
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| raw.strip_prefix(r"\\?\unc\"))
    {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

/// Normalize a path into a canonical uniqueness key.
/// On Windows, strips verbatim prefix, normalizes slashes, and lowercases for case-insensitive matching.
/// On Unix, preserves case and strips trailing slashes.
pub fn normalize_path_key(path: &Path) -> String {
    let s = strip_verbatim_prefix(&path.to_string_lossy());
    normalize_path_key_str(&s, cfg!(windows))
}

/// Platform-parameterized path key normalization (directly testable on Linux).
pub fn normalize_path_key_str(raw: &str, windows_rules: bool) -> String {
    let stripped = strip_verbatim_prefix(raw);
    if windows_rules {
        let mut s = stripped.replace('/', r"\");
        while s.len() > 3 && s.ends_with('\\') {
            s.pop();
        }
        s.to_lowercase()
    } else {
        let mut s = stripped;
        while s.len() > 1 && s.ends_with('/') {
            s.pop();
        }
        s
    }
}

/// Convert a Windows path into a verbatim long-path (`\\?\C:\...` or `\\?\UNC\server\share\...`).
/// Leaves already-verbatim or non-Windows paths unchanged.
pub fn to_windows_verbatim_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        to_windows_verbatim_path_str(&path.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// String-based verbatim path converter (testable on all platforms).
pub fn to_windows_verbatim_path_str(raw: &str) -> PathBuf {
    if raw.starts_with(r"\\?\") {
        return PathBuf::from(raw);
    }
    let normalized = raw.replace('/', r"\");
    if let Some(unc) = normalized.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{unc}"))
    } else {
        PathBuf::from(format!(r"\\?\{normalized}"))
    }
}
