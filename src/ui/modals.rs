use eframe::egui::{self, RichText};

use crate::backend::actions::{ActionValidation, DiskAction};
use crate::backend::model::{
    FileSystemType, NewPartitionKind, ResizeBounds, SystemSnapshot, format_bytes,
};
use crate::backend::persistence::Lang;
use crate::ui::i18n;
use crate::ui::theme::{self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_GREEN, ACCENT_RED, TEXT_MUTED};
use crate::verified::{disk_safety, partition_math};

const CERT_DISK_SAFETY: &str = include_str!("../../fang/disk_safety.cert.json");
const CERT_PARTITION_MATH: &str = include_str!("../../fang/partition_math.cert.json");
const CERT_SCRIPT_PARSER: &str = include_str!("../../fang/script_parser.cert.json");
const CERT_GPT_CRC: &str = include_str!("../../fang/gpt_crc.cert.json");
const CERT_PLAN_QUEUE: &str = include_str!("../../fang/plan_queue.cert.json");

#[derive(Debug, Clone)]
pub enum InputDialog {
    CreatePartition {
        disk_number: u32,
        offset_bytes: Option<u64>,
        max_bytes: u64,
        kind: NewPartitionKind,
        size_mib: String,
        use_max: bool,
        letter: String,
        format_now: bool,
        format_fs: FileSystemType,
        format_label: String,
    },
    PrepareUsbWizard {
        disk_number: u32,
        target_gpt: bool,
        fs: FileSystemType,
        label: String,
        letter: String,
    },
    FormatVolume {
        disk_number: u32,
        partition_number: u32,
        fs: FileSystemType,
        label: String,
        alloc_unit: u32,
        quick: bool,
    },
    AssignLetter {
        disk_number: u32,
        partition_number: u32,
        letter: String,
    },
    AssignMount {
        disk_number: u32,
        partition_number: u32,
        mount_dir: String,
    },
    SetLabel {
        disk_number: u32,
        partition_number: u32,
        label: String,
    },
    SetPartitionType {
        disk_number: u32,
        partition_number: u32,
        is_gpt: bool,
        gpt_guid: String,
        mbr_hex: String,
    },
    SetPartitionAttrs {
        disk_number: u32,
        partition_number: u32,
        readonly: bool,
        hidden: bool,
        no_auto_mount: bool,
    },
    ExtendPartition {
        disk_number: u32,
        partition_number: u32,
        add_mib: u64,
        bounds: Option<ResizeBounds>,
    },
    ShrinkPartition {
        disk_number: u32,
        partition_number: u32,
        current_bytes: u64,
        shrink_mib: u64,
        bounds: Option<ResizeBounds>,
    },
}

impl InputDialog {
    pub fn new_create_partition(disk_number: u32, offset_bytes: Option<u64>, max_bytes: u64, suggested_letter: Option<char>) -> Self {
        Self::CreatePartition {
            disk_number, offset_bytes, max_bytes, kind: NewPartitionKind::Primary, size_mib: String::new(),
            use_max: true, letter: suggested_letter.map(|c| c.to_string()).unwrap_or_default(),
            format_now: false, format_fs: FileSystemType::ExFat, format_label: String::new(),
        }
    }
    pub fn new_prepare_usb(disk_number: u32, suggested_letter: Option<char>) -> Self {
        Self::PrepareUsbWizard {
            disk_number,
            target_gpt: false,
            fs: FileSystemType::ExFat,
            label: "USB".into(),
            letter: suggested_letter.map(|c| c.to_string()).unwrap_or_default(),
        }
    }
    pub fn new_format(disk_number: u32, partition_number: u32, current_label: String) -> Self {
        Self::FormatVolume { disk_number, partition_number, fs: FileSystemType::Ntfs, label: current_label, alloc_unit: 0, quick: true }
    }
    pub fn new_assign_letter(disk_number: u32, partition_number: u32, suggested: char) -> Self {
        Self::AssignLetter { disk_number, partition_number, letter: suggested.to_string() }
    }
    pub fn new_assign_mount(disk_number: u32, partition_number: u32) -> Self {
        Self::AssignMount { disk_number, partition_number, mount_dir: "C:\\Mounts\\Data".into() }
    }
    pub fn new_set_label(disk_number: u32, partition_number: u32, current: String) -> Self {
        Self::SetLabel { disk_number, partition_number, label: current }
    }
    pub fn new_set_type(disk_number: u32, partition_number: u32, is_gpt: bool, current_guid: String, current_mbr: u8) -> Self {
        Self::SetPartitionType { disk_number, partition_number, is_gpt, gpt_guid: current_guid, mbr_hex: format!("0x{current_mbr:02X}") }
    }
    pub fn new_set_attrs(disk_number: u32, partition_number: u32, readonly: bool, hidden: bool, no_auto_mount: bool) -> Self {
        Self::SetPartitionAttrs { disk_number, partition_number, readonly, hidden, no_auto_mount }
    }
    pub fn new_extend(disk_number: u32, partition_number: u32, bounds: Option<ResizeBounds>) -> Self {
        Self::ExtendPartition { disk_number, partition_number, add_mib: 1024, bounds }
    }
    pub fn new_shrink(disk_number: u32, partition_number: u32, current_bytes: u64, bounds: Option<ResizeBounds>) -> Self {
        Self::ShrinkPartition { disk_number, partition_number, current_bytes, shrink_mib: 1024, bounds }
    }
}

