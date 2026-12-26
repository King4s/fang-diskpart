//! Native Win32 storage mutation operations (zero powershell.exe dependency):
//! mount points, drive letters, volume labels, disk attributes, create/clean style,
//! delete partition, active flag, GPT type GUID & attributes.

#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, DeleteVolumeMountPointW, FILE_BEGIN, FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FlushFileBuffers, OPEN_EXISTING, SetFilePointerEx, SetVolumeLabelW,
    SetVolumeMountPointW, WriteFile,
};
#[cfg(windows)]
use windows_sys::Win32::System::IO::DeviceIoControl;
#[cfg(windows)]
use windows_sys::Win32::System::Ioctl::{
    CREATE_DISK, CREATE_DISK_0, CREATE_DISK_GPT, CREATE_DISK_MBR, DRIVE_LAYOUT_INFORMATION_EX,
    DISK_GEOMETRY_EX, FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_DISK_CREATE_DISK,
    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
    IOCTL_DISK_SET_DISK_ATTRIBUTES, IOCTL_DISK_SET_DRIVE_LAYOUT_EX, PARTITION_INFORMATION_EX,
    PARTITION_STYLE_GPT, PARTITION_STYLE_MBR, PARTITION_STYLE_RAW, SET_DISK_ATTRIBUTES,
};

#[cfg(windows)]
const IOCTL_DISK_UPDATE_PROPERTIES: u32 = 0x0007_0140;
#[cfg(windows)]
const DISK_ATTRIBUTE_OFFLINE: u64 = 0x0000_0000_0000_0001;
#[cfg(windows)]
const DISK_ATTRIBUTE_READ_ONLY: u64 = 0x0000_0000_0000_0002;
#[cfg(windows)]
const GPT_BASIC_DATA_ATTRIBUTE_NO_DRIVE_LETTER: u64 = 0x8000_0000_0000_0000;
#[cfg(windows)]
const GPT_BASIC_DATA_ATTRIBUTE_HIDDEN: u64 = 0x4000_0000_0000_0000;
#[cfg(windows)]
const GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY: u64 = 0x1000_0000_0000_0000;

#[cfg(windows)]
struct ScopedHandle(HANDLE);
#[cfg(windows)]
impl Drop for ScopedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0); }
        }
    }
}

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
fn open_rw(path: &str, write_through: bool) -> Result<ScopedHandle, String> {
    let w = to_wide(path);
    let flags = if write_through { FILE_FLAG_WRITE_THROUGH } else { 0 };
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            flags,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("Kunne ikke åbne {path} (Win32 {}).", unsafe { GetLastError() }));
    }
    Ok(ScopedHandle(h))
}

