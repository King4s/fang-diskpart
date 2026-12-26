//! Native Win32 IOCTL partition creation (MBR primary & GPT) without PowerShell/StorageWMI cache lag.

use crate::backend::model::NewPartitionKind;

#[cfg(windows)]
pub fn create_partition_native(
    disk_number: u32,
    kind: NewPartitionKind,
    offset_bytes: Option<u64>,
    size_bytes: Option<u64>,
) -> Result<u32, String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        DISK_GEOMETRY_EX, DRIVE_LAYOUT_INFORMATION_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
        IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_DISK_SET_DRIVE_LAYOUT_EX, PARTITION_INFORMATION_EX,
        PARTITION_STYLE_GPT, PARTITION_STYLE_MBR,
    };

    use crate::backend::win32_native_ops::{parse_guid_str, sanitize_zero_len_mbr_entries};
    use crate::verified::partition_math;

    const IOCTL_DISK_UPDATE_PROPERTIES: u32 = 0x0007_0140;

    struct ScopedHandle(HANDLE);
    impl Drop for ScopedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    // Remove stale 0-byte MBR ghost entries first.
    let _ = sanitize_zero_len_mbr_entries(disk_number);

    let path = format!("\\\\.\\PhysicalDrive{disk_number}");
    let wide: Vec<u16> = OsStr::new(&path).encode_wide().chain(Some(0)).collect();
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(format!("Kunne ikke åbne {path} (Win32 {}).", unsafe { GetLastError() }));
    }
    let guard = ScopedHandle(h);

    let mut geo_buf = vec![0u8; 256];
    let mut geo_ret = 0u32;
    if unsafe {
        DeviceIoControl(
            guard.0,
            IOCTL_DISK_GET_DRIVE_GEOMETRY_EX,
            std::ptr::null(),
            0,
            geo_buf.as_mut_ptr().cast(),
            geo_buf.len() as u32,
            &mut geo_ret,
            std::ptr::null_mut(),
        )
    } == 0
        || geo_ret < std::mem::size_of::<DISK_GEOMETRY_EX>() as u32
    {
        return Err("Kunne ikke læse diskgeometri.".into());
    }
    let geo = unsafe { &*(geo_buf.as_ptr().cast::<DISK_GEOMETRY_EX>()) };
    let sector_size = geo.Geometry.BytesPerSector.max(512) as u64;
    let disk_size = geo.DiskSize.max(0) as u64;

    let mut buf = vec![0u8; 64 * 1024];
    let mut ret = 0u32;
    if unsafe {
        DeviceIoControl(
            guard.0,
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
    let style = layout.PartitionStyle as i32;
    if style != PARTITION_STYLE_GPT && style != PARTITION_STYLE_MBR {
        return Err("Disken er RAW — konvertér den til GPT eller MBR først.".into());
    }
    let is_gpt = style == PARTITION_STYLE_GPT;
    let hdr_off = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let entry_sz = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let count = layout.PartitionCount as usize;

    // Collect occupied non-zero ranges & find free slot.
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut max_part_num = 0u32;
    let mut free_mbr_slot: Option<usize> = None;
    for i in 0..count {
        let off = hdr_off + i * entry_sz;
        if off + entry_sz > buf.len() {
            break;
        }
        let p = unsafe { &*(buf.as_ptr().add(off).cast::<PARTITION_INFORMATION_EX>()) };
        if p.PartitionLength > 0 {
            ranges.push((p.StartingOffset.max(0) as u64, p.PartitionLength as u64));
            if p.PartitionNumber > max_part_num {
                max_part_num = p.PartitionNumber;
            }
        } else if !is_gpt && i < 4 && free_mbr_slot.is_none() {
            free_mbr_slot = Some(i);
        }
    }
    ranges.sort_by_key(|(s, _)| *s);

    let reserve_end = if is_gpt { partition_math::GPT_RESERVE_BYTES } else { 0 };
    let usable_end = disk_size.saturating_sub(reserve_end);
    let usable_start = partition_math::align_up_u64(
        if is_gpt { partition_math::GPT_RESERVE_BYTES } else { sector_size },
        partition_math::ALIGN_1MIB,
    );

    // Find target (start, max_len) gap.
    let (target_start, gap_len) = if let Some(req_off) = offset_bytes {
        let aligned = partition_math::align_up_u64(req_off, partition_math::ALIGN_1MIB);
        let next_start = ranges
            .iter()
            .filter(|(s, _)| *s > aligned)
            .map(|(s, _)| *s)
            .min()
            .unwrap_or(usable_end);
        (aligned, next_start.saturating_sub(aligned))
    } else {
        let mut cursor = usable_start;
        let mut best: Option<(u64, u64)> = None;
        for (s, len) in &ranges {
            let aligned_c = partition_math::align_up_u64(cursor, partition_math::ALIGN_1MIB);
            if *s > aligned_c {
                let g = *s - aligned_c;
                if g >= partition_math::ALIGN_1MIB && best.map(|(_, b)| g > b).unwrap_or(true) {
                    best = Some((aligned_c, g));
                }
            }
            let end = s.saturating_add(*len);
            if end > cursor {
                cursor = end;
            }
        }
        let aligned_c = partition_math::align_up_u64(cursor, partition_math::ALIGN_1MIB);
        if usable_end > aligned_c {
            let g = usable_end - aligned_c;
            if g >= partition_math::ALIGN_1MIB && best.map(|(_, b)| g > b).unwrap_or(true) {
                best = Some((aligned_c, g));
            }
        }
        best.ok_or_else(|| "Ingen ledig uallokeret plads fundet (>= 1 MiB).".to_string())?
    };

    let raw_len = size_bytes.unwrap_or(gap_len).min(gap_len);
    let final_len = partition_math::align_down_u64(raw_len, sector_size);
    match partition_math::validate_partition_placement(target_start, final_len, disk_size, is_gpt, sector_size) {
        0 => {}
        2 => return Err("Partitionen skal være mindst 1 MiB.".into()),
        4 => return Err("Overlapper reserveret MBR/GPT header.".into()),
        5 => return Err("Partitionen rækker ud over diskens slutning.".into()),
        6 => return Err("Overskrider MBR 2 TiB-grænsen.".into()),
        c => return Err(format!("Ugyldig partitionsplacering (kode {c}).")),
    }
    for (rs, rl) in &ranges {
        if partition_math::ranges_overlap(target_start, final_len, *rs, *rl) {
            return Err("Ny partition overlapper en eksisterende partition.".into());
        }
    }

    let slot_idx = if is_gpt {
        if count >= 128 {
            return Err("GPT-tabellen har allerede 128 partitioner.".into());
        }
        count
    } else {
        free_mbr_slot.ok_or_else(|| "Alle 4 MBR primære slots er allerede i brug.".to_string())?
    };

    let off = hdr_off + slot_idx * entry_sz;
    if off + entry_sz > buf.len() {
        return Err("Layout-buffer for lille.".into());
    }
    let new_part_num = if is_gpt { max_part_num + 1 } else { (slot_idx as u32) + 1 };
    let new_bytes_len = hdr_off + (if is_gpt { slot_idx + 1 } else { count.max(4) }) * entry_sz;

    unsafe {
        std::ptr::write_bytes(buf.as_mut_ptr().add(off), 0, entry_sz);
        let p = &mut *(buf.as_mut_ptr().add(off).cast::<PARTITION_INFORMATION_EX>());
        p.PartitionStyle = layout.PartitionStyle as i32;
        p.StartingOffset = target_start as i64;
        p.PartitionLength = final_len as i64;
        p.PartitionNumber = new_part_num;
        p.RewritePartition = true;

        if is_gpt {
            let guid_str = match kind {
                NewPartitionKind::Primary => "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7",
                NewPartitionKind::Efi => "C12A7328-F81F-11D2-BA4B-00A0C93EC93B",
                NewPartitionKind::Msr => "E3C9E316-0B5C-4DB8-817D-F92DF00215AE",
            };
            p.Anonymous.Gpt.PartitionType = parse_guid_str(guid_str)?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1);
            let pid = now ^ ((disk_number as u128) << 80) ^ ((new_part_num as u128) << 48) ^ 0x5F21_9C43_0000_4000_8000_A1B2_C3D4_E5F6;
            p.Anonymous.Gpt.PartitionId = windows_sys::core::GUID::from_u128(pid);
            p.Anonymous.Gpt.Attributes = 0;
            layout.PartitionCount = (slot_idx + 1) as u32;
        } else {
            p.Anonymous.Mbr.PartitionType = match kind {
                NewPartitionKind::Primary => 0x07, // NTFS / exFAT
                NewPartitionKind::Efi => 0xEF,
                NewPartitionKind::Msr => 0x07,
            };
            p.Anonymous.Mbr.BootIndicator = false;
            p.Anonymous.Mbr.RecognizedPartition = true;
            p.Anonymous.Mbr.HiddenSectors = (target_start / sector_size) as u32;
            if layout.PartitionCount < 4 {
                layout.PartitionCount = 4;
            }
        }
    }

    let mut set_ret = 0u32;
    if unsafe {
        DeviceIoControl(
            guard.0,
            IOCTL_DISK_SET_DRIVE_LAYOUT_EX,
            buf.as_ptr().cast(),
            new_bytes_len as u32,
            std::ptr::null_mut(),
            0,
            &mut set_ret,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(format!("IOCTL_DISK_SET_DRIVE_LAYOUT_EX fejlede (Win32 {}).", unsafe { GetLastError() }));
    }

    let mut dummy = 0u32;
    unsafe {
        DeviceIoControl(guard.0, IOCTL_DISK_UPDATE_PROPERTIES, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut dummy, std::ptr::null_mut());
    }
    Ok(new_part_num)
}

#[cfg(not(windows))]
pub fn create_partition_native(
    _disk_number: u32,
    _kind: NewPartitionKind,
    _offset_bytes: Option<u64>,
    _size_bytes: Option<u64>,
) -> Result<u32, String> {
    Err("Kun tilgængelig på Windows.".into())
}
