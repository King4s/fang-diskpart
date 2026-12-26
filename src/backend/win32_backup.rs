use std::fs;
use std::path::Path;

use chrono::Local;

use crate::backend::model::BackupRecord;
use crate::backend::persistence::backups_dir;
use crate::verified::gpt_crc;

const RESERVE_SECTORS: u64 = 34;

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn hex_decode(hex: &str) -> Result<Vec<u8>, String> {
    if hex.len() % 2 != 0 {
        return Err("Ugyldig hex-længde i backup.".into());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).map_err(|e| e.to_string())?;
        let val = u8::from_str_radix(pair, 16).map_err(|e| e.to_string())?;
        out.push(val);
        i += 2;
    }
    Ok(out)
}

pub fn verify_backup_record(rec: &BackupRecord) -> Result<(Vec<u8>, Vec<u8>), String> {
    let head = hex_decode(&rec.head_bytes_b64)?;
    let tail = hex_decode(&rec.tail_bytes_b64)?;
    if head.len() > 65536 || tail.len() > 65536 {
        return Err("Backup-størrelse overstiger Fang CRC32-grænse (64 KiB).".into());
    }
    let h_crc = gpt_crc::crc32_ieee_bytes(&head);
    let t_crc = gpt_crc::crc32_ieee_bytes(&tail);
    if h_crc != rec.head_crc32 {
        return Err(format!(
            "Head CRC32-mismatch (forventet 0x{:08X}, beregnet 0x{h_crc:08X}) — backup kan være korrupt!",
            rec.head_crc32
        ));
    }
    if t_crc != rec.tail_crc32 {
        return Err(format!(
            "Tail CRC32-mismatch (forventet 0x{:08X}, beregnet 0x{t_crc:08X}) — backup kan være korrupt!",
            rec.tail_crc32
        ));
    }
    Ok((head, tail))
}

pub fn list_backups() -> Vec<BackupRecord> {
    let dir = backups_dir();
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut rec) = serde_json::from_str::<BackupRecord>(&raw) {
                rec.path = path.to_string_lossy().to_string();
                rec.crc_valid = verify_backup_record(&rec).is_ok();
                list.push(rec);
            }
        }
    }
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    list
}

