use std::process::Command;
use std::sync::atomic::AtomicBool;

use crate::backend::actions::{ActionValidation, DiskAction, QueuedAction};
use crate::backend::model::{
    PartitionStyle, ResizeBounds, RiskLevel, SystemSnapshot, VhdFormat,
    format_bytes,
};
use crate::backend::{
    sys_utils, win32_backup, win32_native_ops, win32_partition_create, win32_vhd, win32_wipe,
};
use crate::verified::{disk_safety, partition_math, plan_queue};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

pub fn build_preview_commands(action: &DiskAction) -> Vec<String> {
    match action {
        DiskAction::Rescan => vec!["[native Win32] SetupAPI + IOCTL rescan".into()],
        DiskAction::OnlineDisk { disk_number } => {
            vec![format!("[native IOCTL] IOCTL_DISK_SET_DISK_ATTRIBUTES Disk {disk_number} Online")]
        }
        DiskAction::OfflineDisk { disk_number } => {
            vec![format!("[native IOCTL] IOCTL_DISK_SET_DISK_ATTRIBUTES Disk {disk_number} Offline")]
        }
        DiskAction::SetDiskReadOnly { disk_number, readonly } => {
            vec![format!(
                "[native IOCTL] IOCTL_DISK_SET_DISK_ATTRIBUTES Disk {disk_number} ReadOnly={readonly}"
            )]
        }
        DiskAction::ConvertDisk { disk_number, target_gpt } => {
            let style = if *target_gpt { "GPT" } else { "MBR" };
            vec![format!(
                "[native IOCTL] IOCTL_DISK_CREATE_DISK Disk {disk_number} PartitionStyle={style}"
            )]
        }
        DiskAction::CleanDisk { disk_number, zero_all } => {
            let mut cmds = vec![format!(
                "[native IOCTL] FSCTL_LOCK/DISMOUNT + IOCTL_DISK_CREATE_DISK(RAW) Disk {disk_number} + zero 34 head/tail sektorer"
            )];
            if *zero_all {
                cmds.push(format!(
                    "[native Win32] Sector-zeroing: \\\\.\\PhysicalDrive{disk_number} (4 MiB ubufret)"
                ));
            }
            cmds
        }
        DiskAction::CreatePartition {
            disk_number,
            kind,
            offset_bytes,
            size_bytes,
            drive_letter,
        } => {
            let sz_txt = size_bytes.map(format_bytes).unwrap_or_else(|| "maks ledig".into());
            let off_txt = offset_bytes.map(|o| format!(" @ {o} B")).unwrap_or_default();
            let mut cmds = vec![format!(
                "[native IOCTL] IOCTL_DISK_SET_DRIVE_LAYOUT_EX Disk {disk_number} {} ({sz_txt}{off_txt})",
                kind.as_str()
            )];
            if let Some(letter) = drive_letter {
                cmds.push(format!(
                    "Update-HostStorageCache; Set-Partition -DiskNumber {disk_number} -NewDriveLetter {}",
                    letter.to_ascii_uppercase()
                ));
            }
            cmds
        }
        DiskAction::DeletePartition {
            disk_number,
            partition_number,
        } => vec![format!(
            "[native IOCTL] FSCTL_LOCK/DISMOUNT + IOCTL_DISK_SET_DRIVE_LAYOUT_EX Disk {disk_number} Part {partition_number}"
        )],
        DiskAction::ExtendPartition {
            disk_number,
            partition_number,
            add_bytes,
        } => vec![format!(
            "Update-HostStorageCache; $p = Get-Partition -DiskNumber {disk_number} -PartitionNumber {partition_number}; Resize-Partition -DiskNumber {disk_number} -PartitionNumber {partition_number} -Size ($p.Size + {add_bytes})"
        )],
        DiskAction::ShrinkPartition {
            disk_number,
            partition_number,
            shrink_bytes,
            ..
        } => vec![format!(
            "Update-HostStorageCache; $p = Get-Partition -DiskNumber {disk_number} -PartitionNumber {partition_number}; Resize-Partition -DiskNumber {disk_number} -PartitionNumber {partition_number} -Size ($p.Size - {shrink_bytes})"
        )],
        DiskAction::SetPartitionActive {
            disk_number,
            partition_number,
            active,
        } => vec![format!(
            "[native IOCTL] IOCTL_DISK_SET_DRIVE_LAYOUT_EX Disk {disk_number} Part {partition_number} BootIndicator={active}"
        )],
        DiskAction::SetPartitionType {
            disk_number,
            partition_number,
            gpt_type_guid,
            mbr_type,
        } => vec![format!(
            "[native IOCTL] SetPartitionType Disk {disk_number} Part {partition_number} GPT={:?} MBR={:?}",
            gpt_type_guid, mbr_type
        )],
        DiskAction::SetPartitionAttrs {
            disk_number,
            partition_number,
            readonly,
            hidden,
            no_auto_mount,
        } => vec![format!(
            "[native IOCTL] SetPartitionAttrs Disk {disk_number} Part {partition_number} RO={readonly} Hidden={hidden} NoAutoMount={no_auto_mount}"
        )],
        DiskAction::AssignLetter {
            disk_number,
            partition_number,
            letter,
        } => vec![format!(
            "[native Win32] SetVolumeMountPointW {letter}:\\ (Disk {disk_number} Part {partition_number})"
        )],
        DiskAction::RemoveLetter {
            disk_number,
            partition_number,
            letter,
        } => vec![format!(
            "[native Win32] DeleteVolumeMountPointW {letter}:\\ (Disk {disk_number} Part {partition_number})"
        )],
        DiskAction::AssignMount {
            disk_number,
            partition_number,
            mount_dir,
        } => vec![format!(
            "[native Win32] SetVolumeMountPointW {} (Disk {disk_number} Part {partition_number})",
            mount_dir
        )],
        DiskAction::RemoveMount {
            disk_number,
            partition_number,
            mount_dir,
        } => vec![format!(
            "[native Win32] DeleteVolumeMountPointW {} (Disk {disk_number} Part {partition_number})",
            mount_dir
        )],
        DiskAction::FormatVolume {
            disk_number,
            partition_number,
            fs,
            label,
            alloc_unit_bytes,
            quick,
        } => {
            let mut cmd = format!(
                "Update-HostStorageCache; Get-Partition -DiskNumber {disk_number} -PartitionNumber {partition_number} | Format-Volume -FileSystem {} -Confirm:$false",
                fs.as_str()
            );
            if !label.is_empty() {
                cmd.push_str(&format!(" -NewFileSystemLabel {}", ps_quote(label)));
            }
            if *alloc_unit_bytes > 0 {
                cmd.push_str(&format!(" -AllocationUnitSize {alloc_unit_bytes}"));
            }
            if !quick {
                cmd.push_str(" -Full");
            }
            vec![cmd]
        }
        DiskAction::SetVolumeLabel {
            disk_number,
            partition_number,
            label,
        } => vec![format!(
            "[native Win32] SetVolumeLabelW \"{label}\" (Disk {disk_number} Part {partition_number})"
        )],
        DiskAction::RestorePartitionTable {
            disk_number,
            backup_path,
        } => vec![format!(
            "[native Win32] Verify Fang CRC32 + write 34 head/tail sektorer til Disk {disk_number} fra {backup_path}"
        )],
        DiskAction::AttachVdisk { path, readonly } => {
            let mode = if *readonly { "READ_ONLY" } else { "READ_WRITE" };
            vec![format!(
                "[virtdisk.dll] OpenVirtualDisk + AttachVirtualDisk ({mode}): {}",
                ps_quote(path)
            )]
        }
        DiskAction::DetachVdisk { path } => vec![format!(
            "[virtdisk.dll] OpenVirtualDisk + DetachVirtualDisk: {}",
            ps_quote(path)
        )],
        DiskAction::CreateVdisk {
            path,
            size_mib,
            dynamic,
            format,
            parent_path,
        } => {
            if let Some(pp) = parent_path.as_deref().filter(|s| !s.trim().is_empty()) {
                vec![format!(
                    "[virtdisk.dll] CreateVirtualDisk (Differencing {}, parent={}): {}",
                    format.as_str(),
                    ps_quote(pp),
                    ps_quote(path)
                )]
            } else {
                let kind = if *dynamic { "Dynamic" } else { "Fixed" };
                vec![format!(
                    "[virtdisk.dll] CreateVirtualDisk ({} {kind}, {size_mib} MiB): {}",
                    format.as_str(),
                    ps_quote(path)
                )]
            }
        }
        DiskAction::ExpandVdisk { path, new_size_mib } => vec![format!(
            "[virtdisk.dll] ExpandVirtualDisk ({new_size_mib} MiB): {}",
            ps_quote(path)
        )],
        DiskAction::CompactVdisk { path } => {
            vec![format!("[virtdisk.dll] CompactVirtualDisk: {}", ps_quote(path))]
        }
    }
}

