use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use chrono::Local;
use eframe::egui::{self, RichText, ScrollArea};

use crate::backend::actions::{DiskAction, QueuedAction};
use crate::backend::model::{
    AttachedVhdInfo, AuditEntry, BackupRecord, RawSectorsSnapshot, RiskLevel, SystemSnapshot,
};
use crate::backend::persistence::{self, AppSettings, Lang};
use crate::backend::{hotplug, storage_ops, sys_utils, win32_backup, win32_discovery, win32_read, win32_vhd};
use crate::ui::console::{self, ConsoleEvent, ConsoleState};
use crate::ui::disk_map::{self, MapContextEvent, MapSelection};
use crate::ui::extra_tabs::{self, HexTabEvent, VhdTabEvent};
use crate::ui::i18n;
use crate::ui::modals::{self, ConfirmOutcome, DialogSubmit, InputDialog};
use crate::ui::panels::{self, AppTab, InspectorEvent};
use crate::ui::theme::{self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_GREEN, ACCENT_RED, BG_PANEL, TEXT_MUTED, TEXT_PRIMARY};

enum BgMessage {
    ScanDone(SystemSnapshot),
    ActionProgress { label: String, permille: Option<u64> },
    ActionDone { title: String, risk: RiskLevel, dry_run: bool, result: Result<String, String> },
    HeadersDone(Result<RawSectorsSnapshot, String>),
    BackupsDone(Vec<BackupRecord>),
    AttachedVhdsDone(Vec<AttachedVhdInfo>),
    ResizeBoundsDone { disk_number: u32, partition_number: u32, extend: bool, current_bytes: u64, bounds: Option<crate::backend::model::ResizeBounds> },
}

pub struct FangDiskpartApp {
    settings: AppSettings,
    snapshot: SystemSnapshot,
    rx: Receiver<BgMessage>,
    hotplug_rx: Receiver<()>,
    tx: mpsc::Sender<BgMessage>,
    busy: bool,
    progress_label: Option<String>,
    progress_permille: Option<u64>,
    cancel_flag: Arc<AtomicBool>,
    status_banner: Option<(String, bool)>,
    dry_run: bool,
    active_tab: AppTab,
    selection: Option<MapSelection>,
    input_dialog: Option<InputDialog>,
    pending_action: Option<DiskAction>,
    confirm_text: String,
    batch_confirm_open: bool,
    batch_confirm_text: String,
    proofs_open: bool,
    console: ConsoleState,
    audit_log: Vec<AuditEntry>,
    queue: Vec<QueuedAction>,
    next_queue_id: u64,
    // VHD tab
    vhd_path: String,
    vhd_parent_path: String,
    vhd_size_mib: String,
    vhd_dynamic: bool,
    vhd_readonly: bool,
    vhd_is_vhdx: bool,
    attached_vhds: Vec<AttachedVhdInfo>,
    // Hex & backup tab
    hex_disk: u32,
    raw_headers: Option<RawSectorsSnapshot>,
    backups: Vec<BackupRecord>,
}

impl FangDiskpartApp {
    pub fn new(cc: &eframe::CreationContext<'_>, settings: AppSettings) -> Self {
        theme::apply_theme(&cc.egui_ctx, settings.theme);
        let (tx, rx) = mpsc::channel();
        let (hot_tx, hotplug_rx) = mpsc::channel();
        let egui_ctx = cc.egui_ctx.clone();
        hotplug::spawn_device_watcher(hot_tx, move || egui_ctx.request_repaint());

        let mut app = Self {
            settings,
            snapshot: SystemSnapshot::default(),
            rx,
            hotplug_rx,
            tx,
            busy: false,
            progress_label: None,
            progress_permille: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            status_banner: None,
            dry_run: true,
            active_tab: AppTab::Disks,
            selection: None,
            input_dialog: None,
            pending_action: None,
            confirm_text: String::new(),
            batch_confirm_open: false,
            batch_confirm_text: String::new(),
            proofs_open: false,
            console: ConsoleState::default(),
            audit_log: persistence::load_audit_log(),
            queue: Vec::new(),
            next_queue_id: 1,
            vhd_path: String::new(),
            vhd_parent_path: String::new(),
            vhd_size_mib: "1024".into(),
            vhd_dynamic: true,
            vhd_readonly: false,
            vhd_is_vhdx: true,
            attached_vhds: Vec::new(),
            hex_disk: 0,
            raw_headers: None,
            backups: win32_backup::list_backups(),
        };
        app.start_scan();
        app
    }

