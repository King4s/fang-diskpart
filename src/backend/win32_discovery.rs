use crate::backend::model::{RawGptEntry, RawSectorsSnapshot, gpt_type_label};
use crate::verified::{disk_safety, gpt_crc};

#[cfg(windows)]
use std::collections::BTreeSet;
#[cfg(windows)]
use std::ffi::OsStr;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
#[cfg(windows)]
use windows_sys::Win32::System::IO::DeviceIoControl;
#[cfg(windows)]
use windows_sys::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, GUID_DEVINTERFACE_DISK, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
    IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
    STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
    StorageDeviceTemperatureProperty,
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

/// Discovers all connected physical disk numbers via SetupAPI (GUID_DEVINTERFACE_DISK),
/// merged with 0..32 fallback so virtual/iSCSI/NVMe disks above #31 are never missed.
#[cfg(windows)]
pub fn discover_physical_drive_numbers() -> Vec<u32> {
    let mut numbers = BTreeSet::new();
    unsafe {
        let dev_info = SetupDiGetClassDevsW(
            &GUID_DEVINTERFACE_DISK,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if dev_info != (INVALID_HANDLE_VALUE as isize) && dev_info != 0 {
            let mut idx = 0u32;
            loop {
                let mut iface = SP_DEVICE_INTERFACE_DATA {
                    cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    InterfaceClassGuid: GUID_DEVINTERFACE_DISK,
                    Flags: 0,
                    Reserved: 0,
                };
                if SetupDiEnumDeviceInterfaces(
                    dev_info,
                    std::ptr::null(),
                    &GUID_DEVINTERFACE_DISK,
                    idx,
                    &mut iface,
                ) == 0
                {
                    break;
                }
                idx += 1;
                let mut req_size = 0u32;
                SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface,
                    std::ptr::null_mut(),
                    0,
                    &mut req_size,
                    std::ptr::null_mut(),
                );
                if req_size < 8 || req_size > 4096 {
                    continue;
                }
                let mut detail_buf = vec![0u8; req_size as usize];
                let detail = detail_buf
                    .as_mut_ptr()
                    .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface,
                    detail,
                    req_size,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) == 0
                {
                    continue;
                }
                let path_ptr = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
                let h = CreateFileW(
                    path_ptr,
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                );
                if h != INVALID_HANDLE_VALUE && !h.is_null() {
                    let _g = ScopedHandle(h);
                    let mut sdn = STORAGE_DEVICE_NUMBER::default();
                    let mut ret = 0u32;
                    if DeviceIoControl(
                        h,
                        IOCTL_STORAGE_GET_DEVICE_NUMBER,
                        std::ptr::null(),
                        0,
                        (&mut sdn as *mut STORAGE_DEVICE_NUMBER).cast(),
                        std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
                        &mut ret,
                        std::ptr::null_mut(),
                    ) != 0
                    {
                        numbers.insert(sdn.DeviceNumber);
                    }
                }
            }
            SetupDiDestroyDeviceInfoList(dev_info);
        }
    }
    for fallback in 0..32u32 {
        numbers.insert(fallback);
    }
    numbers.into_iter().collect()
}

#[cfg(not(windows))]
pub fn discover_physical_drive_numbers() -> Vec<u32> {
    Vec::new()
}

/// Queries StorageDeviceTemperatureProperty and classifies temperature using Fang.
#[cfg(windows)]
pub fn query_disk_temperature(h: HANDLE) -> (Option<i16>, Option<i16>, Option<i16>, u8) {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceTemperatureProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut buf = vec![0u8; 512];
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&query as *const STORAGE_PROPERTY_QUERY).cast(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || ret < std::mem::size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() as u32 {
        return (None, None, None, 0);
    }
    let desc = unsafe { &*(buf.as_ptr().cast::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>()) };
    if desc.InfoCount == 0 {
        return (None, None, None, 0);
    }
    let temp = desc.TemperatureInfo[0].Temperature;
    if !(-40..=150).contains(&temp) {
        return (None, None, None, 0);
    }
    let warn = if desc.WarningTemperature > 0 && desc.WarningTemperature <= 120 {
        Some(desc.WarningTemperature)
    } else {
        None
    };
    let crit = if desc.CriticalTemperature > 0 && desc.CriticalTemperature <= 150 {
        Some(desc.CriticalTemperature)
    } else {
        None
    };
    let status = disk_safety::classify_disk_temp_c(
        temp as i32,
        warn.unwrap_or(55) as i32,
        crit.unwrap_or(70) as i32,
    );
    (Some(temp), warn, crit, status)
}

