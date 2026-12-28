//! Honest unmasked live-Electron `cargo xtask visual-audit` & `pixel-check` engine (`ADR-0009` Decision 0).
//!
//! All self-snapshot baseline comparisons have been permanently removed. Every cell is compared
//! raw against live VS Code `1.151.1` Electron golden PNGs (`specs/ui-pairs/golden/`) using
//! zero-masking [`dual_audit`] (`< 0.5%`, `<= 3/255`, `<= 1.5px`, `<= 30/255`), emitting failure
//! triptych PNGs, un-faked cross-engine metrics in `audit-summary.json`, and `report.html`.
//!
//! For full-window `1280×800` (`1,024,000` px) verification, see [`pixel_check`].

pub mod dom_geometry;
pub mod dual_audit;
pub mod metrics;
pub mod pixel_check;
pub mod png_codec;
pub mod report;
pub mod triptych;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::dom_spec::REQUIRED_MODES;
pub use dual_audit::{
    DualAuditMetrics, GlyphBox, GlyphBoxKind, MAX_CENTROID_DELTA_PX, MAX_FG_PEAK_DELTA,
    MAX_STRUCTURAL_CHANNEL_DELTA, MAX_STRUCTURAL_DIFF_RATIO,
};
use dom_geometry::{
    build_dom_geometry_report, load_actual_rects_json, load_actual_swatches_json,
    write_dom_geometry_report,
};
use metrics::{compare_crops_dual_two_sided, render_triptych_two_sided};
pub use pixel_check::{
    ALLOWED_STEP_ACTIONS, FULL_WINDOW_HEIGHT, FULL_WINDOW_PIXELS, FULL_WINDOW_WIDTH, UiStepAction,
    UiStepFrame, UiStepSuite, load_ui_step_suite, pixel_check_full_window, render_diff_heatmap,
    validate_ui_step_suite,
};
use png_codec::RgbImage;
pub use triptych::{
    DiffBbox, clear_crop_triptychs_dir, clear_triptychs_dir, compute_top_diff_bboxes,
    render_diagnostic_triptych, render_diagnostic_triptych_with_audit, should_emit_triptych,
};

/// Expected frames per mode (`8` suites = `48` interactive frames).
pub const FRAMES_PER_MODE: usize = 48;
/// Expected total evaluated cells (`3 * 48 = 144`).
pub const TOTAL_UI_PAIR_CELLS: usize = REQUIRED_MODES.len() * FRAMES_PER_MODE;

/// CLI options for `cargo xtask visual-audit`.
#[derive(Clone, Debug)]
pub struct VisualAuditOptions {
    /// Repository workspace root.
    pub workspace_root: PathBuf,
    /// Destination directory for `audit-summary.json`, `report.html`, and triptych PNGs.
    pub out_dir: PathBuf,
    /// Directory containing exported `rscode` crop PNGs (`<mode>/<frame_id>.png`).
    pub rscode_crops_dir: Option<PathBuf>,
    /// Skip invoking `cargo test -p rscode-workbench --test vsc_ui_pair_parity_gate`.
    pub skip_render: bool,
    /// When `true`, exit non-zero if any cell fails live Electron parity (enabled in `DRS-352`).
    pub strict_live: bool,
}

