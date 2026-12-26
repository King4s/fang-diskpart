use chrono::Local;

use crate::backend::crypto_probe;
use crate::backend::model::{
    BusKind, DiskInfo, PartitionInfo, PartitionStyle, SystemSnapshot, VolumeInfo,
    compute_unallocated_gaps, gpt_type_label, mbr_type_label,
};
use crate::backend::win32_discovery::{self, bus_from_win32, drive_type_label, format_guid};

#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, FindFirstVolumeW, FindNextVolumeW,
    FindVolumeClose, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    GetVolumePathNamesForVolumeNameW, OPEN_EXISTING,
};
#[cfg(windows)]
use windows_sys::Win32::System::IO::DeviceIoControl;
#[cfg(windows)]
use windows_sys::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, DRIVE_LAYOUT_INFORMATION_EX, GET_DISK_ATTRIBUTES,
    IOCTL_DISK_GET_DISK_ATTRIBUTES, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
    IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_STORAGE_QUERY_PROPERTY,
    PARTITION_INFORMATION_EX, PARTITION_STYLE_GPT,
    PARTITION_STYLE_MBR, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    StorageDeviceProperty, StorageDeviceSeekPenaltyProperty, VOLUME_DISK_EXTENTS,
};
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
#[cfg(windows)]
use windows_sys::Win32::UI::Shell::ShellExecuteW;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[cfg(windows)]
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
#[cfg(windows)]
const DISK_ATTRIBUTE_OFFLINE: u64 = 0x0000_0000_0000_0001;
#[cfg(windows)]
const DISK_ATTRIBUTE_READ_ONLY: u64 = 0x0000_0000_0000_0002;
#[cfg(windows)]
const GPT_ATTRIBUTE_PLATFORM_REQUIRED: u64 = 0x0000_0000_0000_0001;
#[cfg(windows)]
const GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY: u64 = 0x1000_0000_0000_0000;
#[cfg(windows)]
const GPT_BASIC_DATA_ATTRIBUTE_HIDDEN: u64 = 0x4000_0000_0000_0000;

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(windows)]
fn c_str_at(buf: &[u8], offset: u32) -> String {
    let start = offset as usize;
    if offset == 0 || start >= buf.len() {
        return String::new();
    }
    let slice = &buf[start..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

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
pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let _guard = ScopedHandle(token);
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(windows)]
pub fn relaunch_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Kan ikke finde exe-sti: {e}"))?;
    let exe_w = to_wide(&exe.to_string_lossy());
    let verb_w = to_wide("runas");
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            exe_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        return Err("UAC-elevatering blev afbrudt eller afvist.".into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn relaunch_as_admin() -> Result<(), String> {
    Err("Elevatering er kun understøttet på Windows.".into())
}

#[cfg(windows)]
fn system_drive_letter() -> Option<char> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 {
        return None;
    }
    let s = wide_to_string(&buf[..len as usize]);
    s.chars()
        .next()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
}

#[cfg(windows)]
fn open_device(path: &str, read_access: bool) -> Option<ScopedHandle> {
    let wide = to_wide(path);
    let access = if read_access { GENERIC_READ } else { 0 };
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        None
    } else {
        Some(ScopedHandle(h))
    }
}

#[cfg(windows)]
fn query_disk_geometry(h: HANDLE) -> Option<(u64, u64)> {
    let mut buf = vec![0u8; 256];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || returned < std::mem::size_of::<DISK_GEOMETRY_EX>() as u32 {
        return None;
    }
    let geo = unsafe { &*(buf.as_ptr().cast::<DISK_GEOMETRY_EX>()) };
    let sector = geo.Geometry.BytesPerSector.max(512) as u64;
    let size = geo.DiskSize.max(0) as u64;
    Some((size, sector))
}

