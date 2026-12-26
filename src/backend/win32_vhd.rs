use crate::backend::model::{AttachedVhdInfo, VhdFormat, format_bytes};
use crate::verified::partition_math;

#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows_sys::Win32::Storage::Vhd::{
    ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY,
    AttachVirtualDisk, COMPACT_VIRTUAL_DISK_FLAG_NONE, COMPACT_VIRTUAL_DISK_PARAMETERS,
    COMPACT_VIRTUAL_DISK_VERSION_1, CREATE_VIRTUAL_DISK_FLAG_FULL_PHYSICAL_ALLOCATION,
    CREATE_VIRTUAL_DISK_FLAG_NONE, CREATE_VIRTUAL_DISK_PARAMETERS,
    CREATE_VIRTUAL_DISK_PARAMETERS_0, CREATE_VIRTUAL_DISK_PARAMETERS_0_1,
    CREATE_VIRTUAL_DISK_VERSION_2, CompactVirtualDisk, CreateVirtualDisk,
    DETACH_VIRTUAL_DISK_FLAG_NONE, DetachVirtualDisk, EXPAND_VIRTUAL_DISK_FLAG_NONE,
    EXPAND_VIRTUAL_DISK_PARAMETERS, EXPAND_VIRTUAL_DISK_PARAMETERS_0,
    EXPAND_VIRTUAL_DISK_PARAMETERS_0_0, EXPAND_VIRTUAL_DISK_VERSION_1, ExpandVirtualDisk,
    OPEN_VIRTUAL_DISK_FLAG_NONE, OPEN_VIRTUAL_DISK_PARAMETERS, OPEN_VIRTUAL_DISK_PARAMETERS_0,
    OPEN_VIRTUAL_DISK_PARAMETERS_0_1, OPEN_VIRTUAL_DISK_VERSION_2, OpenVirtualDisk,
    VIRTUAL_DISK_ACCESS_NONE, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_VHD,
    VIRTUAL_STORAGE_TYPE_DEVICE_VHDX, VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
};

#[cfg(windows)]
struct ScopedHandle(HANDLE);

#[cfg(windows)]
impl Drop for ScopedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
fn infer_format(path: &str) -> VhdFormat {
    let lower = path.trim().to_ascii_lowercase();
    if lower.ends_with(".vhd") {
        VhdFormat::Vhd
    } else {
        VhdFormat::Vhdx
    }
}

#[cfg(windows)]
fn storage_type_for(format: VhdFormat) -> VIRTUAL_STORAGE_TYPE {
    let device_id = match format {
        VhdFormat::Vhd => VIRTUAL_STORAGE_TYPE_DEVICE_VHD,
        VhdFormat::Vhdx => VIRTUAL_STORAGE_TYPE_DEVICE_VHDX,
    };
    VIRTUAL_STORAGE_TYPE {
        DeviceId: device_id,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    }
}

#[cfg(windows)]
fn format_win32_error(op: &str, code: u32) -> String {
    let hint = match code {
        2 => "Filen blev ikke fundet.",
        3 => "Stien blev ikke fundet.",
        5 => "Adgang nægtet (kræver Administrator eller filen er i brug).",
        32 => "Filen er låst af en anden proces (frakobl evt. disken først).",
        80 => "Filen findes allerede.",
        87 => "Ugyldig parameter (tjek størrelse og filendelse .vhd/.vhdx).",
        112 => "Ikke nok ledig diskplads.",
        1314 => "Manglende rettighed (kræver Administrator).",
        0xC03A_0014 => "Handlingen kræver at den virtuelle disk er frakoblet eller read-only.",
        0xC03A_0018 => "Den virtuelle disk-fil er allerede tilsluttet.",
        _ => "Se Windows virtdisk.dll fejlkode.",
    };
    format!("{op} fejlede (Win32 0x{code:08X} / {code}): {hint}")
}

#[cfg(windows)]
fn open_vhd_v2(path: &str, readonly: bool) -> Result<ScopedHandle, String> {
    let fmt = infer_format(path);
    let vst = storage_type_for(fmt);
    let wide = to_wide(path);
    let params = OPEN_VIRTUAL_DISK_PARAMETERS {
        Version: OPEN_VIRTUAL_DISK_VERSION_2,
        Anonymous: OPEN_VIRTUAL_DISK_PARAMETERS_0 {
            Version2: OPEN_VIRTUAL_DISK_PARAMETERS_0_1 {
                GetInfoOnly: 0,
                ReadOnly: if readonly { 1 } else { 0 },
                ResiliencyGuid: windows_sys::core::GUID::from_u128(0),
            },
        },
    };
    let mut handle: HANDLE = std::ptr::null_mut();
    let err = unsafe {
        OpenVirtualDisk(
            &vst,
            wide.as_ptr(),
            VIRTUAL_DISK_ACCESS_NONE,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            &params,
            &mut handle,
        )
    };
    if err != 0 {
        return Err(format_win32_error("OpenVirtualDisk", err));
    }
    Ok(ScopedHandle(handle))
}

