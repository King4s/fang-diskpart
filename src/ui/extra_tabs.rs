use eframe::egui::{self, RichText, ScrollArea};

use crate::backend::actions::{DiskAction, QueuedAction};
use crate::backend::html_report;
use crate::backend::model::{
    AttachedVhdInfo, AuditEntry, BackupRecord, RawSectorsSnapshot, RiskLevel, SystemSnapshot,
    VhdFormat, format_bytes,
};
use crate::backend::persistence::{self, Lang};
use crate::ui::i18n;
use crate::ui::theme::{
    self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_GREEN, ACCENT_RED, BG_CARD, BORDER, TEXT_MUTED,
    TEXT_PRIMARY,
};
use crate::verified::{disk_safety, plan_queue};

pub fn render_queue_tab(
    ui: &mut egui::Ui,
    queue: &mut Vec<QueuedAction>,
    snapshot: &SystemSnapshot,
    busy: bool,
    lang: Lang,
) -> bool {
    let mut request_confirm = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(i18n::queue_title(lang)).strong().size(15.0));
        theme::badge(
            ui,
            &format!("{}/{}", queue.len(), plan_queue::QUEUE_MAX_LEN),
            ACCENT_BLUE,
        );
    });
    ui.add_space(6.0);

    if queue.is_empty() {
        ui.label(RichText::new(i18n::queue_empty(lang)).color(TEXT_MUTED));
        return false;
    }

    let mut peak_risk = 0u8;
    let mut sim_parts: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    for d in &snapshot.disks {
        sim_parts.insert(d.disk_number, d.partitions.len() as u32);
    }
    let mut remove_idx = None;
    let mut move_up = None;
    let mut move_down = None;
    let q_len = queue.len();
    ScrollArea::vertical().max_height((ui.available_height() - 60.0).max(120.0)).show(ui, |ui| {
        for (i, item) in queue.iter().enumerate() {
            let r_code = disk_safety::classify_operation_risk(item.action.op_code());
            peak_risk = plan_queue::max_risk_tier(peak_risk, r_code.min(3));
            let risk = RiskLevel::from_fang(r_code);
            let sim_text = if let Some(dn) = item.action.target_disk_number() {
                let cur = *sim_parts.get(&dn).unwrap_or(&0);
                let next = plan_queue::simulate_partition_count(cur, item.action.op_code());
                sim_parts.insert(dn, next);
                format!("Disk {dn}: {cur} → {next} part.")
            } else {
                String::new()
            };

            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(egui::Stroke::new(1.0, BORDER))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("#{} (id:{})", i + 1, item.id)).strong().color(ACCENT_BLUE));
                        theme::badge(ui, i18n::risk_label(lang, risk), theme::risk_color(risk));
                        ui.label(RichText::new(item.action.title_da()).strong().color(TEXT_PRIMARY));
                        if !sim_text.is_empty() {
                            ui.label(RichText::new(sim_text).size(11.5).color(TEXT_MUTED));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(i18n::remove_btn(lang)).clicked() { remove_idx = Some(i); }
                            if ui.add_enabled(i + 1 < q_len, egui::Button::new("↓")).clicked() { move_down = Some(i); }
                            if ui.add_enabled(i > 0, egui::Button::new("↑")).clicked() { move_up = Some(i); }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    });
    if let Some(idx) = move_up { queue.swap(idx, idx - 1); }
    if let Some(idx) = move_down { queue.swap(idx, idx + 1); }
    if let Some(idx) = remove_idx { queue.remove(idx); }

    ui.add_space(8.0);
    let peak = RiskLevel::from_fang(peak_risk);
    ui.horizontal(|ui| {
        theme::badge(ui, &format!("{}: {}", i18n::tr(lang, "Maks risiko", "Max risk"), i18n::risk_label(lang, peak)), theme::risk_color(peak));
        if ui
            .add_enabled(!busy && !queue.is_empty(), egui::Button::new(RichText::new(i18n::run_queue(lang)).color(ACCENT_GREEN)))
            .clicked()
        {
            request_confirm = true;
        }
        if ui.button(i18n::clear_queue(lang)).clicked() {
            queue.clear();
        }
    });
    request_confirm
}

pub enum VhdTabEvent {
    Action(DiskAction),
    RefreshAttached,
}