    fn start_scan(&mut self) {
        if self.busy { return; }
        self.busy = true;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let snap = win32_read::enumerate_storage();
            let _ = tx.send(BgMessage::ScanDone(snap));
        });
    }

    fn request_action(&mut self, action: DiskAction) {
        self.confirm_text.clear();
        self.pending_action = Some(action);
    }

    fn enqueue_action(&mut self, action: DiskAction) {
        match storage_ops::queue_add_check(self.queue.len(), &action, &self.snapshot) {
            Ok(()) => {
                let id = self.next_queue_id;
                self.next_queue_id += 1;
                self.status_banner = Some((format!("Tilføjede til kø: {}", action.title_da()), true));
                self.queue.push(QueuedAction { id, action });
            }
            Err(e) => self.status_banner = Some((e, false)),
        }
    }

    fn dispatch_action(&mut self, action: DiskAction, confirmed: bool) {
        if self.busy { return; }
        let snapshot = self.snapshot.clone();
        let dry_run = self.dry_run;
        let auto_backup = self.settings.auto_backup_tables;
        let title = action.title_da();
        let risk = storage_ops::validate_action(&action, &snapshot, dry_run, confirmed).risk;
        self.busy = true;
        self.progress_label = Some(format!("Starter: {title}"));
        self.progress_permille = None;
        self.cancel_flag.store(false, Ordering::Relaxed);
        let cancel = Arc::clone(&self.cancel_flag);
        let tx = self.tx.clone();
        thread::spawn(move || {
            let tx_p = tx.clone();
            let result = storage_ops::execute_action_with_progress(&action, &snapshot, dry_run, confirmed, auto_backup, &cancel, |label, permille| {
                let _ = tx_p.send(BgMessage::ActionProgress { label, permille });
            });
            let _ = tx.send(BgMessage::ActionDone { title, risk, dry_run, result });
        });
    }

    fn dispatch_batch_queue(&mut self, items: Vec<QueuedAction>) {
        if self.busy || items.is_empty() { return; }
        let snapshot = self.snapshot.clone();
        let dry_run = self.dry_run;
        let auto_backup = self.settings.auto_backup_tables;
        self.busy = true;
        self.cancel_flag.store(false, Ordering::Relaxed);
        let cancel = Arc::clone(&self.cancel_flag);
        let tx = self.tx.clone();
        thread::spawn(move || {
            let tx_p = tx.clone();
            let result = storage_ops::execute_batch_queue(&items, &snapshot, dry_run, auto_backup, &cancel, |label, permille| {
                let _ = tx_p.send(BgMessage::ActionProgress { label, permille });
            });
            let _ = tx.send(BgMessage::ActionDone {
                title: format!("Batch-kø ({} trin)", items.len()),
                risk: RiskLevel::Critical,
                dry_run,
                result,
            });
        });
    }

    fn open_resize_dialog(&mut self, disk_number: u32, partition_number: u32, extend: bool) {
        let current_bytes = self
            .snapshot
            .find_disk(disk_number)
            .and_then(|d| d.partitions.iter().find(|p| p.partition_number == partition_number))
            .map(|p| p.length)
            .unwrap_or(0);
        let tx = self.tx.clone();
        thread::spawn(move || {
            let bounds = storage_ops::query_resize_bounds(disk_number, partition_number).ok();
            let _ = tx.send(BgMessage::ResizeBoundsDone { disk_number, partition_number, extend, current_bytes, bounds });
        });
    }

    fn load_headers(&mut self, disk_number: u32) {
        self.hex_disk = disk_number;
        self.active_tab = AppTab::HexBackup;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(BgMessage::HeadersDone(win32_discovery::read_raw_disk_headers(disk_number)));
        });
    }

    fn backup_disk(&mut self, disk_number: u32) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = win32_backup::backup_partition_table(disk_number)
                .map(|r| format!("Backup gemt: {} (CRC32 0x{:08X})", r.path, r.head_crc32));
            let _ = tx.send(BgMessage::ActionDone { title: format!("Backup Disk {disk_number}"), risk: RiskLevel::Safe, dry_run: false, result: res });
            let _ = tx.send(BgMessage::BackupsDone(win32_backup::list_backups()));
        });
    }

    fn drain_messages(&mut self) {
        while self.hotplug_rx.try_recv().is_ok() {
            self.start_scan();
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BgMessage::ScanDone(snap) => {
                    self.busy = false;
                    self.progress_label = None;
                    self.progress_permille = None;
                    if self.selection.is_none() {
                        self.selection = snap.disks.first().map(|d| MapSelection::Disk(d.disk_number));
                    }
                    self.snapshot = snap;
                }
                BgMessage::ActionProgress { label, permille } => {
                    self.progress_label = Some(label);
                    self.progress_permille = permille;
                }
                BgMessage::ActionDone { title, risk, dry_run, result } => {
                    self.busy = false;
                    self.progress_label = None;
                    self.progress_permille = None;
                    let (success, detail) = match result { Ok(out) => (true, out), Err(err) => (false, err) };
                    self.console.output.push(detail.clone());
                    self.status_banner = Some((format!("{title}: {}", detail.lines().next().unwrap_or("")), success));
                    let is_backup = title.starts_with("Backup ");
                    let entry = AuditEntry {
                        timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                        title, risk, dry_run, success, detail,
                    };
                    persistence::append_audit_entry(&entry);
                    self.audit_log.push(entry);
                    if self.settings.sound_chime && !dry_run && !is_backup {
                        sys_utils::play_completion_chime(success);
                    }
                    if success && !dry_run {
                        self.start_scan();
                    }
                }
                BgMessage::HeadersDone(res) => match res {
                    Ok(h) => self.raw_headers = Some(h),
                    Err(e) => self.status_banner = Some((e, false)),
                },
                BgMessage::BackupsDone(list) => self.backups = list,
                BgMessage::AttachedVhdsDone(list) => self.attached_vhds = list,
                BgMessage::ResizeBoundsDone { disk_number, partition_number, extend, current_bytes, bounds } => {
                    self.input_dialog = Some(if extend {
                        InputDialog::new_extend(disk_number, partition_number, bounds)
                    } else {
                        InputDialog::new_shrink(disk_number, partition_number, current_bytes, bounds)
                    });
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            if i.key_pressed(egui::Key::F5) { self.start_scan(); }
            if i.key_pressed(egui::Key::Escape) {
                self.pending_action = None;
                self.input_dialog = None;
                self.proofs_open = false;
                self.batch_confirm_open = false;
            }
            if i.modifiers.ctrl {
                if i.key_pressed(egui::Key::D) { self.dry_run = !self.dry_run; }
                if i.key_pressed(egui::Key::Num1) { self.active_tab = AppTab::Disks; }
                if i.key_pressed(egui::Key::Num2) { self.active_tab = AppTab::Volumes; }
                if i.key_pressed(egui::Key::Num3) { self.active_tab = AppTab::Queue; }
                if i.key_pressed(egui::Key::Num4) { self.active_tab = AppTab::Vhd; }
                if i.key_pressed(egui::Key::Num5) { self.active_tab = AppTab::HexBackup; }
                if i.key_pressed(egui::Key::Num6) { self.active_tab = AppTab::Console; }
                if i.key_pressed(egui::Key::Num7) { self.active_tab = AppTab::Log; }
            }
        });
    }
}

