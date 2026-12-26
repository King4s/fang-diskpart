use crate::backend::model::RiskLevel;
use crate::backend::persistence::{Lang, ThemeMode};
use crate::verified::disk_safety;

pub fn tr(lang: Lang, da: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Da => da,
        Lang::En => en,
    }
}

pub fn yes_no(l: Lang, v: bool) -> &'static str {
    if v { tr(l, "Ja", "Yes") } else { tr(l, "Nej", "No") }
}

pub fn risk_label(l: Lang, risk: RiskLevel) -> &'static str {
    match l {
        Lang::Da => risk.label_da(),
        Lang::En => risk.label_en(),
    }
}

pub fn theme_label(l: Lang, mode: ThemeMode) -> &'static str {
    match (l, mode) {
        (Lang::Da, ThemeMode::Dark) => "Mørk",
        (Lang::Da, ThemeMode::Light) => "Lys",
        (Lang::Da, ThemeMode::CrtGreen) => "CRT Grøn",
        (Lang::Da, ThemeMode::Amber) => "Amber",
        (Lang::En, ThemeMode::Dark) => "Dark",
        (Lang::En, ThemeMode::Light) => "Light",
        (Lang::En, ThemeMode::CrtGreen) => "CRT Green",
        (Lang::En, ThemeMode::Amber) => "Amber",
    }
}

pub fn guard_message(l: Lang, code: u8, fallback_da: &str) -> String {
    if l == Lang::Da {
        return fallback_da.to_string();
    }
    match code {
        disk_safety::GUARD_ALLOW => "Fang guard: Operation approved.".into(),
        disk_safety::GUARD_DRY_RUN => "Dry-Run active: No changes will be written to disk.".into(),
        disk_safety::GUARD_NEED_ADMIN => "Blocked: Administrator privileges required.".into(),
        disk_safety::GUARD_BLOCK_PROTECTED_DISK => "Blocked by Fang guard: System, boot, and pagefile disks are protected.".into(),
        disk_safety::GUARD_BLOCK_READONLY => "Blocked by Fang guard: Disk is read-only.".into(),
        disk_safety::GUARD_BLOCK_OFFLINE => "Blocked by Fang guard: Disk is offline. Bring it online first.".into(),
        disk_safety::GUARD_BLOCK_UNCONFIRMED => "Awaiting explicit confirmation phrase before execution.".into(),
        disk_safety::GUARD_BLOCK_BITLOCKER => "Blocked by Fang guard: Volume is BitLocker-encrypted/locked (-FVE-FS-).".into(),
        disk_safety::GUARD_BLOCK_UNKNOWN_OP => "Blocked: Unknown operation.".into(),
        _ => fallback_da.to_string(),
    }
}

// Top bar & tabs
pub fn tab_disks(l: Lang) -> &'static str { tr(l, "Diske & Partitioner", "Disks & Partitions") }
pub fn tab_volumes(l: Lang) -> &'static str { tr(l, "Volumer", "Volumes") }
pub fn tab_queue(l: Lang) -> &'static str { tr(l, "Batch-kø", "Batch Queue") }
pub fn tab_vhd(l: Lang) -> &'static str { tr(l, "VHD / VHDX", "VHD / VHDX") }
pub fn tab_hex(l: Lang) -> &'static str { tr(l, "Hex & Backup", "Hex & Backup") }
pub fn tab_console(l: Lang) -> &'static str { tr(l, "Diskpart-konsol", "Diskpart Console") }
pub fn tab_log(l: Lang) -> &'static str { tr(l, "Aktivitetslog", "Audit Log") }
pub fn rescan(l: Lang) -> &'static str { tr(l, "Genindlæs (F5)", "Rescan (F5)") }
pub fn dry_run(l: Lang) -> &'static str { tr(l, "Dry-Run (simulering)", "Dry-Run (simulate)") }
pub fn auto_backup(l: Lang) -> &'static str { tr(l, "Auto-backup", "Auto-backup") }
pub fn chime(l: Lang) -> &'static str { tr(l, "Lyd", "Chime") }
pub fn restart_admin(l: Lang) -> &'static str { tr(l, "Genstart som Administrator", "Restart as Admin") }
pub fn not_admin(l: Lang) -> &'static str { tr(l, "IKKE ADMIN", "NOT ADMIN") }
pub fn cancel(l: Lang) -> &'static str { tr(l, "Afbryd", "Cancel") }
pub fn cancel_btn(l: Lang) -> &'static str { tr(l, "Annuller", "Cancel") }
pub fn working(l: Lang) -> &'static str { tr(l, "Arbejder...", "Working...") }
pub fn copied(l: Lang) -> &'static str { tr(l, "Kopieret til udklipsholder.", "Copied to clipboard.") }