#[cfg(windows)]
fn update_disk_props(h: HANDLE) {
    let mut ret = 0u32;
    unsafe {
        DeviceIoControl(
            h,
            IOCTL_DISK_UPDATE_PROPERTIES,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(windows)]
pub fn parse_guid_str(s: &str) -> Result<windows_sys::core::GUID, String> {
    let clean = s.trim().trim_matches(|c| c == '{' || c == '}');
    let parts: Vec<&str> = clean.split('-').collect();
    if parts.len() != 5 {
        return Err(format!("Ugyldig GUID: '{s}'"));
    }
    let data1 = u32::from_str_radix(parts[0], 16).map_err(|_| format!("Ugyldig GUID: '{s}'"))?;
    let data2 = u16::from_str_radix(parts[1], 16).map_err(|_| format!("Ugyldig GUID: '{s}'"))?;
    let data3 = u16::from_str_radix(parts[2], 16).map_err(|_| format!("Ugyldig GUID: '{s}'"))?;
    let d4_hi = parts[3];
    let d4_lo = parts[4];
    if d4_hi.len() != 4 || d4_lo.len() != 12 {
        return Err(format!("Ugyldig GUID-længde: '{s}'"));
    }
    let mut data4 = [0u8; 8];
    for i in 0..2 {
        data4[i] = u8::from_str_radix(&d4_hi[i * 2..i * 2 + 2], 16)
            .map_err(|_| format!("Ugyldig GUID: '{s}'"))?;
    }
    for i in 0..6 {
        data4[2 + i] = u8::from_str_radix(&d4_lo[i * 2..i * 2 + 2], 16)
            .map_err(|_| format!("Ugyldig GUID: '{s}'"))?;
    }
    Ok(windows_sys::core::GUID {
        data1,
        data2,
        data3,
        data4,
    })
}

#[cfg(windows)]
pub fn assign_mount_point_native(volume_guid_path: &str, mount_path: &str) -> Result<String, String> {
    let mut mp = mount_path.trim().to_string();
    if !mp.ends_with('\\') {
        mp.push('\\');
    }
    let mut vg = volume_guid_path.trim().to_string();
    if !vg.ends_with('\\') {
        vg.push('\\');
    }
    let mp_w = to_wide(&mp);
    let vg_w = to_wide(&vg);
    if unsafe { SetVolumeMountPointW(mp_w.as_ptr(), vg_w.as_ptr()) } == 0 {
        return Err(format!("SetVolumeMountPointW fejlede for {mp} (Win32 {}).", unsafe { GetLastError() }));
    }
    Ok(format!("Monterede volumen på {mp} via native Win32."))
}

#[cfg(windows)]
pub fn remove_mount_point_native(mount_path: &str) -> Result<String, String> {
    let mut mp = mount_path.trim().to_string();
    if !mp.ends_with('\\') {
        mp.push('\\');
    }
    let mp_w = to_wide(&mp);
    if unsafe { DeleteVolumeMountPointW(mp_w.as_ptr()) } == 0 {
        return Err(format!("DeleteVolumeMountPointW fejlede for {mp} (Win32 {}).", unsafe { GetLastError() }));
    }
    Ok(format!("Fjernede monteringspunkt {mp} via native Win32."))
}

#[cfg(windows)]
pub fn set_volume_label_native(root_path: &str, label: &str) -> Result<String, String> {
    let mut root = root_path.trim().to_string();
    if !root.ends_with('\\') {
        root.push('\\');
    }
    let root_w = to_wide(&root);
    let lbl_w = to_wide(label);
    let ptr = if label.is_empty() { std::ptr::null() } else { lbl_w.as_ptr() };
    if unsafe { SetVolumeLabelW(root_w.as_ptr(), ptr) } == 0 {
        return Err(format!("SetVolumeLabelW fejlede for {root} (Win32 {}).", unsafe { GetLastError() }));
    }
    Ok(format!("Satte label \"{label}\" på {root} via native Win32."))
}

#[cfg(windows)]
pub fn set_disk_attributes_native(
    disk_number: u32,
    offline: Option<bool>,
    readonly: Option<bool>,
) -> Result<String, String> {
    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let h = open_rw(&path, false)?;
    let mut attrs = 0u64;
    let mut mask = 0u64;
    if let Some(off) = offline {
        mask |= DISK_ATTRIBUTE_OFFLINE;
        if off {
            attrs |= DISK_ATTRIBUTE_OFFLINE;
        }
    }
    if let Some(ro) = readonly {
        mask |= DISK_ATTRIBUTE_READ_ONLY;
        if ro {
            attrs |= DISK_ATTRIBUTE_READ_ONLY;
        }
    }
    let req = SET_DISK_ATTRIBUTES {
        Version: std::mem::size_of::<SET_DISK_ATTRIBUTES>() as u32,
        Persist: true,
        Reserved1: [0; 3],
        Attributes: attrs,
        AttributesMask: mask,
        Reserved2: [0; 4],
    };
    let mut ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_SET_DISK_ATTRIBUTES,
            (&req as *const SET_DISK_ATTRIBUTES).cast(),
            std::mem::size_of::<SET_DISK_ATTRIBUTES>() as u32,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!("IOCTL_DISK_SET_DISK_ATTRIBUTES fejlede (Win32 {}).", unsafe { GetLastError() }));
    }
    update_disk_props(h.0);
    Ok(format!("Opdaterede disk-attributter på Disk {disk_number} via native IOCTL."))
}