/// Machine-readable result for one `(mode, frame_id)` audit cell.
#[derive(Clone, Debug, Serialize)]
pub struct CellAuditResult {
    /// Mode ID (`dark_2026_modern`, `light_2026_modern`, `dark_modern_classic`).
    pub mode: String,
    /// Suite ID (`01_shell_hover_active_tooltips`, etc.).
    pub suite: String,
    /// Frame ID (`01_01_titlebar_layout_hover_tooltip`, etc.).
    pub frame_id: String,
    /// Whether this cell passed raw live Electron parity (`< 0.5%`, `<= 3/255`, `<= 1.5px`, `<= 30/255`).
    pub passed: bool,
    /// Un-faked cross-engine diff ratio vs live Electron `1.151.1` golden PNG.
    pub structural_diff_ratio: f64,
    /// Structural diff pixel count vs live Electron golden PNG.
    pub structural_diff_pixels: usize,
    /// Total unmasked structural pixels evaluated vs live Electron golden PNG.
    pub structural_total_pixels: usize,
    /// Raw fraction of all pixels differing by `> 3/255` vs live Electron golden PNG.
    pub raw_diff_pixel_ratio: f64,
    /// Dominant background RGB delta (`0..=255`) vs live Electron golden PNG.
    pub bg_delta_max_channel: u8,
    /// Hex color of live Electron golden crop dominant background.
    pub golden_bg_hex: String,
    /// Hex color of `rscode` crop dominant background.
    pub rscode_bg_hex: String,
    /// Worst centroid/anchor drift across evaluated `glyph_boxes` vs live Electron.
    pub max_centroid_delta_px: f64,
    /// Worst peak foreground RGB delta across evaluated `glyph_boxes` vs live Electron.
    pub max_fg_peak_delta: u8,
    /// Count of missing/unexpected ink boxes vs live Electron.
    pub missing_ink_boxes: usize,
    /// Count of merged adjacent keycap gaps vs live Electron.
    pub merged_keycap_gaps: usize,
    /// Total `glyph_boxes` recorded in the manifest for this frame.
    pub glyph_box_count: usize,
    /// Golden crop dimensions `[width, height]`.
    pub golden_size: [u32; 2],
    /// `rscode` crop dimensions `[width, height]`.
    pub rscode_size: [u32; 2],
    /// Live Electron mismatch reasons when `passed == false`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failure_reasons: Vec<String>,
    /// Top-5 connected-component structural diff bounding boxes (empty when passing).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top_diff_bboxes: Vec<DiffBbox>,
}

/// Aggregate JSON ledger written to `target/visual-audit/audit-summary.json`.
#[derive(Clone, Debug, Serialize)]
pub struct AuditSummary {
    /// Total cells checked (`144`).
    pub total_cells: usize,
    /// Live Electron passing cell count (`< 0.5%` / `<= 1.5px` / `<= 30/255`).
    pub live_electron_exact_passed: usize,
    /// Live Electron failing cell count.
    pub failed_cells: usize,
    /// Sum of `missing_ink_boxes` across all `144` cells.
    pub total_missing_ink_boxes: usize,
    /// Count of failing 3-up diagnostic triptych PNGs written under `triptychs/`.
    pub triptych_png_count: usize,
    /// Path to `dom-geometry-report.json` (`<= 1.0px` / `<= 2/255` report).
    pub dom_geometry_report: String,
    /// Enforced structural pixel budget (`0.005` = `0.5%`).
    pub max_structural_diff_ratio: f64,
    /// Enforced structural per-channel tolerance (`3/255`).
    pub max_structural_channel_delta: u8,
    /// Enforced centroid/anchor drift ceiling (`1.5px`).
    pub max_centroid_delta_px: f64,
    /// Enforced peak foreground RGB delta ceiling (`30/255`).
    pub max_fg_peak_delta: u8,
    /// Per-cell audit records.
    pub cells: Vec<CellAuditResult>,
}

/// Outcome returned by [`run_visual_audit`].
#[derive(Clone, Debug)]
pub struct VisualAuditOutcome {
    /// Path to `audit-summary.json`.
    pub summary_path: PathBuf,
    /// Path to `report.html`.
    pub report_path: PathBuf,
    /// Path to `dom-geometry-report.json`.
    pub dom_geometry_path: PathBuf,
    /// Number of failing diagnostic triptych PNGs emitted under `triptychs/`.
    pub triptych_count: usize,
    /// Sum of `missing_ink_boxes` across all evaluated cells.
    pub total_missing_ink_boxes: usize,
    /// Number of cells passing live Electron parity.
    pub live_exact_passed: usize,
    /// Total cells evaluated (`144`).
    pub total_cells: usize,
}