// Inspector & context menu
pub fn inspector_title(l: Lang) -> &'static str { tr(l, "Inspektor & Handlinger", "Inspector & Actions") }
pub fn inspector_hint(l: Lang) -> &'static str {
    tr(l, "Vælg en disk, partition eller uallokeret blok til venstre.", "Select a disk, partition, or unallocated block on the left.")
}
pub fn disk_actions_hdr(l: Lang) -> &'static str { tr(l, "Disk-handlinger (native IOCTL)", "Disk actions (native IOCTL)") }
pub fn destructive_hdr(l: Lang) -> &'static str { tr(l, "Destruktive handlinger", "Destructive actions") }
pub fn actions_hdr(l: Lang) -> &'static str { tr(l, "Handlinger", "Actions") }
pub fn prepare_usb(l: Lang) -> &'static str { tr(l, "Klargør USB/Disk...", "Prepare USB/Disk...") }
pub fn create_part(l: Lang) -> &'static str { tr(l, "Opret partition...", "Create partition...") }
pub fn create_part_here(l: Lang) -> &'static str { tr(l, "Opret partition her...", "Create partition here...") }
pub fn delete_part(l: Lang) -> &'static str { tr(l, "Slet partition", "Delete partition") }
pub fn format_vol(l: Lang) -> &'static str { tr(l, "Formatér...", "Format...") }
pub fn assign_letter(l: Lang) -> &'static str { tr(l, "Tildel bogstav...", "Assign letter...") }
pub fn extend(l: Lang) -> &'static str { tr(l, "Udvid...", "Extend...") }
pub fn shrink(l: Lang) -> &'static str { tr(l, "Formindsk...", "Shrink...") }
pub fn set_label(l: Lang) -> &'static str { tr(l, "Skift label...", "Set label...") }
pub fn mount_folder(l: Lang) -> &'static str { tr(l, "Montér i mappe...", "Mount in folder...") }
pub fn set_online(l: Lang) -> &'static str { tr(l, "Sæt Online", "Set Online") }
pub fn set_offline(l: Lang) -> &'static str { tr(l, "Sæt Offline", "Set Offline") }
pub fn set_ro(l: Lang) -> &'static str { tr(l, "Sæt Read-Only", "Set Read-Only") }
pub fn clear_ro(l: Lang) -> &'static str { tr(l, "Fjern Read-Only", "Clear Read-Only") }
pub fn convert_gpt(l: Lang) -> &'static str { tr(l, "Konvertér GPT", "Convert GPT") }
pub fn convert_mbr(l: Lang) -> &'static str { tr(l, "Konvertér MBR", "Convert MBR") }
pub fn backup_table(l: Lang) -> &'static str { tr(l, "Backup tabel (CRC32)", "Backup table (CRC32)") }
pub fn inspect_hex(l: Lang) -> &'static str { tr(l, "Inspicér MBR/GPT Hex", "Inspect MBR/GPT Hex") }
pub fn clean_table(l: Lang) -> &'static str { tr(l, "CLEAN (ryd tabel)", "CLEAN (wipe table)") }
pub fn clean_all(l: Lang) -> &'static str { tr(l, "CLEAN ALL (nulstil)", "CLEAN ALL (zero disk)") }
pub fn queue_clean(l: Lang) -> &'static str { tr(l, "+ Kø CLEAN", "+ Queue CLEAN") }
pub fn gpt_attrs(l: Lang) -> &'static str { tr(l, "GPT-attributter...", "GPT attributes...") }
pub fn set_active(l: Lang) -> &'static str { tr(l, "Sæt Aktiv", "Set Active") }
pub fn set_inactive(l: Lang) -> &'static str { tr(l, "Sæt Inaktiv", "Set Inactive") }
pub fn unallocated(l: Lang) -> &'static str { tr(l, "Uallokeret", "Unallocated") }
pub fn free_short(l: Lang) -> &'static str { tr(l, "Ledig", "Free") }
pub fn unalloc_title(l: Lang) -> &'static str { tr(l, "Uallokeret område", "Unallocated space") }
pub fn copy_offset(l: Lang) -> &'static str { tr(l, "Kopiér offset", "Copy offset") }
pub fn copy_disk_id(l: Lang) -> &'static str { tr(l, "Kopiér Disk ID", "Copy Disk ID") }
pub fn copy_part_guid(l: Lang) -> &'static str { tr(l, "Kopiér Partition GUID", "Copy Partition GUID") }

