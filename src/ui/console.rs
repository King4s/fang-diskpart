use eframe::egui::{self, RichText, ScrollArea};

use crate::backend::actions::DiskAction;
use crate::backend::model::{FileSystemType, NewPartitionKind, RiskLevel, SystemSnapshot, VhdFormat, format_bytes};
use crate::backend::persistence::Lang;
use crate::ui::i18n;
use crate::ui::theme::{self, ACCENT_BLUE, ACCENT_GREEN, TEXT_MUTED, TEXT_PRIMARY};
use crate::verified::{partition_math, script_parser};

const AUTOCOMPLETE_WORDS: &[&str] = &[
    "LIST DISK", "LIST PARTITION", "LIST VOLUME", "SELECT DISK ", "SELECT PARTITION ",
    "SELECT VOLUME ", "DETAIL DISK", "DETAIL PARTITION", "RESCAN", "ONLINE DISK",
    "OFFLINE DISK", "ATTRIBUTES DISK SET READONLY", "ATTRIBUTES DISK CLEAR READONLY",
    "CREATE PARTITION PRIMARY", "CREATE PARTITION EFI", "CREATE PARTITION MSR",
    "DELETE PARTITION", "FORMAT FS=NTFS QUICK", "FORMAT FS=EXFAT QUICK",
    "FORMAT FS=FAT32 QUICK", "ASSIGN LETTER=", "REMOVE", "EXTEND SIZE=",
    "SHRINK DESIRED=", "CLEAN", "CLEAN ALL", "CONVERT GPT", "CONVERT MBR",
    "ACTIVE", "INACTIVE", "SELECT VDISK FILE=", "ATTACH VDISK", "ATTACH VDISK READONLY",
    "DETACH VDISK", "CREATE VDISK FILE=", "EXPAND VDISK MAXIMUM=", "COMPACT VDISK",
    "SET ID=", "GPT ATTRIBUTES=",
];

#[derive(Default)]
pub struct ConsoleState {
    pub input: String,
    pub output: Vec<String>,
    pub history: Vec<String>,
    pub history_pos: Option<usize>,
    pub script_preview: Vec<(String, RiskLevel, Option<DiskAction>)>,
    pub selected_disk: Option<u32>,
    pub selected_part: Option<u32>,
    pub selected_vol: Option<u32>,
    pub selected_vdisk: Option<String>,
}

impl ConsoleState {
    pub fn welcome(&mut self) {
        if self.output.is_empty() {
            self.output.push("FANG-DISKPART konsol klar (parser + sikkerhedsværn formelt verificeret i Fang).".into());
            self.output.push("Tip: Brug Pil op/ned til historik, Tab til autocomplete, eller 'Importér script (.txt)'.".into());
        }
    }