/// Parses crop-local actual tight `GlyphBox`es exported by `vsc_ui_pair_parity_gate`.
fn load_actual_glyph_boxes(path: &Path) -> Vec<GlyphBox> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let kind = GlyphBoxKind::parse(item.get("kind")?.as_str()?)?;
            Some(GlyphBox {
                kind,
                text: item
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                x: item.get("x")?.as_f64()?,
                y: item.get("y")?.as_f64()?,
                width: item.get("width")?.as_f64()?,
                height: item.get("height")?.as_f64()?,
                fg_rgb: [0xFF, 0xFF, 0xFF],
                font_weight: 400,
            })
        })
        .collect()
}

/// Parses `glyph_boxes` from a frame JSON entry in `specs/vscode-1.151.1-ui-pairs.json`.
#[must_use]
pub fn parse_glyph_boxes(frame: &Value) -> Vec<GlyphBox> {
    let Some(arr) = frame.get("glyph_boxes").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(kind) = item
            .get("kind")
            .and_then(Value::as_str)
            .and_then(GlyphBoxKind::parse)
        else {
            continue;
        };
        let Some(lr) = item.get("local_rect") else {
            continue;
        };
        let (Some(x), Some(y), Some(width), Some(height)) = (
            lr.get("x").and_then(Value::as_f64),
            lr.get("y").and_then(Value::as_f64),
            lr.get("width").and_then(Value::as_f64),
            lr.get("height").and_then(Value::as_f64),
        ) else {
            continue;
        };
        let fg_rgb = item
            .get("fg_hex")
            .and_then(Value::as_str)
            .and_then(parse_hex_rgb)
            .unwrap_or([0xFF, 0xFF, 0xFF]);
        let font_weight = item
            .get("font_weight")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(400);
        out.push(GlyphBox {
            kind,
            text: item
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            x,
            y,
            width,
            height,
            fg_rgb,
            font_weight,
        });
    }
    out
}