#[allow(clippy::too_many_arguments)]
pub fn render_vhd_tab(
    ui: &mut egui::Ui,
    vhd_path: &mut String,
    vhd_parent_path: &mut String,
    vhd_size_mib: &mut String,
    vhd_dynamic: &mut bool,
    vhd_readonly: &mut bool,
    vhd_is_vhdx: &mut bool,
    attached: &[AttachedVhdInfo],
    lang: Lang,
) -> Option<VhdTabEvent> {
    let mut event = None;
    ui.label(RichText::new(i18n::vhd_title(lang)).strong().size(15.0));
    ui.add_space(8.0);

    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(egui::Stroke::new(1.0, BORDER))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Filsti:", "File path:"));
                ui.add(egui::TextEdit::singleline(vhd_path).desired_width(400.0));
                if ui.button(i18n::tr(lang, "Åbn...", "Open...")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Virtual disk", &["vhdx", "vhd"]).pick_file() {
                        *vhd_path = p.to_string_lossy().to_string();
                    }
                }
                if ui.button(i18n::tr(lang, "Gem som...", "Save as...")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("VHDX", &["vhdx"]).add_filter("VHD", &["vhd"]).save_file() {
                        *vhd_path = p.to_string_lossy().to_string();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Parent (valgfri differencing):", "Parent (optional differencing):"));
                ui.add(egui::TextEdit::singleline(vhd_parent_path).desired_width(300.0));
                if ui.button(i18n::tr(lang, "Vælg parent...", "Pick parent...")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Virtual disk", &["vhdx", "vhd"]).pick_file() {
                        *vhd_parent_path = p.to_string_lossy().to_string();
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(i18n::tr(lang, "Størrelse (MiB):", "Size (MiB):"));
                ui.add(egui::TextEdit::singleline(vhd_size_mib).desired_width(110.0));
                ui.checkbox(vhd_dynamic, i18n::tr(lang, "Dynamisk", "Dynamic"));
                ui.checkbox(vhd_readonly, i18n::tr(lang, "Tilslut Read-Only", "Attach Read-Only"));
                ui.checkbox(vhd_is_vhdx, "VHDX");
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n::tr(lang, "Tilslut (ATTACH)", "Attach")).clicked() {
                    event = Some(VhdTabEvent::Action(DiskAction::AttachVdisk {
                        path: vhd_path.trim().to_string(),
                        readonly: *vhd_readonly,
                    }));
                }
                if ui.button(i18n::tr(lang, "Frakobl (DETACH)", "Detach")).clicked() {
                    event = Some(VhdTabEvent::Action(DiskAction::DetachVdisk {
                        path: vhd_path.trim().to_string(),
                    }));
                }
                if ui.button(i18n::tr(lang, "Opret ny (CREATE)", "Create")).clicked() {
                    let size = vhd_size_mib.trim().parse::<u64>().unwrap_or(0);
                    let format = if *vhd_is_vhdx { VhdFormat::Vhdx } else { VhdFormat::Vhd };
                    let parent = if vhd_parent_path.trim().is_empty() { None } else { Some(vhd_parent_path.trim().to_string()) };
                    event = Some(VhdTabEvent::Action(DiskAction::CreateVdisk {
                        path: vhd_path.trim().to_string(),
                        size_mib: size,
                        dynamic: *vhd_dynamic,
                        format,
                        parent_path: parent,
                    }));
                }
                if ui.button(i18n::tr(lang, "Udvid (EXPAND)", "Expand")).clicked() {
                    let size = vhd_size_mib.trim().parse::<u64>().unwrap_or(0);
                    event = Some(VhdTabEvent::Action(DiskAction::ExpandVdisk {
                        path: vhd_path.trim().to_string(),
                        new_size_mib: size,
                    }));
                }
                if ui.button(i18n::tr(lang, "Komprimér (COMPACT)", "Compact")).clicked() {
                    event = Some(VhdTabEvent::Action(DiskAction::CompactVdisk {
                        path: vhd_path.trim().to_string(),
                    }));
                }
            });
        });

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(i18n::vhd_attached_hdr(lang)).strong());
        if ui.button(i18n::vhd_refresh(lang)).clicked() {
            event = Some(VhdTabEvent::RefreshAttached);
        }
    });
    if attached.is_empty() {
        ui.label(RichText::new(i18n::vhd_none(lang)).color(TEXT_MUTED).size(12.0));
    } else {
        for v in attached {
            ui.horizontal(|ui| {
                ui.label(v.disk_number.map(|n| format!("Disk {n}")).unwrap_or_else(|| "-".into()));
                ui.label(format_bytes(v.size_bytes));
                ui.label(RichText::new(&v.path).monospace().size(11.5));
                if ui.button(i18n::tr(lang, "Frakobl", "Detach")).clicked() {
                    event = Some(VhdTabEvent::Action(DiskAction::DetachVdisk { path: v.path.clone() }));
                }
            });
        }
    }
    event
}

