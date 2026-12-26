use eframe::egui::{self, Color32, CornerRadius, Stroke, Visuals};

use crate::backend::model::{PartitionInfo, RiskLevel};
use crate::backend::persistence::ThemeMode;

pub const BG_BASE: Color32 = Color32::from_rgb(16, 19, 24);
pub const BG_PANEL: Color32 = Color32::from_rgb(23, 27, 34);
pub const BG_CARD: Color32 = Color32::from_rgb(30, 35, 44);
pub const BG_CARD_HOVER: Color32 = Color32::from_rgb(38, 45, 56);
pub const BORDER: Color32 = Color32::from_rgb(52, 60, 74);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(230, 236, 245);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 160, 178);

pub const ACCENT_BLUE: Color32 = Color32::from_rgb(66, 153, 225);
pub const ACCENT_GREEN: Color32 = Color32::from_rgb(56, 189, 128);
pub const ACCENT_TEAL: Color32 = Color32::from_rgb(45, 212, 191);
pub const ACCENT_AMBER: Color32 = Color32::from_rgb(245, 178, 62);
pub const ACCENT_PURPLE: Color32 = Color32::from_rgb(168, 128, 245);
pub const ACCENT_RED: Color32 = Color32::from_rgb(239, 83, 80);
pub const ACCENT_SLATE: Color32 = Color32::from_rgb(96, 114, 138);
pub const UNALLOC_BG: Color32 = Color32::from_rgb(26, 30, 38);

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    match mode {
        ThemeMode::Light => {
            let mut v = Visuals::light();
            v.selection.bg_fill = Color32::from_rgba_unmultiplied(37, 99, 235, 45);
            v.selection.stroke = Stroke::new(1.0, ACCENT_BLUE);
            v.window_corner_radius = CornerRadius::same(8);
            ctx.set_visuals(v);
        }
        ThemeMode::CrtGreen => {
            let mut v = Visuals::dark();
            v.panel_fill = Color32::from_rgb(8, 14, 9);
            v.window_fill = Color32::from_rgb(12, 22, 14);
            v.faint_bg_color = Color32::from_rgb(16, 28, 18);
            v.extreme_bg_color = Color32::from_rgb(4, 8, 5);
            v.widgets.noninteractive.bg_fill = Color32::from_rgb(14, 24, 16);
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(120, 255, 145));
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(38, 92, 48));
            v.widgets.inactive.bg_fill = Color32::from_rgb(18, 34, 22);
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(155, 255, 175));
            v.widgets.hovered.bg_fill = Color32::from_rgb(28, 54, 34);
            v.selection.bg_fill = Color32::from_rgba_unmultiplied(78, 255, 104, 60);
            v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(78, 255, 104));
            v.window_corner_radius = CornerRadius::same(4);
            ctx.set_visuals(v);
        }
        ThemeMode::Amber => {
            let mut v = Visuals::dark();
            v.panel_fill = Color32::from_rgb(16, 12, 6);
            v.window_fill = Color32::from_rgb(24, 18, 10);
            v.faint_bg_color = Color32::from_rgb(30, 22, 12);
            v.extreme_bg_color = Color32::from_rgb(10, 7, 3);
            v.widgets.noninteractive.bg_fill = Color32::from_rgb(26, 20, 11);
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(255, 198, 96));
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(102, 72, 26));
            v.widgets.inactive.bg_fill = Color32::from_rgb(36, 26, 14);
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(255, 210, 125));
            v.widgets.hovered.bg_fill = Color32::from_rgb(54, 38, 18);
            v.selection.bg_fill = Color32::from_rgba_unmultiplied(245, 178, 62, 65);
            v.selection.stroke = Stroke::new(1.0, ACCENT_AMBER);
            v.window_corner_radius = CornerRadius::same(4);
            ctx.set_visuals(v);
        }
        ThemeMode::Dark => {
            let mut v = Visuals::dark();
            v.panel_fill = BG_BASE;
            v.window_fill = BG_PANEL;
            v.faint_bg_color = BG_CARD;
            v.extreme_bg_color = Color32::from_rgb(12, 14, 18);
            v.window_stroke = Stroke::new(1.0, BORDER);
            v.window_corner_radius = CornerRadius::same(8);
            v.widgets.noninteractive.bg_fill = BG_CARD;
            v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
            v.widgets.inactive.bg_fill = Color32::from_rgb(34, 41, 52);
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
            v.widgets.inactive.corner_radius = CornerRadius::same(6);
            v.widgets.hovered.bg_fill = BG_CARD_HOVER;
            v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
            v.widgets.hovered.corner_radius = CornerRadius::same(6);
            v.widgets.active.bg_fill = ACCENT_BLUE;
            v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
            v.selection.bg_fill = Color32::from_rgba_unmultiplied(66, 153, 225, 70);
            v.selection.stroke = Stroke::new(1.0, ACCENT_BLUE);
            ctx.set_visuals(v);
        }
    }
}

pub fn partition_color(p: &PartitionInfo) -> Color32 {
    if p.is_bitlocker {
        ACCENT_AMBER
    } else if p.type_label.contains("EFI") {
        ACCENT_TEAL
    } else if p.type_label.contains("Recovery") {
        ACCENT_AMBER
    } else if p.type_label.contains("MSR") {
        ACCENT_SLATE
    } else if let Some(fs) = p.file_system.as_deref() {
        match fs.to_ascii_uppercase().as_str() {
            "FAT32" | "EXFAT" | "FAT" => ACCENT_PURPLE,
            "REFS" => ACCENT_TEAL,
            _ => ACCENT_BLUE,
        }
    } else {
        Color32::from_rgb(76, 110, 156)
    }
}

pub fn risk_color(risk: RiskLevel) -> Color32 {
    match risk {
        RiskLevel::Safe => ACCENT_GREEN,
        RiskLevel::Caution => ACCENT_AMBER,
        RiskLevel::Destructive => Color32::from_rgb(249, 115, 22),
        RiskLevel::Critical => ACCENT_RED,
    }
}

pub fn temp_color(status: u8) -> Color32 {
    match status {
        2 => ACCENT_RED,
        1 => ACCENT_AMBER,
        _ => ACCENT_GREEN,
    }
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 38);
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, color))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(color).size(11.0).strong());
        });
}

/// Generates a crisp 64x64 RGBA disk+shield icon for the native window.
pub fn build_app_icon() -> egui::IconData {
    let w = 64u32;
    let h = 64u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let dx = x as f32 - 31.5;
            let dy = y as f32 - 31.5;
            let dist = (dx * dx + dy * dy).sqrt();
            if (25.0..=28.0).contains(&dist) {
                rgba[idx..idx + 4].copy_from_slice(&[56, 189, 128, 255]);
            } else if (8.0..25.0).contains(&dist) {
                let sector_ring = (dist > 17.5 && dist < 20.5) && (dx > 0.0 || dy < 0.0);
                if sector_ring {
                    rgba[idx..idx + 4].copy_from_slice(&[66, 153, 225, 255]);
                } else {
                    rgba[idx..idx + 4].copy_from_slice(&[24, 32, 46, 255]);
                }
            } else if (4.0..8.0).contains(&dist) {
                rgba[idx..idx + 4].copy_from_slice(&[56, 189, 128, 255]);
            } else if dist < 4.0 {
                rgba[idx..idx + 4].copy_from_slice(&[16, 19, 24, 255]);
            }
        }
    }
    egui::IconData { rgba, width: w, height: h }
}