/// Executes the honest 144-frame visual audit, emits failing-frame diagnostic triptychs under
/// `triptychs/`, `dom-geometry-report.json`, `audit-summary.json`, and `report.html`.
pub fn run_visual_audit(opts: &VisualAuditOptions) -> Result<VisualAuditOutcome> {
    let crops_dir = opts
        .rscode_crops_dir
        .clone()
        .unwrap_or_else(|| opts.out_dir.join("ui-pair-crops"));
    fs::create_dir_all(&crops_dir)
        .with_context(|| format!("failed creating `{}`", crops_dir.display()))?;

    if !opts.skip_render {
        let status = Command::new("cargo")
            .current_dir(&opts.workspace_root)
            .env("RSCODE_UI_PAIR_OUT_DIR", &crops_dir)
            .args([
                "test",
                "-p",
                "rscode-workbench",
                "--test",
                "vsc_ui_pair_parity_gate",
                "--locked",
                "--",
                "--exact",
                "replay_all_144_ui_pair_frames_and_audit",
            ])
            .status()
            .context("failed invoking vsc_ui_pair_parity_gate replay")?;
        if !status.success() && !has_all_144_crops(&opts.workspace_root, &crops_dir) {
            bail!("vsc_ui_pair_parity_gate failed with {status} before exporting all 144 crops");
        }
    }

    let spec_path = opts
        .workspace_root
        .join("specs")
        .join("vscode-1.151.1-ui-pairs.json");
    let spec: Value = serde_json::from_str(
        &fs::read_to_string(&spec_path)
            .with_context(|| format!("failed reading `{}`", spec_path.display()))?,
    )
    .with_context(|| format!("failed parsing `{}`", spec_path.display()))?;

    let triptych_root = opts.out_dir.join("triptych");
    let failing_triptychs_root = opts.out_dir.join("triptychs");
    // Preserve `triptychs/fullwindow/` written by `m21_fullwindow_live_gate` (especially on `--skip-render`).
    clear_crop_triptychs_dir(&failing_triptychs_root, REQUIRED_MODES).map_err(anyhow::Error::msg)?;
    let mut cells = Vec::with_capacity(TOTAL_UI_PAIR_CELLS);
    let mut actual_crop_bgs: Vec<(String, String, String)> = Vec::with_capacity(TOTAL_UI_PAIR_CELLS);
    let mut live_exact_passed = 0usize;
    let mut total_missing_ink_boxes = 0usize;
    let mut triptych_count = 0usize;

    for mode in REQUIRED_MODES {
        let frames_obj = spec["modes"][mode]["frames"]
            .as_object()
            .with_context(|| format!("missing frames object for mode `{mode}`"))?;
        if frames_obj.len() != FRAMES_PER_MODE {
            bail!(
                "mode `{mode}` expected {FRAMES_PER_MODE} frames, found {}",
                frames_obj.len()
            );
        }
        let mut frame_ids: Vec<&String> = frames_obj.keys().collect();
        frame_ids.sort();

        for frame_id in frame_ids {
            let frame = &frames_obj[frame_id];
            let suite = frame["suite"].as_str().unwrap_or_default().to_owned();
            let golden_rel = frame["path"]
                .as_str()
                .with_context(|| format!("missing path for {mode}/{frame_id}"))?;
            let golden_path = opts.workspace_root.join(golden_rel);
            let rscode_path = crops_dir.join(mode).join(format!("{frame_id}.png"));
            if !golden_path.is_file() {
                bail!("missing required live golden PNG `{}`", golden_path.display());
            }
            if !rscode_path.is_file() {
                bail!("missing exported rscode crop `{}`", rscode_path.display());
            }
            let golden = RgbImage::load_png(&golden_path).map_err(anyhow::Error::msg)?;
            let rscode = RgbImage::load_png(&rscode_path).map_err(anyhow::Error::msg)?;

            // Honest un-faked comparison + red-box triptych directly vs live VS Code 1.151.1.
            let glyph_boxes = parse_glyph_boxes(frame);
            let actual_boxes_path = crops_dir.join(mode).join(format!("{frame_id}.actual_boxes.json"));
            let actual_boxes = load_actual_glyph_boxes(&actual_boxes_path);
            let live_m = compare_crops_dual_two_sided(&golden, &rscode, &glyph_boxes, &actual_boxes);
            if live_m.passed {
                live_exact_passed += 1;
            }
            total_missing_ink_boxes += live_m.missing_ink_boxes;
            let rscode_bg_hex = fmt_hex(live_m.rscode_bg_rgb);
            actual_crop_bgs.push(((*mode).to_owned(), frame_id.clone(), rscode_bg_hex.clone()));

            let top_diff_bboxes = if !live_m.passed {
                let failed_glyph_rects: Vec<(f64, f64, f64, f64)> = live_m
                    .glyph_checks
                    .iter()
                    .filter(|c| !c.passed)
                    .map(|c| (c.x, c.y, c.width, c.height))
                    .collect();
                let (diag_img, bbs) = render_diagnostic_triptych_with_audit(
                    &golden,
                    &rscode,
                    &glyph_boxes,
                    &actual_boxes,
                    &failed_glyph_rects,
                );
                diag_img
                    .save_png(&failing_triptychs_root.join(mode).join(format!("{frame_id}.png")))
                    .map_err(anyhow::Error::msg)?;
                triptych_count += 1;
                bbs
            } else {
                Vec::new()
            };

            let trip = render_triptych_two_sided(&golden, &rscode, &glyph_boxes, &actual_boxes);
            trip.save_png(&triptych_root.join(mode).join(format!("{frame_id}.png")))
                .map_err(anyhow::Error::msg)?;

            cells.push(CellAuditResult {
                mode: (*mode).to_owned(),
                suite,
                frame_id: frame_id.clone(),
                passed: live_m.passed,
                structural_diff_ratio: live_m.structural_diff_ratio,
                structural_diff_pixels: live_m.structural_diff_pixels,
                structural_total_pixels: live_m.structural_total_pixels,
                raw_diff_pixel_ratio: live_m.raw_diff_pixel_ratio,
                bg_delta_max_channel: live_m.bg_delta_max_channel,
                golden_bg_hex: fmt_hex(live_m.golden_bg_rgb),
                rscode_bg_hex,
                max_centroid_delta_px: if live_m.max_centroid_delta_px.is_finite() {
                    live_m.max_centroid_delta_px
                } else {
                    999.0
                },
                max_fg_peak_delta: live_m.max_fg_peak_delta,
                missing_ink_boxes: live_m.missing_ink_boxes,
                merged_keycap_gaps: live_m.merged_keycap_gaps,
                glyph_box_count: glyph_boxes.len(),
                golden_size: [golden.width, golden.height],
                rscode_size: [rscode.width, rscode.height],
                failure_reasons: live_m.failure_reasons,
                top_diff_bboxes,
            });
        }
    }

    let actual_rects = load_actual_rects_json(&opts.out_dir.join("dom-actual-rects.json"));
    let mut combined_swatches = actual_crop_bgs;
    combined_swatches.extend(load_actual_swatches_json(&opts.out_dir.join("dom-actual-swatches.json")));
    let dom_report = build_dom_geometry_report(&opts.workspace_root, &combined_swatches, &actual_rects)?;
    let dom_geometry_path = write_dom_geometry_report(&opts.out_dir, &dom_report)?;
    eprintln!(
        "visual-audit: DOM geometry report ({} boxes, {}/{} boxes <= 1.0px; {} swatches, {}/{} swatches <= 2/255) -> {}",
        dom_report.total_box_entries,
        dom_report.evaluated_boxes_passed,
        dom_report.evaluated_boxes_passed + dom_report.evaluated_boxes_failed,
        dom_report.total_swatch_entries,
        dom_report.evaluated_swatches_passed,
        dom_report.evaluated_swatches_passed + dom_report.evaluated_swatches_failed,
        dom_geometry_path.display()
    );
    eprintln!(
        "visual-audit: wrote {triptych_count} failing-frame 3-up triptych(s) -> {}",
        failing_triptychs_root.display()
    );

    let total_cells = cells.len();
    let failed_cells = total_cells - live_exact_passed;
    let summary = AuditSummary {
        total_cells,
        live_electron_exact_passed: live_exact_passed,
        failed_cells,
        total_missing_ink_boxes,
        triptych_png_count: triptych_count,
        dom_geometry_report: dom_geometry_path.display().to_string(),
        max_structural_diff_ratio: MAX_STRUCTURAL_DIFF_RATIO,
        max_structural_channel_delta: MAX_STRUCTURAL_CHANNEL_DELTA,
        max_centroid_delta_px: MAX_CENTROID_DELTA_PX,
        max_fg_peak_delta: MAX_FG_PEAK_DELTA,
        cells,
    };

    fs::create_dir_all(&opts.out_dir)
        .with_context(|| format!("failed creating `{}`", opts.out_dir.display()))?;
    let summary_path = opts.out_dir.join("audit-summary.json");
    fs::write(&summary_path, serde_json::to_string_pretty(&summary)?)
        .with_context(|| format!("failed writing `{}`", summary_path.display()))?;

    let report_path = opts.out_dir.join("report.html");
    let html = report::render_audit_html(&summary.cells, live_exact_passed, total_cells);
    fs::write(&report_path, html)
        .with_context(|| format!("failed writing `{}`", report_path.display()))?;

    if opts.strict_live && failed_cells > 0 {
        bail!(
            "visual-audit (--strict-live) FAILED: {live_exact_passed}/{total_cells} live Electron exact passed ({failed_cells} failed); see {} and {}",
            summary_path.display(),
            report_path.display()
        );
    }

    // ADR-0009 Rev 3 Pillar 1: Verify SHA-256 digests of all 180 full-window 1280x800 live Electron goldens.
    let fw_verified = verify_fullwindow_manifest_sha256(&opts.workspace_root)?;
    eprintln!("visual-audit: verified {fw_verified}/180 full-window 1280x800 live Electron golden SHA-256 digests");

    if !opts.skip_render {
        let fw_status = Command::new("cargo")
            .current_dir(&opts.workspace_root)
            .args([
                "test",
                "-p",
                "rscode-workbench",
                "--test",
                "m21_fullwindow_live_gate",
                "--locked",
            ])
            .status()
            .context("failed invoking m21_fullwindow_live_gate")?;
        if !fw_status.success() {
            bail!("m21_fullwindow_live_gate failed with {fw_status}");
        }
    }

    Ok(VisualAuditOutcome {
        summary_path,
        report_path,
        dom_geometry_path,
        triptych_count,
        total_missing_ink_boxes,
        live_exact_passed,
        total_cells,
    })
}

