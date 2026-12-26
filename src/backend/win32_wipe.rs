use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::backend::model::format_bytes;
use crate::verified::partition_math;

pub const DEFAULT_WIPE_CHUNK_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB

#[derive(Debug, Clone, Copy)]
pub struct WipeProgress {
    pub written_bytes: u64,
    pub total_bytes: u64,
    pub permille: u64,
    pub mb_per_sec: f64,
    pub eta_secs: Option<u64>,
}

/// Core Fang-verified zero-write loop with throughput (MB/s) and ETA calculation.
pub fn wipe_stream_zeroed<W: Write>(
    writer: &mut W,
    total_bytes: u64,
    chunk_size: u64,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(WipeProgress),
) -> Result<u64, String> {
    if total_bytes == 0 {
        return Err("Diskstørrelse er 0 bytes — intet at nulstille.".into());
    }
    let eff_chunk = chunk_size.max(512) as usize;
    let zeros = vec![0u8; eff_chunk];
    let mut offset = 0u64;
    let started = Instant::now();

    while offset < total_bytes {
        if cancel.load(Ordering::Relaxed) {
            return Err(format!(
                "Nulstilling afbrudt af bruger efter {} / {} ({:.1}%).",
                format_bytes(offset),
                format_bytes(total_bytes),
                (partition_math::compute_usage_permille(offset, total_bytes) as f64) / 10.0
            ));
        }

        let next_len = partition_math::next_wipe_chunk_len(offset, total_bytes, eff_chunk as u64);
        if next_len == 0 {
            break;
        }
        writer
            .write_all(&zeros[..next_len as usize])
            .map_err(|e| format!("Skrivning fejlede ved offset {offset} B: {e}"))?;
        offset = offset.saturating_add(next_len);
        let elapsed = started.elapsed().as_secs_f64().max(0.000_1);
        let bytes_per_sec = (offset as f64) / elapsed;
        let mb_per_sec = bytes_per_sec / (1024.0 * 1024.0);
        let eta_secs = if bytes_per_sec > 1.0 && offset < total_bytes {
            Some(((total_bytes - offset) as f64 / bytes_per_sec).ceil() as u64)
        } else {
            Some(0)
        };
        on_progress(WipeProgress {
            written_bytes: offset,
            total_bytes,
            permille: partition_math::compute_usage_permille(offset, total_bytes),
            mb_per_sec,
            eta_secs,
        });
    }

    writer
        .flush()
        .map_err(|e| format!("Flush fejlede efter nulstilling: {e}"))?;
    Ok(offset)
}

#[cfg(windows)]
pub fn zero_physical_disk(
    disk_number: u32,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(WipeProgress),
) -> Result<String, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_NO_BUFFERING, FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FlushFileBuffers, OPEN_EXISTING, WriteFile,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX};

    const IOCTL_DISK_UPDATE_PROPERTIES: u32 = 0x0007_0140;

    struct ScopedHandle(HANDLE);
    impl Drop for ScopedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe { CloseHandle(self.0); }
            }
        }
    }

    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let wide: Vec<u16> = OsStr::new(&path).encode_wide().chain(Some(0)).collect();
    // Try unbuffered direct I/O first for peak throughput; fall back to write-through.
    let mut h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        h = unsafe {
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
    }
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("Kunne ikke åbne {path} til sector-zeroing (Win32 {}).", unsafe { GetLastError() }));
    }
    let guard = ScopedHandle(h);

    let mut geo_buf = vec![0u8; 256];
    let mut returned = 0u32;
    let ok_geo = unsafe {
        DeviceIoControl(
            guard.0,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            geo_buf.as_mut_ptr().cast(),
            geo_buf.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok_geo == 0 || returned < std::mem::size_of::<DISK_GEOMETRY_EX>() as u32 {
        return Err(format!("Kunne ikke læse geometri for {path}."));
    }
    let geo = unsafe { &*(geo_buf.as_ptr().cast::<DISK_GEOMETRY_EX>()) };
    let sector_size = geo.Geometry.BytesPerSector.max(512) as u64;
    let raw_size = geo.DiskSize.max(0) as u64;
    let total_bytes = partition_math::align_down_u64(raw_size, sector_size);
    if total_bytes == 0 {
        return Err(format!("Disk {disk_number} rapporterer 0 sektorer."));
    }

    struct RawDiskWriter(HANDLE);
    impl Write for RawDiskWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut written = 0u32;
            let ok = unsafe {
                WriteFile(
                    self.0,
                    buf.as_ptr().cast(),
                    buf.len() as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                Err(std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32))
            } else {
                Ok(written as usize)
            }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            if unsafe { FlushFileBuffers(self.0) } == 0 {
                Err(std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32))
            } else {
                Ok(())
            }
        }
    }

    let aligned_chunk = partition_math::align_down_u64(DEFAULT_WIPE_CHUNK_BYTES, sector_size).max(sector_size);
    let mut writer = RawDiskWriter(guard.0);
    let wiped = wipe_stream_zeroed(&mut writer, total_bytes, aligned_chunk, cancel, |p| {
        on_progress(p);
    })?;

    let mut dummy = 0u32;
    unsafe {
        DeviceIoControl(
            guard.0,
            IOCTL_DISK_UPDATE_PROPERTIES,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut dummy,
            std::ptr::null_mut(),
        );
    }

    Ok(format!("Nulstillede {} ({wiped} bytes) på {path}.", format_bytes(wiped)))
}

#[cfg(not(windows))]
pub fn zero_physical_disk(
    _disk_number: u32,
    _cancel: &AtomicBool,
    _on_progress: impl FnMut(WipeProgress),
) -> Result<String, String> {
    Err("Native sector-zeroing er kun tilgængelig på Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wipe_stream_fills_all_bytes_with_zero() {
        let mut buf = Vec::new();
        let cancel = AtomicBool::new(false);
        let mut last = WipeProgress { written_bytes: 0, total_bytes: 0, permille: 0, mb_per_sec: 0.0, eta_secs: None };
        let written = wipe_stream_zeroed(&mut buf, 1300, 512, &cancel, |p| { last = p; })
            .expect("wipe should succeed");
        assert_eq!(written, 1300);
        assert_eq!(buf.len(), 1300);
        assert!(buf.iter().all(|&b| b == 0));
        assert_eq!(last.permille, 1000);
        assert_eq!(last.eta_secs, Some(0));
    }

    #[test]
    fn wipe_stream_honors_cancel_flag() {
        let mut buf = Vec::new();
        let cancel = AtomicBool::new(false);
        let res = wipe_stream_zeroed(&mut buf, 4096, 512, &cancel, |p| {
            if p.written_bytes >= 1024 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(res.is_err());
        assert_eq!(buf.len(), 1024);
    }
}