#[cfg(windows)]
pub fn create_vdisk(
    path: &str,
    size_mib: u64,
    dynamic: bool,
    format: VhdFormat,
    parent_path: Option<&str>,
) -> Result<String, String> {
    let is_vhdx = matches!(format, VhdFormat::Vhdx);
    let clean_parent = parent_path.map(str::trim).filter(|p| !p.is_empty());
    let size_bytes = if clean_parent.is_some() {
        0
    } else {
        match partition_math::validate_vhd_size(size_mib, is_vhdx) {
            1 => return Err("Virtuel disk skal være mindst 3 MiB.".into()),
            2 => {
                return Err(format!(
                    "Størrelsen overstiger maksimum for {} (2040 GiB for VHD, 64 TiB for VHDX).",
                    format.as_str()
                ));
            }
            _ => {}
        }
        let b = partition_math::mib_to_bytes_checked(size_mib);
        if b == 0 {
            return Err("Størrelsesberegning gav u64 overflow.".into());
        }
        b
    };

    let vst = storage_type_for(format);
    let wide = to_wide(path);
    let parent_wide = clean_parent.map(to_wide);
    let flags = if clean_parent.is_some() || dynamic {
        CREATE_VIRTUAL_DISK_FLAG_NONE
    } else {
        CREATE_VIRTUAL_DISK_FLAG_FULL_PHYSICAL_ALLOCATION
    };
    let parent_vst = clean_parent
        .map(|p| storage_type_for(infer_format(p)))
        .unwrap_or_default();
    let params = CREATE_VIRTUAL_DISK_PARAMETERS {
        Version: CREATE_VIRTUAL_DISK_VERSION_2,
        Anonymous: CREATE_VIRTUAL_DISK_PARAMETERS_0 {
            Version2: CREATE_VIRTUAL_DISK_PARAMETERS_0_1 {
                MaximumSize: size_bytes,
                BlockSizeInBytes: 0,
                SectorSizeInBytes: 0,
                PhysicalSectorSizeInBytes: 0,
                ParentPath: parent_wide
                    .as_ref()
                    .map(|w| w.as_ptr())
                    .unwrap_or(std::ptr::null()),
                ParentVirtualStorageType: parent_vst,
                ..Default::default()
            },
        },
    };
    let mut handle: HANDLE = std::ptr::null_mut();
    let err = unsafe {
        CreateVirtualDisk(
            &vst,
            wide.as_ptr(),
            VIRTUAL_DISK_ACCESS_NONE,
            std::ptr::null_mut(),
            flags,
            0,
            &params,
            std::ptr::null(),
            &mut handle,
        )
    };
    if err != 0 {
        return Err(format_win32_error("CreateVirtualDisk", err));
    }
    let _guard = ScopedHandle(handle);
    if let Some(pp) = clean_parent {
        Ok(format!(
            "Oprettede differencing {} via native virtdisk.dll:\n{path}\nParent: {pp}",
            format.as_str()
        ))
    } else {
        let kind = if dynamic { "dynamisk" } else { "fast" };
        Ok(format!(
            "Oprettede {kind} {} ({}) via native virtdisk.dll:\n{path}",
            format.as_str(),
            format_bytes(size_bytes)
        ))
    }
}

#[cfg(windows)]
pub fn list_attached_vhds() -> Vec<AttachedVhdInfo> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Disk | Where-Object { $_.BusType -eq 'FileBackedVirtual' -or $_.Model -match 'Virtual Disk' } | ForEach-Object { \"$($_.Number)|$($_.Size)|$($_.Location)\" }",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(out) = out else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.trim().splitn(3, '|').collect();
            if parts.len() < 3 {
                return None;
            }
            let disk_number = parts[0].trim().parse::<u32>().ok();
            let size_bytes = parts[1].trim().parse::<u64>().unwrap_or(0);
            let path = parts[2].trim().to_string();
            if path.is_empty() {
                None
            } else {
                Some(AttachedVhdInfo {
                    path,
                    disk_number,
                    size_bytes,
                })
            }
        })
        .collect()
}