pub enum HexTabEvent {
    LoadHeaders(u32),
    CreateBackup(u32),
    RestoreBackup(u32, String),
    RefreshBackups,
}

pub fn render_hex_backup_tab(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    selected_disk: &mut u32,
    raw: Option<&RawSectorsSnapshot>,
    backups: &[BackupRecord],
    lang: Lang,
) -> Option<HexTabEvent> {
    let mut ev = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(i18n::hex_title(lang)).strong().size(15.0));
        egui::ComboBox::from_id_salt("hex_disk_pick")
            .selected_text(format!("Disk {selected_disk}"))
            .show_ui(ui, |ui| {
                for d in &snapshot.disks {
                    ui.selectable_value(selected_disk, d.disk_number, format!("Disk {} ({})", d.disk_number, d.style.as_str()));
                }
            });
        if ui.button(i18n::hex_read(lang)).clicked() {
            ev = Some(HexTabEvent::LoadHeaders(*selected_disk));
        }
        if ui.button(i18n::hex_backup_now(lang)).clicked() {
            ev = Some(HexTabEvent::CreateBackup(*selected_disk));
        }
        if ui.button(i18n::hex_refresh_backups(lang)).clicked() {
            ev = Some(HexTabEvent::RefreshBackups);
        }
    });
    ui.add_space(6.0);

    if let Some(h) = raw {
        ui.horizontal_wrapped(|ui| {
            theme::badge(ui, if h.mbr_sig_ok { "MBR 0x55AA: OK" } else { "MBR 0x55AA: MANGLER" }, if h.mbr_sig_ok { ACCENT_GREEN } else { ACCENT_AMBER });
            theme::badge(ui, if h.gpt_magic_ok { "EFI PART: OK" } else { "EFI PART: NEJ" }, if h.gpt_magic_ok { ACCENT_GREEN } else { TEXT_MUTED });
            if h.gpt_magic_ok {
                theme::badge(ui, if h.gpt_crc_ok { "GPT CRC32: OK" } else { "GPT CRC32: FEJL" }, if h.gpt_crc_ok { ACCENT_GREEN } else { ACCENT_RED });
                theme::badge(ui, if h.entries_crc_ok { "Entries CRC32: OK" } else { "Entries CRC32: FEJL" }, if h.entries_crc_ok { ACCENT_GREEN } else { ACCENT_AMBER });
                theme::badge(ui, if h.backup_gpt_valid { "Backup GPT: OK" } else { "Backup GPT: FEJL" }, if h.backup_gpt_valid { ACCENT_GREEN } else { ACCENT_RED });
                theme::badge(ui, if h.primary_backup_match { "Primær==Backup" } else { "Primær!=Backup" }, if h.primary_backup_match { ACCENT_GREEN } else { ACCENT_RED });
                ui.label(format!("Disk {} ({} B) · Rev 0x{:08X} · Header {} B · LBA0 CRC 0x{:08X} · LBA1 CRC 0x{:08X}", h.disk_number, h.sector_size, h.gpt_revision, h.gpt_header_size, h.lba0_crc32, h.lba1_crc32));
            }
        });
        ui.add_space(4.0);
        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            if !h.gpt_entries.is_empty() {
                ui.label(RichText::new("GPT Partition Entries (LBA 2–33)").strong().color(ACCENT_BLUE));
                egui::Grid::new("gpt_entries_grid").striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                    for col in ["#", "Type", "Navn", "First LBA", "Last LBA", "Attrs"] {
                        ui.label(RichText::new(col).strong().size(11.0).color(TEXT_MUTED));
                    }
                    ui.end_row();
                    for ge in &h.gpt_entries {
                        ui.label(format!("{}", ge.index));
                        ui.label(&ge.type_label);
                        ui.label(if ge.name.is_empty() { "-" } else { &ge.name });
                        ui.label(format!("{}", ge.first_lba));
                        ui.label(format!("{}", ge.last_lba));
                        ui.label(format!("0x{:016X}", ge.attributes));
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
            }
            ui.label(RichText::new("LBA 0 (MBR, første 512 bytes)").strong().color(ACCENT_BLUE));
            ui.label(RichText::new(format_hex_dump(&h.lba0[..h.lba0.len().min(512)])).monospace().size(11.0));
            ui.add_space(6.0);
            ui.label(RichText::new("LBA 1 (GPT Header, første 128 bytes)").strong().color(ACCENT_BLUE));
            ui.label(RichText::new(format_hex_dump(&h.lba1[..h.lba1.len().min(128)])).monospace().size(11.0));
        });
    } else {
        ui.label(RichText::new(i18n::hex_hint(lang)).color(TEXT_MUTED));
    }

    ui.separator();
    ui.label(RichText::new(i18n::hex_backups_hdr(lang)).strong());
    if backups.is_empty() {
        ui.label(RichText::new(i18n::hex_no_backups(lang)).color(TEXT_MUTED));
    } else {
        ScrollArea::vertical().show(ui, |ui| {
            for b in backups {
                ui.horizontal(|ui| {
                    theme::badge(ui, if b.crc_valid { "CRC32 OK" } else { i18n::tr(lang, "KORRUPT", "CORRUPT") }, if b.crc_valid { ACCENT_GREEN } else { ACCENT_RED });
                    ui.label(format!("{} · Disk {} ({}) · {}", b.created_at, b.disk_number, b.style, format_bytes(b.disk_size_bytes)));
                    if b.crc_valid && ui.button(i18n::restore_btn(lang)).clicked() {
                        ev = Some(HexTabEvent::RestoreBackup(b.disk_number, b.path.clone()));
                    }
                });
            }
        });
    }
    ev
}