impl eframe::App for FangDiskpartApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            if rect.width() >= 900.0 && rect.height() >= 600.0 {
                self.settings.window_width = rect.width();
                self.settings.window_height = rect.height();
            }
        }
        self.drain_messages();
        self.handle_shortcuts(&ctx);
        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        let lang = self.settings.lang;
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("FANG-DISKPART").size(17.0).strong().color(TEXT_PRIMARY));
                if ui.button(RichText::new("Fang Verified · 572 VCs").color(ACCENT_GREEN).strong()).clicked() {
                    self.proofs_open = true;
                }
                ui.separator();
                if self.snapshot.is_admin {
                    theme::badge(ui, "ADMINISTRATOR", ACCENT_GREEN);
                } else {
                    theme::badge(ui, i18n::not_admin(lang), ACCENT_AMBER);
                    if ui.button(i18n::restart_admin(lang)).clicked() {
                        match win32_read::relaunch_as_admin() {
                            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => self.status_banner = Some((e, false)),
                        }
                    }
                }
                ui.separator();
                let dry_c = if self.dry_run { ACCENT_BLUE } else { ACCENT_RED };
                ui.checkbox(&mut self.dry_run, RichText::new(i18n::dry_run(lang)).color(dry_c).strong());
                if ui.checkbox(&mut self.settings.auto_backup_tables, i18n::auto_backup(lang)).changed() {
                    self.settings.save();
                }
                if ui.checkbox(&mut self.settings.sound_chime, i18n::chime(lang)).changed() {
                    self.settings.save();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new(i18n::rescan(lang))).clicked() {
                        self.start_scan();
                    }
                    if ui.button(i18n::theme_label(lang, self.settings.theme)).clicked() {
                        self.settings.theme = self.settings.theme.next();
                        self.settings.dark_mode = !matches!(self.settings.theme, persistence::ThemeMode::Light);
                        theme::apply_theme(&ctx, self.settings.theme);
                        self.settings.save();
                    }
                    if ui.button(if lang == Lang::Da { "EN" } else { "DA" }).clicked() {
                        self.settings.lang = if lang == Lang::Da { Lang::En } else { Lang::Da };
                        self.settings.save();
                    }
                });
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.active_tab, AppTab::Disks, i18n::tab_disks(lang));
                ui.selectable_value(&mut self.active_tab, AppTab::Volumes, i18n::tab_volumes(lang));
                ui.selectable_value(&mut self.active_tab, AppTab::Queue, format!("{} ({})", i18n::tab_queue(lang), self.queue.len()));
                ui.selectable_value(&mut self.active_tab, AppTab::Vhd, i18n::tab_vhd(lang));
                ui.selectable_value(&mut self.active_tab, AppTab::HexBackup, i18n::tab_hex(lang));
                ui.selectable_value(&mut self.active_tab, AppTab::Console, i18n::tab_console(lang));
                ui.selectable_value(&mut self.active_tab, AppTab::Log, format!("{} ({})", i18n::tab_log(lang), self.audit_log.len()));
            });
            ui.add_space(2.0);
        });

        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.busy {
                    ui.spinner();
                    ui.label(RichText::new(self.progress_label.as_deref().unwrap_or(i18n::working(lang))).size(12.0));
                    if let Some(pm) = self.progress_permille {
                        ui.add(egui::ProgressBar::new((pm as f32) / 1000.0).desired_width(180.0).show_percentage());
                        if ui.button(RichText::new(i18n::cancel(lang)).color(ACCENT_RED)).clicked() {
                            self.cancel_flag.store(true, Ordering::Relaxed);
                        }
                    }
                } else if let Some((msg, ok)) = &self.status_banner {
                    ui.label(RichText::new(msg).color(if *ok { ACCENT_GREEN } else { ACCENT_RED }).size(12.0));
                } else {
                    ui.label(RichText::new(format!("{} diske · {} volumer · Native Win32 IOCTL + virtdisk.dll · F5/Ctrl+D/Ctrl+1..7", self.snapshot.disks.len(), self.snapshot.volumes.len())).color(TEXT_MUTED).size(12.0));
                }
            });
        });

        if self.active_tab == AppTab::Disks {
            egui::Panel::right("inspector_panel")
                .resizable(true)
                .default_size(340.0)
                .min_size(270.0)
                .frame(egui::Frame::new().fill(BG_PANEL).inner_margin(egui::Margin::same(12)))
                .show(ui, |ui| {
                    if let Some(ev) = panels::render_inspector_panel(ui, &self.snapshot, self.selection, lang) {
                        match ev {
                            InspectorEvent::RequestAction(act) => self.request_action(act),
                            InspectorEvent::QueueAction(act) => self.enqueue_action(act),
                            InspectorEvent::OpenDialog(dlg) => self.input_dialog = Some(dlg),
                            InspectorEvent::OpenResizeDialog { disk_number, partition_number, extend } => self.open_resize_dialog(disk_number, partition_number, extend),
                            InspectorEvent::OpenHex(dn) => self.load_headers(dn),
                            InspectorEvent::BackupDisk(dn) => self.backup_disk(dn),
                            InspectorEvent::OpenPrepareUsb(dn) => {
                                self.input_dialog = Some(InputDialog::new_prepare_usb(dn, self.snapshot.next_free_letter()));
                            }
                        }
                    }
                });
        }

        egui::CentralPanel::default().show(ui, |ui| {
            for w in &self.snapshot.warnings {
                egui::Frame::new().fill(egui::Color32::from_rgba_unmultiplied(245, 178, 62, 24)).stroke(egui::Stroke::new(1.0, ACCENT_AMBER)).corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.label(RichText::new(w).color(ACCENT_AMBER).size(12.0));
                });
                ui.add_space(6.0);
            }

            match self.active_tab {
                AppTab::Disks => {
                    let mut ctx_ev = None;
                    ScrollArea::vertical().show(ui, |ui| {
                        for disk in &self.snapshot.disks {
                            if let Some(e) = disk_map::render_disk_card(ui, disk, &mut self.selection, lang) { ctx_ev = Some(e); }
                            ui.add_space(8.0);
                        }
                    });
                    if let Some(ev) = ctx_ev {
                        match ev {
                            MapContextEvent::Action(a) => self.request_action(a),
                            MapContextEvent::QueueAction(a) => self.enqueue_action(a),
                            MapContextEvent::OpenHex(dn) => self.load_headers(dn),
                            MapContextEvent::OpenExplorer(ch) => { let _ = std::process::Command::new("explorer.exe").arg(format!("{ch}:\\")).spawn(); }
                            MapContextEvent::CopyText(s) => { ctx.copy_text(s); self.status_banner = Some((i18n::copied(lang).into(), true)); }
                            MapContextEvent::BackupDisk(dn) => self.backup_disk(dn),
                            MapContextEvent::SelectAndCreatePart(dn, off, max) => self.input_dialog = Some(InputDialog::new_create_partition(dn, off, max, self.snapshot.next_free_letter())),
                            MapContextEvent::SelectAndPrepareUsb(dn) => self.input_dialog = Some(InputDialog::new_prepare_usb(dn, self.snapshot.next_free_letter())),
                            MapContextEvent::SelectAndFormat(dn, pn, lbl) => self.input_dialog = Some(InputDialog::new_format(dn, pn, lbl)),
                            MapContextEvent::SelectAndAssignLetter(dn, pn) => self.input_dialog = Some(InputDialog::new_assign_letter(dn, pn, self.snapshot.next_free_letter().unwrap_or('E'))),
                            MapContextEvent::SelectAndResize(dn, pn, ext) => self.open_resize_dialog(dn, pn, ext),
                        }
                    }
                }
                AppTab::Volumes => panels::render_volumes_tab(ui, &self.snapshot, &mut self.selection, lang),
                AppTab::Queue => {
                    if extra_tabs::render_queue_tab(ui, &mut self.queue, &self.snapshot, self.busy, lang) {
                        self.batch_confirm_text.clear();
                        self.batch_confirm_open = true;
                    }
                }
                AppTab::Vhd => {
                    if let Some(ev) = extra_tabs::render_vhd_tab(
                        ui, &mut self.vhd_path, &mut self.vhd_parent_path, &mut self.vhd_size_mib,
                        &mut self.vhd_dynamic, &mut self.vhd_readonly, &mut self.vhd_is_vhdx, &self.attached_vhds, lang,
                    ) {
                        match ev {
                            VhdTabEvent::Action(a) => self.request_action(a),
                            VhdTabEvent::RefreshAttached => {
                                let tx = self.tx.clone();
                                thread::spawn(move || { let _ = tx.send(BgMessage::AttachedVhdsDone(win32_vhd::list_attached_vhds())); });
                            }
                        }
                    }
                }
                AppTab::HexBackup => {
                    if let Some(ev) = extra_tabs::render_hex_backup_tab(ui, &self.snapshot, &mut self.hex_disk, self.raw_headers.as_ref(), &self.backups, lang) {
                        match ev {
                            HexTabEvent::LoadHeaders(dn) => self.load_headers(dn),
                            HexTabEvent::CreateBackup(dn) => self.backup_disk(dn),
                            HexTabEvent::RestoreBackup(dn, path) => self.request_action(DiskAction::RestorePartitionTable { disk_number: dn, backup_path: path }),
                            HexTabEvent::RefreshBackups => self.backups = win32_backup::list_backups(),
                        }
                    }
                }
                AppTab::Console => {
                    if let Some(ev) = console::render_console_tab(ui, &mut self.console, &self.snapshot, lang) {
                        match ev {
                            ConsoleEvent::Action(a) => self.request_action(a),
                            ConsoleEvent::EnqueueMany(list) => {
                                for a in list { self.enqueue_action(a); }
                                self.active_tab = AppTab::Queue;
                            }
                        }
                    }
                }
                AppTab::Log => {
                    if let Some(msg) = extra_tabs::render_audit_log_tab(ui, &self.snapshot, &self.audit_log, lang) {
                        self.status_banner = Some((msg, true));
                    }
                }
            }
        });

        if let Some(sub) = modals::render_input_dialog(&ctx, &mut self.input_dialog, lang) {
            match sub {
                DialogSubmit::Execute(a) => self.request_action(a),
                DialogSubmit::Enqueue(a) => self.enqueue_action(a),
                DialogSubmit::EnqueueMany(list) => {
                    for a in list { self.enqueue_action(a); }
                    self.active_tab = AppTab::Queue;
                }
            }
        }
        if let Some(true) = modals::render_batch_confirm_modal(&ctx, &mut self.batch_confirm_open, &self.queue, self.dry_run, &mut self.batch_confirm_text, lang) {
            let items = std::mem::take(&mut self.queue);
            self.dispatch_batch_queue(items);
        }
        modals::render_proofs_modal(&ctx, &mut self.proofs_open, lang);

        if let Some(action) = self.pending_action.clone() {
            let validation = storage_ops::validate_action(&action, &self.snapshot, self.dry_run, false);
            if let Some(outcome) = modals::render_confirm_modal(&ctx, &self.pending_action, &mut self.confirm_text, &self.snapshot, self.dry_run, &validation, lang) {
                self.pending_action = None;
                self.confirm_text.clear();
                if let ConfirmOutcome::Execute { action, confirmed } = outcome {
                    self.dispatch_action(action, confirmed);
                }
            }
        }
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.settings.save();
    }
}
