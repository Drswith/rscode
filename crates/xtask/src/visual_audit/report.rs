//! Self-contained HTML triptych report generator for `cargo xtask visual-audit`.

use super::CellAuditResult;

/// Formats the self-contained HTML triptych dashboard for all 48 audit cells.
#[must_use]
pub fn render_audit_html(results: &[CellAuditResult], passed: usize, total: usize) -> String {
    let mut rows = String::new();
    for r in results {
        let badge = if r.passed {
            "<span class=\"pass\">PASS</span>"
        } else {
            "<span class=\"fail\">FAIL</span>"
        };
        let triptych = format!("triptych/{}/{}.png", r.mode, r.region);
        rows.push_str(&format!(
            "<section class=\"cell {}\"><header><h3>{}/{} {badge}</h3>\
             <p>layout_ssim={:.4} · bg_delta={}/255 (golden {} vs rscode {}) · diff_px={:.2}% · size={}x{} vs {}x{}</p></header>\
             <div class=\"img-wrap\"><img src=\"{triptych}\" alt=\"{}/{}\"></div></section>\n",
            if r.passed { "ok" } else { "bad" },
            r.mode,
            r.region,
            r.layout_ssim,
            r.bg_delta_max_channel,
            r.golden_bg_hex,
            r.rscode_bg_hex,
            r.diff_pixel_ratio * 100.0,
            r.golden_size[0],
            r.golden_size[1],
            r.rscode_size[0],
            r.rscode_size[1],
            r.mode,
            r.region,
        ));
    }

    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>rscode visual-audit ({passed}/{total} PASS)</title>\
         <style>\
         body{{margin:0;background:#121314;color:#e6edf3;font:13px/1.45 -apple-system,BlinkMacSystemFont,sans-serif}}\
         .top{{position:sticky;top:0;z-index:10;background:#191a1b;border-bottom:1px solid #2a2b2c;padding:12px 20px;display:flex;justify-content:space-between;align-items:center}}\
         .top h1{{margin:0;font-size:15px}}\
         main{{padding:16px 20px 40px;display:grid;gap:14px}}\
         .cell{{background:#191a1b;border:1px solid #2a2b2c;border-radius:8px;padding:12px}}\
         .cell.bad{{border-color:#d9534f}}\
         .cell header{{display:flex;justify-content:space-between;flex-wrap:wrap;gap:8px;margin-bottom:8px}}\
         .cell h3{{margin:0;font-size:13px}}.cell p{{margin:0;font-size:12px;color:#8c8c8c}}\
         .pass{{background:#1f6f3d;color:#fff;padding:1px 6px;border-radius:4px;font-size:11px}}\
         .fail{{background:#b52d2a;color:#fff;padding:1px 6px;border-radius:4px;font-size:11px}}\
         .img-wrap{{overflow-x:auto;background:#121314;border:1px solid #2a2b2c;border-radius:4px;padding:4px}}\
         .img-wrap img{{display:block;max-width:100%;height:auto}}\
         </style></head><body>\
         <div class=\"top\"><h1>rscode vs Live Electron 1.151.1 — Two-Sided Visual Audit ({passed}/{total} PASS)</h1>\
         <span>VS Code Golden | rscode Actual | Red-Box Diff</span></div>\
         <main>{rows}</main></body></html>\n"
    )
}
