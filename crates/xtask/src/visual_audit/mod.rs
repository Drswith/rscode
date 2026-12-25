//! Two-sided `cargo xtask visual-audit` engine (`ADR-0006` Hard Lock 4).
//!
//! Compares all 3 modes × 16 regions (`48` cells) against committed live Electron golden crops
//! under `specs/golden-crops/` without any `cpui*` dependency in `xtask`.

pub mod metrics;
pub mod png_codec;
pub mod report;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::dom_spec::{REQUIRED_MODES, REQUIRED_REGIONS};
use metrics::{compare_crops, render_triptych};
use png_codec::RgbImage;

/// Minimum required tile-level structural `layout_ssim` after glyph-stroke suppression.
pub const DEFAULT_MIN_LAYOUT_SSIM: f64 = 0.96;
/// Maximum allowed dominant-background RGB single-channel delta (`<= 2/255`).
pub const DEFAULT_MAX_BG_DELTA: u8 = 2;

/// CLI options for `cargo xtask visual-audit`.
#[derive(Clone, Debug)]
pub struct VisualAuditOptions {
    /// Repository workspace root.
    pub workspace_root: PathBuf,
    /// Destination directory for `audit-summary.json`, `report.html`, and triptych PNGs.
    pub out_dir: PathBuf,
    /// Directory containing exported `rscode` crop PNGs (`<mode>/<region>.png`).
    pub rscode_crops_dir: Option<PathBuf>,
    /// Skip invoking `cargo test -p rscode-workbench --test vsc_visual_parity_gate`.
    pub skip_render: bool,
    /// Minimum passing `layout_ssim` threshold.
    pub min_layout_ssim: f64,
    /// Maximum passing background RGB single-channel delta.
    pub max_bg_delta: u8,
}

