//! Inspired by F:\AI-Projekter\discreaper\src\html_report.rs:
//! Generates a standalone HTML system storage & audit report.

use std::fs;
use std::path::Path;

use crate::backend::model::{AuditEntry, SystemSnapshot, format_bytes};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn write_html_report(
    path: &Path,
    snapshot: &SystemSnapshot,
    log: &[AuditEntry],
) -> Result<(), String> {
    let mut disks_html = String::new();
    for d in &snapshot.disks {
        let mut bar_html = String::new();
        for p in &d.partitions {
            let pct = if d.size_bytes > 0 {
                ((p.length as f64 / d.size_bytes as f64) * 100.0).max(4.0)
            } else {
                10.0
            };
            let color = if p.is_bitlocker {
                "#f5b23e"
            } else if p.type_label.contains("EFI") {
                "#2dd4bf"
            } else if p.type_label.contains("Recovery") {
                "#f5b23e"
            } else {
                "#4299e1"
            };
            let lbl = p
                .drive_letter
                .map(|c| format!("{c}: "))
                .unwrap_or_default();
            let crypto = p
                .crypto_label
                .as_deref()
                .map(|c| format!(" [{c}]"))
                .unwrap_or_default();
            bar_html.push_str(&format!(
                "<div class='seg' style='width:{pct:.2}%;background:{color}22;border-color:{color}' title='{}'><b>{lbl}P{}</b> {} {}</div>",
                esc(&format!("{} ({}) {} B{}", p.type_label, format_bytes(p.length), p.starting_offset, crypto)),
                p.partition_number,
                esc(p.file_system.as_deref().unwrap_or(&p.type_label)),
                esc(&format_bytes(p.length))
            ));
        }
        let temp_txt = d.temp_c.map(|t| format!(" · {t}°C")).unwrap_or_default();
        let prot = if d.is_protected() {
            " <span class='badge red'>SYSTEM / BOOT</span>"
        } else {
            ""
        };
        let vhd_info = d
            .vhd_backing_path
            .as_deref()
            .map(|p| format!("<div class='meta'>VHD: {}</div>", esc(p)))
            .unwrap_or_default();
        disks_html.push_str(&format!(
            "<div class='card'><h3>Disk {} — {} ({}, {}, {}{}){prot}</h3>{vhd_info}<div class='bar'>{bar_html}</div></div>",
            d.disk_number,
            esc(&d.friendly_name),
            esc(&format_bytes(d.size_bytes)),
            d.style.as_str(),
            d.bus_type.as_str(),
            temp_txt
        ));
    }

    let mut log_rows = String::new();
    for e in log.iter().rev() {
        let mode = if e.dry_run { "Dry-Run" } else { "Live" };
        let cls = if e.success { "ok" } else { "bad" };
        log_rows.push_str(&format!(
            "<tr class='{cls}'><td>{}</td><td>{mode}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            esc(&e.timestamp),
            esc(e.risk.label_da()),
            esc(&e.title),
            esc(&e.detail.replace('\n', " | "))
        ));
    }

    let html = format!(
        r#"<!doctype html>
<html lang="da">
<head>
<meta charset="utf-8">
<title>FANG-DISKPART Rapport</title>
<style>
body{{background:#101318;color:#e6ecf5;font-family:Segoe UI,Consolas,sans-serif;margin:0;padding:24px}}
h1{{color:#38bd80;margin:0 0 4px}} .sub{{color:#94a0b2;margin-bottom:18px;font-size:13px}}
.card{{background:#1e232c;border:1px solid #343c4a;border-radius:8px;padding:12px;margin-bottom:12px}}
.card h3{{margin:0 0 8px;font-size:15px}} .meta{{color:#94a0b2;font-size:12px;margin-bottom:6px}}
.bar{{display:flex;gap:4px;min-height:42px;align-items:stretch}}
.seg{{border:1px solid;border-radius:5px;padding:6px;font-size:11px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}}
.badge{{font-size:10px;padding:2px 6px;border-radius:4px;border:1px solid}}.red{{color:#ef5350;border-color:#ef5350}}
table{{width:100%;border-collapse:collapse;font-size:12px}} th,td{{border-bottom:1px solid #343c4a;padding:6px;text-align:left}}
tr.ok td:nth-child(2){{color:#38bd80}} tr.bad td{{color:#ef5350}}
</style>
</head>
<body>
<h1>FANG-DISKPART v0.3.0 — Lagerrapport</h1>
<div class="sub">Scannet: {} · Diske: {} · Volumer: {} · Formelt verificeret med Fang (572 VCs)</div>
{}
<h2>Aktivitetslog ({})</h2>
<table><thead><tr><th>Tid</th><th>Mode</th><th>Risiko</th><th>Handling</th><th>Detalje</th></tr></thead><tbody>{}</tbody></table>
</body>
</html>"#,
        esc(&snapshot.scanned_at),
        snapshot.disks.len(),
        snapshot.volumes.len(),
        disks_html,
        log.len(),
        log_rows
    );
    fs::write(path, html).map_err(|e| format!("Kunne ikke skrive HTML-rapport: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::model::RiskLevel;

    #[test]
    fn generates_valid_html_report() {
        let tmp = std::env::temp_dir().join("fang_diskpart_report_test.html");
        let snap = SystemSnapshot {
            scanned_at: "12:00:00".into(),
            ..Default::default()
        };
        let log = vec![AuditEntry {
            timestamp: "12:00:01".into(),
            title: "Test <action>".into(),
            risk: RiskLevel::Safe,
            dry_run: true,
            success: true,
            detail: "OK".into(),
        }];
        write_html_report(&tmp, &snap, &log).expect("write report");
        let content = fs::read_to_string(&tmp).expect("read report");
        assert!(content.contains("FANG-DISKPART v0.3.0"));
        assert!(content.contains("Test &lt;action&gt;"));
        let _ = fs::remove_file(&tmp);
    }
}