pub enum DialogSubmit {
    Execute(DiskAction),
    Enqueue(DiskAction),
    EnqueueMany(Vec<DiskAction>),
}

pub fn render_input_dialog(ctx: &egui::Context, dialog: &mut Option<InputDialog>, lang: Lang) -> Option<DialogSubmit> {
    let Some(dlg) = dialog.as_mut() else { return None; };
    let mut submit = None;
    let mut cancel = false;

    let title = match dlg {
        InputDialog::CreatePartition { disk_number, .. } => format!("{} Disk {disk_number}", i18n::tr(lang, "Opret partition på", "Create partition on")),
        InputDialog::PrepareUsbWizard { disk_number, .. } => format!("{} {disk_number}", i18n::tr(lang, "Klargør USB/Disk", "Prepare USB/Disk")),
        InputDialog::FormatVolume { disk_number, partition_number, .. } => format!("{} Disk {disk_number} Part {partition_number}", i18n::tr(lang, "Formatér", "Format")),
        InputDialog::AssignLetter { disk_number, partition_number, .. } => format!("{} (Disk {disk_number} Part {partition_number})", i18n::tr(lang, "Tildel bogstav", "Assign letter")),
        InputDialog::AssignMount { disk_number, partition_number, .. } => format!("{} (Disk {disk_number} Part {partition_number})", i18n::tr(lang, "Montér i NTFS-mappe", "Mount in NTFS folder")),
        InputDialog::SetLabel { disk_number, partition_number, .. } => format!("{} (Disk {disk_number} Part {partition_number})", i18n::tr(lang, "Skift label", "Set label")),
        InputDialog::SetPartitionType { disk_number, partition_number, .. } => format!("SET ID / Type (Disk {disk_number} Part {partition_number})"),
        InputDialog::SetPartitionAttrs { disk_number, partition_number, .. } => format!("{} (Disk {disk_number} Part {partition_number})", i18n::tr(lang, "GPT-attributter", "GPT attributes")),
        InputDialog::ExtendPartition { disk_number, partition_number, .. } => format!("{} (Disk {disk_number} Part {partition_number})", i18n::tr(lang, "Udvid", "Extend")),
        InputDialog::ShrinkPartition { disk_number, partition_number, .. } => format!("{} (Disk {disk_number} Part {partition_number})", i18n::tr(lang, "Formindsk", "Shrink")),
    };

    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(390.0);
            let built: Option<DiskAction>;
            let mut wizard_actions: Option<Vec<DiskAction>> = None;
            match dlg {
                InputDialog::CreatePartition { disk_number, offset_bytes, max_bytes, kind, size_mib, use_max, letter, format_now, format_fs, format_label } => {
                    ui.label(format!("Ledig plads: {}", format_bytes(*max_bytes)));
                    ui.horizontal(|ui| {
                        for k in [NewPartitionKind::Primary, NewPartitionKind::Efi, NewPartitionKind::Msr] {
                            ui.selectable_value(kind, k, k.as_str());
                        }
                    });
                    ui.checkbox(use_max, "Brug maksimal ledig plads");
                    if !*use_max {
                        ui.horizontal(|ui| { ui.label("Størrelse (MiB):"); ui.text_edit_singleline(size_mib); });
                    }
                    if *kind == NewPartitionKind::Primary {
                        ui.horizontal(|ui| { ui.label("Bogstav (valgfri):"); ui.add(egui::TextEdit::singleline(letter).desired_width(40.0)); });
                        ui.checkbox(format_now, "Formatér med det samme (via Batch-kø)");
                        if *format_now {
                            ui.horizontal(|ui| {
                                for f in [FileSystemType::Ntfs, FileSystemType::ExFat, FileSystemType::Fat32] {
                                    ui.selectable_value(format_fs, f, f.as_str());
                                }
                            });
                            ui.horizontal(|ui| { ui.label("Label:"); ui.text_edit_singleline(format_label); });
                        }
                    }
                    let create = DiskAction::CreatePartition {
                        disk_number: *disk_number,
                        kind: *kind,
                        offset_bytes: *offset_bytes,
                        size_bytes: if *use_max { None } else { size_mib.trim().parse::<u64>().ok().map(partition_math::mib_to_bytes_checked) },
                        drive_letter: if *kind == NewPartitionKind::Primary {
                            letter.trim().chars().next().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase())
                        } else { None },
                    };
                    if *kind == NewPartitionKind::Primary && *format_now {
                        wizard_actions = Some(vec![
                            create.clone(),
                            DiskAction::FormatVolume {
                                disk_number: *disk_number,
                                partition_number: 1,
                                fs: *format_fs,
                                label: format_label.trim().to_string(),
                                alloc_unit_bytes: 0,
                                quick: true,
                            },
                        ]);
                    }
                    built = Some(create);
                }
                InputDialog::PrepareUsbWizard { disk_number, target_gpt, fs, label, letter } => {
                    ui.label("Bygger 4-trins plan i Batch-køen: CLEAN → Konvertér → Create → Format");
                    ui.horizontal(|ui| {
                        ui.selectable_value(target_gpt, false, "MBR");
                        ui.selectable_value(target_gpt, true, "GPT");
                    });
                    ui.horizontal(|ui| {
                        for f in [FileSystemType::ExFat, FileSystemType::Ntfs, FileSystemType::Fat32] {
                            ui.selectable_value(fs, f, f.as_str());
                        }
                    });
                    ui.horizontal(|ui| { ui.label("Label:"); ui.text_edit_singleline(label); });
                    ui.horizontal(|ui| { ui.label("Bogstav:"); ui.add(egui::TextEdit::singleline(letter).desired_width(40.0)); });
                    let ch = letter.trim().chars().next().filter(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase());
                    wizard_actions = Some(vec![
                        DiskAction::CleanDisk { disk_number: *disk_number, zero_all: false },
                        DiskAction::ConvertDisk { disk_number: *disk_number, target_gpt: *target_gpt },
                        DiskAction::CreatePartition { disk_number: *disk_number, kind: NewPartitionKind::Primary, offset_bytes: None, size_bytes: None, drive_letter: ch },
                        DiskAction::FormatVolume { disk_number: *disk_number, partition_number: 1, fs: *fs, label: label.trim().to_string(), alloc_unit_bytes: 0, quick: true },
                    ]);
                    built = None;
                }
                InputDialog::FormatVolume { disk_number, partition_number, fs, label, alloc_unit, quick } => {
                    ui.horizontal(|ui| {
                        for f in [FileSystemType::Ntfs, FileSystemType::Fat32, FileSystemType::ExFat, FileSystemType::ReFs] {
                            ui.selectable_value(fs, f, f.as_str());
                        }
                    });
                    ui.horizontal(|ui| { ui.label("Label:"); ui.text_edit_singleline(label); });
                    ui.horizontal(|ui| {
                        ui.label("Cluster:");
                        egui::ComboBox::from_id_salt("alloc_unit_combo")
                            .selected_text(if *alloc_unit == 0 { "Standard".into() } else { format!("{alloc_unit} B") })
                            .show_ui(ui, |ui| {
                                for au in [0u32, 4096, 8192, 16384, 32768, 65536] {
                                    ui.selectable_value(alloc_unit, au, if au == 0 { "Standard".into() } else { format!("{au} B") });
                                }
                            });
                    });
                    ui.checkbox(quick, "Hurtigformatering (Quick)");
                    built = Some(DiskAction::FormatVolume {
                        disk_number: *disk_number, partition_number: *partition_number, fs: *fs,
                        label: label.trim().to_string(), alloc_unit_bytes: *alloc_unit, quick: *quick,
                    });
                }
                InputDialog::AssignLetter { disk_number, partition_number, letter } => {
                    ui.horizontal(|ui| { ui.label("Drevbogstav:"); ui.add(egui::TextEdit::singleline(letter).desired_width(40.0)); });
                    let ch = letter.trim().chars().next().unwrap_or('?').to_ascii_uppercase();
                    built = Some(DiskAction::AssignLetter { disk_number: *disk_number, partition_number: *partition_number, letter: ch });
                }
                InputDialog::AssignMount { disk_number, partition_number, mount_dir } => {
                    ui.label("Tom NTFS-mappe (f.eks. C:\\Mounts\\Data):");
                    ui.text_edit_singleline(mount_dir);
                    built = Some(DiskAction::AssignMount { disk_number: *disk_number, partition_number: *partition_number, mount_dir: mount_dir.trim().to_string() });
                }
                InputDialog::SetLabel { disk_number, partition_number, label } => {
                    ui.horizontal(|ui| { ui.label("Ny label:"); ui.text_edit_singleline(label); });
                    built = Some(DiskAction::SetVolumeLabel { disk_number: *disk_number, partition_number: *partition_number, label: label.trim().to_string() });
                }
                InputDialog::SetPartitionType { disk_number, partition_number, is_gpt, gpt_guid, mbr_hex } => {
                    if *is_gpt {
                        ui.label("Vælg kendt GPT Type GUID eller indtast:");
                        ui.horizontal_wrapped(|ui| {
                            for (name, g) in [
                                ("Basic Data", "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"),
                                ("EFI", "C12A7328-F81F-11D2-BA4B-00A0C93EC93B"),
                                ("MSR", "E3C9E316-0B5C-4DB8-817D-F92DF00215AE"),
                                ("Recovery", "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC"),
                                ("Linux", "0FC63DAF-8483-4772-8E79-3D69D8477DE4"),
                            ] {
                                if ui.button(name).clicked() { *gpt_guid = g.into(); }
                            }
                        });
                        ui.text_edit_singleline(gpt_guid);
                        built = Some(DiskAction::SetPartitionType { disk_number: *disk_number, partition_number: *partition_number, gpt_type_guid: Some(gpt_guid.trim().to_string()), mbr_type: None });
                    } else {
                        ui.horizontal(|ui| { ui.label("MBR Type (hex):"); ui.text_edit_singleline(mbr_hex); });
                        let mt = u8::from_str_radix(mbr_hex.trim().trim_start_matches("0x").trim_start_matches("0X"), 16).unwrap_or(0x07);
                        built = Some(DiskAction::SetPartitionType { disk_number: *disk_number, partition_number: *partition_number, gpt_type_guid: None, mbr_type: Some(mt) });
                    }
                }
                InputDialog::SetPartitionAttrs { disk_number, partition_number, readonly, hidden, no_auto_mount } => {
                    ui.checkbox(readonly, "Read-Only (skrivebeskyttet)");
                    ui.checkbox(hidden, "Hidden (skjult)");
                    ui.checkbox(no_auto_mount, "No Auto-Mount (intet automatisk drevbogstav)");
                    built = Some(DiskAction::SetPartitionAttrs { disk_number: *disk_number, partition_number: *partition_number, readonly: *readonly, hidden: *hidden, no_auto_mount: *no_auto_mount });
                }
                InputDialog::ExtendPartition { disk_number, partition_number, add_mib, bounds } => {
                    let max_mib = bounds.map(|b| partition_math::bytes_to_mib_floor(b.max_bytes)).unwrap_or(65536).max(1);
                    if let Some(b) = bounds {
                        ui.label(format!("Understøttet maks udvidelse: {}", format_bytes(b.max_bytes)));
                    }
                    ui.add(egui::Slider::new(add_mib, 1..=max_mib).text("MiB"));
                    built = Some(DiskAction::ExtendPartition {
                        disk_number: *disk_number, partition_number: *partition_number,
                        add_bytes: partition_math::mib_to_bytes_checked(*add_mib),
                    });
                }
                InputDialog::ShrinkPartition { disk_number, partition_number, current_bytes, shrink_mib, bounds } => {
                    let min_allowed = bounds.map(|b| b.min_bytes).unwrap_or(0);
                    let max_shrink_mib = partition_math::bytes_to_mib_floor(current_bytes.saturating_sub(min_allowed)).max(1);
                    if let Some(b) = bounds {
                        ui.label(format!("Min. størrelse: {} · Maks formindskelse: {} MiB", format_bytes(b.min_bytes), max_shrink_mib));
                    }
                    ui.add(egui::Slider::new(shrink_mib, 1..=max_shrink_mib).text("MiB"));
                    built = Some(DiskAction::ShrinkPartition {
                        disk_number: *disk_number, partition_number: *partition_number,
                        shrink_bytes: partition_math::mib_to_bytes_checked(*shrink_mib),
                        min_allowed_size: min_allowed,
                    });
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if let Some(list) = wizard_actions {
                    if ui.button(RichText::new(i18n::send_plan_to_queue(lang)).color(ACCENT_GREEN)).clicked() {
                        submit = Some(DialogSubmit::EnqueueMany(list));
                    }
                } else if let Some(act) = built {
                    if ui.button(RichText::new(i18n::continue_to_fang(lang)).color(ACCENT_GREEN)).clicked() {
                        submit = Some(DialogSubmit::Execute(act.clone()));
                    }
                    if ui.button(i18n::add_to_queue(lang)).clicked() {
                        submit = Some(DialogSubmit::Enqueue(act));
                    }
                }
                if ui.button(i18n::cancel_btn(lang)).clicked() { cancel = true; }
            });
        });

    if submit.is_some() || cancel { *dialog = None; }
    submit
}