fn guard_message_da(code: u8) -> &'static str {
    match code {
        disk_safety::GUARD_ALLOW => "Fang-værn: Handlingen er godkendt.",
        disk_safety::GUARD_DRY_RUN => "Dry-Run aktiv: Ingen ændringer udføres på disken.",
        disk_safety::GUARD_NEED_ADMIN => "Blokeret: Kræver Administrator-rettigheder.",
        disk_safety::GUARD_BLOCK_PROTECTED_DISK => {
            "Blokeret af Fang-værn: System-, boot- og pagefile-diske er beskyttet."
        }
        disk_safety::GUARD_BLOCK_READONLY => {
            "Blokeret af Fang-værn: Disken er skrivebeskyttet (Read-Only)."
        }
        disk_safety::GUARD_BLOCK_OFFLINE => {
            "Blokeret af Fang-værn: Disken er offline. Sæt den online først."
        }
        disk_safety::GUARD_BLOCK_UNCONFIRMED => {
            "Afventer eksplicit bekræftelsesfrase før udførelse."
        }
        disk_safety::GUARD_BLOCK_BITLOCKER => {
            "Blokeret af Fang-værn: Volumen er BitLocker-krypteret/låst (-FVE-FS-)."
        }
        _ => "Blokeret: Ukendt operation.",
    }
}