/// Verifies `1280×800` dimensions and SHA-256 digests for all 180 full-window live Electron goldens.
pub fn verify_fullwindow_manifest_sha256(workspace_root: &Path) -> Result<usize> {
    use sha2::{Digest, Sha256};

    let manifest_path = workspace_root.join("specs/ui-pairs/golden/fullwindow/manifest.json");
    let manifest: Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path)
            .with_context(|| format!("missing `{}`", manifest_path.display()))?,
    )
    .with_context(|| format!("invalid JSON `{}`", manifest_path.display()))?;

    let mut count = 0usize;
    for mode in REQUIRED_MODES {
        let frames = manifest["modes"][mode]["frames"]
            .as_object()
            .with_context(|| format!("missing fullwindow mode `{mode}`"))?;
        for (fid, meta) in frames {
            let rel = meta["path"]
                .as_str()
                .with_context(|| format!("missing path for {mode}/{fid}"))?;
            let expected = meta["sha256"]
                .as_str()
                .with_context(|| format!("missing sha256 for {mode}/{fid}"))?;
            let bytes = fs::read(workspace_root.join(rel))
                .with_context(|| format!("missing golden PNG `{rel}`"))?;
            let actual = Sha256::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            if actual != expected {
                bail!("SHA-256 mismatch for golden `{rel}`: expected {expected}, got {actual}");
            }
            let w = meta["width"].as_u64().unwrap_or(0);
            let h = meta["height"].as_u64().unwrap_or(0);
            if w != u64::from(FULL_WINDOW_WIDTH) || h != u64::from(FULL_WINDOW_HEIGHT) {
                bail!("golden `{rel}` must be {FULL_WINDOW_WIDTH}x{FULL_WINDOW_HEIGHT}, got {w}x{h}");
            }
            count += 1;
        }
    }
    if count < 180 {
        bail!("expected >= 180 full-window golden frames, found {count}");
    }
    Ok(count)
}

/// Checks whether a directory contains all 144 exported ui-pair crop PNGs (`3 x 48`).
#[must_use]
pub fn has_all_144_crops(workspace_root: &Path, crops_dir: &Path) -> bool {
    let spec_path = workspace_root
        .join("specs")
        .join("vscode-1.151.1-ui-pairs.json");
    let Ok(raw) = fs::read_to_string(spec_path) else {
        return false;
    };
    let Ok(spec) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    REQUIRED_MODES.iter().all(|mode| {
        spec["modes"][mode]["frames"]
            .as_object()
            .is_some_and(|frames| {
                frames.len() == FRAMES_PER_MODE
                    && frames
                        .keys()
                        .all(|fid| crops_dir.join(mode).join(format!("{fid}.png")).is_file())
            })
    })
}

/// Backward-compatible alias for [`has_all_144_crops`].
#[must_use]
pub fn has_all_126_crops(workspace_root: &Path, crops_dir: &Path) -> bool {
    has_all_144_crops(workspace_root, crops_dir)
}

fn fmt_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

fn parse_hex_rgb(raw: &str) -> Option<[u8; 3]> {
    let hex = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if hex.len() < 6 {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ])
}
