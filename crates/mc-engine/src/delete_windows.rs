#![allow(unsafe_code)]

use std::path::Path;

use mc_core::{McError, Result, to_windows_verbatim_path};
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_RECYCLEONDELETE,
    FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
};
use windows::core::PCWSTR;

/// Forced-recycle deletion via Windows Shell `IFileOperation` with `FOFX_RECYCLEONDELETE`.
/// If Windows cannot place the item into the Recycle Bin (too large, removable/network drive,
/// recycling disabled, or file locked), this fails with an explicit error instead of silently
/// performing a permanent delete (FR-7.2, §6.8).
pub fn move_to_recycle_bin(path: &Path, hwnd: Option<isize>) -> Result<()> {
    let verbatim = to_windows_verbatim_path(path);
    // SHCreateItemFromParsingName prefers standard paths when <= 259 chars, verbatim otherwise.
    let display = mc_core::display_path(path);
    let target_str = if display.len() < 259 {
        display
    } else {
        verbatim.to_string_lossy().into_owned()
    };
    let wide: Vec<u16> = target_str
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: Initialize COM on this dedicated blocking worker thread and uninitialize on exit.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        let res = perform_recycle(&wide, hwnd);
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

unsafe fn perform_recycle(wide_path: &[u16], hwnd: Option<isize>) -> Result<()> {
    // SAFETY: caller has initialized COM on the current thread.
    let op: IFileOperation = unsafe {
        CoCreateInstance(&FileOperation, None, CLSCTX_ALL)
            .map_err(|e| McError::TrashFailed(format!("CoCreateInstance(FileOperation): {e}")))?
    };

    let flags =
        FOF_ALLOWUNDO | FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOFX_RECYCLEONDELETE;
    unsafe {
        op.SetOperationFlags(flags)
            .map_err(|e| McError::TrashFailed(format!("SetOperationFlags: {e}")))?;
        if let Some(raw_hwnd) = hwnd {
            let _ = op.SetOwnerWindow(HWND(raw_hwnd as *mut core::ffi::c_void));
        }

        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide_path.as_ptr()), None)
            .map_err(|e| McError::TrashFailed(format!("SHCreateItemFromParsingName: {e}")))?;

        op.DeleteItem(&item, None)
            .map_err(|e| McError::TrashFailed(format!("DeleteItem: {e}")))?;
        op.PerformOperations().map_err(|e| {
            McError::TrashFailed(format!(
                "Windows could not move the file to the Recycle Bin ({e}). \
                 The file was left untouched."
            ))
        })?;

        let aborted: BOOL = op
            .GetAnyOperationsAborted()
            .map_err(|e| McError::TrashFailed(format!("GetAnyOperationsAborted: {e}")))?;
        if aborted.as_bool() {
            return Err(McError::TrashFailed(
                "Recycle Bin operation was aborted (item may exceed bin size, be on a \
                 removable/network volume, or be locked by another process). \
                 The file was left untouched."
                    .to_string(),
            ));
        }
    }
    Ok(())
}