fn extra_param_validation(action: &DiskAction, snapshot: &SystemSnapshot) -> Option<String> {
    match action {
        DiskAction::AssignLetter { letter, .. } => {
            match disk_safety::validate_drive_letter(*letter as u8, snapshot.used_drive_letter_mask()) {
                1 => Some(format!("Ugyldigt drevbogstav: '{letter}'")),
                2 => Some(format!("Drevbogstavet {letter}: er allerede i brug.")),
                _ => None,
            }
        }
        DiskAction::AssignMount { mount_dir, .. } | DiskAction::RemoveMount { mount_dir, .. } => {
            if mount_dir.len() > 256 {
                return Some("Monteringssti er for lang.".into());
            }
            match disk_safety::validate_mount_path_ascii(mount_dir.as_bytes()) {
                1 => Some("Monteringssti skal være mellem 4 og 240 tegn.".into()),
                2 => Some("Monteringssti skal starte med X:\\ (f.eks. C:\\Mounts\\Data).".into()),
                3 => Some("Monteringssti indeholder ugyldige tegn.".into()),
                _ => None,
            }
        }
        DiskAction::ConvertDisk { disk_number, target_gpt } => {
            let disk = snapshot.find_disk(*disk_number)?;
            match partition_math::validate_convert_style(*target_gpt, disk.size_bytes, disk.partitions.len() as u32) {
                1 => Some("Disken skal være tom (0 partitioner) før konvertering mellem GPT og MBR.".into()),
                2 => Some("Disken er større end 2 TiB og kan ikke konverteres til MBR.".into()),
                _ => None,
            }
        }
        DiskAction::CreatePartition { disk_number, offset_bytes, size_bytes, drive_letter, .. } => {
            let disk = snapshot.find_disk(*disk_number)?;
            if disk.style == PartitionStyle::Raw {
                return Some("Disken er RAW — konvertér den til GPT eller MBR først.".into());
            }
            if let Some(ch) = drive_letter {
                if disk_safety::validate_drive_letter(*ch as u8, snapshot.used_drive_letter_mask()) != 0 {
                    return Some(format!("Drevbogstavet {ch}: er ugyldigt eller optaget."));
                }
            }
            if let (Some(off), Some(sz)) = (offset_bytes, size_bytes) {
                match partition_math::validate_partition_placement(*off, *sz, disk.size_bytes, disk.style.is_gpt(), disk.sector_size) {
                    1 => return Some("Ugyldig sektorstørrelse.".into()),
                    2 => return Some("Partitionen skal være mindst 1 MiB.".into()),
                    3 => return Some("Start-offset er ikke sektor-justeret.".into()),
                    4 => return Some("Overlapper reserveret MBR/GPT header-område.".into()),
                    5 => return Some("Partitionen rækker ud over diskens slutning.".into()),
                    6 => return Some("Overskrider MBR 2 TiB-grænsen.".into()),
                    _ => {}
                }
                for existing in &disk.partitions {
                    if partition_math::ranges_overlap(*off, *sz, existing.starting_offset, existing.length) {
                        return Some(format!("Overlapper eksisterende Partition {}.", existing.partition_number));
                    }
                }
            }
            None
        }
        DiskAction::ExtendPartition { disk_number, partition_number, add_bytes } => {
            let disk = snapshot.find_disk(*disk_number)?;
            let part = disk.partitions.iter().find(|p| p.partition_number == *partition_number)?;
            let part_end = part.starting_offset.saturating_add(part.length);
            let next_start = disk
                .partitions
                .iter()
                .filter(|p| p.starting_offset >= part_end)
                .map(|p| p.starting_offset)
                .min()
                .unwrap_or(disk.size_bytes.saturating_sub(if disk.style.is_gpt() { partition_math::GPT_RESERVE_BYTES } else { 0 }));
            match partition_math::validate_extend_size(part.length, *add_bytes, next_start.saturating_sub(part_end)) {
                1 => Some("Udvidelsesstørrelsen skal være større end 0.".into()),
                2 => Some("Ikke nok sammenhængende ledig plads efter partitionen.".into()),
                3 => Some("Udvidelsen vil give u64 overflow.".into()),
                _ => None,
            }
        }
        DiskAction::ShrinkPartition { disk_number, partition_number, shrink_bytes, min_allowed_size } => {
            let disk = snapshot.find_disk(*disk_number)?;
            let part = disk.partitions.iter().find(|p| p.partition_number == *partition_number)?;
            match partition_math::validate_shrink_size(part.length, *shrink_bytes, *min_allowed_size) {
                1 => Some("Formindskelsesstørrelsen skal være større end 0.".into()),
                2 => Some("Kan ikke formindske mere end partitionens nuværende størrelse.".into()),
                3 => Some("Resultatet er mindre end den tilladte minimumsstørrelse.".into()),
                _ => None,
            }
        }
        DiskAction::FormatVolume { disk_number, partition_number, fs, label, alloc_unit_bytes, .. } => {
            let disk = snapshot.find_disk(*disk_number)?;
            let part = disk.partitions.iter().find(|p| p.partition_number == *partition_number)?;
            match partition_math::validate_format_fs(fs.fang_code(), part.length, *alloc_unit_bytes) {
                1 => return Some("Ukendt filsystem.".into()),
                2 => return Some("FAT32 er begrænset til maksimalt 32 GiB ved Windows-formatering.".into()),
                3 => return Some("Volumen er for lille (< 1 MiB).".into()),
                4 => return Some("Ugyldig cluster-størrelse.".into()),
                _ => {}
            }
            if label.len() <= 256 && disk_safety::validate_volume_label(label.as_bytes(), fs.fang_code()) != 0 {
                return Some("Volume-label er ugyldig eller for lang til filsystemet.".into());
            }
            None
        }
        DiskAction::SetVolumeLabel { disk_number, partition_number, label } => {
            let disk = snapshot.find_disk(*disk_number)?;
            let part = disk.partitions.iter().find(|p| p.partition_number == *partition_number)?;
            let fs_code = match part.file_system.as_deref() {
                Some("FAT32") => partition_math::FS_FAT32,
                Some("exFAT") => partition_math::FS_EXFAT,
                Some("ReFS") => partition_math::FS_REFS,
                _ => partition_math::FS_NTFS,
            };
            if label.len() > 256 || disk_safety::validate_volume_label(label.as_bytes(), fs_code) != 0 {
                return Some("Volume-label er ugyldig eller for lang.".into());
            }
            None
        }
        DiskAction::CreateVdisk { path, size_mib, format, parent_path, dynamic } => {
            if path.trim().is_empty() {
                Some("Angiv en gyldig filsti.".into())
            } else if parent_path.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                None
            } else {
                match partition_math::validate_vhd_size(*size_mib, matches!(format, VhdFormat::Vhdx)) {
                    1 => return Some("Virtuel disk skal være mindst 3 MiB.".into()),
                    2 => return Some("Størrelsen overstiger VHD/VHDX formatets maksimum.".into()),
                    _ => {}
                }
                if !*dynamic {
                    let needed = partition_math::mib_to_bytes_checked(*size_mib);
                    if let Some(free) = sys_utils::free_disk_bytes(std::path::Path::new(path)) {
                        if needed > free {
                            return Some(format!("Ikke nok fri diskplads (kræver {}, ledig {}).", format_bytes(needed), format_bytes(free)));
                        }
                    }
                }
                None
            }
        }
        DiskAction::ExpandVdisk { path, new_size_mib } => {
            if path.trim().is_empty() {
                Some("Angiv en gyldig VHD/VHDX-filsti.".into())
            } else {
                let is_vhdx = !path.trim().to_ascii_lowercase().ends_with(".vhd");
                match partition_math::validate_vhd_size(*new_size_mib, is_vhdx) {
                    1 => Some("Ny størrelse skal være mindst 3 MiB.".into()),
                    2 => Some("Ny størrelse overstiger formatets maksimum.".into()),
                    _ => None,
                }
            }
        }
        DiskAction::AttachVdisk { path, .. }
        | DiskAction::DetachVdisk { path }
        | DiskAction::CompactVdisk { path } => {
            if path.trim().is_empty() { Some("Angiv en gyldig VHD/VHDX-filsti.".into()) } else { None }
        }
        DiskAction::RestorePartitionTable { backup_path, .. } => {
            if backup_path.trim().is_empty() { Some("Vælg en gyldig backup-fil.".into()) } else { None }
        }
        _ => None,
    }
}

