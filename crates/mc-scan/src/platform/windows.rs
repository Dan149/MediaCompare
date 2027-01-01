#![allow(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use mc_core::{FileIdentity, Result, to_windows_verbatim_path};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_SEQUENTIAL_SCAN, FILE_ID_INFO, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, NORMAL_PRIORITY_CLASS, PROCESS_MODE_BACKGROUND_BEGIN,
    PROCESS_MODE_BACKGROUND_END, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};
use windows::core::PCWSTR;

fn to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        // SAFETY: HandleGuard owns a valid Win32 handle opened by CreateFileW.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn file_identity(path: &Path) -> Result<FileIdentity> {
    let verbatim = to_windows_verbatim_path(path);
    let wide = to_wide(&verbatim);
    // SAFETY: wide is NUL-terminated UTF-16; handle is closed via HandleGuard on drop.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?
    };
    let _guard = HandleGuard(handle);

    // Prefer 128-bit FileIdInfo (supports both NTFS and ReFS).
    let mut id_info = FILE_ID_INFO::default();
    // SAFETY: `id_info` is valid for writes of `size_of::<FILE_ID_INFO>()` bytes.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&raw mut id_info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok.is_ok() {
        return Ok(FileIdentity {
            vol_id: id_info.VolumeSerialNumber.to_le_bytes().to_vec(),
            file_id: id_info.FileId.Identifier.to_vec(),
        });
    }

    // Fallback to 64-bit BY_HANDLE_FILE_INFORMATION.
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `info` is valid for writes by GetFileInformationByHandle.
    unsafe {
        GetFileInformationByHandle(handle, &mut info)
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;
    }
    let mut fid = Vec::with_capacity(8);
    fid.extend_from_slice(&info.nFileIndexHigh.to_le_bytes());
    fid.extend_from_slice(&info.nFileIndexLow.to_le_bytes());
    Ok(FileIdentity {
        vol_id: info.dwVolumeSerialNumber.to_le_bytes().to_vec(),
        file_id: fid,
    })
}

pub fn open_read_sequential(path: &Path) -> Result<File> {
    let verbatim = to_windows_verbatim_path(path);
    let f = OpenOptions::new()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN.0)
        .open(verbatim)?;
    Ok(f)
}

pub fn canonicalize_for_catalog(path: &Path) -> Result<PathBuf> {
    let verbatim = to_windows_verbatim_path(path);
    let wide = to_wide(&verbatim);
    // SAFETY: wide is NUL-terminated UTF-16; HandleGuard closes the handle.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?
    };
    let _guard = HandleGuard(handle);

    let mut buf = vec![0u16; 1024];
    // SAFETY: buf is valid for buf.len() UTF-16 code units.
    let len = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, VOLUME_NAME_DOS) };
    if len == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if len as usize >= buf.len() {
        buf.resize(len as usize + 1, 0);
        // SAFETY: resized buffer fits the returned path length.
        let len2 = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, VOLUME_NAME_DOS) };
        if len2 == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        buf.truncate(len2 as usize);
    } else {
        buf.truncate(len as usize);
    }
    let s = String::from_utf16_lossy(&buf);
    Ok(PathBuf::from(mc_core::strip_verbatim_prefix(&s)))
}

pub fn is_rotational_volume(path: &Path) -> Option<bool> {
    let s = mc_core::display_path(path);
    let bytes = s.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' {
        return None;
    }
    let drive = bytes[0] as char;
    let vol_path = format!(r"\\.\{drive}:");
    let wide: Vec<u16> = vol_path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: querying storage seek penalty requires opening the volume with 0 desired access.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
        .ok()?
    };
    let _guard = HandleGuard(handle);

    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut desc = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut returned = 0u32;
    // SAFETY: query and desc pointers match the supplied byte sizes.
    let res = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some((&raw mut desc).cast()),
            size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            Some(&mut returned),
            None,
        )
    };
    if res.is_ok() {
        Some(desc.IncursSeekPenalty)
    } else {
        None
    }
}

pub fn set_background_priority(enabled: bool) {
    // SAFETY: adjusting current process priority and EcoQoS power throttling.
    unsafe {
        let proc_handle = GetCurrentProcess();
        let mode = if enabled {
            PROCESS_MODE_BACKGROUND_BEGIN
        } else {
            PROCESS_MODE_BACKGROUND_END
        };
        if SetPriorityClass(proc_handle, mode).is_err() && !enabled {
            let _ = SetPriorityClass(proc_handle, NORMAL_PRIORITY_CLASS);
        }
        let throttling = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if enabled {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        let _ = SetProcessInformation(
            proc_handle,
            ProcessPowerThrottling,
            (&raw const throttling).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

pub fn current_rss_bytes() -> Option<u64> {
    None
}
