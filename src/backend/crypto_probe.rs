//! Adapted from F:\AI-Projekter\discreaper\src\fs_probe\entropy.rs:
//! Detects BitLocker, LUKS, and high-entropy encrypted volumes/partitions (e.g. VeraCrypt/TrueCrypt).

pub const HIGH_ENTROPY_THRESHOLD: f64 = 7.85;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CryptoVerdict {
    None,
    BitLocker,
    Luks,
    HighEntropy(f64),
}

impl CryptoVerdict {
    pub fn is_encrypted(self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn label(self) -> Option<String> {
        match self {
            Self::None => None,
            Self::BitLocker => Some("BitLocker (-FVE-FS-)".into()),
            Self::Luks => Some("LUKS krypteret".into()),
            Self::HighEntropy(h) => Some(format!("Høj entropi ({h:.2}/8.00)")),
        }
    }
}

/// Computes Shannon entropy in bits/byte (`0.0` = constant, `8.0` = uniform random/encrypted).
pub fn shannon_entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut freq = [0usize; 256];
    for &b in data {
        freq[b as usize] += 1;
    }
    let len = data.len() as f64;
    let mut ent = 0.0;
    for &c in &freq {
        if c > 0 {
            let p = c as f64 / len;
            ent -= p * p.log2();
        }
    }
    ent
}

/// Inspects a boot sector or partition header for known encryption signatures or high entropy.
pub fn probe_partition_crypto(buf: &[u8]) -> CryptoVerdict {
    if buf.len() < 16 {
        return CryptoVerdict::None;
    }
    if &buf[3..11] == b"-FVE-FS-" {
        return CryptoVerdict::BitLocker;
    }
    if &buf[0..6] == b"LUKS\xBA\xBE" {
        return CryptoVerdict::Luks;
    }
    // Ignore well-known unencrypted filesystem/executable headers before entropy scoring.
    let is_known_plain = &buf[3..7] == b"NTFS"
        || &buf[3..8] == b"EXFAT"
        || (buf.len() >= 90 && &buf[82..87] == b"FAT32")
        || (buf.len() >= 62 && &buf[54..59] == b"FAT16")
        || (buf.len() >= 62 && &buf[54..59] == b"FAT12")
        || buf.starts_with(b"MZ")
        || buf.starts_with(b"\x7FELF")
        || buf.starts_with(b"%PDF")
        || buf.starts_with(b"MSDOS");
    if is_known_plain {
        return CryptoVerdict::None;
    }
    let ent = shannon_entropy(buf);
    if ent >= HIGH_ENTROPY_THRESHOLD {
        CryptoVerdict::HighEntropy(ent)
    } else {
        CryptoVerdict::None
    }
}

/// Reads the first 2048 bytes of a volume GUID path or raw partition offset read-only and classifies crypto.
#[cfg(windows)]
pub fn probe_volume_or_partition_crypto(
    disk_number: u32,
    starting_offset: u64,
    volume_guid_path: Option<&str>,
) -> CryptoVerdict {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_BEGIN, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
        SetFilePointerEx,
    };

    let (target, seek_off) = if let Some(vg) = volume_guid_path {
        (vg.trim_end_matches('\\').to_string(), 0u64)
    } else {
        (format!("\\\\.\\PhysicalDrive{disk_number}"), starting_offset)
    };
    let wide: Vec<u16> = OsStr::new(&target).encode_wide().chain(Some(0)).collect();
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
        return CryptoVerdict::None;
    }
    let mut buf = [0u8; 2048];
    let mut read = 0u32;
    let ok = unsafe {
        if seek_off > 0 {
            let mut pos = 0i64;
            SetFilePointerEx(h, seek_off as i64, &mut pos, FILE_BEGIN);
        }
        let r = ReadFile(h, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read, std::ptr::null_mut());
        CloseHandle(h);
        r
    };
    if ok == 0 || read < 16 {
        CryptoVerdict::None
    } else {
        probe_partition_crypto(&buf[..read as usize])
    }
}

#[cfg(not(windows))]
pub fn probe_volume_or_partition_crypto(
    _disk_number: u32,
    _starting_offset: u64,
    _volume_guid_path: Option<&str>,
) -> CryptoVerdict {
    CryptoVerdict::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_bitlocker_luks_plain_and_high_entropy() {
        let mut bl = [0u8; 512];
        bl[3..11].copy_from_slice(b"-FVE-FS-");
        assert_eq!(probe_partition_crypto(&bl), CryptoVerdict::BitLocker);

        let mut luks = [0u8; 512];
        luks[0..6].copy_from_slice(b"LUKS\xBA\xBE");
        assert_eq!(probe_partition_crypto(&luks), CryptoVerdict::Luks);

        let mut ntfs = [0u8; 512];
        ntfs[3..7].copy_from_slice(b"NTFS");
        assert_eq!(probe_partition_crypto(&ntfs), CryptoVerdict::None);

        let zeros = [0u8; 512];
        assert_eq!(probe_partition_crypto(&zeros), CryptoVerdict::None);

        let mut rand_like = [0u8; 512];
        for (i, b) in rand_like.iter_mut().enumerate() {
            *b = (i & 0xFF) as u8;
        }
        assert!(matches!(probe_partition_crypto(&rand_like), CryptoVerdict::HighEntropy(_)));
    }
}