pub fn validate_action(
    action: &DiskAction,
    snapshot: &SystemSnapshot,
    dry_run: bool,
    confirmed: bool,
) -> ActionValidation {
    let op = action.op_code();
    let risk = RiskLevel::from_fang(disk_safety::classify_operation_risk(op));
    let target = action.target_disk_number().and_then(|n| snapshot.find_disk(n));
    let target_part = target.and_then(|d| {
        action
            .target_partition_number()
            .and_then(|pn| d.partitions.iter().find(|p| p.partition_number == pn))
    });
    let (sys, boot, page, offline, ro) = match target {
        Some(d) => (d.is_system_disk, d.is_boot_disk, d.is_pagefile_disk, d.is_offline, d.is_readonly),
        None => (false, false, false, false, false),
    };
    let is_bitlocker = target_part.map(|p| p.is_bitlocker).unwrap_or_else(|| {
        target.map(|d| d.partitions.iter().any(|p| p.is_bitlocker)).unwrap_or(false)
    });
    let has_vss = target_part.map(|p| p.has_vss_snapshots).unwrap_or(false);
    let vss_warning = disk_safety::classify_vss_warning(op, has_vss);

    let guard_code = disk_safety::guard_disk_operation_v2(
        op, sys, boot, page, offline, ro, snapshot.is_admin, dry_run, confirmed, is_bitlocker,
    );
    let preview_commands = build_preview_commands(action);
    let confirmation_phrase = action.required_confirmation_phrase();

    if let Some(err) = extra_param_validation(action, snapshot) {
        return ActionValidation {
            guard_code,
            risk,
            allowed_to_execute: false,
            is_dry_run_only: dry_run,
            hard_blocked: true,
            vss_warning,
            message_da: err,
            preview_commands,
            confirmation_phrase,
        };
    }

    let is_dry_run_only = guard_code == disk_safety::GUARD_DRY_RUN;
    let hard_blocked = matches!(
        guard_code,
        disk_safety::GUARD_NEED_ADMIN
            | disk_safety::GUARD_BLOCK_PROTECTED_DISK
            | disk_safety::GUARD_BLOCK_READONLY
            | disk_safety::GUARD_BLOCK_OFFLINE
            | disk_safety::GUARD_BLOCK_UNKNOWN_OP
            | disk_safety::GUARD_BLOCK_BITLOCKER
    );
    ActionValidation {
        guard_code,
        risk,
        allowed_to_execute: guard_code == disk_safety::GUARD_ALLOW,
        is_dry_run_only,
        hard_blocked,
        vss_warning,
        message_da: guard_message_da(guard_code).to_string(),
        preview_commands,
        confirmation_phrase,
    }
}