#[cfg(windows)]
pub fn create_disk_style_native(disk_number: u32, target_gpt: bool) -> Result<String, String> {
    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let h = open_rw(&path, false)?;
    let cd = if target_gpt {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(1);
        let guid_u128 = now ^ ((disk_number as u128) << 96) ^ 0x4A1B_8C2D_0000_4000_8000_F0E1_D2C3_B4A5;
        CREATE_DISK {
            PartitionStyle: PARTITION_STYLE_GPT,
            Anonymous: CREATE_DISK_0 {
                Gpt: CREATE_DISK_GPT {
                    DiskId: windows_sys::core::GUID::from_u128(guid_u128),
                    MaxPartitionCount: 128,
                },
            },
        }
    } else {
        let sig = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0x1234_5678))
            ^ (disk_number.wrapping_mul(0x9E37_79B9));
        CREATE_DISK {
            PartitionStyle: PARTITION_STYLE_MBR,
            Anonymous: CREATE_DISK_0 {
                Mbr: CREATE_DISK_MBR { Signature: sig.max(1) },
            },
        }
    };
    let mut ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_CREATE_DISK,
            (&cd as *const CREATE_DISK).cast(),
            std::mem::size_of::<CREATE_DISK>() as u32,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!("IOCTL_DISK_CREATE_DISK fejlede (Win32 {}).", unsafe { GetLastError() }));
    }
    update_disk_props(h.0);
    let label = if target_gpt { "GPT" } else { "MBR" };
    Ok(format!("Konverterede/initialiserede Disk {disk_number} til {label} via native IOCTL."))
}

#[cfg(windows)]
pub fn lock_and_dismount_volume(volume_guid_path: &str) {
    let trimmed = volume_guid_path.trim_end_matches('\\');
    if let Ok(h) = open_rw(trimmed, false) {
        let mut ret = 0u32;
        unsafe {
            DeviceIoControl(h.0, FSCTL_LOCK_VOLUME, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut ret, std::ptr::null_mut());
            DeviceIoControl(h.0, FSCTL_DISMOUNT_VOLUME, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut ret, std::ptr::null_mut());
        }
    }
}

#[cfg(windows)]
pub fn clean_disk_native(disk_number: u32, volume_paths: &[String]) -> Result<String, String> {
    for vp in volume_paths {
        lock_and_dismount_volume(vp);
    }
    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let h = open_rw(&path, true)?;

    let mut geo_buf = vec![0u8; 256];
    let mut ret = 0u32;
    let mut disk_size = 0u64;
    let mut sector_size = 512u64;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            geo_buf.as_mut_ptr().cast(),
            geo_buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    } != 0
        && ret >= std::mem::size_of::<DISK_GEOMETRY_EX>() as u32
    {
        let geo = unsafe { &*(geo_buf.as_ptr().cast::<DISK_GEOMETRY_EX>()) };
        sector_size = geo.Geometry.BytesPerSector.max(512) as u64;
        disk_size = geo.DiskSize.max(0) as u64;
    }

    let raw_cd = CREATE_DISK {
        PartitionStyle: PARTITION_STYLE_RAW,
        Anonymous: CREATE_DISK_0::default(),
    };
    unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_CREATE_DISK,
            (&raw_cd as *const CREATE_DISK).cast(),
            std::mem::size_of::<CREATE_DISK>() as u32,
            std::ptr::null_mut(),
            0,
            &mut ret,
            std::ptr::null_mut(),
        );
    }

    // Zero first & last 34 sectors to remove protective MBR + primary/backup GPT cleanly.
    let region_len = (34 * sector_size).min(65536).min(disk_size) as usize;
    if region_len > 0 {
        let zeros = vec![0u8; region_len];
        let mut pos = 0i64;
        let mut written = 0u32;
        unsafe {
            SetFilePointerEx(h.0, 0, &mut pos, FILE_BEGIN);
            WriteFile(h.0, zeros.as_ptr().cast(), region_len as u32, &mut written, std::ptr::null_mut());
            if disk_size > region_len as u64 {
                let tail = disk_size - region_len as u64;
                SetFilePointerEx(h.0, tail as i64, &mut pos, FILE_BEGIN);
                WriteFile(h.0, zeros.as_ptr().cast(), region_len as u32, &mut written, std::ptr::null_mut());
            }
            FlushFileBuffers(h.0);
        }
    }
    update_disk_props(h.0);
    Ok(format!("Ryddede partitionstabel på Disk {disk_number} via native Win32 IOCTL."))
}

