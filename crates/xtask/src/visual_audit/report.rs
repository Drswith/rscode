//! Self-contained HTML triptych report generator for the 126-frame two-tier `cargo xtask visual-audit`.

use super::CellAuditResult;

/// Formats the self-contained HTML triptych dashboard for all 126 audit cells.
#[must_use]
pub fn render_audit_html(
    results: &[CellAuditResult],
    passed: usize,
    total: usize,
    live_exact_passed: usize,
) -> String {
    let mut rows = String::new();
    for r in results {
        let badge = if r.passed {
            "<span class=\"pass\">T1 PASS</span>"
        } else {
            "<span class=\"fail\">T1 REGRESS</span>"
        };
        let triptych = format!("triptych/{}/{}.png", r.mode, r.frame_id);
        let reasons = if r.failure_reasons.is_empty() {
            String::new()
        } else {
            format!(
                "<div class=\"reasons\">{}</div>",
                escape_html(&r.failure_reasons.iter().take(4).cloned().collect::<Vec<_>>().join(" | "))
            )
        };
        rows.push_str(&format!(
            "<section class=\"cell {}\"><header><h3>{}/{} {badge}</h3>\
             <p>T1_baseline={:.3}% ({} px) | T2_live_struct={:.2}% ({}/{}) · raw={:.2}% · cent={:.2}px · fg_peak={} · miss={} · key={} · bg_delta={}/255 ({} vs {})</p></header>\
             {reasons}<div class=\"img-wrap\"><img src=\"{triptych}\" alt=\"{}/{}\"></div></section>\n",
            if r.passed { "ok" } else { "bad" },
            r.mode,
            r.frame_id,
            r.baseline_structural_diff_ratio * 100.0,
            r.baseline_diff_pixels,
            r.structural_diff_ratio * 100.0,
            r.structural_diff_pixels,
            r.structural_total_pixels,
            r.raw_diff_pixel_ratio * 100.0,
            r.max_centroid_delta_px,
            r.max_fg_peak_delta,
            r.missing_ink_boxes,
            r.merged_keycap_gaps,
            r.bg_delta_max_channel,
            r.golden_bg_hex,
            r.rscode_bg_hex,
            r.mode,
            r.frame_id,
        ));
    }

    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>rscode 126-frame unmasked visual-audit (T1 {passed}/{total} PASS, T2 live exact {live_exact_passed}/{total})</title>\
         <style>\
         body{{margin:0;background:#121314;color:#e6edf3;font:13px/1.45 -apple-system,BlinkMacSystemFont,sans-serif}}\
         .top{{position:sticky;top:0;z-index:10;background:#191a1b;border-bottom:1px solid #2a2b2c;padding:12px 20px;display:flex;justify-content:space-between;align-items:center}}\
         .top h1{{margin:0;font-size:15px}}\
         main{{padding:16px 20px 40px;display:grid;gap:14px}}\
         .cell{{background:#191a1b;border:1px solid #2a2b2c;border-radius:8px;padding:12px}}\
         .cell.bad{{border-color:#d9534f}}\
         .cell header{{display:flex;justify-content:space-between;flex-wrap:wrap;gap:8px;margin-bottom:8px}}\
         .cell h3{{margin:0;font-size:13px}}.cell p{{margin:0;font-size:12px;color:#8c8c8c}}\
         .reasons{{margin:0 0 8px;color:#ff9b96;font-size:11px;font-family:ui-monospace,monospace}}\
         .pass{{background:#1f6f3d;color:#fff;padding:1px 6px;border-radius:4px;font-size:11px}}\
         .fail{{background:#b52d2a;color:#fff;padding:1px 6px;border-radius:4px;font-size:11px}}\
         .img-wrap{{overflow-x:auto;background:#121314;border:1px solid #2a2b2c;border-radius:4px;padding:4px}}\
         .img-wrap img{{display:block;max-width:100%;height:auto}}\
         </style></head><body>\
         <div class=\"top\"><h1>rscode WorkbenchApp — 126-Frame Two-Tier Unmasked Audit (T1 {passed}/{total} PASS · T2 live exact {live_exact_passed}/{total})</h1>\
         <span>VS Code 1.151.1 Live | rscode WorkbenchApp | Unmasked Red-Box Diff Heatmap</span></div>\
         <main>{rows}</main></body></html>\n"
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