fn find_volume_guid_for_part(snapshot: &SystemSnapshot, disk_num: u32, part_num: u32) -> Option<String> {
    let part = snapshot
        .find_disk(disk_num)?
        .partitions
        .iter()
        .find(|p| p.partition_number == part_num)?;
    snapshot
        .volumes
        .iter()
        .find(|v| v.disk_number == Some(disk_num) && v.starting_offset == Some(part.starting_offset))
        .map(|v| v.volume_guid_path.clone())
}

fn find_disk_volume_guids(snapshot: &SystemSnapshot, disk_num: u32) -> Vec<String> {
    snapshot
        .volumes
        .iter()
        .filter(|v| v.disk_number == Some(disk_num))
        .map(|v| v.volume_guid_path.clone())
        .collect()
}

pub fn query_resize_bounds(disk_number: u32, partition_number: u32) -> Result<ResizeBounds, String> {
    let script = format!(
        "$s = Get-PartitionSupportedSize -DiskNumber {disk_number} -PartitionNumber {partition_number}; Write-Output \"$($s.SizeMin)|$($s.SizeMax)\""
    );
    let out = run_powershell(&script)?;
    let parts: Vec<&str> = out.trim().split('|').collect();
    if parts.len() != 2 {
        return Err("Uventet svar fra Get-PartitionSupportedSize.".into());
    }
    let min_bytes = parts[0].trim().parse::<u64>().map_err(|e| e.to_string())?;
    let max_bytes = parts[1].trim().parse::<u64>().map_err(|e| e.to_string())?;
    Ok(ResizeBounds { min_bytes, max_bytes })
}

