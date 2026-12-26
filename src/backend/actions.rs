use crate::backend::model::{
    FileSystemType, NewPartitionKind, RiskLevel, VhdFormat, format_bytes,
};
use crate::verified::disk_safety;

#[derive(Debug, Clone)]
pub enum DiskAction {
    Rescan,
    OnlineDisk { disk_number: u32 },
    OfflineDisk { disk_number: u32 },
    SetDiskReadOnly { disk_number: u32, readonly: bool },
    ConvertDisk { disk_number: u32, target_gpt: bool },
    CleanDisk { disk_number: u32, zero_all: bool },
    CreatePartition {
        disk_number: u32,
        kind: NewPartitionKind,
        offset_bytes: Option<u64>,
        size_bytes: Option<u64>,
        drive_letter: Option<char>,
    },
    DeletePartition { disk_number: u32, partition_number: u32 },
    ExtendPartition {
        disk_number: u32,
        partition_number: u32,
        add_bytes: u64,
    },
    ShrinkPartition {
        disk_number: u32,
        partition_number: u32,
        shrink_bytes: u64,
        min_allowed_size: u64,
    },
    SetPartitionActive {
        disk_number: u32,
        partition_number: u32,
        active: bool,
    },
    SetPartitionType {
        disk_number: u32,
        partition_number: u32,
        gpt_type_guid: Option<String>,
        mbr_type: Option<u8>,
    },
    SetPartitionAttrs {
        disk_number: u32,
        partition_number: u32,
        readonly: bool,
        hidden: bool,
        no_auto_mount: bool,
    },
    AssignLetter {
        disk_number: u32,
        partition_number: u32,
        letter: char,
    },
    RemoveLetter {
        disk_number: u32,
        partition_number: u32,
        letter: char,
    },
    AssignMount {
        disk_number: u32,
        partition_number: u32,
        mount_dir: String,
    },
    RemoveMount {
        disk_number: u32,
        partition_number: u32,
        mount_dir: String,
    },
    FormatVolume {
        disk_number: u32,
        partition_number: u32,
        fs: FileSystemType,
        label: String,
        alloc_unit_bytes: u32,
        quick: bool,
    },
    SetVolumeLabel {
        disk_number: u32,
        partition_number: u32,
        label: String,
    },
    RestorePartitionTable {
        disk_number: u32,
        backup_path: String,
    },
    AttachVdisk { path: String, readonly: bool },
    DetachVdisk { path: String },
    CreateVdisk {
        path: String,
        size_mib: u64,
        dynamic: bool,
        format: VhdFormat,
        parent_path: Option<String>,
    },
    ExpandVdisk { path: String, new_size_mib: u64 },
    CompactVdisk { path: String },
}

impl DiskAction {
    pub fn op_code(&self) -> u8 {
        match self {
            Self::Rescan => disk_safety::OP_RESCAN,
            Self::OnlineDisk { .. } => disk_safety::OP_ONLINE,
            Self::OfflineDisk { .. } => disk_safety::OP_OFFLINE,
            Self::SetDiskReadOnly { readonly: true, .. } => disk_safety::OP_SET_READONLY,
            Self::SetDiskReadOnly { readonly: false, .. } => disk_safety::OP_CLEAR_READONLY,
            Self::ConvertDisk { target_gpt: true, .. } => disk_safety::OP_CONVERT_GPT,
            Self::ConvertDisk { target_gpt: false, .. } => disk_safety::OP_CONVERT_MBR,
            Self::CleanDisk { zero_all: false, .. } => disk_safety::OP_CLEAN_DISK,
            Self::CleanDisk { zero_all: true, .. } => disk_safety::OP_CLEAN_ALL,
            Self::CreatePartition { .. } => disk_safety::OP_CREATE_PART,
            Self::DeletePartition { .. } => disk_safety::OP_DELETE_PART,
            Self::ExtendPartition { .. } => disk_safety::OP_EXTEND_PART,
            Self::ShrinkPartition { .. } => disk_safety::OP_SHRINK_PART,
            Self::SetPartitionActive { active: true, .. } => disk_safety::OP_SET_ACTIVE,
            Self::SetPartitionActive { active: false, .. } => disk_safety::OP_SET_INACTIVE,
            Self::SetPartitionType { .. } => disk_safety::OP_SET_PART_ID,
            Self::SetPartitionAttrs { .. } => disk_safety::OP_SET_PART_ATTRS,
            Self::AssignLetter { .. } => disk_safety::OP_ASSIGN_LETTER,
            Self::RemoveLetter { .. } => disk_safety::OP_REMOVE_LETTER,
            Self::AssignMount { .. } => disk_safety::OP_ASSIGN_MOUNT,
            Self::RemoveMount { .. } => disk_safety::OP_REMOVE_MOUNT,
            Self::FormatVolume { .. } => disk_safety::OP_FORMAT_VOL,
            Self::SetVolumeLabel { .. } => disk_safety::OP_SET_LABEL,
            Self::RestorePartitionTable { .. } => disk_safety::OP_RESTORE_TABLE,
            Self::AttachVdisk { .. } => disk_safety::OP_ATTACH_VDISK,
            Self::DetachVdisk { .. } => disk_safety::OP_DETACH_VDISK,
            Self::CreateVdisk { .. } => disk_safety::OP_CREATE_VDISK,
            Self::ExpandVdisk { .. } => disk_safety::OP_EXPAND_VDISK,
            Self::CompactVdisk { .. } => disk_safety::OP_COMPACT_VDISK,
        }
    }