    pub fn analyze_script_text(&mut self, text: &str, snapshot: &SystemSnapshot) {
        self.script_preview.clear();
        let saved_disk = self.selected_disk;
        let saved_part = self.selected_part;
        let saved_vol = self.selected_vol;
        let saved_out_len = self.output.len();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.len() > 512 {
                continue;
            }
            let verb = script_parser::classify_command_verb(trimmed.as_bytes());
            if verb == script_parser::VERB_EMPTY_OR_COMMENT {
                continue;
            }
            let risk_code = script_parser::command_verb_to_risk(verb);
            let risk = RiskLevel::from_fang(risk_code.min(3));
            let act = self.execute_line_internal(trimmed, snapshot, false);
            self.script_preview.push((trimmed.to_string(), risk, act));
        }
        self.output.truncate(saved_out_len);
        self.selected_disk = saved_disk;
        self.selected_part = saved_part;
        self.selected_vol = saved_vol;
    }

    pub fn execute_line(&mut self, line: &str, snapshot: &SystemSnapshot) -> Option<DiskAction> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.history.push(trimmed.to_string());
        self.history_pos = None;
        self.execute_line_internal(trimmed, snapshot, true)
    }

    fn execute_line_internal(&mut self, trimmed: &str, snapshot: &SystemSnapshot, log_echo: bool) -> Option<DiskAction> {
        if log_echo {
            self.output.push(format!("FANG-DISKPART> {trimmed}"));
        }
        if trimmed.len() > 512 {
            self.output.push("Fejl: Linjen overstiger Fang-grænsen på 512 bytes.".into());
            return None;
        }
        let verb = script_parser::classify_command_verb(trimmed.as_bytes());
        let noun = script_parser::classify_target_noun(trimmed.as_bytes());
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        match verb {
            script_parser::VERB_EMPTY_OR_COMMENT => None,
            script_parser::VERB_LIST => { if log_echo { self.handle_list(noun, snapshot); } None }
            script_parser::VERB_SELECT => { self.handle_select(noun, tokens.get(2).copied(), snapshot, log_echo); None }
            script_parser::VERB_DETAIL => { if log_echo { self.handle_detail(noun, snapshot); } None }
            script_parser::VERB_RESCAN => Some(DiskAction::Rescan),
            script_parser::VERB_ONLINE => self.selected_disk.map(|d| DiskAction::OnlineDisk { disk_number: d }),
            script_parser::VERB_OFFLINE => self.selected_disk.map(|d| DiskAction::OfflineDisk { disk_number: d }),
            script_parser::VERB_ATTRIBUTES => {
                let dn = self.selected_disk?;
                let lower = trimmed.to_ascii_lowercase();
                if lower.contains("set") && lower.contains("readonly") {
                    Some(DiskAction::SetDiskReadOnly { disk_number: dn, readonly: true })
                } else if lower.contains("clear") && lower.contains("readonly") {
                    Some(DiskAction::SetDiskReadOnly { disk_number: dn, readonly: false })
                } else { None }
            }
            script_parser::VERB_CLEAN => self.selected_disk.map(|d| DiskAction::CleanDisk {
                disk_number: d, zero_all: noun == script_parser::NOUN_ALL,
            }),
            script_parser::VERB_CONVERT => {
                let dn = self.selected_disk?;
                if noun == script_parser::NOUN_GPT { Some(DiskAction::ConvertDisk { disk_number: dn, target_gpt: true }) }
                else if noun == script_parser::NOUN_MBR { Some(DiskAction::ConvertDisk { disk_number: dn, target_gpt: false }) }
                else { None }
            }
            script_parser::VERB_CREATE => self.handle_create(&tokens),
            script_parser::VERB_DELETE => self.selected_disk.zip(self.selected_part).map(|(d, p)| DiskAction::DeletePartition { disk_number: d, partition_number: p }),
            script_parser::VERB_FORMAT => self.handle_format(&tokens),
            script_parser::VERB_ASSIGN => self.handle_assign(&tokens, snapshot),
            script_parser::VERB_REMOVE => self.handle_remove(snapshot),
            script_parser::VERB_ACTIVE => self.selected_disk.zip(self.selected_part).map(|(d, p)| DiskAction::SetPartitionActive { disk_number: d, partition_number: p, active: true }),
            script_parser::VERB_INACTIVE => self.selected_disk.zip(self.selected_part).map(|(d, p)| DiskAction::SetPartitionActive { disk_number: d, partition_number: p, active: false }),
            script_parser::VERB_EXTEND => self.handle_extend(&tokens),
            script_parser::VERB_SHRINK => self.handle_shrink(&tokens),
            script_parser::VERB_ATTACH if noun == script_parser::NOUN_VDISK => {
                let path = self.selected_vdisk.clone()?;
                let ro = tokens.iter().any(|t| t.eq_ignore_ascii_case("readonly"));
                Some(DiskAction::AttachVdisk { path, readonly: ro })
            }
            script_parser::VERB_DETACH if noun == script_parser::NOUN_VDISK => {
                let path = self.selected_vdisk.clone()?;
                Some(DiskAction::DetachVdisk { path })
            }
            script_parser::VERB_EXPAND if noun == script_parser::NOUN_VDISK => {
                let path = self.selected_vdisk.clone()?;
                let mib = parse_kv(&tokens, "maximum=").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                Some(DiskAction::ExpandVdisk { path, new_size_mib: mib })
            }
            script_parser::VERB_COMPACT if noun == script_parser::NOUN_VDISK => {
                let path = self.selected_vdisk.clone()?;
                Some(DiskAction::CompactVdisk { path })
            }
            _ => {
                let low = trimmed.to_ascii_lowercase();
                if low.starts_with("set id=") {
                    let (dn, pn) = self.selected_disk.zip(self.selected_part)?;
                    let val = trimmed[7..].trim().trim_matches('"');
                    if val.contains('-') {
                        return Some(DiskAction::SetPartitionType { disk_number: dn, partition_number: pn, gpt_type_guid: Some(val.into()), mbr_type: None });
                    }
                    let mt = u8::from_str_radix(val.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()?;
                    return Some(DiskAction::SetPartitionType { disk_number: dn, partition_number: pn, gpt_type_guid: None, mbr_type: Some(mt) });
                }
                if low.starts_with("gpt attributes=") {
                    let (dn, pn) = self.selected_disk.zip(self.selected_part)?;
                    let raw = trimmed[15..].trim().trim_start_matches("0x").trim_start_matches("0X");
                    let mask = u64::from_str_radix(raw, 16).ok()?;
                    return Some(DiskAction::SetPartitionAttrs {
                        disk_number: dn,
                        partition_number: pn,
                        readonly: (mask & 0x1000_0000_0000_0000) != 0,
                        hidden: (mask & 0x4000_0000_0000_0000) != 0,
                        no_auto_mount: (mask & 0x8000_0000_0000_0000) != 0,
                    });
                }
                if log_echo {
                    self.output.push(format!("Ukendt kommando: {trimmed}"));
                }
                None
            }
        }
    }

    fn handle_list(&mut self, noun: u8, snapshot: &SystemSnapshot) {
        match noun {
            script_parser::NOUN_DISK => {
                self.output.push("  Disk ###  Status     Størrelse   Stil  Temp  Flags".into());
                for d in &snapshot.disks {
                    let sel = if self.selected_disk == Some(d.disk_number) { "*" } else { " " };
                    let st = if d.is_offline { "Offline" } else { "Online " };
                    let tmp = d.temp_c.map(|t| format!("{t}°C")).unwrap_or_else(|| "-".into());
                    let flag = if d.is_protected() { "SYSTEM/BOOT" } else { "" };
                    self.output.push(format!("{sel} Disk {:<3}  {st}    {:<10}  {:<4}  {:<4}  {flag}", d.disk_number, format_bytes(d.size_bytes), d.style.as_str(), tmp));
                }
            }
            script_parser::NOUN_PARTITION => {
                if let Some(d) = self.selected_disk.and_then(|n| snapshot.find_disk(n)) {
                    for p in &d.partitions {
                        let sel = if self.selected_part == Some(p.partition_number) { "*" } else { " " };
                        self.output.push(format!("{sel} Partition {:<3}  {:<16}  {:<10}  {} B", p.partition_number, p.type_label, format_bytes(p.length), p.starting_offset));
                    }
                }
            }
            script_parser::NOUN_VOLUME => {
                for v in &snapshot.volumes {
                    let sel = if self.selected_vol == Some(v.index) { "*" } else { " " };
                    let ltr = v.drive_letter.map(|c| format!("{c}")).unwrap_or_else(|| " ".into());
                    self.output.push(format!("{sel} Vol {:<3}  {ltr}  {:<12}  {:<5}  {}", v.index, v.label, v.file_system, format_bytes(v.total_bytes)));
                }
            }
            _ => self.output.push("Brug: LIST DISK | LIST PARTITION | LIST VOLUME".into()),
        }
    }

    fn handle_select(&mut self, noun: u8, arg: Option<&str>, snapshot: &SystemSnapshot, log_echo: bool) {
        if noun == script_parser::NOUN_VDISK {
            if let Some(raw) = arg {
                let p = if raw.to_ascii_lowercase().starts_with("file=") { &raw[5..] } else { raw };
                let clean = p.trim_matches('"').to_string();
                self.selected_vdisk = Some(clean.clone());
                if log_echo { self.output.push(format!("VDisk valgt: {clean}")); }
            }
            return;
        }
        let Some(raw) = arg else { return; };
        if raw.len() > 64 || !script_parser::has_valid_uint_ascii(raw.as_bytes()) { return; }
        let n = script_parser::parse_u64_ascii(raw.as_bytes()) as u32;
        match noun {
            script_parser::NOUN_DISK if snapshot.find_disk(n).is_some() => {
                self.selected_disk = Some(n);
                self.selected_part = None;
                if log_echo { self.output.push(format!("Disk {n} er nu valgt.")); }
            }
            script_parser::NOUN_PARTITION => {
                self.selected_part = Some(n);
                if log_echo { self.output.push(format!("Partition {n} er nu valgt.")); }
            }
            script_parser::NOUN_VOLUME => {
                self.selected_vol = Some(n);
                if log_echo { self.output.push(format!("Volume {n} er nu valgt.")); }
            }
            _ => {}
        }
    }

    fn handle_detail(&mut self, noun: u8, snapshot: &SystemSnapshot) {
        if noun == script_parser::NOUN_PARTITION {
            if let (Some(dn), Some(pn)) = (self.selected_disk, self.selected_part) {
                if let Some(p) = snapshot.find_disk(dn).and_then(|d| d.partitions.iter().find(|p| p.partition_number == pn)) {
                    self.output.push(format!("Partition {pn}: {} | {} | Offset {} B | FS: {}", p.type_label, format_bytes(p.length), p.starting_offset, p.file_system.as_deref().unwrap_or("-")));
                }
            }
        } else if let Some(d) = self.selected_disk.and_then(|n| snapshot.find_disk(n)) {
            self.output.push(format!("{} | ID: {} | Stil: {} | {} | Bus: {} | Beskyttet: {}", d.friendly_name, d.disk_id, d.style.as_str(), format_bytes(d.size_bytes), d.bus_type.as_str(), if d.is_protected() { "JA" } else { "Nej" }));
        }
    }

    fn handle_create(&mut self, tokens: &[&str]) -> Option<DiskAction> {
        if tokens.get(1).map(|s| s.eq_ignore_ascii_case("vdisk")).unwrap_or(false) {
            let path = parse_kv(tokens, "file=")?.trim_matches('"').to_string();
            let size_mib = parse_kv(tokens, "maximum=").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let dynamic = !parse_kv(tokens, "type=").map(|t| t.eq_ignore_ascii_case("fixed")).unwrap_or(false);
            let parent_path = parse_kv(tokens, "parent=").map(|s| s.trim_matches('"').to_string());
            let format = if path.to_ascii_lowercase().ends_with(".vhd") { VhdFormat::Vhd } else { VhdFormat::Vhdx };
            return Some(DiskAction::CreateVdisk { path, size_mib, dynamic, format, parent_path });
        }
        let disk_number = self.selected_disk?;
        let kind = match tokens.get(2).map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("primary") => NewPartitionKind::Primary,
            Some("efi") => NewPartitionKind::Efi,
            Some("msr") => NewPartitionKind::Msr,
            _ => return None,
        };
        let size_bytes = parse_kv(tokens, "size=").and_then(|v| v.parse::<u64>().ok()).map(partition_math::mib_to_bytes_checked);
        Some(DiskAction::CreatePartition { disk_number, kind, offset_bytes: None, size_bytes, drive_letter: None })
    }

    fn handle_format(&mut self, tokens: &[&str]) -> Option<DiskAction> {
        let (disk_number, partition_number) = self.selected_disk.zip(self.selected_part)?;
        let fs = match parse_kv(tokens, "fs=").unwrap_or("ntfs").to_ascii_lowercase().as_str() {
            "fat32" => FileSystemType::Fat32,
            "exfat" => FileSystemType::ExFat,
            "refs" => FileSystemType::ReFs,
            _ => FileSystemType::Ntfs,
        };
        let label = parse_kv(tokens, "label=").unwrap_or("").trim_matches('"').to_string();
        let quick = tokens.iter().any(|t| t.eq_ignore_ascii_case("quick"));
        Some(DiskAction::FormatVolume { disk_number, partition_number, fs, label, alloc_unit_bytes: 0, quick })
    }

    fn handle_assign(&mut self, tokens: &[&str], snapshot: &SystemSnapshot) -> Option<DiskAction> {
        let (disk_number, partition_number) = self.selected_disk.zip(self.selected_part)?;
        if let Some(m) = parse_kv(tokens, "mount=") {
            return Some(DiskAction::AssignMount { disk_number, partition_number, mount_dir: m.trim_matches('"').to_string() });
        }
        let letter = parse_kv(tokens, "letter=").and_then(|v| v.chars().next()).map(|c| c.to_ascii_uppercase()).or_else(|| snapshot.next_free_letter())?;
        Some(DiskAction::AssignLetter { disk_number, partition_number, letter })
    }

    fn handle_remove(&mut self, snapshot: &SystemSnapshot) -> Option<DiskAction> {
        let (disk_number, partition_number) = self.selected_disk.zip(self.selected_part)?;
        let letter = snapshot.find_disk(disk_number)?.partitions.iter().find(|p| p.partition_number == partition_number)?.drive_letter?;
        Some(DiskAction::RemoveLetter { disk_number, partition_number, letter })
    }

    fn handle_extend(&mut self, tokens: &[&str]) -> Option<DiskAction> {
        let (disk_number, partition_number) = self.selected_disk.zip(self.selected_part)?;
        let mib = parse_kv(tokens, "size=").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        Some(DiskAction::ExtendPartition { disk_number, partition_number, add_bytes: partition_math::mib_to_bytes_checked(mib) })
    }

    fn handle_shrink(&mut self, tokens: &[&str]) -> Option<DiskAction> {
        let (disk_number, partition_number) = self.selected_disk.zip(self.selected_part)?;
        let mib = parse_kv(tokens, "desired=").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        Some(DiskAction::ShrinkPartition { disk_number, partition_number, shrink_bytes: partition_math::mib_to_bytes_checked(mib), min_allowed_size: 0 })
    }
}