#[cfg(windows)]
pub fn backup_partition_table(disk_number: u32) -> Result<BackupRecord, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_BEGIN, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
        SetFilePointerEx,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX};

    struct ScopedHandle(HANDLE);
    impl Drop for ScopedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(self.0); }
            }
        }
    }

    let dev_path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let wide: Vec<u16> = OsStr::new(&dev_path).encode_wide().chain(Some(0)).collect();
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
        return Err(format!("Kunne ikke åbne {dev_path} (Win32 {}).", unsafe { GetLastError() }));
    }
    let guard = ScopedHandle(h);

    let mut geo_buf = vec![0u8; 256];
    let mut ret = 0u32;
    let ok_geo = unsafe {
        DeviceIoControl(
            guard.0,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            geo_buf.as_mut_ptr().cast(),
            geo_buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    if ok_geo == 0 || ret < std::mem::size_of::<DISK_GEOMETRY_EX>() as u32 {
        return Err("Kunne ikke læse diskgeometri til backup.".into());
    }
    let geo = unsafe { &*(geo_buf.as_ptr().cast::<DISK_GEOMETRY_EX>()) };
    let sector_size = geo.Geometry.BytesPerSector.max(512) as u64;
    let disk_size = geo.DiskSize.max(0) as u64;
    let region_len = (RESERVE_SECTORS * sector_size).min(65536).min(disk_size) as usize;
    let mut head = vec![0u8; region_len];
    let mut read = 0u32;
    if unsafe { ReadFile(guard.0, head.as_mut_ptr().cast(), region_len as u32, &mut read, std::ptr::null_mut()) } == 0 {
        return Err("Kunne ikke læse første 34 sektorer.".into());
    }
    head.truncate(read as usize);

    let tail_off = disk_size.saturating_sub(region_len as u64);
    let mut new_pos = 0i64;
    unsafe { SetFilePointerEx(guard.0, tail_off as i64, &mut new_pos, FILE_BEGIN); }
    let mut tail = vec![0u8; region_len];
    read = 0;
    if unsafe { ReadFile(guard.0, tail.as_mut_ptr().cast(), region_len as u32, &mut read, std::ptr::null_mut()) } == 0 {
        return Err("Kunne ikke læse sidste 34 sektorer.".into());
    }
    tail.truncate(read as usize);

    let style = if tail.len() >= 512 && gpt_crc::verify_gpt_header_magic(&head[sector_size as usize..]) {
        "GPT".into()
    } else if gpt_crc::verify_mbr_signature(&head) {
        "MBR".into()
    } else {
        "RAW".into()
    };

    let head_crc32 = gpt_crc::crc32_ieee_bytes(&head);
    let tail_crc32 = gpt_crc::crc32_ieee_bytes(&tail);
    let ts = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let file_path = backups_dir().join(format!("disk{disk_number}_{ts}.json"));
    let rec = BackupRecord {
        path: file_path.to_string_lossy().to_string(),
        disk_number,
        disk_size_bytes: disk_size,
        sector_size,
        style,
        created_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        head_crc32,
        tail_crc32,
        head_bytes_b64: hex_encode(&head),
        tail_bytes_b64: hex_encode(&tail),
        crc_valid: true,
    };
    let json = serde_json::to_string_pretty(&rec).map_err(|e| e.to_string())?;
    fs::write(&file_path, json).map_err(|e| format!("Kunne ikke gemme backup: {e}"))?;
    Ok(rec)
}

#[cfg(windows)]
pub fn restore_partition_table(disk_number: u32, backup_path: &str) -> Result<String, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_BEGIN, FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FlushFileBuffers, OPEN_EXISTING, SetFilePointerEx, WriteFile,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const IOCTL_DISK_UPDATE_PROPERTIES: u32 = 0x0007_0140;

    let raw = fs::read_to_string(Path::new(backup_path))
        .map_err(|e| format!("Kunne ikke læse backup-fil: {e}"))?;
    let rec: BackupRecord = serde_json::from_str(&raw)
        .map_err(|e| format!("Ugyldig backup-JSON: {e}"))?;
    let (head, tail) = verify_backup_record(&rec)?;

    struct ScopedHandle(HANDLE);
    impl Drop for ScopedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(self.0); }
            }
        }
    }

    let dev_path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let wide: Vec<u16> = OsStr::new(&dev_path).encode_wide().chain(Some(0)).collect();
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_WRITE_THROUGH,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("Kunne ikke åbne {dev_path} (Win32 {}).", unsafe { GetLastError() }));
    }
    let guard = ScopedHandle(h);

    let mut written = 0u32;
    let mut pos = 0i64;
    unsafe { SetFilePointerEx(guard.0, 0, &mut pos, FILE_BEGIN); }
    if unsafe { WriteFile(guard.0, head.as_ptr().cast(), head.len() as u32, &mut written, std::ptr::null_mut()) } == 0 {
        return Err(format!("Skrivning af head-sektorer fejlede (Win32 {}).", unsafe { GetLastError() }));
    }
    let tail_off = rec.disk_size_bytes.saturating_sub(tail.len() as u64);
    unsafe { SetFilePointerEx(guard.0, tail_off as i64, &mut pos, FILE_BEGIN); }
    if unsafe { WriteFile(guard.0, tail.as_ptr().cast(), tail.len() as u32, &mut written, std::ptr::null_mut()) } == 0 {
        return Err(format!("Skrivning af tail-sektorer fejlede (Win32 {}).", unsafe { GetLastError() }));
    }
    unsafe {
        FlushFileBuffers(guard.0);
        let mut dummy = 0u32;
        DeviceIoControl(guard.0, IOCTL_DISK_UPDATE_PROPERTIES, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut dummy, std::ptr::null_mut());
    }
    Ok(format!(
        "Gendannede {} partitionstabel på Disk {disk_number} (Fang CRC32 verificeret: 0x{:08X} / 0x{:08X}).",
        rec.style, rec.head_crc32, rec.tail_crc32
    ))
}

#[cfg(not(windows))]
pub fn backup_partition_table(_disk_number: u32) -> Result<BackupRecord, String> {
    Err("Kun tilgængelig på Windows.".into())
}
#[cfg(not(windows))]
pub fn restore_partition_table(_disk_number: u32, _backup_path: &str) -> Result<String, String> {
    Err("Kun tilgængelig på Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_crc32_roundtrip_and_tamper_detection() {
        let head = vec![0xAAu8; 512];
        let tail = vec![0x55u8; 512];
        let mut rec = BackupRecord {
            path: "test.json".into(),
            disk_number: 1,
            disk_size_bytes: 1024 * 1024,
            sector_size: 512,
            style: "MBR".into(),
            created_at: "2026-12-26".into(),
            head_crc32: gpt_crc::crc32_ieee_bytes(&head),
            tail_crc32: gpt_crc::crc32_ieee_bytes(&tail),
            head_bytes_b64: hex_encode(&head),
            tail_bytes_b64: hex_encode(&tail),
            crc_valid: true,
        };
        assert!(verify_backup_record(&rec).is_ok());
        rec.head_bytes_b64.replace_range(0..2, "bb");
        assert!(verify_backup_record(&rec).is_err());
    }
}