#[cfg(windows)]
pub fn attach_vdisk(path: &str, readonly: bool) -> Result<String, String> {
    let handle = open_vhd_v2(path, readonly)?;
    let mut flags = ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME;
    if readonly {
        flags |= ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY;
    }
    let err = unsafe {
        AttachVirtualDisk(
            handle.0,
            std::ptr::null_mut(),
            flags,
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if err != 0 {
        return Err(format_win32_error("AttachVirtualDisk", err));
    }
    let mode = if readonly { "read-only" } else { "read-write" };
    Ok(format!(
        "Tilsluttede virtuel disk ({mode}) via native virtdisk.dll:\n{path}"
    ))
}

#[cfg(windows)]
pub fn detach_vdisk(path: &str) -> Result<String, String> {
    let handle = open_vhd_v2(path, false)?;
    let err = unsafe { DetachVirtualDisk(handle.0, DETACH_VIRTUAL_DISK_FLAG_NONE, 0) };
    if err != 0 {
        return Err(format_win32_error("DetachVirtualDisk", err));
    }
    Ok(format!(
        "Frakoblede virtuel disk via native virtdisk.dll:\n{path}"
    ))
}

#[cfg(windows)]
pub fn expand_vdisk(path: &str, new_size_mib: u64) -> Result<String, String> {
    let fmt = infer_format(path);
    let is_vhdx = matches!(fmt, VhdFormat::Vhdx);
    match partition_math::validate_vhd_size(new_size_mib, is_vhdx) {
        1 => return Err("Ny størrelse skal være mindst 3 MiB.".into()),
        2 => {
            return Err(format!(
                "Ny størrelse overstiger maksimum for {}.",
                fmt.as_str()
            ));
        }
        _ => {}
    }
    let new_size_bytes = partition_math::mib_to_bytes_checked(new_size_mib);
    let handle = open_vhd_v2(path, false)?;
    let params = EXPAND_VIRTUAL_DISK_PARAMETERS {
        Version: EXPAND_VIRTUAL_DISK_VERSION_1,
        Anonymous: EXPAND_VIRTUAL_DISK_PARAMETERS_0 {
            Version1: EXPAND_VIRTUAL_DISK_PARAMETERS_0_0 {
                NewSize: new_size_bytes,
            },
        },
    };
    let err = unsafe {
        ExpandVirtualDisk(
            handle.0,
            EXPAND_VIRTUAL_DISK_FLAG_NONE,
            &params,
            std::ptr::null(),
        )
    };
    if err != 0 {
        return Err(format_win32_error("ExpandVirtualDisk", err));
    }
    Ok(format!(
        "Udvidet virtuel disk til {} via native virtdisk.dll:\n{path}",
        format_bytes(new_size_bytes)
    ))
}

#[cfg(windows)]
pub fn compact_vdisk(path: &str) -> Result<String, String> {
    let handle = open_vhd_v2(path, false)?;
    let params = COMPACT_VIRTUAL_DISK_PARAMETERS {
        Version: COMPACT_VIRTUAL_DISK_VERSION_1,
        Anonymous: Default::default(),
    };
    let err = unsafe {
        CompactVirtualDisk(
            handle.0,
            COMPACT_VIRTUAL_DISK_FLAG_NONE,
            &params,
            std::ptr::null(),
        )
    };
    if err != 0 {
        return Err(format_win32_error("CompactVirtualDisk", err));
    }
    Ok(format!(
        "Komprimerede virtuel disk via native virtdisk.dll:\n{path}"
    ))
}

#[cfg(not(windows))]
pub fn create_vdisk(_: &str, _: u64, _: bool, _: VhdFormat, _: Option<&str>) -> Result<String, String> {
    Err("Native virtdisk.dll er kun tilgængelig på Windows.".into())
}
#[cfg(not(windows))]
pub fn list_attached_vhds() -> Vec<AttachedVhdInfo> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn attach_vdisk(_: &str, _: bool) -> Result<String, String> {
    Err("Native virtdisk.dll er kun tilgængelig på Windows.".into())
}
#[cfg(not(windows))]
pub fn detach_vdisk(_: &str) -> Result<String, String> {
    Err("Native virtdisk.dll er kun tilgængelig på Windows.".into())
}
#[cfg(not(windows))]
pub fn expand_vdisk(_: &str, _: u64) -> Result<String, String> {
    Err("Native virtdisk.dll er kun tilgængelig på Windows.".into())
}
#[cfg(not(windows))]
pub fn compact_vdisk(_: &str) -> Result<String, String> {
    Err("Native virtdisk.dll er kun tilgængelig på Windows.".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn vhd_create_expand_compact_roundtrip() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("fang_diskpart_test_{nanos}.vhdx"));
        let path_str = path.to_string_lossy().to_string();

        let created = create_vdisk(&path_str, 4, true, VhdFormat::Vhdx, None);
        assert!(created.is_ok(), "create failed: {created:?}");

        let expanded = expand_vdisk(&path_str, 8);
        assert!(expanded.is_ok(), "expand failed: {expanded:?}");

        let compacted = compact_vdisk(&path_str);
        assert!(compacted.is_ok(), "compact failed: {compacted:?}");

        // Differencing VHDX child referencing parent
        let child_path = std::env::temp_dir().join(format!("fang_diskpart_child_{nanos}.vhdx"));
        let child_str = child_path.to_string_lossy().to_string();
        let diff = create_vdisk(&child_str, 0, true, VhdFormat::Vhdx, Some(&path_str));
        assert!(diff.is_ok(), "differencing create failed: {diff:?}");

        let _ = std::fs::remove_file(&child_path);
        let _ = std::fs::remove_file(&path);
    }
}