fn parse_kv<'a>(tokens: &'a [&'a str], prefix: &str) -> Option<&'a str> {
    let p_lower = prefix.to_ascii_lowercase();
    tokens.iter().find_map(|t| if t.to_ascii_lowercase().starts_with(&p_lower) { Some(&t[prefix.len()..]) } else { None })
}

pub enum ConsoleEvent {
    Action(DiskAction),
    EnqueueMany(Vec<DiskAction>),
}

pub fn render_console_tab(ui: &mut egui::Ui, state: &mut ConsoleState, snapshot: &SystemSnapshot, lang: Lang) -> Option<ConsoleEvent> {
    state.welcome();
    let mut ev = None;

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(i18n::console_title(lang)).strong().size(15.0));
        if let Some(d) = state.selected_disk { theme::badge(ui, &format!("Disk {d}"), ACCENT_BLUE); }
        if let Some(p) = state.selected_part { theme::badge(ui, &format!("Part {p}"), ACCENT_BLUE); }
        if ui.button(i18n::import_script(lang)).clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("Diskpart script", &["txt", "dps"]).pick_file() {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    state.analyze_script_text(&text, snapshot);
                }
            }
        }
        if !state.input.trim().is_empty() && state.input.len() <= 512 {
            let v = script_parser::classify_command_verb(state.input.as_bytes());
            let r = script_parser::command_verb_to_risk(v);
            if r <= 3 {
                theme::badge(ui, i18n::risk_label(lang, RiskLevel::from_fang(r)), theme::risk_color(RiskLevel::from_fang(r)));
            }
        }
    });

    if !state.script_preview.is_empty() {
        ui.add_space(4.0);
        egui::Frame::new().fill(theme::BG_CARD).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(i18n::static_analysis(lang)).strong());
                if ui.button(RichText::new(i18n::send_to_queue(lang)).color(ACCENT_GREEN)).clicked() {
                    let acts: Vec<DiskAction> = state.script_preview.iter().filter_map(|(_, _, a)| a.clone()).collect();
                    if !acts.is_empty() { ev = Some(ConsoleEvent::EnqueueMany(acts)); }
                    state.script_preview.clear();
                }
                if ui.button(i18n::close_report(lang)).clicked() { state.script_preview.clear(); }
            });
            for (line, risk, _) in &state.script_preview {
                ui.horizontal(|ui| {
                    theme::badge(ui, i18n::risk_label(lang, *risk), theme::risk_color(*risk));
                    ui.label(RichText::new(line).monospace().size(11.5));
                });
            }
        });
    }

    ui.add_space(6.0);
    let out_h = (ui.available_height() - 48.0).max(120.0);
    egui::Frame::new().fill(egui::Color32::from_rgb(12, 14, 18)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ScrollArea::vertical().max_height(out_h).stick_to_bottom(true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for line in &state.output {
                let color = if line.starts_with("FANG-DISKPART>") { ACCENT_BLUE } else if line.starts_with("Fejl") || line.starts_with("Ukendt") { theme::ACCENT_RED } else { TEXT_PRIMARY };
                ui.label(RichText::new(line).monospace().size(12.0).color(color));
            }
        });
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(">").monospace().color(TEXT_MUTED));
        let resp = ui.add(
            egui::TextEdit::singleline(&mut state.input)
                .desired_width((ui.available_width() - 90.0).max(120.0))
                .font(egui::TextStyle::Monospace)
                .hint_text(i18n::console_hint(lang)),
        );
        if resp.has_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !state.history.is_empty() {
                let next = state.history_pos.map(|p| p.saturating_sub(1)).unwrap_or(state.history.len() - 1);
                state.history_pos = Some(next);
                state.input = state.history[next].clone();
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                if let Some(p) = state.history_pos {
                    if p + 1 < state.history.len() {
                        state.history_pos = Some(p + 1);
                        state.input = state.history[p + 1].clone();
                    } else {
                        state.history_pos = None;
                        state.input.clear();
                    }
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Tab)) {
                let prefix = state.input.to_ascii_uppercase();
                if let Some(hit) = AUTOCOMPLETE_WORDS.iter().find(|w| w.starts_with(&prefix)) {
                    state.input = (*hit).to_string();
                }
            }
        }
        let run = ui.button(i18n::run_btn(lang)).clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        if run {
            let cmd = std::mem::take(&mut state.input);
            if let Some(act) = state.execute_line(&cmd, snapshot) {
                ev = Some(ConsoleEvent::Action(act));
            }
            resp.request_focus();
        }
    });
    ev
}