    pub fn target_disk_number(&self) -> Option<u32> {
        match self {
            Self::OnlineDisk { disk_number }
            | Self::OfflineDisk { disk_number }
            | Self::SetDiskReadOnly { disk_number, .. }
            | Self::ConvertDisk { disk_number, .. }
            | Self::CleanDisk { disk_number, .. }
            | Self::CreatePartition { disk_number, .. }
            | Self::DeletePartition { disk_number, .. }
            | Self::ExtendPartition { disk_number, .. }
            | Self::ShrinkPartition { disk_number, .. }
            | Self::SetPartitionActive { disk_number, .. }
            | Self::SetPartitionType { disk_number, .. }
            | Self::SetPartitionAttrs { disk_number, .. }
            | Self::AssignLetter { disk_number, .. }
            | Self::RemoveLetter { disk_number, .. }
            | Self::AssignMount { disk_number, .. }
            | Self::RemoveMount { disk_number, .. }
            | Self::FormatVolume { disk_number, .. }
            | Self::SetVolumeLabel { disk_number, .. }
            | Self::RestorePartitionTable { disk_number, .. } => Some(*disk_number),
            Self::Rescan
            | Self::AttachVdisk { .. }
            | Self::DetachVdisk { .. }
            | Self::CreateVdisk { .. }
            | Self::ExpandVdisk { .. }
            | Self::CompactVdisk { .. } => None,
        }
    }

    pub fn target_partition_number(&self) -> Option<u32> {
        match self {
            Self::DeletePartition { partition_number, .. }
            | Self::ExtendPartition { partition_number, .. }
            | Self::ShrinkPartition { partition_number, .. }
            | Self::SetPartitionActive { partition_number, .. }
            | Self::SetPartitionType { partition_number, .. }
            | Self::SetPartitionAttrs { partition_number, .. }
            | Self::AssignLetter { partition_number, .. }
            | Self::RemoveLetter { partition_number, .. }
            | Self::AssignMount { partition_number, .. }
            | Self::RemoveMount { partition_number, .. }
            | Self::FormatVolume { partition_number, .. }
            | Self::SetVolumeLabel { partition_number, .. } => Some(*partition_number),
            _ => None,
        }
    }

