#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod ui;
mod verified;

use eframe::egui;

use crate::app::FangDiskpartApp;
use crate::backend::persistence::AppSettings;
use crate::ui::theme;

fn main() -> eframe::Result<()> {
    let settings = AppSettings::load();
    let size = [
        settings.window_width.clamp(900.0, 3840.0),
        settings.window_height.clamp(600.0, 2160.0),
    ];
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("FANG-DISKPART v0.3 — Verificeret Diskmanager")
            .with_inner_size(size)
            .with_min_inner_size([900.0, 600.0])
            .with_icon(theme::build_app_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "FANG-DISKPART",
        native_options,
        Box::new(move |cc| Ok(Box::new(FangDiskpartApp::new(cc, settings)))),
    )
}
