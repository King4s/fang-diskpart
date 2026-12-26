use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::backend::model::AuditEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    Da,
    En,
}

impl Default for Lang {
    fn default() -> Self {
        Self::Da
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
    CrtGreen,
    Amber,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Dark
    }
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::CrtGreen,
            Self::CrtGreen => Self::Amber,
            Self::Amber => Self::Dark,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub lang: Lang,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default = "default_true")]
    pub sound_chime: bool,
    #[serde(default = "default_w")]
    pub window_width: f32,
    #[serde(default = "default_h")]
    pub window_height: f32,
    #[serde(default = "default_true")]
    pub auto_backup_tables: bool,
}

fn default_true() -> bool { true }
fn default_w() -> f32 { 1320.0 }
fn default_h() -> f32 { 860.0 }

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            lang: Lang::Da,
            dark_mode: true,
            theme: ThemeMode::Dark,
            sound_chime: true,
            window_width: 1320.0,
            window_height: 860.0,
            auto_backup_tables: true,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("fang-diskpart");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn backups_dir() -> PathBuf {
    let dir = app_data_dir().join("backups");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn audit_log_path() -> PathBuf {
    app_data_dir().join("audit.jsonl")
}

impl AppSettings {
    pub fn load() -> Self {
        let path = settings_path();
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(settings_path(), json);
        }
    }
}

pub fn load_audit_log() -> Vec<AuditEntry> {
    let Ok(text) = fs::read_to_string(audit_log_path()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<AuditEntry>(line).ok())
        .collect()
}

pub fn append_audit_entry(entry: &AuditEntry) {
    if let Ok(line) = serde_json::to_string(entry) {
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(audit_log_path())
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

pub fn export_audit_json(entries: &[AuditEntry], path: &std::path::Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(entries)
        .map_err(|e| format!("JSON-serialisering fejlede: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Kunne ikke skrive fil: {e}"))
}

pub fn export_audit_markdown(entries: &[AuditEntry], path: &std::path::Path) -> Result<(), String> {
    let mut md = String::from("# FANG-DISKPART Aktivitetslog\n\n");
    md.push_str("| Tid | Mode | Status | Risiko | Handling | Detalje |\n");
    md.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for e in entries {
        let mode = if e.dry_run { "Dry-Run" } else { "Live" };
        let status = if e.success { "OK" } else { "FEJL" };
        let detail_flat = e.detail.replace('\n', " / ").replace('|', "\\|");
        let title_flat = e.title.replace('|', "\\|");
        md.push_str(&format!(
            "| {} | {mode} | {status} | {} | {title_flat} | {detail_flat} |\n",
            e.timestamp,
            e.risk.label_da()
        ));
    }
    fs::write(path, md).map_err(|e| format!("Kunne ikke skrive Markdown: {e}"))
}