// Queue, VHD, Hex, Log, Console
pub fn queue_title(l: Lang) -> &'static str { tr(l, "Batch-kø (GParted-stil, Fang-simuleret)", "Batch Queue (GParted-style, Fang-simulated)") }
pub fn queue_empty(l: Lang) -> &'static str {
    tr(l, "Køen er tom. Brug højrekliksmenu, inspektor eller konsol-import til at tilføje trin.", "Queue is empty. Use context menu, inspector, or console import to add steps.")
}
pub fn run_queue(l: Lang) -> &'static str { tr(l, "Udfør hele køen", "Execute queue") }
pub fn clear_queue(l: Lang) -> &'static str { tr(l, "Ryd kø", "Clear queue") }
pub fn remove_btn(l: Lang) -> &'static str { tr(l, "Fjern", "Remove") }
pub fn vhd_title(l: Lang) -> &'static str { tr(l, "Virtuelle diske (native virtdisk.dll — virker uden Hyper-V)", "Virtual disks (native virtdisk.dll — no Hyper-V required)") }
pub fn vhd_attached_hdr(l: Lang) -> &'static str { tr(l, "Aktuelt monterede VHD/VHDX", "Currently attached VHD/VHDX") }
pub fn vhd_refresh(l: Lang) -> &'static str { tr(l, "Opdatér liste", "Refresh list") }
pub fn vhd_none(l: Lang) -> &'static str { tr(l, "Ingen monterede virtuelle diske fundet (eller klik Opdatér liste).", "No attached virtual disks found (or click Refresh list).") }
pub fn hex_title(l: Lang) -> &'static str { tr(l, "MBR / GPT Hex-inspektor & Backups (Fang CRC32)", "MBR / GPT Hex Inspector & Backups (Fang CRC32)") }
pub fn hex_read(l: Lang) -> &'static str { tr(l, "Læs LBA 0 & 1", "Read LBA 0 & 1") }
pub fn hex_backup_now(l: Lang) -> &'static str { tr(l, "Tag backup nu", "Backup now") }
pub fn hex_refresh_backups(l: Lang) -> &'static str { tr(l, "Opdatér backups", "Refresh backups") }
pub fn hex_hint(l: Lang) -> &'static str { tr(l, "Klik 'Læs LBA 0 & 1' for read-only sektorinspektion.", "Click 'Read LBA 0 & 1' for read-only sector inspection.") }
pub fn hex_backups_hdr(l: Lang) -> &'static str { tr(l, "Gemte partitionstabel-backups", "Saved partition table backups") }
pub fn hex_no_backups(l: Lang) -> &'static str { tr(l, "Ingen backups endnu.", "No backups yet.") }
pub fn restore_btn(l: Lang) -> &'static str { tr(l, "Gendan", "Restore") }
pub fn audit_title(l: Lang) -> &'static str { tr(l, "Persistent aktivitets- & sikkerhedslog", "Persistent audit & safety log") }
pub fn audit_empty(l: Lang) -> &'static str { tr(l, "Ingen handlinger udført endnu.", "No actions executed yet.") }
pub fn export_html(l: Lang) -> &'static str { tr(l, "Eksportér HTML-rapport", "Export HTML report") }
pub fn export_json(l: Lang) -> &'static str { tr(l, "Eksportér JSON", "Export JSON") }
pub fn export_md(l: Lang) -> &'static str { tr(l, "Eksportér Markdown", "Export Markdown") }
pub fn console_title(l: Lang) -> &'static str { tr(l, "Diskpart-kompatibel konsol", "Diskpart-compatible console") }
pub fn import_script(l: Lang) -> &'static str { tr(l, "Importér script (.txt)", "Import script (.txt)") }
pub fn console_hint(l: Lang) -> &'static str { tr(l, "LIST DISK (Pil op/ned = historik, Tab = autocomplete)", "LIST DISK (Up/Down = history, Tab = autocomplete)") }
pub fn run_btn(l: Lang) -> &'static str { tr(l, "Kør", "Run") }
pub fn static_analysis(l: Lang) -> &'static str { tr(l, "Statisk Fang-scriptanalyse", "Static Fang script analysis") }
pub fn send_to_queue(l: Lang) -> &'static str { tr(l, "Send alle trin til Batch-kø", "Send all steps to Batch Queue") }
pub fn close_report(l: Lang) -> &'static str { tr(l, "Luk rapport", "Close report") }

// Modals
pub fn continue_to_fang(l: Lang) -> &'static str { tr(l, "Fortsæt til Fang-tjek", "Continue to Fang guard") }
pub fn add_to_queue(l: Lang) -> &'static str { tr(l, "+ Tilføj til kø", "+ Add to queue") }
pub fn send_plan_to_queue(l: Lang) -> &'static str { tr(l, "Send plan til Batch-kø", "Send plan to Batch Queue") }
pub fn fang_safety_title(l: Lang) -> &'static str { tr(l, "Fang Sikkerhedskontrol", "Fang Safety Gate") }
pub fn planned_calls(l: Lang) -> &'static str { tr(l, "Planlagte kald:", "Planned calls:") }
pub fn run_dry_run(l: Lang) -> &'static str { tr(l, "Kør Dry-Run preview", "Run Dry-Run preview") }
pub fn exec_destructive(l: Lang) -> &'static str { tr(l, "UDFØR DESTRUKTIV HANDLING", "EXECUTE DESTRUCTIVE ACTION") }
pub fn exec_action(l: Lang) -> &'static str { tr(l, "Udfør handling", "Execute action") }
pub fn proofs_title(l: Lang) -> &'static str { tr(l, "Fang Formelle Beviser & SHA-256 Certifikater", "Fang Formal Proofs & SHA-256 Certificates") }
pub fn proofs_summary(l: Lang) -> &'static str {
    tr(l, "Alle sikkerhedsværn, geometri, CRC32 og batch-simulering er matematisk bevist i Fang (572/572 VCs).", "All safety guards, geometry, CRC32, and batch simulation are mathematically proved in Fang (572/572 VCs).")
}
pub fn batch_confirm_title(l: Lang) -> &'static str { tr(l, "Fang Batch-kø Bekræftelse", "Fang Batch Queue Confirmation") }