pub enum ConfirmOutcome {
    Execute { action: DiskAction, confirmed: bool },
    Cancel,
}

pub fn render_confirm_modal(
    ctx: &egui::Context,
    pending: &Option<DiskAction>,
    confirm_text: &mut String,
    _snapshot: &SystemSnapshot,
    dry_run: bool,
    validation: &ActionValidation,
    lang: Lang,
) -> Option<ConfirmOutcome> {
    let action = pending.as_ref()?;
    let mut outcome = None;
    egui::Window::new(i18n::fang_safety_title(lang))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(490.0);
            ui.horizontal(|ui| {
                theme::badge(ui, i18n::risk_label(lang, validation.risk), theme::risk_color(validation.risk));
                if dry_run { theme::badge(ui, i18n::tr(lang, "DRY-RUN AKTIV", "DRY-RUN ACTIVE"), ACCENT_BLUE); }
                if validation.hard_blocked { theme::badge(ui, i18n::tr(lang, "BLOKERET", "BLOCKED"), ACCENT_RED); }
                if validation.vss_warning { theme::badge(ui, "VSS SNAPSHOTS", ACCENT_AMBER); }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(action.title_da()).strong().size(15.0));
            ui.add_space(4.0);
            let msg_color = if validation.hard_blocked { ACCENT_RED } else if dry_run { ACCENT_BLUE } else { ACCENT_GREEN };
            let msg = i18n::guard_message(lang, validation.guard_code, &validation.message_da);
            ui.label(RichText::new(format!("{msg} (Fang kode {})", validation.guard_code)).color(msg_color));

            ui.add_space(8.0);
            ui.label(RichText::new(i18n::planned_calls(lang)).color(TEXT_MUTED).size(12.0));
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(12, 14, 18))
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    for line in &validation.preview_commands {
                        ui.label(RichText::new(line).monospace().size(11.5));
                    }
                });

            let phrase_ok = match &validation.confirmation_phrase {
                Some(expected) if !dry_run && !validation.hard_blocked => {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("Skriv præcist \"{expected}\" for at bekræfte:")).color(ACCENT_AMBER));
                    ui.text_edit_singleline(confirm_text);
                    if confirm_text.len() <= 256 && expected.len() <= 256 {
                        disk_safety::validate_confirmation_phrase(confirm_text.as_bytes(), expected.as_bytes())
                    } else { false }
                }
                _ => true,
            };

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if dry_run {
                    if ui.button(i18n::run_dry_run(lang)).clicked() {
                        outcome = Some(ConfirmOutcome::Execute { action: action.clone(), confirmed: false });
                    }
                } else {
                    let can_run = !validation.hard_blocked && phrase_ok;
                    let btn_label = if validation.risk.requires_phrase() {
                        RichText::new(i18n::exec_destructive(lang)).color(ACCENT_RED)
                    } else {
                        RichText::new(i18n::exec_action(lang)).color(ACCENT_GREEN)
                    };
                    if ui.add_enabled(can_run, egui::Button::new(btn_label)).clicked() {
                        outcome = Some(ConfirmOutcome::Execute { action: action.clone(), confirmed: true });
                    }
                }
                if ui.button(i18n::cancel_btn(lang)).clicked() { outcome = Some(ConfirmOutcome::Cancel); }
            });
        });
    outcome
}