#[cfg(windows)]
fn query_storage_descriptor(h: HANDLE) -> (String, String, String, BusKind, bool) {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut buf = vec![0u8; 1024];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&query as *const STORAGE_PROPERTY_QUERY).cast(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || returned < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32 {
        return (String::new(), String::new(), String::new(), BusKind::Unknown, false);
    }
    let desc = unsafe { &*(buf.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()) };
    let valid = &buf[..returned as usize];
    let vendor = c_str_at(valid, desc.VendorIdOffset);
    let product = c_str_at(valid, desc.ProductIdOffset);
    let serial = c_str_at(valid, desc.SerialNumberOffset);
    let bus = bus_from_win32(desc.BusType);
    let removable = desc.RemovableMedia;
    (vendor, product, serial, bus, removable)
}

#[cfg(windows)]
fn query_seek_penalty_is_ssd(h: HANDLE) -> Option<bool> {
    #[repr(C)]
    struct SeekPenaltyDesc {
        version: u32,
        size: u32,
        incurs_seek_penalty: u8,
    }
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut out = SeekPenaltyDesc {
        version: 0,
        size: 0,
        incurs_seek_penalty: 0,
    };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&query as *const STORAGE_PROPERTY_QUERY).cast(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            (&mut out as *mut SeekPenaltyDesc).cast(),
            std::mem::size_of::<SeekPenaltyDesc>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || returned < std::mem::size_of::<SeekPenaltyDesc>() as u32 {
        None
    } else {
        Some(out.incurs_seek_penalty == 0)
    }
}

#[cfg(windows)]
fn query_disk_attributes(h: HANDLE) -> (bool, bool) {
    let mut attrs = GET_DISK_ATTRIBUTES {
        Version: std::mem::size_of::<GET_DISK_ATTRIBUTES>() as u32,
        Reserved1: 0,
        Attributes: 0,
    };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_DISK_GET_DISK_ATTRIBUTES,
            std::ptr::null(),
            0,
            (&mut attrs as *mut GET_DISK_ATTRIBUTES).cast(),
            std::mem::size_of::<GET_DISK_ATTRIBUTES>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        (false, false)
    } else {
        let offline = (attrs.Attributes & DISK_ATTRIBUTE_OFFLINE) != 0;
        let readonly = (attrs.Attributes & DISK_ATTRIBUTE_READ_ONLY) != 0;
        (offline, readonly)
    }
}

#[cfg(windows)]
fn query_drive_layout(
    h: HANDLE,
    disk_number: u32,
) -> (PartitionStyle, String, Vec<PartitionInfo>) {
    let mut buf = vec![0u8; 32 * 1024];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
            std::ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || returned < 48 {
        return (PartitionStyle::Raw, String::new(), Vec::new());
    }
    let layout = unsafe { &*(buf.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>()) };
    let style = match layout.PartitionStyle as i32 {
        PARTITION_STYLE_GPT => PartitionStyle::Gpt,
        PARTITION_STYLE_MBR => PartitionStyle::Mbr,
        _ => PartitionStyle::Raw,
    };
    let disk_id = match style {
        PartitionStyle::Gpt => format_guid(unsafe { &layout.Anonymous.Gpt.DiskId }),
        PartitionStyle::Mbr => format!("{:08X}", unsafe { layout.Anonymous.Mbr.Signature }),
        PartitionStyle::Raw => String::new(),
    };

    let count = layout.PartitionCount as usize;
    let header_off = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let entry_size = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let mut parts = Vec::new();
    for i in 0..count {
        let off = header_off + i * entry_size;
        if off + entry_size > returned as usize {
            break;
        }
        let p = unsafe { &*(buf.as_ptr().add(off).cast::<PARTITION_INFORMATION_EX>()) };
        if p.PartitionNumber == 0 || p.PartitionLength <= 0 {
            continue;
        }
        let p_style = p.PartitionStyle as i32;
        let (type_label, type_id, partition_guid, gpt_attributes, mbr_type, is_bootable, is_hidden, is_readonly) =
            if p_style == PARTITION_STYLE_GPT {
                let g = unsafe { &p.Anonymous.Gpt };
                let tguid = format_guid(&g.PartitionType);
                let pguid = format_guid(&g.PartitionId);
                let attrs = g.Attributes;
                let lbl = gpt_type_label(&tguid).to_string();
                let hidden = (attrs & GPT_BASIC_DATA_ATTRIBUTE_HIDDEN) != 0;
                let ro = (attrs & GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY) != 0;
                let bootable = (attrs & GPT_ATTRIBUTE_PLATFORM_REQUIRED) != 0;
                (lbl, tguid, Some(pguid), attrs, None, bootable, hidden, ro)
            } else if p_style == PARTITION_STYLE_MBR {
                let m = unsafe { &p.Anonymous.Mbr };
                let mt = m.PartitionType;
                let lbl = mbr_type_label(mt).to_string();
                let active = m.BootIndicator;
                (lbl, format!("0x{mt:02X}"), None, 0, Some(mt), active, false, false)
            } else {
                ("RAW Partition".into(), String::new(), None, 0, None, false, false, false)
            };

        parts.push(PartitionInfo {
            disk_number,
            partition_number: p.PartitionNumber,
            starting_offset: p.StartingOffset.max(0) as u64,
            length: p.PartitionLength.max(0) as u64,
            type_label,
            type_id,
            partition_guid,
            gpt_attributes,
            mbr_type,
            is_bootable,
            is_system: false,
            is_boot: false,
            is_hidden,
            is_readonly,
            is_bitlocker: false,
            crypto_label: None,
            has_vss_snapshots: false,
            drive_letter: None,
            mount_paths: Vec::new(),
            volume_label: None,
            file_system: None,
            free_bytes: None,
            total_bytes: None,
        });
    }
    parts.sort_by_key(|p| p.starting_offset);
    (style, disk_id, parts)
}

