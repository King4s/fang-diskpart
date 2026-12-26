use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};

use crate::backend::actions::DiskAction;
use crate::backend::model::{DiskInfo, PartitionInfo, UnallocatedGap, format_bytes};
use crate::backend::persistence::Lang;
use crate::ui::i18n;
use crate::ui::theme::{
    self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_GREEN, ACCENT_RED, ACCENT_SLATE, BG_CARD, BORDER,
    TEXT_MUTED, TEXT_PRIMARY, UNALLOC_BG,
};
use crate::verified::partition_math;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapSelection {
    Disk(u32),
    Partition(u32, u32),
    Gap(u32, u64),
}

pub enum MapContextEvent {
    Action(DiskAction),
    QueueAction(DiskAction),
    OpenHex(u32),
    OpenExplorer(char),
    CopyText(String),
    BackupDisk(u32),
    SelectAndCreatePart(u32, Option<u64>, u64),
    SelectAndPrepareUsb(u32),
    SelectAndFormat(u32, u32, String),
    SelectAndAssignLetter(u32, u32),
    SelectAndResize(u32, u32, bool),
}

enum MapBlock<'a> {
    Part(&'a PartitionInfo),
    Gap(&'a UnallocatedGap),
}

impl<'a> MapBlock<'a> {
    fn offset(&self) -> u64 {
        match self {
            Self::Part(p) => p.starting_offset,
            Self::Gap(g) => g.starting_offset,
        }
    }
    fn length(&self) -> u64 {
        match self {
            Self::Part(p) => p.length,
            Self::Gap(g) => g.length,
        }
    }
}

pub fn render_disk_card(
    ui: &mut egui::Ui,
    disk: &DiskInfo,
    selection: &mut Option<MapSelection>,
    lang: Lang,
) -> Option<MapContextEvent> {
    let mut ctx_event = None;
    let disk_selected = *selection == Some(MapSelection::Disk(disk.disk_number));
    let border_color = if disk_selected {
        ACCENT_BLUE
    } else if disk.is_protected() {
        Color32::from_rgb(130, 58, 60)
    } else {
        BORDER
    };

    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(if disk_selected { 1.8 } else { 1.0 }, border_color))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let header_text = format!(
                    "Disk {} — {}",
                    disk.disk_number,
                    if disk.friendly_name.is_empty() { "Ukendt disk" } else { &disk.friendly_name }
                );
                let resp = ui.add(
                    egui::Button::new(RichText::new(header_text).size(14.0).strong().color(TEXT_PRIMARY))
                        .frame(false),
                );
                if resp.clicked() {
                    *selection = Some(MapSelection::Disk(disk.disk_number));
                }
                resp.context_menu(|ui| {
                    if ui.button(i18n::inspect_hex(lang)).clicked() {
                        ctx_event = Some(MapContextEvent::OpenHex(disk.disk_number));
                        ui.close();
                    }
                    if ui.button(i18n::backup_table(lang)).clicked() {
                        ctx_event = Some(MapContextEvent::BackupDisk(disk.disk_number));
                        ui.close();
                    }
                    if ui.button(i18n::create_part(lang)).clicked() {
                        ctx_event = Some(MapContextEvent::SelectAndCreatePart(
                            disk.disk_number,
                            None,
                            disk.total_free_gap_bytes(),
                        ));
                        ui.close();
                    }
                    if !disk.is_protected() && ui.button(i18n::prepare_usb(lang)).clicked() {
                        ctx_event = Some(MapContextEvent::SelectAndPrepareUsb(disk.disk_number));
                        ui.close();
                    }
                    if ui.button(i18n::copy_disk_id(lang)).clicked() {
                        ctx_event = Some(MapContextEvent::CopyText(disk.disk_id.clone()));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button(i18n::queue_clean(lang)).clicked() {
                        ctx_event = Some(MapContextEvent::QueueAction(DiskAction::CleanDisk {
                            disk_number: disk.disk_number,
                            zero_all: false,
                        }));
                        ui.close();
                    }
                });

                ui.label(
                    RichText::new(format!(
                        "{}  |  {}  |  {}  |  {}",
                        format_bytes(disk.size_bytes),
                        disk.style.as_str(),
                        disk.bus_type.as_str(),
                        disk.media_label()
                    ))
                    .size(12.0)
                    .color(TEXT_MUTED),
                );

                if let Some(t) = disk.temp_c {
                    theme::badge(ui, &format!("{t}°C"), theme::temp_color(disk.temp_status));
                }
                if disk.vhd_backing_path.is_some() {
                    theme::badge(ui, "VHDX", ACCENT_BLUE);
                }
                if disk.partitions.iter().any(|p| p.has_vss_snapshots) {
                    theme::badge(ui, "VSS", ACCENT_AMBER);
                }
                if disk.is_system_disk || disk.is_boot_disk {
                    theme::badge(ui, "SYSTEM / BOOT", ACCENT_RED);
                }
                if disk.is_pagefile_disk {
                    theme::badge(ui, "PAGEFILE", ACCENT_AMBER);
                }
                if disk.is_readonly {
                    theme::badge(ui, "READ-ONLY", ACCENT_AMBER);
                }
                if disk.is_offline {
                    theme::badge(ui, "OFFLINE", ACCENT_SLATE);
                } else {
                    theme::badge(ui, "ONLINE", ACCENT_GREEN);
                }
            });

            ui.add_space(6.0);

            let mut blocks: Vec<MapBlock<'_>> = Vec::new();
            for p in &disk.partitions {
                blocks.push(MapBlock::Part(p));
            }
            for g in &disk.gaps {
                blocks.push(MapBlock::Gap(g));
            }
            blocks.sort_by_key(|b| b.offset());

            let total_width = ui.available_width().max(240.0);
            let bar_height = 68.0;
            if blocks.is_empty() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_width, bar_height), Sense::click());
                ui.painter().rect(rect, CornerRadius::same(6), UNALLOC_BG, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                let msg = if disk.style == crate::backend::model::PartitionStyle::Raw {
                    i18n::tr(lang, "RAW / Ikke initialiseret (ingen partitionstabel)", "RAW / Uninitialized (no partition table)")
                } else {
                    i18n::tr(lang, "Ingen partitioner (hele disken er ledig)", "No partitions (entire disk is free)")
                };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(12.0), TEXT_MUTED);
                if resp.clicked() {
                    *selection = Some(MapSelection::Disk(disk.disk_number));
                }
                return;
            }

            let raw_weights: Vec<f64> = blocks
                .iter()
                .map(|b| ((b.length() as f64) / (disk.size_bytes.max(1) as f64)).max(0.055))
                .collect();
            let weight_sum: f64 = raw_weights.iter().sum::<f64>().max(1.0);
            let gap_px = 4.0;
            let usable_w = (total_width - gap_px * (blocks.len().saturating_sub(1) as f32)).max(60.0);

            let (strip_rect, _) = ui.allocate_exact_size(Vec2::new(total_width, bar_height), Sense::hover());
            let mut x = strip_rect.left();
            for (idx, block) in blocks.iter().enumerate() {
                let w = if idx + 1 == blocks.len() {
                    (strip_rect.right() - x).max(20.0)
                } else {
                    ((raw_weights[idx] / weight_sum) as f32 * usable_w).max(26.0)
                };
                let rect = Rect::from_min_size(egui::pos2(x, strip_rect.top()), Vec2::new(w, bar_height));
                x += w + gap_px;

                let resp = ui.interact(
                    rect,
                    ui.make_persistent_id(("disk_block", disk.disk_number, idx, block.offset())),
                    Sense::click(),
                );

                match block {
                    MapBlock::Part(p) => {
                        let base = theme::partition_color(p);
                        let is_sel = *selection == Some(MapSelection::Partition(disk.disk_number, p.partition_number));
                        let fill = if resp.hovered() {
                            Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 85)
                        } else {
                            Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 52)
                        };
                        ui.painter().rect(rect, CornerRadius::same(5), fill, Stroke::new(if is_sel { 2.0 } else { 1.0 }, if is_sel { Color32::WHITE } else { base }), StrokeKind::Inside);
                        ui.painter().rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width(), 4.0)), CornerRadius::same(2), base);

                        if let (Some(free), Some(total)) = (p.free_bytes, p.total_bytes) {
                            if total > 0 {
                                let permille = partition_math::compute_usage_permille(total.saturating_sub(free), total);
                                let frac = (permille as f32) / 1000.0;
                                let bar_bg = Rect::from_min_size(egui::pos2(rect.left() + 5.0, rect.bottom() - 8.0), Vec2::new((rect.width() - 10.0).max(0.0), 4.0));
                                ui.painter().rect_filled(bar_bg, CornerRadius::same(2), Color32::from_rgba_unmultiplied(0, 0, 0, 120));
                                ui.painter().rect_filled(Rect::from_min_size(bar_bg.min, Vec2::new(bar_bg.width() * frac, 4.0)), CornerRadius::same(2), base);
                            }
                        }

                        let lock_prefix = if p.is_bitlocker { "🔒 " } else { "" };
                        let title = match (p.drive_letter, p.volume_label.as_deref()) {
                            (Some(ch), Some(lbl)) if !lbl.is_empty() && w > 110.0 => format!("{lock_prefix}{ch}: {lbl}"),
                            (Some(ch), _) => format!("{lock_prefix}{ch}:"),
                            (None, _) if w > 85.0 => format!("{lock_prefix}{}", p.type_label),
                            (None, _) => format!("{lock_prefix}P{}", p.partition_number),
                        };
                        let subtitle = if w > 90.0 {
                            format!("{} {}", format_bytes(p.length), p.file_system.as_deref().unwrap_or("")).trim().to_string()
                        } else {
                            format_bytes(p.length)
                        };
                        ui.painter().with_clip_rect(rect.shrink(4.0)).text(egui::pos2(rect.left() + 7.0, rect.top() + 18.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(12.0), TEXT_PRIMARY);
                        ui.painter().with_clip_rect(rect.shrink(4.0)).text(egui::pos2(rect.left() + 7.0, rect.top() + 36.0), egui::Align2::LEFT_CENTER, subtitle, egui::FontId::proportional(11.0), TEXT_MUTED);

                        if resp.clicked() {
                            *selection = Some(MapSelection::Partition(disk.disk_number, p.partition_number));
                        }
                        let resp_menu = resp.clone();
                        resp_menu.context_menu(|ui| {
                            if let Some(ch) = p.drive_letter {
                                let open_lbl = if lang == Lang::Da {
                                    format!("Åbn {ch}:\\ i Stifinder")
                                } else {
                                    format!("Open {ch}:\\ in Explorer")
                                };
                                if ui.button(open_lbl).clicked() {
                                    ctx_event = Some(MapContextEvent::OpenExplorer(ch));
                                    ui.close();
                                }
                            }
                            if ui.button(i18n::assign_letter(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::SelectAndAssignLetter(disk.disk_number, p.partition_number));
                                ui.close();
                            }
                            if ui.button(i18n::extend(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::SelectAndResize(disk.disk_number, p.partition_number, true));
                                ui.close();
                            }
                            if ui.button(i18n::shrink(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::SelectAndResize(disk.disk_number, p.partition_number, false));
                                ui.close();
                            }
                            if ui.button(i18n::format_vol(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::SelectAndFormat(disk.disk_number, p.partition_number, p.volume_label.clone().unwrap_or_default()));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(i18n::copy_offset(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::CopyText(p.starting_offset.to_string()));
                                ui.close();
                            }
                            if let Some(g) = &p.partition_guid {
                                if ui.button(i18n::copy_part_guid(lang)).clicked() {
                                    ctx_event = Some(MapContextEvent::CopyText(g.clone()));
                                    ui.close();
                                }
                            }
                            if ui.button(RichText::new(i18n::delete_part(lang)).color(ACCENT_RED)).clicked() {
                                ctx_event = Some(MapContextEvent::Action(DiskAction::DeletePartition {
                                    disk_number: disk.disk_number,
                                    partition_number: p.partition_number,
                                }));
                                ui.close();
                            }
                        });
                        resp.on_hover_text(format!(
                            "Partition {} ({})\nStørrelse: {}\nOffset: {} B\nFilsystem: {}\nKryptering: {}\nVSS snapshots: {}\nGUID/Type: {}",
                            p.partition_number,
                            p.type_label,
                            format_bytes(p.length),
                            p.starting_offset,
                            p.file_system.as_deref().unwrap_or("-"),
                            p.crypto_label.as_deref().unwrap_or("Nej"),
                            if p.has_vss_snapshots { "Ja" } else { "Nej" },
                            p.type_id
                        ));
                    }
                    MapBlock::Gap(g) => {
                        let is_sel = *selection == Some(MapSelection::Gap(disk.disk_number, g.starting_offset));
                        ui.painter().rect(
                            rect,
                            CornerRadius::same(5),
                            if resp.hovered() { Color32::from_rgb(36, 42, 52) } else { UNALLOC_BG },
                            Stroke::new(if is_sel { 2.0 } else { 1.0 }, if is_sel { Color32::WHITE } else { BORDER }),
                            StrokeKind::Inside,
                        );
                        ui.painter().with_clip_rect(rect.shrink(4.0)).text(rect.center() - Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, if w > 80.0 { i18n::unallocated(lang) } else { i18n::free_short(lang) }, egui::FontId::proportional(11.0), TEXT_MUTED);
                        ui.painter().with_clip_rect(rect.shrink(4.0)).text(rect.center() + Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, format_bytes(g.length), egui::FontId::proportional(11.0), TEXT_PRIMARY);
                        if resp.clicked() {
                            *selection = Some(MapSelection::Gap(disk.disk_number, g.starting_offset));
                        }
                        let resp_menu = resp.clone();
                        resp_menu.context_menu(|ui| {
                            if ui.button(i18n::create_part_here(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::SelectAndCreatePart(disk.disk_number, Some(g.starting_offset), g.length));
                                ui.close();
                            }
                            if ui.button(i18n::copy_offset(lang)).clicked() {
                                ctx_event = Some(MapContextEvent::CopyText(g.starting_offset.to_string()));
                                ui.close();
                            }
                        });
                        resp.on_hover_text(format!("{}\nOffset: {} B\n{}: {}", i18n::unalloc_title(lang), g.starting_offset, i18n::tr(lang, "Størrelse", "Size"), format_bytes(g.length)));
                    }
                }
            }
        });
    ctx_event
}