#[cfg(windows)]
fn modify_layout(
    disk_number: u32,
    mut f: impl FnMut(&mut PARTITION_INFORMATION_EX) -> Result<bool, String>,
) -> Result<(), String> {
    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let h = open_rw(&path, false)?;
    let mut buf = vec![0u8; 32 * 1024];
    let mut ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
            std::ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!("IOCTL_DISK_GET_DRIVE_LAYOUT_EX fejlede (Win32 {}).", unsafe { GetLastError() }));
    }
    let layout = unsafe { &mut *(buf.as_mut_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>()) };
    let count = layout.PartitionCount as usize;
    let hdr_off = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let entry_sz = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let mut touched = false;
    for i in 0..count {
        let off = hdr_off + i * entry_sz;
        if off + entry_sz > ret as usize {
            break;
        }
        let p = unsafe { &mut *(buf.as_mut_ptr().add(off).cast::<PARTITION_INFORMATION_EX>()) };
        if p.PartitionNumber > 0 && f(p)? {
            p.RewritePartition = true;
            touched = true;
        }
    }
    if !touched {
        return Err("Målpartitionen blev ikke fundet i diskens layout.".into());
    }
    let mut set_ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_SET_DRIVE_LAYOUT_EX,
            buf.as_ptr().cast(),
            ret,
            std::ptr::null_mut(),
            0,
            &mut set_ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!("IOCTL_DISK_SET_DRIVE_LAYOUT_EX fejlede (Win32 {}).", unsafe { GetLastError() }));
    }
    update_disk_props(h.0);
    Ok(())
}

#[cfg(windows)]
pub fn delete_partition_native(
    disk_number: u32,
    partition_number: u32,
    volume_guid: Option<&str>,
    drive_letter: Option<char>,
) -> Result<String, String> {
    if let Some(ch) = drive_letter {
        let _ = remove_mount_point_native(&format!("{}:\\", ch.to_ascii_uppercase()));
    }
    if let Some(vg) = volume_guid {
        lock_and_dismount_volume(vg);
    }

    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let h = open_rw(&path, false)?;
    let mut buf = vec![0u8; 32 * 1024];
    let mut ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
            std::ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!(
            "IOCTL_DISK_GET_DRIVE_LAYOUT_EX fejlede (Win32 {}).",
            unsafe { GetLastError() }
        ));
    }

    let layout = unsafe { &mut *(buf.as_mut_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>()) };
    let style = layout.PartitionStyle as i32;
    let count = layout.PartitionCount as usize;
    let hdr_off = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let entry_sz = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let mut target_idx = None;
    for i in 0..count {
        let off = hdr_off + i * entry_sz;
        if off + entry_sz > ret as usize {
            break;
        }
        let p = unsafe { &*(buf.as_ptr().add(off).cast::<PARTITION_INFORMATION_EX>()) };
        if p.PartitionNumber == partition_number {
            target_idx = Some(i);
            break;
        }
    }
    let Some(idx) = target_idx else {
        return Err("Målpartitionen blev ikke fundet i diskens layout.".into());
    };

    if style == PARTITION_STYLE_MBR {
        let off = hdr_off + idx * entry_sz;
        let p = unsafe { &mut *(buf.as_mut_ptr().add(off).cast::<PARTITION_INFORMATION_EX>()) };
        p.StartingOffset = 0;
        p.PartitionLength = 0;
        p.PartitionNumber = 0;
        p.RewritePartition = true;
        p.Anonymous.Mbr.PartitionType = 0;
        p.Anonymous.Mbr.BootIndicator = false;
        p.Anonymous.Mbr.RecognizedPartition = false;
        p.Anonymous.Mbr.HiddenSectors = 0;
    } else if style == PARTITION_STYLE_GPT {
        let valid_count = count.min((ret as usize).saturating_sub(hdr_off) / entry_sz);
        for j in idx..valid_count.saturating_sub(1) {
            let src_off = hdr_off + (j + 1) * entry_sz;
            let dst_off = hdr_off + j * entry_sz;
            unsafe {
                std::ptr::copy(buf.as_ptr().add(src_off), buf.as_mut_ptr().add(dst_off), entry_sz);
                let p = &mut *(buf.as_mut_ptr().add(dst_off).cast::<PARTITION_INFORMATION_EX>());
                p.RewritePartition = true;
            }
        }
        if valid_count > 0 {
            let last_off = hdr_off + (valid_count - 1) * entry_sz;
            unsafe {
                std::ptr::write_bytes(buf.as_mut_ptr().add(last_off), 0, entry_sz);
            }
            layout.PartitionCount = (valid_count - 1) as u32;
        }
    } else {
        return Err("Ukendt partitionsstil til sletning.".into());
    }

    let mut set_ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_SET_DRIVE_LAYOUT_EX,
            buf.as_ptr().cast(),
            ret,
            std::ptr::null_mut(),
            0,
            &mut set_ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!(
            "IOCTL_DISK_SET_DRIVE_LAYOUT_EX fejlede (Win32 {}).",
            unsafe { GetLastError() }
        ));
    }
    update_disk_props(h.0);
    Ok(format!("Slettede Partition {partition_number} på Disk {disk_number} via native IOCTL."))
}

