use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use mc_core::{FfmpegState, McError, Result};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[cfg(windows)]
const FFMPEG_BIN: &str = "ffmpeg.exe";
#[cfg(not(windows))]
const FFMPEG_BIN: &str = "ffmpeg";

#[cfg(windows)]
const FFPROBE_BIN: &str = "ffprobe.exe";
#[cfg(not(windows))]
const FFPROBE_BIN: &str = "ffprobe";

pub struct FfmpegDiscovery;

impl FfmpegDiscovery {
    /// Discover and validate an FFmpeg/FFprobe pair strictly following FR-9.2:
    /// 1. Explicit folder/path configured in Settings
    /// 2. Same folder as the MediaCompare executable (portable install)
    /// 3. `PATH` (both binaries must be in the same directory)
    /// 4. Common Windows install locations (WinGet, Chocolatey, Scoop, `%ProgramFiles%`)
    pub fn discover_blocking(custom_dir: Option<&Path>, timeout: Duration) -> FfmpegState {
        let mut errors = Vec::new();

        // Step 1: Custom configured path/folder.
        if let Some(dir) = custom_dir {
            let folder = if dir.is_file() {
                dir.parent().unwrap_or(dir)
            } else {
                dir
            };
            if let Some(state) = try_dir(folder, "settings", timeout, &mut errors) {
                return state;
            }
        }

        // Step 2: Same folder as executable.
        if let Ok(exe) = std::env::current_exe()
            && let Some(exe_dir) = exe.parent()
            && let Some(state) = try_dir(exe_dir, "executable_dir", timeout, &mut errors)
        {
            return state;
        }

        // Step 3: PATH (both binaries in the same directory).
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                if let Some(state) = try_dir(&dir, "PATH", timeout, &mut errors) {
                    return state;
                }
            }
        }

        // Step 4: Common Windows install locations.
        for candidate in common_windows_dirs() {
            if let Some(state) = try_dir(&candidate, "common_location", timeout, &mut errors) {
                return state;
            }
        }

        let detail = if errors.is_empty() {
            "FFmpeg and FFprobe were not found. Install FFmpeg (e.g. `winget install Gyan.FFmpeg`) or select the folder in Settings.".to_string()
        } else {
            format!(
                "FFmpeg pair validation failed ({}). Select a valid folder in Settings.",
                errors.join("; ")
            )
        };
        FfmpegState::missing(detail)
    }

    /// Testable discovery using explicit candidate directories and binary names.
    pub fn discover_in_dirs(
        dirs: &[(&str, PathBuf)],
        ffmpeg_name: &str,
        ffprobe_name: &str,
        timeout: Duration,
    ) -> FfmpegState {
        let mut errors = Vec::new();
        for (step, dir) in dirs {
            let ffmpeg = dir.join(ffmpeg_name);
            let ffprobe = dir.join(ffprobe_name);
            if ffmpeg.is_file() && ffprobe.is_file() {
                match validate_pair(&ffmpeg, &ffprobe, timeout) {
                    Ok(version) => {
                        return FfmpegState {
                            available: true,
                            ffmpeg_path: Some(ffmpeg),
                            ffprobe_path: Some(ffprobe),
                            version: Some(version),
                            source_step: Some((*step).to_string()),
                            message: None,
                        };
                    }
                    Err(e) => errors.push(format!("{}: {e}", dir.display())),
                }
            }
        }
        FfmpegState::missing(if errors.is_empty() {
            "FFmpeg not found".to_string()
        } else {
            errors.join("; ")
        })
    }
}

fn try_dir(
    dir: &Path,
    step: &str,
    timeout: Duration,
    errors: &mut Vec<String>,
) -> Option<FfmpegState> {
    let ffmpeg = dir.join(FFMPEG_BIN);
    let ffprobe = dir.join(FFPROBE_BIN);
    if !ffmpeg.is_file() || !ffprobe.is_file() {
        return None;
    }
    match validate_pair(&ffmpeg, &ffprobe, timeout) {
        Ok(version) => Some(FfmpegState {
            available: true,
            ffmpeg_path: Some(ffmpeg),
            ffprobe_path: Some(ffprobe),
            version: Some(version),
            source_step: Some(step.to_string()),
            message: None,
        }),
        Err(e) => {
            errors.push(format!("{}: {e}", dir.display()));
            None
        }
    }
}