/// Reads LBA 0 (MBR), LBA 1 (GPT header), LBA 2..33 (GPT entries) and backup GPT header read-only.
#[cfg(windows)]
pub fn read_raw_disk_headers(disk_number: u32) -> Result<RawSectorsSnapshot, String> {
    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let wide: Vec<u16> = OsStr::new(&path).encode_wide().chain(Some(0)).collect();
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("Kunne ikke åbne {path} til hex-læsning (kræver evt. Administrator)."));
    }
    let _g = ScopedHandle(h);
    let mut geo_buf = vec![0u8; 256];
    let mut ret = 0u32;
    let mut sector_size = 512u64;
    let mut disk_size = 0u64;
    if unsafe {
        DeviceIoControl(
            h,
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

    let read_len = (sector_size * 2).min(8192) as usize;
    let mut raw = vec![0u8; read_len];
    let mut read = 0u32;
    if unsafe { ReadFile(h, raw.as_mut_ptr().cast(), read_len as u32, &mut read, std::ptr::null_mut()) } == 0
        || (read as usize) < (sector_size as usize)
    {
        return Err(format!("Kunne ikke læse sektor 0/1 fra {path}."));
    }
    let ssz = sector_size as usize;
    let lba0 = raw[..ssz.min(4096)].to_vec();
    let lba1 = if (read as usize) >= ssz * 2 {
        raw[ssz..(ssz * 2).min(raw.len())].to_vec()
    } else {
        vec![0u8; 512]
    };

    let mbr_sig_ok = gpt_crc::verify_mbr_signature(&lba0);
    let gpt_magic_ok = gpt_crc::verify_gpt_header_magic(&lba1);
    let gpt_crc_ok = gpt_crc::verify_gpt_header_crc32(&lba1);
    let gpt_revision = gpt_crc::extract_gpt_revision(&lba1);
    let gpt_header_size = gpt_crc::extract_gpt_header_size(&lba1);
    let lba0_crc32 = gpt_crc::crc32_ieee_bytes(&lba0);
    let lba1_crc32 = gpt_crc::crc32_ieee_bytes(&lba1);

    let mut backup_gpt_valid = false;
    let mut primary_backup_match = false;
    let mut entries_crc_ok = false;
    let mut gpt_entries = Vec::new();

    if gpt_magic_ok {
        use windows_sys::Win32::Storage::FileSystem::{FILE_BEGIN, SetFilePointerEx};
        let entry_count = gpt_crc::extract_gpt_entry_count(&lba1).min(128) as usize;
        let entry_size = gpt_crc::extract_gpt_entry_size(&lba1).max(128).min(512) as usize;
        let expected_e_crc = gpt_crc::extract_gpt_entries_crc32(&lba1);
        let arr_bytes = (entry_count * entry_size).min(65536);
        if arr_bytes > 0 && arr_bytes % ssz == 0 {
            let mut ebuf = vec![0u8; arr_bytes];
            let mut pos = 0i64;
            let mut eread = 0u32;
            unsafe {
                SetFilePointerEx(h, (sector_size * 2) as i64, &mut pos, FILE_BEGIN);
                if ReadFile(h, ebuf.as_mut_ptr().cast(), arr_bytes as u32, &mut eread, std::ptr::null_mut()) != 0
                    && eread as usize == arr_bytes
                {
                    entries_crc_ok = gpt_crc::verify_gpt_entries_crc32(&ebuf, expected_e_crc);
                    for i in 0..entry_count {
                        let off = i * entry_size;
                        if off + 128 > ebuf.len() { break; }
                        let slice = &ebuf[off..off + 128];
                        if slice[0..16].iter().all(|&b| b == 0) { continue; }
                        let d1 = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
                        let d2 = u16::from_le_bytes([slice[4], slice[5]]);
                        let d3 = u16::from_le_bytes([slice[6], slice[7]]);
                        let g = format!(
                            "{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
                            slice[8], slice[9], slice[10], slice[11], slice[12], slice[13], slice[14], slice[15]
                        );
                        let first_lba = gpt_crc::extract_u64_le(slice, 32);
                        let last_lba = gpt_crc::extract_u64_le(slice, 40);
                        let attributes = gpt_crc::extract_u64_le(slice, 48);
                        let name_u16: Vec<u16> = slice[56..128]
                            .chunks_exact(2)
                            .map(|c| u16::from_le_bytes([c[0], c[1]]))
                            .take_while(|&u| u != 0)
                            .collect();
                        gpt_entries.push(RawGptEntry {
                            index: (i + 1) as u32,
                            name: String::from_utf16_lossy(&name_u16),
                            type_label: gpt_type_label(&g).to_string(),
                            first_lba,
                            last_lba,
                            attributes,
                        });
                    }
                }
            }
        }
        if disk_size >= sector_size * 2 {
            let mut backup_buf = vec![0u8; ssz.min(4096)];
            let mut pos = 0i64;
            let mut bread = 0u32;
            unsafe {
                SetFilePointerEx(h, (disk_size - sector_size) as i64, &mut pos, FILE_BEGIN);
                if ReadFile(h, backup_buf.as_mut_ptr().cast(), backup_buf.len() as u32, &mut bread, std::ptr::null_mut()) != 0
                    && bread as usize >= 92
                {
                    let b_slice = &backup_buf[..bread as usize];
                    backup_gpt_valid = gpt_crc::verify_gpt_header_crc32(b_slice);
                    primary_backup_match = gpt_crc::verify_gpt_primary_backup_match(&lba1, b_slice);
                }
            }
        }
    }

    Ok(RawSectorsSnapshot {
        disk_number,
        sector_size,
        lba0,
        lba1,
        mbr_sig_ok,
        gpt_magic_ok,
        gpt_crc_ok,
        backup_gpt_valid,
        primary_backup_match,
        entries_crc_ok,
        gpt_revision,
        gpt_header_size,
        lba0_crc32,
        lba1_crc32,
        gpt_entries,
    })
}

/// Queries live VSS shadow copy volume GUIDs in a single fast CIM call.
#[cfg(windows)]
pub fn query_vss_volume_guids() -> std::collections::HashSet<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-CimInstance -ClassName Win32_ShadowCopy -ErrorAction SilentlyContinue | ForEach-Object { $_.VolumeName }",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(out) = out else { return std::collections::HashSet::new(); };
    if !out.status.success() { return std::collections::HashSet::new(); }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Queries backing VHD/VHDX file paths for attached virtual disks.
#[cfg(windows)]
pub fn query_vhd_disk_locations() -> std::collections::HashMap<u32, String> {
    let mut map = std::collections::HashMap::new();
    for v in crate::backend::win32_vhd::list_attached_vhds() {
        if let Some(dn) = v.disk_number {
            map.insert(dn, v.path);
        }
    }
    map
}

#[cfg(windows)]
pub fn format_guid(g: &windows_sys::core::GUID) -> String {
    format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        g.data1, g.data2, g.data3,
        g.data4[0], g.data4[1], g.data4[2], g.data4[3],
        g.data4[4], g.data4[5], g.data4[6], g.data4[7],
    )
}

#[cfg(windows)]
pub fn bus_from_win32(bus_type: i32) -> crate::backend::model::BusKind {
    use crate::backend::model::BusKind;
    match bus_type {
        17 => BusKind::Nvme,
        11 => BusKind::Sata,
        1 => BusKind::Scsi,
        10 => BusKind::Sas,
        7 => BusKind::Usb,
        14 | 15 => BusKind::Virtual,
        12 | 13 => BusKind::Sd,
        _ => BusKind::Unknown,
    }
}

#[cfg(windows)]
pub fn drive_type_label(dt: u32) -> &'static str {
    match dt {
        2 => "Flytbar",
        3 => "Fast disk",
        4 => "Netværk",
        5 => "Optisk",
        6 => "RAM-disk",
        _ => "Ukendt",
    }
}

#[cfg(not(windows))]
pub fn read_raw_disk_headers(_disk_number: u32) -> Result<RawSectorsSnapshot, String> {
    Err("Kun tilgængelig på Windows.".into())
}