pub fn render_proofs_modal(ctx: &egui::Context, open: &mut bool, lang: Lang) {
    if !*open { return; }
    let mut keep = true;
    egui::Window::new(i18n::proofs_title(lang))
        .open(&mut keep)
        .resizable(true)
        .default_width(600.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(RichText::new(i18n::proofs_summary(lang)).color(ACCENT_GREEN).strong());
            ui.add_space(6.0);
            for (name, raw) in [
                ("disk_safety.fg", CERT_DISK_SAFETY),
                ("partition_math.fg", CERT_PARTITION_MATH),
                ("script_parser.fg", CERT_SCRIPT_PARSER),
                ("gpt_crc.fg", CERT_GPT_CRC),
                ("plan_queue.fg", CERT_PLAN_QUEUE),
            ] {
                let parsed: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
                let vcs = parsed["proved_vcs"].as_u64().unwrap_or(0);
                let sha = parsed["source_sha256"].as_str().unwrap_or("?");
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(20, 24, 30))
                    .corner_radius(egui::CornerRadius::same(5))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            theme::badge(ui, &format!("{vcs} VCs"), ACCENT_GREEN);
                            ui.label(RichText::new(name).strong());
                        });
                        ui.label(RichText::new(format!("SHA-256: {sha}")).monospace().size(10.5).color(TEXT_MUTED));
                    });
                ui.add_space(3.0);
            }
        });
    if !keep { *open = false; }
}