#[cfg(windows)]
fn query_volume_extent(volume_guid_path: &str) -> Option<(u32, u64)> {
    // Strip trailing backslash for opening the volume handle.
    let trimmed = volume_guid_path.trim_end_matches('\\');
    let handle = open_device(trimmed, false)?;
    let mut buf = vec![0u8; 512];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle.0,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            std::ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || returned < std::mem::size_of::<VOLUME_DISK_EXTENTS>() as u32 {
        return None;
    }
    let ext = unsafe { &*(buf.as_ptr().cast::<VOLUME_DISK_EXTENTS>()) };
    if ext.NumberOfDiskExtents == 0 {
        return None;
    }
    let first = &ext.Extents[0];
    Some((first.DiskNumber, first.StartingOffset.max(0) as u64))
}

#[cfg(windows)]
fn enumerate_volumes(
    sys_letter: Option<char>,
    vss_guids: &std::collections::HashSet<String>,
) -> Vec<VolumeInfo> {
    let mut volumes = Vec::new();
    let mut name_buf = [0u16; 260];
    let find = unsafe { FindFirstVolumeW(name_buf.as_mut_ptr(), name_buf.len() as u32) };
    if find == INVALID_HANDLE_VALUE || find.is_null() {
        return volumes;
    }
    let mut idx = 0u32;
    loop {
        let vol_guid = wide_to_string(&name_buf);
        let vol_w = to_wide(&vol_guid);

        let mut path_buf = vec![0u16; 1024];
        let mut out_len = 0u32;
        let mut mount_paths = Vec::new();
        let ok_paths = unsafe {
            GetVolumePathNamesForVolumeNameW(
                vol_w.as_ptr(),
                path_buf.as_mut_ptr(),
                path_buf.len() as u32,
                &mut out_len,
            )
        };
        if ok_paths != 0 && out_len > 0 {
            let mut start = 0usize;
            let limit = (out_len as usize).min(path_buf.len());
            while start < limit {
                if path_buf[start] == 0 {
                    break;
                }
                let end = path_buf[start..limit]
                    .iter()
                    .position(|&c| c == 0)
                    .map(|p| start + p)
                    .unwrap_or(limit);
                mount_paths.push(String::from_utf16_lossy(&path_buf[start..end]));
                start = end + 1;
            }
        }

        let drive_letter = mount_paths.iter().find_map(|p| {
            let bytes = p.as_bytes();
            if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
                Some((bytes[0] as char).to_ascii_uppercase())
            } else {
                None
            }
        });

        let mut label_buf = [0u16; 260];
        let mut fs_buf = [0u16; 128];
        let mut fs_flags = 0u32;
        let ok_info = unsafe {
            GetVolumeInformationW(
                vol_w.as_ptr(),
                label_buf.as_mut_ptr(),
                label_buf.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut fs_flags,
                fs_buf.as_mut_ptr(),
                fs_buf.len() as u32,
            )
        };
        let label = if ok_info != 0 {
            wide_to_string(&label_buf)
        } else {
            String::new()
        };
        let file_system = if ok_info != 0 {
            wide_to_string(&fs_buf)
        } else {
            String::new()
        };
        const FILE_READ_ONLY_VOLUME: u32 = 0x0008_0000;
        let is_readonly = (fs_flags & FILE_READ_ONLY_VOLUME) != 0;

        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut free_total = 0u64;
        let ok_space = unsafe {
            GetDiskFreeSpaceExW(
                vol_w.as_ptr(),
                &mut free_avail,
                &mut total,
                &mut free_total,
            )
        };
        if ok_space == 0 {
            total = 0;
            free_total = 0;
        }

        let dt = unsafe { GetDriveTypeW(vol_w.as_ptr()) };
        let extent = query_volume_extent(&vol_guid);
        let is_boot = drive_letter.is_some() && drive_letter == sys_letter;
        let has_pagefile = drive_letter
            .map(|c| std::path::Path::new(&format!("{c}:\\pagefile.sys")).exists())
            .unwrap_or(false);

        let crypto = crypto_probe::probe_volume_or_partition_crypto(
            extent.map(|e| e.0).unwrap_or(0),
            extent.map(|e| e.1).unwrap_or(0),
            Some(&vol_guid),
        );
        let is_bitlocker = crypto.is_encrypted();
        let crypto_label = crypto.label();
        let has_vss_snapshots = vss_guids.contains(&vol_guid.to_ascii_lowercase());

        volumes.push(VolumeInfo {
            index: idx,
            volume_guid_path: vol_guid,
            mount_paths,
            drive_letter,
            label,
            file_system,
            total_bytes: total,
            free_bytes: free_total,
            drive_type: drive_type_label(dt).to_string(),
            disk_number: extent.map(|e| e.0),
            starting_offset: extent.map(|e| e.1),
            is_system: is_boot,
            is_boot,
            is_pagefile: has_pagefile,
            is_readonly,
            is_bitlocker,
            crypto_label,
            has_vss_snapshots,
        });
        idx += 1;

        name_buf.fill(0);
        if unsafe { FindNextVolumeW(find, name_buf.as_mut_ptr(), name_buf.len() as u32) } == 0 {
            break;
        }
    }
    unsafe {
        FindVolumeClose(find);
    }
    volumes.sort_by(|a, b| match (a.drive_letter, b.drive_letter) {
        (Some(la), Some(lb)) => la.cmp(&lb),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.index.cmp(&b.index),
    });
    for (i, v) in volumes.iter_mut().enumerate() {
        v.index = i as u32;
    }
    volumes
}