    pub fn title_da(&self) -> String {
        match self {
            Self::Rescan => "Genindlæs lager (RESCAN)".into(),
            Self::OnlineDisk { disk_number } => format!("Sæt Disk {disk_number} Online"),
            Self::OfflineDisk { disk_number } => format!("Sæt Disk {disk_number} Offline"),
            Self::SetDiskReadOnly { disk_number, readonly: true } => {
                format!("Sæt skrivebeskyttelse på Disk {disk_number}")
            }
            Self::SetDiskReadOnly { disk_number, readonly: false } => {
                format!("Fjern skrivebeskyttelse på Disk {disk_number}")
            }
            Self::ConvertDisk { disk_number, target_gpt } => {
                let st = if *target_gpt { "GPT" } else { "MBR" };
                format!("Konvertér Disk {disk_number} til {st}")
            }
            Self::CleanDisk { disk_number, zero_all: false } => {
                format!("Ryd partitionstabel på Disk {disk_number} (CLEAN)")
            }
            Self::CleanDisk { disk_number, zero_all: true } => {
                format!("Nulstil hele Disk {disk_number} (CLEAN ALL)")
            }
            Self::CreatePartition { disk_number, kind, .. } => {
                format!("Opret {} partition på Disk {disk_number}", kind.as_str())
            }
            Self::DeletePartition { disk_number, partition_number } => {
                format!("Slet Partition {partition_number} på Disk {disk_number}")
            }
            Self::ExtendPartition { disk_number, partition_number, add_bytes } => {
                format!("Udvid Disk {disk_number} Part {partition_number} (+{})", format_bytes(*add_bytes))
            }
            Self::ShrinkPartition { disk_number, partition_number, shrink_bytes, .. } => {
                format!("Formindsk Disk {disk_number} Part {partition_number} (-{})", format_bytes(*shrink_bytes))
            }
            Self::SetPartitionActive { disk_number, partition_number, active } => {
                let state = if *active { "aktiv" } else { "inaktiv" };
                format!("Marker Disk {disk_number} Part {partition_number} som {state}")
            }
            Self::SetPartitionType { disk_number, partition_number, .. } => {
                format!("Skift type-ID på Disk {disk_number} Part {partition_number}")
            }
            Self::SetPartitionAttrs { disk_number, partition_number, .. } => {
                format!("Opdatér attributter på Disk {disk_number} Part {partition_number}")
            }
            Self::AssignLetter { disk_number, partition_number, letter } => {
                format!("Tildel {letter}: til Disk {disk_number} Part {partition_number}")
            }
            Self::RemoveLetter { disk_number, partition_number, letter } => {
                format!("Fjern {letter}: fra Disk {disk_number} Part {partition_number}")
            }
            Self::AssignMount { disk_number, partition_number, mount_dir } => {
                format!("Montér Disk {disk_number} Part {partition_number} i {mount_dir}")
            }
            Self::RemoveMount { disk_number, partition_number, mount_dir } => {
                format!("Afmontér {mount_dir} fra Disk {disk_number} Part {partition_number}")
            }
            Self::FormatVolume { disk_number, partition_number, fs, label, .. } => {
                format!("Formatér Disk {disk_number} Part {partition_number} som {} ({label})", fs.as_str())
            }
            Self::SetVolumeLabel { disk_number, partition_number, label } => {
                format!("Skift label på Disk {disk_number} Part {partition_number} til \"{label}\"")
            }
            Self::RestorePartitionTable { disk_number, backup_path } => {
                format!("Gendan partitionstabel på Disk {disk_number} fra {backup_path}")
            }
            Self::AttachVdisk { path, .. } => format!("Tilslut virtuel disk: {path}"),
            Self::DetachVdisk { path } => format!("Frakobl virtuel disk: {path}"),
            Self::CreateVdisk { path, size_mib, format, parent_path, .. } => {
                if parent_path.is_some() {
                    format!("Opret differencing {}: {path}", format.as_str())
                } else {
                    format!("Opret {} ({size_mib} MiB): {path}", format.as_str())
                }
            }
            Self::ExpandVdisk { path, new_size_mib } => {
                format!("Udvid virtuel disk til {new_size_mib} MiB: {path}")
            }
            Self::CompactVdisk { path } => format!("Komprimér virtuel disk: {path}"),
        }
    }

    pub fn required_confirmation_phrase(&self) -> Option<String> {
        match self {
            Self::CleanDisk { disk_number, zero_all: true } => {
                Some(format!("CLEAN ALL DISK {disk_number}"))
            }
            Self::CleanDisk { disk_number, zero_all: false } => {
                Some(format!("CLEAN DISK {disk_number}"))
            }
            Self::DeletePartition { disk_number, partition_number } => {
                Some(format!("DELETE DISK {disk_number} PART {partition_number}"))
            }
            Self::FormatVolume { disk_number, partition_number, .. } => {
                Some(format!("FORMAT DISK {disk_number} PART {partition_number}"))
            }
            Self::ConvertDisk { disk_number, target_gpt } => {
                let st = if *target_gpt { "GPT" } else { "MBR" };
                Some(format!("CONVERT DISK {disk_number} {st}"))
            }
            Self::SetPartitionType { disk_number, partition_number, .. } => {
                Some(format!("SET ID DISK {disk_number} PART {partition_number}"))
            }
            Self::RestorePartitionTable { disk_number, .. } => {
                Some(format!("RESTORE DISK {disk_number}"))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActionValidation {
    pub guard_code: u8,
    pub risk: RiskLevel,
    pub allowed_to_execute: bool,
    pub is_dry_run_only: bool,
    pub hard_blocked: bool,
    pub vss_warning: bool,
    pub message_da: String,
    pub preview_commands: Vec<String>,
    pub confirmation_phrase: Option<String>,
}

#[derive(Debug, Clone)]
pub struct QueuedAction {
    pub id: u64,
    pub action: DiskAction,
}