#[cfg(test)]
pub fn execute_action(
    action: &DiskAction,
    snapshot: &SystemSnapshot,
    dry_run: bool,
    confirmed: bool,
) -> Result<String, String> {
    let cancel = AtomicBool::new(false);
    execute_action_with_progress(action, snapshot, dry_run, confirmed, false, &cancel, |_, _| {})
}

pub fn execute_action_with_progress(
    action: &DiskAction,
    snapshot: &SystemSnapshot,
    dry_run: bool,
    confirmed: bool,
    auto_backup: bool,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(String, Option<u64>),
) -> Result<String, String> {
    let v = validate_action(action, snapshot, dry_run, confirmed);
    if v.is_dry_run_only {
        return Ok(format!(
            "[DRY-RUN] Ingen ændring udført.\nPlanlagt operation:\n{}",
            v.preview_commands.join("\n")
        ));
    }
    if !v.allowed_to_execute {
        return Err(v.message_da);
    }

    // Automatic Fang-CRC32 backup before destructive table operations (#8).
    let mut backup_note = String::new();
    if auto_backup {
        if let Some(dn) = action.target_disk_number() {
            if matches!(action, DiskAction::CleanDisk { .. } | DiskAction::ConvertDisk { .. } | DiskAction::DeletePartition { .. }) {
                if let Ok(rec) = win32_backup::backup_partition_table(dn) {
                    backup_note = format!("Auto-backup gemt: {} (CRC32 0x{:08X})\n", rec.path, rec.head_crc32);
                }
            }
        }
    }

    let result = match action {
        DiskAction::Rescan => Ok("Genindlæste lager via native Win32.".into()),
        DiskAction::OnlineDisk { disk_number } => win32_native_ops::set_disk_attributes_native(*disk_number, Some(false), None),
        DiskAction::OfflineDisk { disk_number } => win32_native_ops::set_disk_attributes_native(*disk_number, Some(true), None),
        DiskAction::SetDiskReadOnly { disk_number, readonly } => win32_native_ops::set_disk_attributes_native(*disk_number, None, Some(*readonly)),
        DiskAction::ConvertDisk { disk_number, target_gpt } => win32_native_ops::create_disk_style_native(*disk_number, *target_gpt),
        DiskAction::CleanDisk { disk_number, zero_all: false } => {
            let vgs = find_disk_volume_guids(snapshot, *disk_number);
            win32_native_ops::clean_disk_native(*disk_number, &vgs)
        }
        DiskAction::CleanDisk { disk_number, zero_all: true } => {
            on_progress(format!("Rydder partitionstabel på Disk {disk_number}..."), Some(0));
            let vgs = find_disk_volume_guids(snapshot, *disk_number);
            let mut log = win32_native_ops::clean_disk_native(*disk_number, &vgs)?;
            let wipe_res = win32_wipe::zero_physical_disk(*disk_number, cancel, |p| {
                let eta = p.eta_secs.map(|s| format!(" · ETA {s}s")).unwrap_or_default();
                on_progress(
                    format!("Nulstiller Disk {disk_number}: {} / {} ({:.0} MB/s{eta})", format_bytes(p.written_bytes), format_bytes(p.total_bytes), p.mb_per_sec),
                    Some(p.permille),
                );
            })?;
            log.push('\n');
            log.push_str(&wipe_res);
            Ok(log)
        }
        DiskAction::DeletePartition { disk_number, partition_number } => {
            let vg = find_volume_guid_for_part(snapshot, *disk_number, *partition_number);
            let dl = snapshot
                .find_disk(*disk_number)
                .and_then(|d| d.partitions.iter().find(|p| p.partition_number == *partition_number))
                .and_then(|p| p.drive_letter);
            win32_native_ops::delete_partition_native(*disk_number, *partition_number, vg.as_deref(), dl)
        }
        DiskAction::CreatePartition { disk_number, kind, offset_bytes, size_bytes, drive_letter } => {
            let pnum = win32_partition_create::create_partition_native(*disk_number, *kind, *offset_bytes, *size_bytes)?;
            let mut msg = format!("Oprettede {} Partition {pnum} på Disk {disk_number} via native IOCTL.", kind.as_str());
            if let Some(letter) = drive_letter {
                let up = letter.to_ascii_uppercase();
                let assign_cmd = format!("Update-HostStorageCache; Set-Partition -DiskNumber {disk_number} -PartitionNumber {pnum} -NewDriveLetter {up}");
                if let Err(e) = run_powershell(&assign_cmd) {
                    msg.push_str(&format!("\nBemærk: Drevbogstav {up}: kunne ikke tildeles automatisk ({e})."));
                } else {
                    msg.push_str(&format!("\nTildelte drevbogstav {up}:."));
                }
            }
            Ok(msg)
        }
        DiskAction::SetPartitionActive { disk_number, partition_number, active } => {
            win32_native_ops::set_partition_active_native(*disk_number, *partition_number, *active)
        }
        DiskAction::SetPartitionType { disk_number, partition_number, gpt_type_guid, mbr_type } => {
            win32_native_ops::set_partition_type_native(*disk_number, *partition_number, gpt_type_guid.as_deref(), *mbr_type)
        }
        DiskAction::SetPartitionAttrs { disk_number, partition_number, readonly, hidden, no_auto_mount } => {
            win32_native_ops::set_partition_attrs_native(*disk_number, *partition_number, *readonly, *hidden, *no_auto_mount)
        }
        DiskAction::AssignLetter { disk_number, partition_number, letter } => {
            let up = letter.to_ascii_uppercase();
            // If the partition already has a different drive letter, remove the old one first.
            if let Some(old) = snapshot
                .find_disk(*disk_number)
                .and_then(|d| d.partitions.iter().find(|p| p.partition_number == *partition_number))
                .and_then(|p| p.drive_letter)
            {
                if old.to_ascii_uppercase() != up {
                    let _ = win32_native_ops::remove_mount_point_native(&format!("{}:\\", old.to_ascii_uppercase()));
                }
            }
            if let Some(vg) = find_volume_guid_for_part(snapshot, *disk_number, *partition_number) {
                win32_native_ops::assign_mount_point_native(&vg, &format!("{up}:\\"))
            } else {
                // Fallback for unformatted (RAW) partitions that do not yet have a Volume GUID.
                let cmd = format!(
                    "Update-HostStorageCache; Set-Partition -DiskNumber {disk_number} -PartitionNumber {partition_number} -NewDriveLetter {up}"
                );
                run_powershell(&cmd).map(|_| format!("Tildelte {up}: til uformateret Disk {disk_number} Part {partition_number}."))
            }
        }
        DiskAction::RemoveLetter { letter, .. } => {
            win32_native_ops::remove_mount_point_native(&format!("{}:\\", letter.to_ascii_uppercase()))
        }
        DiskAction::AssignMount { disk_number, partition_number, mount_dir } => {
            let vg = find_volume_guid_for_part(snapshot, *disk_number, *partition_number)
                .ok_or_else(|| "Volumen har intet Volume GUID.".to_string())?;
            win32_native_ops::assign_mount_point_native(&vg, mount_dir)
        }
        DiskAction::RemoveMount { mount_dir, .. } => {
            win32_native_ops::remove_mount_point_native(mount_dir)
        }
        DiskAction::SetVolumeLabel { disk_number, partition_number, label } => {
            let vg = find_volume_guid_for_part(snapshot, *disk_number, *partition_number)
                .ok_or_else(|| "Volumen har intet Volume GUID.".to_string())?;
            win32_native_ops::set_volume_label_native(&vg, label)
        }
        DiskAction::RestorePartitionTable { disk_number, backup_path } => {
            win32_backup::restore_partition_table(*disk_number, backup_path)
        }
        DiskAction::CreateVdisk { path, size_mib, dynamic, format, parent_path } => {
            win32_vhd::create_vdisk(path, *size_mib, *dynamic, *format, parent_path.as_deref())
        }
        DiskAction::AttachVdisk { path, readonly } => win32_vhd::attach_vdisk(path, *readonly),
        DiskAction::DetachVdisk { path } => win32_vhd::detach_vdisk(path),
        DiskAction::ExpandVdisk { path, new_size_mib } => win32_vhd::expand_vdisk(path, *new_size_mib),
        DiskAction::CompactVdisk { path } => win32_vhd::compact_vdisk(path),
        _ => run_powershell(&v.preview_commands.join("; ")),
    }?;
    Ok(format!("{backup_note}{result}"))
}