pub fn render_batch_confirm_modal(
    ctx: &egui::Context,
    open: &mut bool,
    queue: &[crate::backend::actions::QueuedAction],
    dry_run: bool,
    confirm_text: &mut String,
    lang: Lang,
) -> Option<bool> {
    if !*open { return None; }
    let mut result = None;
    let expected = format!("RUN QUEUE {} OPS", queue.len());
    egui::Window::new(i18n::batch_confirm_title(lang))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(480.0);
            if dry_run {
                theme::badge(ui, i18n::tr(lang, "DRY-RUN AKTIV", "DRY-RUN ACTIVE"), ACCENT_BLUE);
            } else {
                theme::badge(ui, i18n::tr(lang, "LIVE UDFØRELSE", "LIVE EXECUTION"), ACCENT_RED);
            }
            ui.add_space(6.0);
            for (i, item) in queue.iter().enumerate() {
                ui.label(format!("{}. {}", i + 1, item.action.title_da()));
            }
            let phrase_ok = if dry_run {
                true
            } else {
                ui.add_space(8.0);
                ui.label(RichText::new(format!("Skriv præcist \"{expected}\" for at køre køen:")).color(ACCENT_AMBER));
                ui.text_edit_singleline(confirm_text);
                confirm_text.len() <= 256
                    && expected.len() <= 256
                    && disk_safety::validate_confirmation_phrase(confirm_text.as_bytes(), expected.as_bytes())
            };
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(phrase_ok, egui::Button::new(RichText::new(if dry_run { "Kør Dry-Run kø" } else { "UDFØR BATCH-KØ" }).color(if dry_run { ACCENT_BLUE } else { ACCENT_RED }))).clicked() {
                    result = Some(true);
                }
                if ui.button("Annuller").clicked() {
                    result = Some(false);
                }
            });
        });
    if result.is_some() {
        *open = false;
        confirm_text.clear();
    }
    result
}