#[cfg(windows)]
pub fn enumerate_storage() -> SystemSnapshot {
    let admin = is_elevated();
    let sys_letter = system_drive_letter();
    let mut warnings = Vec::new();
    let vss_guids = if admin { win32_discovery::query_vss_volume_guids() } else { std::collections::HashSet::new() };
    let vhd_locs = if admin { win32_discovery::query_vhd_disk_locations() } else { std::collections::HashMap::new() };
    let volumes = enumerate_volumes(sys_letter, &vss_guids);
    let mut disks = Vec::new();

    let drive_nums = win32_discovery::discover_physical_drive_numbers();
    for disk_num in drive_nums {
        let path = format!("\\\\.\\PhysicalDrive{disk_num}");
        let handle = open_device(&path, true).or_else(|| open_device(&path, false));
        let Some(h) = handle else {
            continue;
        };

        let Some((size_bytes, sector_size)) = query_disk_geometry(h.0) else {
            continue;
        };
        let (vendor, product, serial, bus_type, is_removable) = query_storage_descriptor(h.0);
        let is_ssd = query_seek_penalty_is_ssd(h.0);
        let (is_offline, is_readonly) = query_disk_attributes(h.0);
        let (temp_c, temp_warn_c, temp_crit_c, temp_status) = win32_discovery::query_disk_temperature(h.0);
        let (style, disk_id, mut partitions) = query_drive_layout(h.0, disk_num);

        let mut is_system_disk = false;
        let mut is_boot_disk = false;
        let mut is_pagefile_disk = false;

        for p in &mut partitions {
            if p.type_label == "EFI System" {
                is_system_disk = true;
                p.is_system = true;
            }
            if let Some(vol) = volumes.iter().find(|v| {
                v.disk_number == Some(disk_num) && v.starting_offset == Some(p.starting_offset)
            }) {
                p.drive_letter = vol.drive_letter;
                p.mount_paths = vol.mount_paths.clone();
                p.is_bitlocker = vol.is_bitlocker;
                p.crypto_label = vol.crypto_label.clone();
                p.has_vss_snapshots = vol.has_vss_snapshots;
                p.volume_label = if vol.label.is_empty() {
                    None
                } else {
                    Some(vol.label.clone())
                };
                p.file_system = if vol.file_system.is_empty() {
                    None
                } else {
                    Some(vol.file_system.clone())
                };
                p.free_bytes = Some(vol.free_bytes);
                p.total_bytes = Some(vol.total_bytes);
                if vol.is_boot {
                    p.is_boot = true;
                    is_boot_disk = true;
                    is_system_disk = true;
                }
                if vol.is_pagefile {
                    is_pagefile_disk = true;
                }
                if vol.is_readonly {
                    p.is_readonly = true;
                }
            }
        }

        let vhd_backing_path = vhd_locs.get(&disk_num).cloned();
        let is_virtual = vhd_backing_path.is_some()
            || bus_type == crate::backend::model::BusKind::Virtual
            || product.to_ascii_lowercase().contains("virtual disk");
        let friendly_name = match (vendor.is_empty(), product.is_empty()) {
            (false, false) => format!("{vendor} {product}"),
            (true, false) => product,
            (false, true) => vendor.clone(),
            (true, true) => format!("PhysicalDrive{disk_num}"),
        };
        let gaps = compute_unallocated_gaps(disk_num, size_bytes, style.is_gpt(), &partitions);

        disks.push(DiskInfo {
            disk_number: disk_num,
            friendly_name,
            vendor,
            serial,
            bus_type,
            is_ssd,
            is_removable,
            is_virtual,
            size_bytes,
            sector_size,
            style,
            disk_id,
            is_offline,
            is_readonly,
            is_system_disk,
            is_boot_disk,
            is_pagefile_disk,
            temp_c,
            temp_warn_c,
            temp_crit_c,
            temp_status,
            vhd_backing_path,
            partitions,
            gaps,
        });
    }

    if !admin {
        warnings.push(
            "Kører uden Administrator-rettigheder: Nogle diske eller partitionsdetaljer kan være skjult, og alle ændringer er blokeret af Fang-værnet."
                .into(),
        );
    }

    SystemSnapshot {
        is_admin: admin,
        system_drive_letter: sys_letter,
        logical_drives_mask: unsafe { GetLogicalDrives() },
        disks,
        volumes,
        warnings,
        scanned_at: Local::now().format("%H:%M:%S").to_string(),
    }
}

#[cfg(not(windows))]
pub fn enumerate_storage() -> SystemSnapshot {
    SystemSnapshot {
        is_admin: false,
        system_drive_letter: None,
        logical_drives_mask: 0,
        disks: Vec::new(),
        volumes: Vec::new(),
        warnings: vec!["Win32 IOCTL-scanning er kun tilgængelig på Windows.".into()],
        scanned_at: Local::now().format("%H:%M:%S").to_string(),
    }
}