pub fn execute_batch_queue(
    queue: &[QueuedAction],
    snapshot: &SystemSnapshot,
    dry_run: bool,
    auto_backup: bool,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(String, Option<u64>),
) -> Result<String, String> {
    if queue.is_empty() {
        return Err("Batch-køen er tom.".into());
    }
    let total = queue.len() as u64;
    let mut logs = Vec::new();
    for (idx, item) in queue.iter().enumerate() {
        let pm = partition_math::compute_usage_permille(idx as u64, total);
        on_progress(format!("Kø {}/{}: {}", idx + 1, total, item.action.title_da()), Some(pm));
        let res = execute_action_with_progress(&item.action, snapshot, dry_run, true, auto_backup, cancel, &mut on_progress)?;
        logs.push(format!("[{}/{}] {} -> {}", idx + 1, total, item.action.title_da(), res));
    }
    on_progress("Batch-kø fuldført".into(), Some(1000));
    Ok(logs.join("\n"))
}

pub fn queue_add_check(queue_len: usize, action: &DiskAction, snapshot: &SystemSnapshot) -> Result<(), String> {
    let protected = action
        .target_disk_number()
        .and_then(|n| snapshot.find_disk(n))
        .map(|d| d.is_protected())
        .unwrap_or(false);
    match plan_queue::validate_queue_add(queue_len, action.op_code(), protected) {
        0 => Ok(()),
        1 => Err(format!("Batch-køen er fuld (maks {}).", plan_queue::QUEUE_MAX_LEN)),
        2 => Err("Ukendt operation.".into()),
        _ => Err("Blokeret af Fang plan_queue: Handlingen er ikke tilladt på en beskyttet systemdisk.".into()),
    }
}

fn run_powershell(script: &str) -> Result<String, String> {
    let wrapped = format!("$ErrorActionPreference = 'Stop'; {script}");
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &wrapped]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().map_err(|e| format!("Kunne ikke starte PowerShell Storage API: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(if stdout.is_empty() { "Udført uden fejl.".into() } else { stdout })
    } else {
        Err(if stderr.is_empty() { format!("Storage-kommando fejlede ({:?})", out.status.code()) } else { stderr })
    }
}

#[cfg(test)]
#[path = "storage_ops_tests.rs"]
mod tests;
