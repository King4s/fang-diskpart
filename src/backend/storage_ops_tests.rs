use super::*;
use crate::backend::model::{BusKind, DiskInfo, NewPartitionKind, PartitionInfo, PartitionStyle};

fn sample_snapshot(is_admin: bool) -> SystemSnapshot {
    SystemSnapshot {
        is_admin,
        system_drive_letter: Some('C'),
        logical_drives_mask: 0,
        disks: vec![
            DiskInfo {
                disk_number: 0,
                friendly_name: "System NVMe".into(),
                vendor: "Test".into(),
                serial: "SYS0".into(),
                bus_type: BusKind::Nvme,
                is_ssd: Some(true),
                is_removable: false,
                is_virtual: false,
                size_bytes: 512 * 1024 * 1024 * 1024,
                sector_size: 512,
                style: PartitionStyle::Gpt,
                disk_id: "0000".into(),
                is_offline: false,
                is_readonly: false,
                is_system_disk: true,
                is_boot_disk: true,
                is_pagefile_disk: true,
                temp_c: Some(41),
                temp_warn_c: Some(55),
                temp_crit_c: Some(70),
                temp_status: 0,
                vhd_backing_path: None,
                partitions: vec![PartitionInfo {
                    disk_number: 0,
                    partition_number: 1,
                    starting_offset: 1024 * 1024,
                    length: 200 * 1024 * 1024 * 1024,
                    type_label: "Basic Data".into(),
                    type_id: "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7".into(),
                    partition_guid: None,
                    gpt_attributes: 0,
                    mbr_type: None,
                    is_bootable: false,
                    is_system: false,
                    is_boot: true,
                    is_hidden: false,
                    is_readonly: false,
                    is_bitlocker: false,
                    crypto_label: None,
                    has_vss_snapshots: false,
                    drive_letter: Some('C'),
                    mount_paths: vec!["C:\\".into()],
                    volume_label: Some("Windows".into()),
                    file_system: Some("NTFS".into()),
                    free_bytes: Some(100 * 1024 * 1024 * 1024),
                    total_bytes: Some(200 * 1024 * 1024 * 1024),
                }],
                gaps: vec![],
            },
            DiskInfo {
                disk_number: 1,
                friendly_name: "Data SSD".into(),
                vendor: "Test".into(),
                serial: "DATA1".into(),
                bus_type: BusKind::Sata,
                is_ssd: Some(true),
                is_removable: false,
                is_virtual: false,
                size_bytes: 100 * 1024 * 1024 * 1024,
                sector_size: 512,
                style: PartitionStyle::Gpt,
                disk_id: "1111".into(),
                is_offline: false,
                is_readonly: false,
                is_system_disk: false,
                is_boot_disk: false,
                is_pagefile_disk: false,
                temp_c: None,
                temp_warn_c: None,
                temp_crit_c: None,
                temp_status: 0,
                vhd_backing_path: None,
                partitions: vec![],
                gaps: vec![],
            },
        ],
        volumes: vec![],
        warnings: vec![],
        scanned_at: "12:00:00".into(),
    }
}

#[test]
fn system_disk_always_blocked() {
    let snap = sample_snapshot(true);
    let v = validate_action(&DiskAction::CleanDisk { disk_number: 0, zero_all: false }, &snap, false, true);
    assert!(!v.allowed_to_execute);
    assert!(v.hard_blocked);
    assert_eq!(v.guard_code, disk_safety::GUARD_BLOCK_PROTECTED_DISK);
}

#[test]
fn dry_run_never_executes() {
    let snap = sample_snapshot(true);
    let res = execute_action(&DiskAction::CleanDisk { disk_number: 1, zero_all: true }, &snap, true, true);
    let msg = res.expect("dry-run returns preview");
    assert!(msg.contains("[DRY-RUN]"));
    assert!(msg.contains("IOCTL_DISK_CREATE_DISK"));
    assert!(msg.contains("Sector-zeroing"));
}

#[test]
fn bitlocker_blocks_format_and_delete() {
    let mut snap = sample_snapshot(true);
    snap.disks[1].partitions.push(PartitionInfo {
        disk_number: 1,
        partition_number: 1,
        starting_offset: 1024 * 1024,
        length: 20 * 1024 * 1024 * 1024,
        type_label: "Basic Data".into(),
        type_id: String::new(),
        partition_guid: None,
        gpt_attributes: 0,
        mbr_type: None,
        is_bootable: false,
        is_system: false,
        is_boot: false,
        is_hidden: false,
        is_readonly: false,
        is_bitlocker: true,
        crypto_label: Some("BitLocker (-FVE-FS-)".into()),
        has_vss_snapshots: false,
        drive_letter: Some('E'),
        mount_paths: vec![],
        volume_label: None,
        file_system: None,
        free_bytes: None,
        total_bytes: None,
    });
    let v = validate_action(&DiskAction::DeletePartition { disk_number: 1, partition_number: 1 }, &snap, false, true);
    assert_eq!(v.guard_code, disk_safety::GUARD_BLOCK_BITLOCKER);
    assert!(v.hard_blocked);
}

#[test]
fn vhd_size_limit_and_queue_guard() {
    let snap = sample_snapshot(true);
    let v_bad = validate_action(
        &DiskAction::CreateVdisk {
            path: "C:\\temp\\too_big.vhd".into(),
            size_mib: partition_math::VHD_MAX_MIB + 1,
            dynamic: true,
            format: VhdFormat::Vhd,
            parent_path: None,
        },
        &snap,
        false,
        true,
    );
    assert!(v_bad.hard_blocked);
    assert!(queue_add_check(0, &DiskAction::CleanDisk { disk_number: 0, zero_all: false }, &snap).is_err());
    assert!(queue_add_check(0, &DiskAction::CleanDisk { disk_number: 1, zero_all: false }, &snap).is_ok());
}

#[test]
fn logical_drives_mask_blocks_network_and_virtual_letters() {
    let mut snap = sample_snapshot(true);
    // Simulate G: (bit 6) and Z: (bit 25) present via GetLogicalDrives() (e.g. Google Drive / SMB).
    snap.logical_drives_mask = (1u32 << 6) | (1u32 << 25);

    let g_res = validate_action(
        &DiskAction::AssignLetter {
            disk_number: 1,
            partition_number: 1,
            letter: 'G',
        },
        &snap,
        false,
        true,
    );
    assert!(g_res.hard_blocked);
    assert!(g_res.message_da.contains("allerede i brug"));

    let z_res = validate_action(
        &DiskAction::CreatePartition {
            disk_number: 1,
            kind: NewPartitionKind::Primary,
            offset_bytes: None,
            size_bytes: None,
            drive_letter: Some('Z'),
        },
        &snap,
        false,
        true,
    );
    assert!(z_res.hard_blocked);
    assert!(z_res.message_da.contains("optaget"));

    // Next free letter starting from D should skip G: if D-F are taken.
    snap.logical_drives_mask |= (1u32 << 2) | (1u32 << 3) | (1u32 << 4) | (1u32 << 5);
    assert_eq!(snap.next_free_letter(), Some('H'));
}

#[test]
fn create_partition_rejects_raw_disk() {
    let mut snap = sample_snapshot(true);
    snap.disks[1].style = PartitionStyle::Raw;
    let v = validate_action(
        &DiskAction::CreatePartition {
            disk_number: 1,
            kind: NewPartitionKind::Primary,
            offset_bytes: None,
            size_bytes: None,
            drive_letter: None,
        },
        &snap,
        false,
        true,
    );
    assert!(v.hard_blocked);
    assert!(v.message_da.contains("RAW"));
}