/// Clears lingering 0-byte MBR entries that still carry a non-zero PartitionType
/// (so StorageWMI does not report LargestFreeExtent = 0 or a ghost partition).
#[cfg(windows)]
pub fn sanitize_zero_len_mbr_entries(disk_number: u32) -> Result<bool, String> {
    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let h = open_rw(&path, false)?;
    let mut buf = vec![0u8; 32 * 1024];
    let mut ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
            std::ptr::null(),
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!(
            "IOCTL_DISK_GET_DRIVE_LAYOUT_EX fejlede (Win32 {}).",
            unsafe { GetLastError() }
        ));
    }

    let layout = unsafe { &mut *(buf.as_mut_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>()) };
    if layout.PartitionStyle as i32 != PARTITION_STYLE_MBR {
        return Ok(false);
    }
    let count = layout.PartitionCount as usize;
    let hdr_off = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let entry_sz = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let mut cleaned = false;
    for i in 0..count {
        let off = hdr_off + i * entry_sz;
        if off + entry_sz > ret as usize {
            break;
        }
        let p = unsafe { &mut *(buf.as_mut_ptr().add(off).cast::<PARTITION_INFORMATION_EX>()) };
        let mbr_type = unsafe { p.Anonymous.Mbr.PartitionType };
        if p.PartitionLength == 0 && mbr_type != 0 {
            p.StartingOffset = 0;
            p.PartitionLength = 0;
            p.PartitionNumber = 0;
            p.RewritePartition = true;
            p.Anonymous.Mbr.PartitionType = 0;
            p.Anonymous.Mbr.BootIndicator = false;
            p.Anonymous.Mbr.RecognizedPartition = false;
            p.Anonymous.Mbr.HiddenSectors = 0;
            cleaned = true;
        }
    }
    if !cleaned {
        return Ok(false);
    }
    let mut set_ret = 0u32;
    if unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_DISK_SET_DRIVE_LAYOUT_EX,
            buf.as_ptr().cast(),
            ret,
            std::ptr::null_mut(),
            0,
            &mut set_ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!(
            "IOCTL_DISK_SET_DRIVE_LAYOUT_EX fejlede (Win32 {}).",
            unsafe { GetLastError() }
        ));
    }
    update_disk_props(h.0);
    Ok(true)
}

