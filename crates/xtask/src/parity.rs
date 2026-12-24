//! Vanilla `Code - OSS 1.151.1` side-by-side HTML parity report generator (`DRS-322`, `ADR-0004`).
//!
//! Default mode (`--rscode-only`) renders all 10 core `1280x800` scenarios headlessly via
//! `cpui-test` with zero window focus stealing. Optional `--with-vscode` prepares isolated
//! `--user-data-dir` / `--extensions-dir` / `--locale en-US` launch arguments without calling
//! macOS `open` or `osascript ... activate`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Viewport dimensions shared by every parity scenario.
pub const PARITY_WIDTH: u32 = 1280;
/// Viewport height shared by every parity scenario.
pub const PARITY_HEIGHT: u32 = 800;

/// Metadata describing one of the 10 core visual parity scenarios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParityScenario {
    /// Two-digit display index (`1..=10`).
    pub index: u8,
    /// Stable filename slug (`<slug>.png`).
    pub slug: &'static str,
    /// Short human-readable scenario title.
    pub title: &'static str,
    /// Focus areas checked against Vanilla `Code - OSS 1.151.1`.
    pub focus: &'static str,
}

/// Canonical 10-scenario parity matrix at `1280x800`.
pub const PARITY_SCENARIOS: [ParityScenario; 10] = [
    ParityScenario {
        index: 1,
        slug: "01_dark_2026_modern_ui",
        title: "Default Dark 2026 Modern UI",
        focus: "Title Bar Command Center, Activity Bar, Explorer, Editor, Terminal",
    },
    ParityScenario {
        index: 2,
        slug: "02_light_2026_modern_ui",
        title: "Light 2026 Modern UI",
        focus: "Floating light cards, borders, syntax contrast, status bar",
    },
    ParityScenario {
        index: 3,
        slug: "03_modern_compact_density",
        title: "Modern Compact Density",
        focus: "window.density.layout = compact, reduced gaps and paddings",
    },
    ParityScenario {
        index: 4,
        slug: "04_classic_dark_modern",
        title: "Classic Dark Modern",
        focus: "Flat docked 6-zone shell with 1px hairline borders",
    },
    ParityScenario {
        index: 5,
        slug: "05_split_editor_groups",
        title: "Split Editor (2 Groups)",
        focus: "Two horizontal groups, active tab accent, Close Group action",
    },
    ParityScenario {
        index: 6,
        slug: "06_global_search_inline_drawer",
        title: "Global Search & Details Drawer",
        focus: "Left chevron, inline Aa/ab/.* & AB, ... include/exclude drawer",
    },
    ParityScenario {
        index: 7,
        slug: "07_scm_and_dual_pane_diff",
        title: "Source Control & Dual-Pane Diff",
        focus: "Staged/Changes rows, dual-pane cell grid & Bezier connectors",
    },
    ParityScenario {
        index: 8,
        slug: "08_multi_terminal_right_tree",
        title: "Multi-Terminal Right Instance Tree",
        focus: "Panel action icons, vertical instance tree, split connector",
    },
    ParityScenario {
        index: 9,
        slug: "09_extensions_and_detail_tab",
        title: "Extensions Sidebar & Detail Tab",
        focus: "Funnel filter, INSTALLED/POPULAR accordions, Markdown Detail tab",
    },
    ParityScenario {
        index: 10,
        slug: "10_command_center_and_layout",
        title: "Command Center & Customize Layout",
        focus: "Back/Forward capsule, Quick Access, Customize Layout / Settings",
    },
];

/// CLI configuration for `cargo xtask parity-report`.
#[derive(Clone, Debug)]
pub struct ParityReportOptions {
    /// Repository workspace root.
    pub workspace_root: PathBuf,
    /// Destination directory for `index.html` and PNG captures.
    pub out_dir: PathBuf,
    /// Optional directory containing pre-rendered `rscode` `<slug>.png` files (skips `cargo test`).
    pub rscode_dir: Option<PathBuf>,
    /// Optional directory containing clean Vanilla `Code - OSS` `<slug>.png` files.
    pub vscode_dir: Option<PathBuf>,
    /// When `true`, prepares isolated clean-profile VS Code launch instructions (never steals focus).
    pub with_vscode: bool,
    /// Isolated temporary profile directory used when `with_vscode` is enabled.
    pub vscode_profile_root: Option<PathBuf>,
}