fn common_windows_dirs() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
            let pkgs = local.join("Microsoft").join("WinGet").join("Packages");
            if let Ok(entries) = std::fs::read_dir(&pkgs) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if name.contains("ffmpeg") {
                        dirs.push(entry.path().join("bin"));
                        if let Ok(sub) = std::fs::read_dir(entry.path()) {
                            for se in sub.flatten() {
                                let bin = se.path().join("bin");
                                if bin.is_dir() {
                                    dirs.push(bin);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(choco) = std::env::var_os("ChocolateyInstall") {
            dirs.push(PathBuf::from(choco).join("bin"));
        } else {
            dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            dirs.push(PathBuf::from(profile).join("scoop").join("shims"));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles") {
            let pf = PathBuf::from(pf);
            dirs.push(pf.join("FFmpeg").join("bin"));
            dirs.push(pf.join("ffmpeg").join("bin"));
        }
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
    }
    dirs
}

/// Validate both `ffmpeg` and `ffprobe` by executing them directly with `["-version"]`.
pub fn validate_pair(ffmpeg: &Path, ffprobe: &Path, timeout: Duration) -> Result<String> {
    let f_out = run_blocking_version(ffmpeg, timeout)?;
    let _p_out = run_blocking_version(ffprobe, timeout)?;
    let first_line = f_out.lines().next().unwrap_or("ffmpeg").trim().to_string();
    Ok(first_line)
}

fn run_blocking_version(exe: &Path, timeout: Duration) -> Result<String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| McError::FfmpegFailed(format!("spawn {}: {e}", exe.display())))?;
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                if let Some(mut s) = child.stdout.take() {
                    let _ = std::io::Read::read_to_string(&mut s, &mut stdout);
                }
                if !status.success() {
                    return Err(McError::FfmpegFailed(format!(
                        "{} exited with {status}",
                        exe.display()
                    )));
                }
                return Ok(stdout);
            }
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(McError::Timeout(timeout.as_secs().max(1)));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                return Err(McError::FfmpegFailed(format!(
                    "wait {}: {e}",
                    exe.display()
                )));
            }
        }
    }
}

/// Run an external executable with argument arrays (never a shell), bounded stdout, timeout,
/// and kill-on-cancel/drop.
pub async fn run_command_bounded(
    exe: &Path,
    args: &[String],
    timeout: Duration,
    max_stdout: usize,
    cancel: &CancellationToken,
) -> Result<(Vec<u8>, String)> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| McError::FfmpegFailed(format!("failed to spawn {}: {e}", exe.display())))?;

    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| McError::FfmpegFailed("stdout pipe unavailable".to_string()))?;
    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| McError::FfmpegFailed("stderr pipe unavailable".to_string()))?;

    let read_future = async {
        let mut out_buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = stdout_pipe.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            if out_buf.len() + n > max_stdout {
                return Err(McError::FfmpegFailed(
                    "process stdout exceeded safety bound".to_string(),
                ));
            }
            out_buf.extend_from_slice(&chunk[..n]);
        }
        let mut err_buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut err_buf).await;
        let status = child.wait().await?;
        Ok((
            out_buf,
            String::from_utf8_lossy(&err_buf).into_owned(),
            status,
        ))
    };

    tokio::select! {
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            Err(McError::Cancelled)
        }
        res = tokio::time::timeout(timeout, read_future) => {
            match res {
                Err(_) => {
                    let _ = child.kill().await;
                    Err(McError::Timeout(timeout.as_secs().max(1)))
                }
                Ok(Err(e)) => Err(e),
                Ok(Ok((out, err, status))) => {
                    if !status.success() {
                        Err(McError::FfmpegFailed(format!(
                            "{} exited {status}: {}",
                            exe.display(),
                            err.lines().last().unwrap_or("error")
                        )))
                    } else {
                        Ok((out, err))
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[cfg(unix)]
    fn write_fake_exe(dir: &Path, name: &str, version_line: &str) {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        let script = format!("#!/bin/sh\necho \"{version_line}\"\n");
        std::fs::write(&p, script).unwrap();
        let mut perms = std::fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&p, perms).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn discovery_respects_priority_order_and_requires_pair() {
        let d_missing = TempDir::new().unwrap();
        let d_settings = TempDir::new().unwrap();
        let d_path = TempDir::new().unwrap();
        // Only ffmpeg in first dir (missing ffprobe) -> must skip.
        write_fake_exe(d_missing.path(), "ffmpeg", "ffmpeg version bad");
        write_fake_exe(d_settings.path(), "ffmpeg", "ffmpeg version 7.1-settings");
        write_fake_exe(d_settings.path(), "ffprobe", "ffprobe version 7.1-settings");
        write_fake_exe(d_path.path(), "ffmpeg", "ffmpeg version 6.0-path");
        write_fake_exe(d_path.path(), "ffprobe", "ffprobe version 6.0-path");

        let state = FfmpegDiscovery::discover_in_dirs(
            &[
                ("incomplete", d_missing.path().to_path_buf()),
                ("settings", d_settings.path().to_path_buf()),
                ("PATH", d_path.path().to_path_buf()),
            ],
            "ffmpeg",
            "ffprobe",
            Duration::from_secs(5),
        );
        assert!(state.available);
        assert_eq!(state.source_step.as_deref(), Some("settings"));
        assert!(state.version.unwrap().contains("7.1-settings"));
    }
}