#[cfg(windows)]
pub fn set_partition_active_native(disk_number: u32, partition_number: u32, active: bool) -> Result<String, String> {
    modify_layout(disk_number, |p| {
        if p.PartitionStyle as i32 == PARTITION_STYLE_MBR {
            let m = unsafe { &mut p.Anonymous.Mbr };
            if p.PartitionNumber == partition_number {
                m.BootIndicator = active;
                return Ok(true);
            } else if active && m.BootIndicator {
                m.BootIndicator = false;
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    Ok(format!("Opdaterede aktiv-flag på Disk {disk_number} Part {partition_number} via native IOCTL."))
}

#[cfg(windows)]
pub fn set_partition_type_native(
    disk_number: u32,
    partition_number: u32,
    gpt_type_guid: Option<&str>,
    mbr_type: Option<u8>,
) -> Result<String, String> {
    let parsed_guid = match gpt_type_guid {
        Some(g) => Some(parse_guid_str(g)?),
        None => None,
    };
    modify_layout(disk_number, |p| {
        if p.PartitionNumber != partition_number {
            return Ok(false);
        }
        if p.PartitionStyle as i32 == PARTITION_STYLE_GPT {
            if let Some(g) = parsed_guid {
                p.Anonymous.Gpt.PartitionType = g;
                return Ok(true);
            }
            return Err("Angiv en gyldig GPT Type GUID.".into());
        } else if p.PartitionStyle as i32 == PARTITION_STYLE_MBR {
            if let Some(mt) = mbr_type {
                p.Anonymous.Mbr.PartitionType = mt;
                return Ok(true);
            }
            return Err("Angiv en gyldig MBR type-byte (f.eks. 0x07).".into());
        }
        Ok(false)
    })?;
    Ok(format!("Opdaterede partitionstype på Disk {disk_number} Part {partition_number} via native IOCTL."))
}

#[cfg(windows)]
pub fn set_partition_attrs_native(
    disk_number: u32,
    partition_number: u32,
    readonly: bool,
    hidden: bool,
    no_auto_mount: bool,
) -> Result<String, String> {
    modify_layout(disk_number, |p| {
        if p.PartitionNumber != partition_number {
            return Ok(false);
        }
        if p.PartitionStyle as i32 == PARTITION_STYLE_GPT {
            let attrs = unsafe { &mut p.Anonymous.Gpt.Attributes };
            let clear_mask = GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY
                | GPT_BASIC_DATA_ATTRIBUTE_HIDDEN
                | GPT_BASIC_DATA_ATTRIBUTE_NO_DRIVE_LETTER;
            *attrs &= !clear_mask;
            if readonly { *attrs |= GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY; }
            if hidden { *attrs |= GPT_BASIC_DATA_ATTRIBUTE_HIDDEN; }
            if no_auto_mount { *attrs |= GPT_BASIC_DATA_ATTRIBUTE_NO_DRIVE_LETTER; }
            return Ok(true);
        }
        Err("GPT-attributter gælder kun GPT-partitioner.".into())
    })?;
    Ok(format!("Opdaterede GPT-attributter på Disk {disk_number} Part {partition_number} via native IOCTL."))
}

#[cfg(not(windows))]
pub fn assign_mount_point_native(_: &str, _: &str) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn remove_mount_point_native(_: &str) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn set_volume_label_native(_: &str, _: &str) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn set_disk_attributes_native(_: u32, _: Option<bool>, _: Option<bool>) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn create_disk_style_native(_: u32, _: bool) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn clean_disk_native(_: u32, _: &[String]) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn delete_partition_native(_: u32, _: u32, _: Option<&str>, _: Option<char>) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn sanitize_zero_len_mbr_entries(_: u32) -> Result<bool, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn set_partition_active_native(_: u32, _: u32, _: bool) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn set_partition_type_native(_: u32, _: u32, _: Option<&str>, _: Option<u8>) -> Result<String, String> { Err("Kun Windows.".into()) }
#[cfg(not(windows))]
pub fn set_partition_attrs_native(_: u32, _: u32, _: bool, _: bool, _: bool) -> Result<String, String> { Err("Kun Windows.".into()) }