/// Summary returned after writing a parity report directory.
#[derive(Clone, Debug)]
pub struct ParityReportOutcome {
    /// Absolute path to generated `index.html`.
    pub html_path: PathBuf,
    /// Number of `rscode` scenario PNGs found/generated.
    pub rscode_found: usize,
    /// Number of clean Vanilla VS Code reference PNGs paired.
    pub vscode_found: usize,
    /// Prepared isolated VS Code CLI arguments when `--with-vscode` is requested.
    pub vscode_args: Option<Vec<String>>,
}

/// Builds clean, isolated CLI flags for launching Vanilla `Code - OSS` / VS Code headlessly or
/// side-by-side without touching the user's real profile or stealing OS focus.
#[must_use]
pub fn build_isolated_vscode_args(profile_root: &Path, workspace_dir: &Path) -> Vec<String> {
    let user_data_dir = profile_root.join("clean-user-data");
    let extensions_dir = profile_root.join("empty-extensions");
    vec![
        "--user-data-dir".to_owned(),
        user_data_dir.display().to_string(),
        "--extensions-dir".to_owned(),
        extensions_dir.display().to_string(),
        "--locale".to_owned(),
        "en-US".to_owned(),
        "--disable-gpu-sandbox".to_owned(),
        "--new-window".to_owned(),
        workspace_dir.display().to_string(),
    ]
}

/// Executes `cargo xtask parity-report`.
pub fn run_parity_report(opts: &ParityReportOptions) -> Result<ParityReportOutcome> {
    let rscode_out = opts.out_dir.join("rscode");
    fs::create_dir_all(&rscode_out)
        .with_context(|| format!("failed to create `{}`", rscode_out.display()))?;

    let source_rscode_dir = if let Some(existing) = &opts.rscode_dir {
        existing.clone()
    } else {
        let status = Command::new("cargo")
            .current_dir(&opts.workspace_root)
            .env("RSCODE_PARITY_OUT_DIR", &rscode_out)
            .args([
                "test",
                "-p",
                "rscode-workbench",
                "--test",
                "m14_vanilla_parity_and_panels",
                "--locked",
                "--",
                "--exact",
                "dump_parity_report_scenarios",
            ])
            .status()
            .context("failed to invoke headless rscode parity scenario capture")?;
        if !status.success() {
            bail!("headless parity scenario capture exited with {status}");
        }
        rscode_out.clone()
    };

    let mut rscode_found = 0_usize;
    let mut vscode_found = 0_usize;
    let vscode_copy_dir = opts.out_dir.join("vscode");
    if opts.vscode_dir.is_some() {
        fs::create_dir_all(&vscode_copy_dir)
            .with_context(|| format!("failed to create `{}`", vscode_copy_dir.display()))?;
    }

    for sc in PARITY_SCENARIOS {
        let filename = format!("{}.png", sc.slug);
        let src_rs = source_rscode_dir.join(&filename);
        let dst_rs = rscode_out.join(&filename);
        if src_rs.is_file() {
            if src_rs != dst_rs {
                fs::copy(&src_rs, &dst_rs).with_context(|| {
                    format!("failed copying `{}` to `{}`", src_rs.display(), dst_rs.display())
                })?;
            }
            rscode_found += 1;
        }
        if let Some(vs_dir) = &opts.vscode_dir {
            let src_vs = vs_dir.join(&filename);
            if src_vs.is_file() {
                let dst_vs = vscode_copy_dir.join(&filename);
                fs::copy(&src_vs, &dst_vs).with_context(|| {
                    format!("failed copying `{}` to `{}`", src_vs.display(), dst_vs.display())
                })?;
                vscode_found += 1;
            }
        }
    }

    let vscode_args = if opts.with_vscode {
        let root = opts
            .vscode_profile_root
            .clone()
            .unwrap_or_else(|| opts.out_dir.join("vscode-clean-profile"));
        let user_data = root.join("clean-user-data");
        let empty_exts = root.join("empty-extensions");
        fs::create_dir_all(&user_data)
            .with_context(|| format!("failed creating `{}`", user_data.display()))?;
        fs::create_dir_all(&empty_exts)
            .with_context(|| format!("failed creating `{}`", empty_exts.display()))?;
        let settings_path = user_data.join("User");
        fs::create_dir_all(&settings_path)
            .with_context(|| format!("failed creating `{}`", settings_path.display()))?;
        let clean_settings = serde_json::json!({
            "workbench.colorTheme": "Default Dark 2026",
            "workbench.startupEditor": "none",
            "telemetry.telemetryLevel": "off",
            "update.mode": "none",
            "extensions.autoUpdate": false
        });
        fs::write(
            settings_path.join("settings.json"),
            serde_json::to_string_pretty(&clean_settings)?,
        )
        .context("failed writing isolated clean VS Code settings.json")?;
        let args = build_isolated_vscode_args(&root, &opts.workspace_root);
        let cmd_json = serde_json::json!({
            "note": "Isolated Vanilla Code - OSS args (never calls open or osascript activate)",
            "width": PARITY_WIDTH,
            "height": PARITY_HEIGHT,
            "args": args,
            "scenarios": PARITY_SCENARIOS.iter().map(|s| s.slug).collect::<Vec<_>>(),
        });
        fs::write(
            opts.out_dir.join("vscode-launch-args.json"),
            serde_json::to_string_pretty(&cmd_json)?,
        )
        .context("failed writing vscode-launch-args.json")?;
        Some(args)
    } else {
        None
    };

    let html = render_parity_html(
        &rscode_out,
        if opts.vscode_dir.is_some() {
            Some(vscode_copy_dir.as_path())
        } else {
            None
        },
        vscode_args.as_deref(),
    );
    let html_path = opts.out_dir.join("index.html");
    fs::write(&html_path, html)
        .with_context(|| format!("failed to write `{}`", html_path.display()))?;

    Ok(ParityReportOutcome {
        html_path,
        rscode_found,
        vscode_found,
        vscode_args,
    })
}