/// Machine-readable result for one `(mode, region)` audit cell.
#[derive(Clone, Debug, Serialize)]
pub struct CellAuditResult {
    /// Mode ID (`dark_2026_modern`, `light_2026_modern`, `dark_modern_classic`).
    pub mode: String,
    /// Region ID (`1..=16`).
    pub region: String,
    /// Whether both `layout_ssim` and `bg_delta_max_channel` passed.
    pub passed: bool,
    /// Tile-level structural `layout_ssim` (`0.0..=1.0`).
    pub layout_ssim: f64,
    /// Dominant background RGB delta (`0..=255`).
    pub bg_delta_max_channel: u8,
    /// Hex color of golden crop dominant background.
    pub golden_bg_hex: String,
    /// Hex color of `rscode` crop dominant background.
    pub rscode_bg_hex: String,
    /// Fraction of pixels differing by `> 12` on any channel.
    pub diff_pixel_ratio: f64,
    /// Golden crop dimensions `[width, height]`.
    pub golden_size: [u32; 2],
    /// `rscode` crop dimensions `[width, height]`.
    pub rscode_size: [u32; 2],
    /// Optional human-readable failure reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

/// Aggregate JSON ledger written to `target/visual-audit/audit-summary.json`.
#[derive(Clone, Debug, Serialize)]
pub struct AuditSummary {
    /// Total cells checked (`48`).
    pub total_cells: usize,
    /// Passing cell count.
    pub passed_cells: usize,
    /// Failing cell count.
    pub failed_cells: usize,
    /// Enforced minimum `layout_ssim`.
    pub min_layout_ssim: f64,
    /// Enforced maximum background RGB delta.
    pub max_bg_delta: u8,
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
    /// Number of passed cells.
    pub passed_cells: usize,
    /// Total cells evaluated (`48`).
    pub total_cells: usize,
}

/// Executes the full two-sided 48-cell visual audit and returns non-Ok if any cell fails.
pub fn run_visual_audit(opts: &VisualAuditOptions) -> Result<VisualAuditOutcome> {
    let crops_dir = opts
        .rscode_crops_dir
        .clone()
        .unwrap_or_else(|| opts.out_dir.join("rscode-crops"));
    fs::create_dir_all(&crops_dir)
        .with_context(|| format!("failed creating `{}`", crops_dir.display()))?;

    if !opts.skip_render {
        let status = Command::new("cargo")
            .current_dir(&opts.workspace_root)
            .env("RSCODE_VISUAL_AUDIT_DIR", &crops_dir)
            .args([
                "test",
                "-p",
                "rscode-workbench",
                "--test",
                "vsc_visual_parity_gate",
                "--locked",
                "--",
                "--exact",
                "export_all_48_rscode_crops_and_audit",
            ])
            .status()
            .context("failed invoking vsc_visual_parity_gate crop export")?;
        if !status.success() {
            bail!("vsc_visual_parity_gate failed with {status}");
        }
    }

    let golden_root = opts.workspace_root.join("specs").join("golden-crops");
    let triptych_root = opts.out_dir.join("triptych");
    let mut cells = Vec::with_capacity(REQUIRED_MODES.len() * REQUIRED_REGIONS.len());
    let mut passed_cells = 0usize;

    for mode in REQUIRED_MODES {
        for region in REQUIRED_REGIONS {
            let golden_path = golden_root.join(mode).join(format!("{region}.png"));
            let rscode_path = crops_dir.join(mode).join(format!("{region}.png"));
            if !golden_path.is_file() {
                bail!("missing required golden crop `{}`", golden_path.display());
            }
            if !rscode_path.is_file() {
                bail!("missing exported rscode crop `{}`", rscode_path.display());
            }
            let golden = RgbImage::load_png(&golden_path)?;
            let rscode = RgbImage::load_png(&rscode_path)?;
            let m = compare_crops(&golden, &rscode);
            let trip = render_triptych(&golden, &rscode);
            trip.save_png(&triptych_root.join(mode).join(format!("{region}.png")))?;

            let mut reasons = Vec::new();
            if m.layout_ssim < opts.min_layout_ssim {
                reasons.push(format!(
                    "layout_ssim {:.4} < {:.4}",
                    m.layout_ssim, opts.min_layout_ssim
                ));
            }
            if m.bg_delta_max_channel > opts.max_bg_delta {
                reasons.push(format!(
                    "bg_delta {} > {}",
                    m.bg_delta_max_channel, opts.max_bg_delta
                ));
            }
            let passed = reasons.is_empty();
            if passed {
                passed_cells += 1;
            }
            cells.push(CellAuditResult {
                mode: (*mode).to_owned(),
                region: (*region).to_owned(),
                passed,
                layout_ssim: m.layout_ssim,
                bg_delta_max_channel: m.bg_delta_max_channel,
                golden_bg_hex: fmt_hex(m.golden_bg_rgb),
                rscode_bg_hex: fmt_hex(m.rscode_bg_rgb),
                diff_pixel_ratio: m.diff_pixel_ratio,
                golden_size: [golden.width, golden.height],
                rscode_size: [rscode.width, rscode.height],
                failure_reason: if reasons.is_empty() {
                    None
                } else {
                    Some(reasons.join("; "))
                },
            });
        }
    }

    let total_cells = cells.len();
    let failed_cells = total_cells - passed_cells;
    let summary = AuditSummary {
        total_cells,
        passed_cells,
        failed_cells,
        min_layout_ssim: opts.min_layout_ssim,
        max_bg_delta: opts.max_bg_delta,
        cells,
    };

    fs::create_dir_all(&opts.out_dir)
        .with_context(|| format!("failed creating `{}`", opts.out_dir.display()))?;
    let summary_path = opts.out_dir.join("audit-summary.json");
    fs::write(&summary_path, serde_json::to_string_pretty(&summary)?)
        .with_context(|| format!("failed writing `{}`", summary_path.display()))?;

    let report_path = opts.out_dir.join("report.html");
    let html = report::render_audit_html(&summary.cells, passed_cells, total_cells);
    fs::write(&report_path, html)
        .with_context(|| format!("failed writing `{}`", report_path.display()))?;

    if failed_cells > 0 {
        bail!(
            "visual-audit FAILED: {passed_cells}/{total_cells} passed ({failed_cells} failed); see {} and {}",
            summary_path.display(),
            report_path.display()
        );
    }

    Ok(VisualAuditOutcome {
        summary_path,
        report_path,
        passed_cells,
        total_cells,
    })
}

fn fmt_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Checks whether a directory contains all 48 exported crop PNGs.
#[must_use]
pub fn has_all_48_crops(dir: &Path) -> bool {
    REQUIRED_MODES.iter().all(|m| {
        REQUIRED_REGIONS
            .iter()
            .all(|r| dir.join(m).join(format!("{r}.png")).is_file())
    })
}
