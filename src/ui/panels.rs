use eframe::egui::{self, RichText, ScrollArea};

use crate::backend::actions::DiskAction;
use crate::backend::model::{SystemSnapshot, format_bytes};
use crate::backend::persistence::Lang;
use crate::ui::disk_map::MapSelection;
use crate::ui::i18n;
use crate::ui::modals::InputDialog;
use crate::ui::theme::{
    self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_RED, ACCENT_SLATE, TEXT_MUTED, TEXT_PRIMARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Disks,
    Volumes,
    Queue,
    Vhd,
    HexBackup,
    Console,
    Log,
}

pub enum InspectorEvent {
    RequestAction(DiskAction),
    QueueAction(DiskAction),
    OpenDialog(InputDialog),
    OpenResizeDialog { disk_number: u32, partition_number: u32, extend: bool },
    OpenHex(u32),
    BackupDisk(u32),
    OpenPrepareUsb(u32),
}

pub fn render_inspector_panel(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    selection: Option<MapSelection>,
    lang: Lang,
) -> Option<InspectorEvent> {
    let mut ev = None;
    ui.heading(RichText::new(i18n::inspector_title(lang)).size(15.0).color(TEXT_PRIMARY));
    ui.separator();

    let Some(sel) = selection else {
        ui.label(RichText::new(i18n::inspector_hint(lang)).color(TEXT_MUTED));
        return None;
    };

    ScrollArea::vertical().show(ui, |ui| match sel {
        MapSelection::Disk(disk_num) => {
            let Some(disk) = snapshot.find_disk(disk_num) else {
                ui.label("Valgt disk findes ikke længere.");
                return;
            };
            ui.label(RichText::new(format!("DETAIL DISK {disk_num}")).strong().color(ACCENT_BLUE));
            ui.add_space(4.0);
            detail_row(ui, "Model", &disk.friendly_name);
            detail_row(ui, "Disk ID", &disk.disk_id);
            detail_row(ui, i18n::tr(lang, "Stil", "Style"), disk.style.as_str());
            detail_row(ui, i18n::tr(lang, "Størrelse", "Size"), &format_bytes(disk.size_bytes));
            detail_row(ui, i18n::tr(lang, "Allokeret plads", "Allocated"), &format_bytes(disk.total_allocated_bytes()));
            detail_row(ui, i18n::tr(lang, "Ledig plads", "Free space"), &format_bytes(disk.total_free_gap_bytes()));
            detail_row(ui, i18n::tr(lang, "Sektor", "Sector"), &format!("{} B", disk.sector_size));
            detail_row(ui, i18n::tr(lang, "Bus / medie", "Bus / media"), &format!("{} / {}", disk.bus_type.as_str(), disk.media_label()));
            if let Some(t) = disk.temp_c {
                detail_row(ui, i18n::tr(lang, "Temperatur", "Temperature"), &format!("{t}°C"));
            }
            if let Some(vp) = &disk.vhd_backing_path {
                detail_row(ui, i18n::tr(lang, "VHD-fil", "VHD file"), vp);
            }
            detail_row(ui, i18n::tr(lang, "Serienummer", "Serial"), if disk.serial.is_empty() { "-" } else { &disk.serial });
            detail_row(ui, "Status", if disk.is_offline { "Offline" } else { "Online" });
            detail_row(ui, "Read-Only", i18n::yes_no(lang, disk.is_readonly));
            detail_row(ui, i18n::tr(lang, "Beskyttet OS-disk", "Protected OS disk"), if disk.is_protected() { i18n::tr(lang, "JA (Fang-beskyttet)", "YES (Fang-protected)") } else { i18n::tr(lang, "Nej", "No") });

            ui.add_space(10.0);
            ui.label(RichText::new(i18n::disk_actions_hdr(lang)).strong().color(TEXT_PRIMARY));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if disk.is_offline {
                    if ui.button(i18n::set_online(lang)).clicked() {
                        ev = Some(InspectorEvent::RequestAction(DiskAction::OnlineDisk { disk_number: disk_num }));
                    }
                } else if ui.button(i18n::set_offline(lang)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::OfflineDisk { disk_number: disk_num }));
                }
                if disk.is_readonly {
                    if ui.button(i18n::clear_ro(lang)).clicked() {
                        ev = Some(InspectorEvent::RequestAction(DiskAction::SetDiskReadOnly { disk_number: disk_num, readonly: false }));
                    }
                } else if ui.button(i18n::set_ro(lang)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::SetDiskReadOnly { disk_number: disk_num, readonly: true }));
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n::create_part(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_create_partition(
                        disk_num,
                        None,
                        disk.total_free_gap_bytes(),
                        snapshot.next_free_letter(),
                    )));
                }
                if !disk.is_protected() && ui.button(i18n::prepare_usb(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenPrepareUsb(disk_num));
                }
                if ui.button(i18n::convert_gpt(lang)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::ConvertDisk { disk_number: disk_num, target_gpt: true }));
                }
                if ui.button(i18n::convert_mbr(lang)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::ConvertDisk { disk_number: disk_num, target_gpt: false }));
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Hex MBR/GPT").clicked() {
                    ev = Some(InspectorEvent::OpenHex(disk_num));
                }
                if ui.button(i18n::backup_table(lang)).clicked() {
                    ev = Some(InspectorEvent::BackupDisk(disk_num));
                }
                if ui.button(i18n::queue_clean(lang)).clicked() {
                    ev = Some(InspectorEvent::QueueAction(DiskAction::CleanDisk { disk_number: disk_num, zero_all: false }));
                }
            });

            ui.add_space(8.0);
            ui.label(RichText::new(i18n::destructive_hdr(lang)).strong().color(ACCENT_RED));
            ui.horizontal_wrapped(|ui| {
                if ui.button(RichText::new(i18n::clean_table(lang)).color(ACCENT_AMBER)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::CleanDisk { disk_number: disk_num, zero_all: false }));
                }
                if ui.button(RichText::new(i18n::clean_all(lang)).color(ACCENT_RED)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::CleanDisk { disk_number: disk_num, zero_all: true }));
                }
            });
        }
        MapSelection::Partition(disk_num, part_num) => {
            let Some(disk) = snapshot.find_disk(disk_num) else {
                ui.label("Disk findes ikke længere.");
                return;
            };
            let Some(part) = disk.partitions.iter().find(|p| p.partition_number == part_num) else {
                ui.label("Partition findes ikke længere.");
                return;
            };
            ui.label(RichText::new(format!("DETAIL PARTITION {part_num} (Disk {disk_num})")).strong().color(ACCENT_BLUE));
            ui.add_space(4.0);
            detail_row(ui, i18n::tr(lang, "Type", "Type"), &part.type_label);
            detail_row(ui, "Type ID", &part.type_id);
            detail_row(ui, i18n::tr(lang, "Størrelse", "Size"), &format_bytes(part.length));
            detail_row(ui, "Offset", &format!("{} B", part.starting_offset));
            detail_row(ui, i18n::tr(lang, "Drevbogstav", "Drive letter"), &part.drive_letter.map(|c| format!("{c}:")).unwrap_or_else(|| "-".into()));
            detail_row(ui, "Label", part.volume_label.as_deref().unwrap_or("-"));
            detail_row(ui, i18n::tr(lang, "Filsystem", "File system"), part.file_system.as_deref().unwrap_or("-"));
            if let (Some(free), Some(total)) = (part.free_bytes, part.total_bytes) {
                detail_row(ui, i18n::tr(lang, "Ledig / total", "Free / total"), &format!("{} / {}", format_bytes(free), format_bytes(total)));
            }
            detail_row(ui, i18n::tr(lang, "Kryptering", "Encryption"), part.crypto_label.as_deref().unwrap_or(i18n::tr(lang, "Nej", "No")));
            detail_row(ui, "VSS snapshots", i18n::yes_no(lang, part.has_vss_snapshots));
            detail_row(ui, i18n::tr(lang, "Skjult / RO", "Hidden / RO"), &format!("{} / {}", i18n::yes_no(lang, part.is_hidden), i18n::yes_no(lang, part.is_readonly)));

            ui.add_space(10.0);
            ui.label(RichText::new(i18n::actions_hdr(lang)).strong().color(TEXT_PRIMARY));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n::assign_letter(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_assign_letter(
                        disk_num, part_num, snapshot.next_free_letter().unwrap_or('E'),
                    )));
                }
                if let Some(ch) = part.drive_letter {
                    if ui.button(format!("Fjern {ch}:")).clicked() {
                        ev = Some(InspectorEvent::RequestAction(DiskAction::RemoveLetter { disk_number: disk_num, partition_number: part_num, letter: ch }));
                    }
                }
                if ui.button(i18n::mount_folder(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_assign_mount(disk_num, part_num)));
                }
                for mp in part.mount_paths.iter().filter(|m| m.len() > 3) {
                    if ui.button(format!("Afmontér {mp}")).clicked() {
                        ev = Some(InspectorEvent::RequestAction(DiskAction::RemoveMount {
                            disk_number: disk_num,
                            partition_number: part_num,
                            mount_dir: mp.clone(),
                        }));
                    }
                }
                if ui.button(i18n::set_label(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_set_label(
                        disk_num, part_num, part.volume_label.clone().unwrap_or_default(),
                    )));
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n::extend(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenResizeDialog { disk_number: disk_num, partition_number: part_num, extend: true });
                }
                if ui.button(i18n::shrink(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenResizeDialog { disk_number: disk_num, partition_number: part_num, extend: false });
                }
                if ui.button("Type / ID...").clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_set_type(
                        disk_num, part_num, part.mbr_type.is_none(), part.type_id.clone(), part.mbr_type.unwrap_or(0x07),
                    )));
                }
                if part.mbr_type.is_none() && ui.button(i18n::gpt_attrs(lang)).clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_set_attrs(
                        disk_num, part_num, part.is_readonly, part.is_hidden, (part.gpt_attributes & 0x8000_0000_0000_0000) != 0,
                    )));
                }
                if part.mbr_type.is_some() {
                    let toggle_label = if part.is_bootable { i18n::set_inactive(lang) } else { i18n::set_active(lang) };
                    if ui.button(toggle_label).clicked() {
                        ev = Some(InspectorEvent::RequestAction(DiskAction::SetPartitionActive { disk_number: disk_num, partition_number: part_num, active: !part.is_bootable }));
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(RichText::new(i18n::format_vol(lang)).color(ACCENT_AMBER)).clicked() {
                    ev = Some(InspectorEvent::OpenDialog(InputDialog::new_format(
                        disk_num, part_num, part.volume_label.clone().unwrap_or_default(),
                    )));
                }
                if ui.button(RichText::new(i18n::delete_part(lang)).color(ACCENT_RED)).clicked() {
                    ev = Some(InspectorEvent::RequestAction(DiskAction::DeletePartition { disk_number: disk_num, partition_number: part_num }));
                }
            });
        }
        MapSelection::Gap(disk_num, offset) => {
            let Some(disk) = snapshot.find_disk(disk_num) else { return; };
            let Some(gap) = disk.gaps.iter().find(|g| g.starting_offset == offset) else { return; };
            ui.label(RichText::new(i18n::unalloc_title(lang)).strong().color(ACCENT_BLUE));
            ui.add_space(4.0);
            detail_row(ui, "Disk", &format!("Disk {disk_num}"));
            detail_row(ui, i18n::tr(lang, "Start-offset", "Start offset"), &format!("{} B", gap.starting_offset));
            detail_row(ui, i18n::tr(lang, "Størrelse", "Size"), &format_bytes(gap.length));
            ui.add_space(8.0);
            if ui.button(i18n::create_part_here(lang)).clicked() {
                ev = Some(InspectorEvent::OpenDialog(InputDialog::new_create_partition(
                    disk_num, Some(gap.starting_offset), gap.length, snapshot.next_free_letter(),
                )));
            }
        }
    });
    ev
}