/// Renders the self-contained HTML parity report with toggleable grid rulers.
#[must_use]
pub fn render_parity_html(
    rscode_dir: &Path,
    vscode_dir: Option<&Path>,
    vscode_args: Option<&[String]>,
) -> String {
    let mut cards = String::new();
    for sc in PARITY_SCENARIOS {
        let fname = format!("{}.png", sc.slug);
        let rs_exists = rscode_dir.join(&fname).is_file();
        let vs_exists = vscode_dir.is_some_and(|d| d.join(&fname).is_file());

        let rs_pane = if rs_exists {
            format!(
                "<div class=\"frame\"><img src=\"rscode/{fname}\" alt=\"rscode {title}\" width=\"{PARITY_WIDTH}\" height=\"{PARITY_HEIGHT}\"><div class=\"ruler\"></div></div>",
                title = html_escape(sc.title)
            )
        } else {
            format!("<div class=\"missing\">Missing <code>rscode/{fname}</code></div>")
        };

        let vs_pane = if vs_exists {
            format!(
                "<div class=\"frame\"><img src=\"vscode/{fname}\" alt=\"Code - OSS {title}\" width=\"{PARITY_WIDTH}\" height=\"{PARITY_HEIGHT}\"><div class=\"ruler\"></div></div>",
                title = html_escape(sc.title)
            )
        } else {
            format!(
                "<div class=\"missing\">No Vanilla reference captured (<code>--with-vscode</code> + <code>vscode/{fname}</code>)</div>"
            )
        };

        cards.push_str(&format!(
            "<section class=\"scenario\" id=\"{slug}\">\
             <header><h2>{idx:02}. {title}</h2><p>{focus}</p></header>\
             <div class=\"pair\">\
             <figure><figcaption>rscode (pure CPU)</figcaption>{rs_pane}</figure>\
             <figure><figcaption>Vanilla Code - OSS 1.151.1</figcaption>{vs_pane}</figure>\
             </div></section>\n",
            slug = sc.slug,
            idx = sc.index,
            title = html_escape(sc.title),
            focus = html_escape(sc.focus),
        ));
    }

    let args_banner = if let Some(args) = vscode_args {
        format!(
            "<div class=\"banner\"><strong>Isolated VS Code profile prepared (zero focus steal):</strong> <code>code {}</code></div>",
            html_escape(&args.join(" "))
        )
    } else {
        "<div class=\"banner\"><strong>Mode:</strong> Headless <code>--rscode-only</code> (pass <code>--with-vscode</code> to generate isolated clean-profile launch args).</div>".to_owned()
    };

    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>rscode Vanilla Parity Report ({PARITY_WIDTH}x{PARITY_HEIGHT})</title>\
         <style>\
         body{{margin:0;background:#111315;color:#e6edf3;font:13px/1.45 -apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif}}\
         .top{{position:sticky;top:0;z-index:10;background:#181b1f;border-bottom:1px solid #2c313a;padding:12px 20px;display:flex;align-items:center;justify-content:space-between;gap:16px}}\
         .top h1{{margin:0;font-size:15px}}.controls{{display:flex;gap:12px;align-items:center}}\
         .controls label{{cursor:pointer;user-select:none;display:flex;gap:6px;align-items:center;color:#9da7b3}}\
         .banner{{margin:14px 20px 0;padding:10px 14px;border:1px solid #2c313a;border-radius:8px;background:#181b1f;color:#b8c2cc;word-break:break-all}}\
         main{{padding:16px 20px 40px;display:grid;gap:20px}}\
         .scenario{{background:#181b1f;border:1px solid #2c313a;border-radius:10px;padding:14px}}\
         .scenario header{{display:flex;justify-content:space-between;align-items:baseline;flex-wrap:wrap;gap:8px;margin-bottom:10px}}\
         .scenario h2{{margin:0;font-size:14px}}.scenario p{{margin:0;color:#8b949e;font-size:12px}}\
         .pair{{display:grid;grid-template-columns:1fr 1fr;gap:12px}}\
         figure{{margin:0}}figcaption{{font-size:11px;color:#8b949e;margin-bottom:6px;text-transform:uppercase;letter-spacing:.04em}}\
         .frame{{position:relative;border:1px solid #30363d;border-radius:6px;overflow:hidden;background:#0d1117}}\
         .frame img{{display:block;width:100%;height:auto}}\
         .ruler{{display:none;position:absolute;inset:0;pointer-events:none;background-image:linear-gradient(to right,rgba(88,166,255,.22) 1px,transparent 1px),linear-gradient(to bottom,rgba(88,166,255,.22) 1px,transparent 1px);background-size:48px 32px}}\
         body.show-grid .ruler{{display:block}}\
         body.single-col .pair{{grid-template-columns:1fr}}\
         .missing{{padding:36px 16px;text-align:center;border:1px dashed #30363d;border-radius:6px;color:#8b949e;font-size:12px}}\
         code{{background:#0d1117;padding:1px 5px;border-radius:4px;font-size:11px}}\
         </style></head><body class=\"show-grid\">\
         <div class=\"top\"><h1>rscode vs Vanilla Code - OSS 1.151.1 — 10-Scenario Parity ({PARITY_WIDTH}x{PARITY_HEIGHT})</h1>\
         <div class=\"controls\">\
         <label><input type=\"checkbox\" checked onchange=\"document.body.classList.toggle('show-grid',this.checked)\"> Grid Rulers (48x32)</label>\
         <label><input type=\"checkbox\" onchange=\"document.body.classList.toggle('single-col',this.checked)\"> Stack Vertically</label>\
         </div></div>\
         {args_banner}\
         <main>{cards}</main></body></html>\n"
    )
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_have_unique_slugs_and_isolated_vscode_args() {
        assert_eq!(PARITY_SCENARIOS.len(), 10);
        let mut slugs = std::collections::HashSet::new();
        for sc in PARITY_SCENARIOS {
            assert!(slugs.insert(sc.slug), "duplicate slug {}", sc.slug);
        }
        let args = build_isolated_vscode_args(Path::new("/tmp/clean-prof"), Path::new("/tmp/ws"));
        assert!(args.contains(&"--user-data-dir".to_owned()));
        assert!(args.contains(&"--extensions-dir".to_owned()));
        assert!(args.contains(&"--locale".to_owned()));
        assert!(args.contains(&"en-US".to_owned()));
        let joined = args.join(" ");
        assert!(!joined.contains("osascript"));
    }
}
