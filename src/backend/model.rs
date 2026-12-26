use serde::{Deserialize, Serialize};

use crate::verified::disk_safety;
use crate::verified::partition_math;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartitionStyle {
    Gpt,
    Mbr,
    Raw,
}

impl PartitionStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gpt => "GPT",
            Self::Mbr => "MBR",
            Self::Raw => "RAW",
        }
    }

    pub fn is_gpt(self) -> bool {
        matches!(self, Self::Gpt)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileSystemType {
    Ntfs,
    Fat32,
    ExFat,
    ReFs,
}

impl FileSystemType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ntfs => "NTFS",
            Self::Fat32 => "FAT32",
            Self::ExFat => "exFAT",
            Self::ReFs => "ReFS",
        }
    }

    pub fn fang_code(self) -> u8 {
        match self {
            Self::Ntfs => partition_math::FS_NTFS,
            Self::Fat32 => partition_math::FS_FAT32,
            Self::ExFat => partition_math::FS_EXFAT,
            Self::ReFs => partition_math::FS_REFS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NewPartitionKind {
    Primary,
    Efi,
    Msr,
}

impl NewPartitionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Efi => "EFI System",
            Self::Msr => "MSR (Reserved)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VhdFormat {
    Vhd,
    Vhdx,
}

impl VhdFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vhd => "VHD",
            Self::Vhdx => "VHDX",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BusKind {
    Nvme,
    Sata,
    Scsi,
    Sas,
    Usb,
    Virtual,
    Sd,
    Unknown,
}

impl BusKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nvme => "NVMe",
            Self::Sata => "SATA",
            Self::Scsi => "SCSI",
            Self::Sas => "SAS",
            Self::Usb => "USB",
            Self::Virtual => "Virtual",
            Self::Sd => "SD",
            Self::Unknown => "Ukendt",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskLevel {
    Safe,
    Caution,
    Destructive,
    Critical,
}

impl RiskLevel {
    pub fn from_fang(code: u8) -> Self {
        match code {
            disk_safety::RISK_SAFE => Self::Safe,
            disk_safety::RISK_CAUTION => Self::Caution,
            disk_safety::RISK_DESTRUCTIVE => Self::Destructive,
            _ => Self::Critical,
        }
    }

    pub fn label_da(self) -> &'static str {
        match self {
            Self::Safe => "Sikker",
            Self::Caution => "Forsigtig",
            Self::Destructive => "Destruktiv",
            Self::Critical => "Kritisk",
        }
    }

    #[allow(dead_code)]
    pub fn label_en(self) -> &'static str {
        match self {
            Self::Safe => "Safe",
            Self::Caution => "Caution",
            Self::Destructive => "Destructive",
            Self::Critical => "Critical",
        }
    }

    pub fn requires_phrase(self) -> bool {
        matches!(self, Self::Destructive | Self::Critical)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartitionInfo {
    pub disk_number: u32,
    pub partition_number: u32,
    pub starting_offset: u64,
    pub length: u64,
    pub type_label: String,
    pub type_id: String,
    pub partition_guid: Option<String>,
    pub gpt_attributes: u64,
    pub mbr_type: Option<u8>,
    pub is_bootable: bool,
    pub is_system: bool,
    pub is_boot: bool,
    pub is_hidden: bool,
    pub is_readonly: bool,
    pub is_bitlocker: bool,
    pub crypto_label: Option<String>,
    pub has_vss_snapshots: bool,
    pub drive_letter: Option<char>,
    pub mount_paths: Vec<String>,
    pub volume_label: Option<String>,
    pub file_system: Option<String>,
    pub free_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnallocatedGap {
    pub disk_number: u32,
    pub starting_offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub disk_number: u32,
    pub friendly_name: String,
    pub vendor: String,
    pub serial: String,
    pub bus_type: BusKind,
    pub is_ssd: Option<bool>,
    pub is_removable: bool,
    pub is_virtual: bool,
    pub size_bytes: u64,
    pub sector_size: u64,
    pub style: PartitionStyle,
    pub disk_id: String,
    pub is_offline: bool,
    pub is_readonly: bool,
    pub is_system_disk: bool,
    pub is_boot_disk: bool,
    pub is_pagefile_disk: bool,
    pub temp_c: Option<i16>,
    pub temp_warn_c: Option<i16>,
    pub temp_crit_c: Option<i16>,
    pub temp_status: u8,
    pub vhd_backing_path: Option<String>,
    pub partitions: Vec<PartitionInfo>,
    pub gaps: Vec<UnallocatedGap>,
}

impl DiskInfo {
    pub fn is_protected(&self) -> bool {
        self.is_system_disk || self.is_boot_disk || self.is_pagefile_disk
    }

    pub fn media_label(&self) -> &'static str {
        if self.is_virtual {
            "VHD/VHDX"
        } else if self.is_removable {
            "Flytbar"
        } else {
            match self.is_ssd {
                Some(true) => "SSD",
                Some(false) => "HDD",
                None => "Disk",
            }
        }
    }

    pub fn total_allocated_bytes(&self) -> u64 {
        self.partitions
            .iter()
            .fold(0u64, |acc, p| acc.saturating_add(p.length))
    }

    pub fn total_free_gap_bytes(&self) -> u64 {
        self.gaps
            .iter()
            .fold(0u64, |acc, g| acc.saturating_add(g.length))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeInfo {
    pub index: u32,
    pub volume_guid_path: String,
    pub mount_paths: Vec<String>,
    pub drive_letter: Option<char>,
    pub label: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub drive_type: String,
    pub disk_number: Option<u32>,
    pub starting_offset: Option<u64>,
    pub is_system: bool,
    pub is_boot: bool,
    pub is_pagefile: bool,
    pub is_readonly: bool,
    pub is_bitlocker: bool,
    pub crypto_label: Option<String>,
    pub has_vss_snapshots: bool,
}

impl VolumeInfo {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.free_bytes)
    }

    pub fn usage_permille(&self) -> u64 {
        partition_math::compute_usage_permille(self.used_bytes(), self.total_bytes)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub is_admin: bool,
    pub system_drive_letter: Option<char>,
    pub logical_drives_mask: u32,
    pub disks: Vec<DiskInfo>,
    pub volumes: Vec<VolumeInfo>,
    pub warnings: Vec<String>,
    pub scanned_at: String,
}

impl SystemSnapshot {
    pub fn find_disk(&self, disk_number: u32) -> Option<&DiskInfo> {
        self.disks.iter().find(|d| d.disk_number == disk_number)
    }

    pub fn used_drive_letter_mask(&self) -> u32 {
        let mut mask = self.logical_drives_mask;
        for vol in &self.volumes {
            if let Some(ch) = vol.drive_letter {
                let u = ch.to_ascii_uppercase() as u8;
                if (65..=90).contains(&u) {
                    mask |= 1u32 << (u - 65);
                }
            }
        }
        for disk in &self.disks {
            for part in &disk.partitions {
                if let Some(ch) = part.drive_letter {
                    let u = ch.to_ascii_uppercase() as u8;
                    if (65..=90).contains(&u) {
                        mask |= 1u32 << (u - 65);
                    }
                }
            }
        }
        mask
    }

    pub fn next_free_letter(&self) -> Option<char> {
        let code = disk_safety::next_free_drive_letter(self.used_drive_letter_mask());
        if code == 0 { None } else { Some(code as char) }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: String,
    pub title: String,
    pub risk: RiskLevel,
    pub dry_run: bool,
    pub success: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRecord {
    pub path: String,
    pub disk_number: u32,
    pub disk_size_bytes: u64,
    pub sector_size: u64,
    pub style: String,
    pub created_at: String,
    pub head_crc32: u32,
    pub tail_crc32: u32,
    pub head_bytes_b64: String,
    pub tail_bytes_b64: String,
    #[serde(skip)]
    pub crc_valid: bool,
}

#[derive(Debug, Clone)]
pub struct RawGptEntry {
    pub index: u32,
    pub name: String,
    pub type_label: String,
    pub first_lba: u64,
    pub last_lba: u64,
    pub attributes: u64,
}

#[derive(Debug, Clone)]
pub struct RawSectorsSnapshot {
    pub disk_number: u32,
    pub sector_size: u64,
    pub lba0: Vec<u8>,
    pub lba1: Vec<u8>,
    pub mbr_sig_ok: bool,
    pub gpt_magic_ok: bool,
    pub gpt_crc_ok: bool,
    pub backup_gpt_valid: bool,
    pub primary_backup_match: bool,
    pub entries_crc_ok: bool,
    pub gpt_revision: u32,
    pub gpt_header_size: u32,
    pub lba0_crc32: u32,
    pub lba1_crc32: u32,
    pub gpt_entries: Vec<RawGptEntry>,
}

#[derive(Debug, Clone, Copy)]
pub struct ResizeBounds {
    pub min_bytes: u64,
    pub max_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct AttachedVhdInfo {
    pub path: String,
    pub disk_number: Option<u32>,
    pub size_bytes: u64,
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    const TIB: f64 = GIB * 1024.0;
    let b = bytes as f64;
    if b >= TIB {
        format!("{:.2} TiB", b / TIB)
    } else if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn gpt_type_label(guid: &str) -> &'static str {
    match guid.to_ascii_uppercase().as_str() {
        "C12A7328-F81F-11D2-BA4B-00A0C93EC93B" => "EFI System",
        "E3C9E316-0B5C-4DB8-817D-F92DF00215AE" => "MSR (Reserved)",
        "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7" => "Basic Data",
        "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC" => "Recovery",
        "5808C8AA-7E8F-42E0-85D2-E1E90434CFB3" => "LDM Metadata",
        "AF9B60A0-1431-4F62-BC68-3311714A69AD" => "LDM Data",
        "0FC63DAF-8483-4772-8E79-3D69D8477DE4" => "Linux Filesystem",
        "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F" => "Linux Swap",
        "37A08982-F11C-4150-AE8C-F06C92D99A51" => "Storage Spaces",
        _ => "GPT Partition",
    }
}

pub fn mbr_type_label(t: u8) -> &'static str {
    match t {
        0x00 => "Tom",
        0x01 => "FAT12",
        0x04 | 0x06 | 0x0E => "FAT16",
        0x05 | 0x0F => "Extended",
        0x07 => "NTFS / exFAT",
        0x0B | 0x0C => "FAT32",
        0x11 | 0x17 => "Hidden FAT/NTFS",
        0x27 => "Windows Recovery",
        0x42 => "LDM Dynamic",
        0x82 => "Linux Swap",
        0x83 => "Linux",
        0xEE => "GPT Protective",
        0xEF => "EFI System",
        _ => "MBR Partition",
    }
}

pub fn compute_unallocated_gaps(
    disk_number: u32,
    disk_size_bytes: u64,
    is_gpt: bool,
    partitions: &[PartitionInfo],
) -> Vec<UnallocatedGap> {
    let mut sorted: Vec<(u64, u64)> = partitions
        .iter()
        .filter(|p| p.length > 0)
        .map(|p| (p.starting_offset, p.length))
        .collect();
    sorted.sort_by_key(|(s, _)| *s);

    let reserve_start = if is_gpt {
        partition_math::GPT_RESERVE_BYTES
    } else {
        partition_math::SECTOR_512
    };
    let reserve_end = if is_gpt {
        partition_math::GPT_RESERVE_BYTES
    } else {
        0
    };
    let usable_end = disk_size_bytes.saturating_sub(reserve_end);
    let mut cursor = reserve_start;
    let mut gaps = Vec::new();

    for (start, len) in sorted {
        let aligned_cursor = partition_math::align_up_u64(cursor, partition_math::ALIGN_1MIB);
        let check_start = if aligned_cursor > 0 && aligned_cursor <= start {
            aligned_cursor
        } else {
            cursor
        };
        if start > check_start {
            let gap_len = start - check_start;
            if gap_len >= partition_math::ALIGN_1MIB {
                gaps.push(UnallocatedGap {
                    disk_number,
                    starting_offset: check_start,
                    length: gap_len,
                });
            }
        }
        let end = start.saturating_add(len);
        if end > cursor {
            cursor = end;
        }
    }

    if usable_end > cursor {
        let aligned_cursor = partition_math::align_up_u64(cursor, partition_math::ALIGN_1MIB);
        let tail_start = if aligned_cursor > 0 && aligned_cursor <= usable_end {
            aligned_cursor
        } else {
            cursor
        };
        let tail_len = usable_end - tail_start;
        if tail_len >= partition_math::ALIGN_1MIB {
            gaps.push(UnallocatedGap {
                disk_number,
                starting_offset: tail_start,
                length: tail_len,
            });
        }
    }
    gaps
}