fn format_hex_dump(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, chunk) in bytes.chunks(16).enumerate() {
        out.push_str(&format!("{:04X}: ", i * 16));
        for b in chunk {
            out.push_str(&format!("{b:02X} "));
        }
        out.push_str(" | ");
        for &b in chunk {
            let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
            out.push(ch);
        }
        out.push('\n');
    }
    out
}

pub fn render_audit_log_tab(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    log: &[AuditEntry],
    lang: Lang,
) -> Option<String> {
    let mut status = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(i18n::audit_title(lang)).strong().size(15.0));
        if ui.button(i18n::export_html(lang)).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name("fang-diskpart-rapport.html").save_file() {
                status = Some(match html_report::write_html_report(&p, snapshot, log) {
                    Ok(()) => format!("Eksporterede HTML-rapport til {}", p.display()),
                    Err(e) => e,
                });
            }
        }
        if ui.button(i18n::export_json(lang)).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name("fang-diskpart-audit.json").save_file() {
                status = Some(match persistence::export_audit_json(log, &p) {
                    Ok(()) => format!("Eksporterede log til {}", p.display()),
                    Err(e) => e,
                });
            }
        }
        if ui.button(i18n::export_md(lang)).clicked() {
            if let Some(p) = rfd::FileDialog::new().set_file_name("fang-diskpart-audit.md").save_file() {
                status = Some(match persistence::export_audit_markdown(log, &p) {
                    Ok(()) => format!("Eksporterede Markdown til {}", p.display()),
                    Err(e) => e,
                });
            }
        }
    });
    ui.add_space(6.0);
    if log.is_empty() {
        ui.label(RichText::new(i18n::audit_empty(lang)).color(TEXT_MUTED));
        return status;
    }
    ScrollArea::vertical().show(ui, |ui| {
        for entry in log.iter().rev() {
            let color = if entry.dry_run { ACCENT_BLUE } else if entry.success { ACCENT_GREEN } else { ACCENT_RED };
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(egui::Stroke::new(1.0, BORDER))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&entry.timestamp).monospace().color(TEXT_MUTED));
                        theme::badge(ui, if entry.dry_run { "DRY-RUN" } else if entry.success { i18n::tr(lang, "UDFØRT", "OK") } else { i18n::tr(lang, "FEJL / BLOKERET", "ERR / BLOCKED") }, color);
                        theme::badge(ui, i18n::risk_label(lang, entry.risk), theme::risk_color(entry.risk));
                        ui.label(RichText::new(&entry.title).strong().color(TEXT_PRIMARY));
                    });
                    if !entry.detail.is_empty() {
                        ui.label(RichText::new(&entry.detail).monospace().size(11.5).color(TEXT_MUTED));
                    }
                });
            ui.add_space(4.0);
        }
    });
    status
}