fn detail_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{label}:")).color(TEXT_MUTED).size(12.0));
        ui.label(RichText::new(value).color(TEXT_PRIMARY).size(12.0));
    });
}

pub fn render_volumes_tab(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    selection: &mut Option<MapSelection>,
    lang: Lang,
) {
    ui.label(RichText::new(i18n::tr(lang, "Registrerede volumer (Win32 Volume API)", "Registered volumes (Win32 Volume API)")).strong().size(14.0));
    ui.add_space(6.0);
    ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("volumes_grid")
            .striped(true)
            .spacing([14.0, 8.0])
            .show(ui, |ui| {
                let cols = if lang == Lang::Da {
                    ["Vol", "Bogstav / Mount", "Label", "FS", "Type", "Brugt / Total", "Forbrug", "Disk", "Flags"]
                } else {
                    ["Vol", "Letter / Mount", "Label", "FS", "Type", "Used / Total", "Usage", "Disk", "Flags"]
                };
                for h in cols {
                    ui.label(RichText::new(h).strong().color(TEXT_MUTED).size(12.0));
                }
                ui.end_row();
                for v in &snapshot.volumes {
                    ui.label(format!("{}", v.index));
                    let m = if !v.mount_paths.is_empty() {
                        v.mount_paths.join(", ")
                    } else {
                        v.drive_letter.map(|c| format!("{c}:")).unwrap_or_else(|| "-".into())
                    };
                    ui.label(m);
                    ui.label(if v.label.is_empty() { "-" } else { &v.label });
                    ui.label(if v.file_system.is_empty() { "-" } else { &v.file_system });
                    ui.label(&v.drive_type);
                    ui.label(format!("{} / {}", format_bytes(v.used_bytes()), format_bytes(v.total_bytes)));
                    ui.label(format!("{:.1}%", (v.usage_permille() as f32) / 10.0));
                    if let Some(dn) = v.disk_number {
                        if ui.link(format!("Disk {dn}")).clicked() {
                            *selection = Some(MapSelection::Disk(dn));
                        }
                    } else {
                        ui.label("-");
                    }
                    ui.horizontal(|ui| {
                        if v.is_boot || v.is_system { theme::badge(ui, "SYSTEM", ACCENT_RED); }
                        if v.is_bitlocker { theme::badge(ui, "BITLOCKER", ACCENT_AMBER); }
                        if v.is_pagefile { theme::badge(ui, "PAGEFILE", ACCENT_AMBER); }
                        if v.is_readonly { theme::badge(ui, "RO", ACCENT_SLATE); }
                    });
                    ui.end_row();
                }
            });
    });
}
