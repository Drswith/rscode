//! Full-window `1280×800` (`1,024,000` px) `pixel-check` diff engine and declarative
//! `specs/ui-steps/*.json` step-suite schema (`ADR-0009` Decision 0).
//!
//! Zero external crates, zero `cpui`, zero self-baseline fallbacks. Compares full-window
//! screenshots directly against live VS Code `1.151.1` Electron captures, exempting only tight
//! `glyph_boxes` ink interiors + `1px` AA ring, and emits diff heatmap PNGs on mismatch.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::dual_audit::{
    DualAuditMetrics, GlyphBox, MAX_STRUCTURAL_CHANNEL_DELTA, RgbView, audit_dual,
    audit_dual_two_sided, build_tight_ink_exclusion, build_two_sided_tight_ink_exclusion,
    channel_diff,
};
use super::png_codec::RgbImage;

/// Authoritative full-window width for `pixel-check` (`1280` logical pixels at `1x`).
pub const FULL_WINDOW_WIDTH: u32 = 1280;
/// Authoritative full-window height for `pixel-check` (`800` logical pixels at `1x`).
pub const FULL_WINDOW_HEIGHT: u32 = 800;
/// Total pixels verified in one full-window `pixel-check` pass (`1,024,000` px).
pub const FULL_WINDOW_PIXELS: usize = (FULL_WINDOW_WIDTH as usize) * (FULL_WINDOW_HEIGHT as usize);

/// Hard ceiling for the overall 180-frame cross-engine median structural diff (`ADR-0011` Wave 4 ratchet).
pub const MAX_FULLWINDOW_MEDIAN_PCT: f64 = 4.3;

/// Semantic frame category for Pillar 4 tight cross-engine ceilings (`ADR-0009` Rev 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FullWindowCategory {
    /// Initial Classic clean shell (`fw_01`, `dark_modern_classic`).
    InitialClassic,
    /// Initial Modern clean shell (`fw_01`, `dark_2026_modern` / `light_2026_modern`).
    InitialModern,
    /// Workbench shell, Explorer, Breadcrumbs, Context Menus, Palette, Notifications, Splits.
    WorkbenchShellMenusPalette,
    /// Activity Bar views (`Search`, `Source Control`, `Run & Debug`, `Extensions`).
    ActivityViews,
    /// Docked editors, Find & Replace, Side-by-side Diff, `EditorContext`.
    EditorsFindDiff,
    /// Bottom panel tabs (`Problems`, `Output`, `Debug Console`, `Terminal`, `Split Terminal`).
    PanelSplitTerminal,
    /// Floating `1.151.1` Preferences modals (`Settings`, `Keyboard Shortcuts`, `Define Keybinding`).
    FloatingModalPrefs,
}

impl FullWindowCategory {
    /// Classifies a `(mode, frame_id)` pair into its Pillar 4 category.
    #[must_use]
    pub fn classify(mode: &str, frame_id: &str) -> Self {
        if frame_id == "fw_01_initial_explorer_300px" {
            return if mode == "dark_modern_classic" {
                Self::InitialClassic
            } else {
                Self::InitialModern
            };
        }
        let num = frame_id
            .split('_')
            .nth(1)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        match num {
            11..=22 => Self::ActivityViews,
            23..=32 => Self::PanelSplitTerminal,
            37..=40 => Self::FloatingModalPrefs,
            33..=36 | 41 => Self::EditorsFindDiff,
            _ => Self::WorkbenchShellMenusPalette,
        }
    }

    /// Returns the Pillar 4 hard structural diff ceiling (%) calibrated right above the
    /// measured `v0.3.4` (`ADR-0011` Wave 4) macOS floor, slightly relaxed for Linux/Windows system fonts.
    #[must_use]
    pub const fn max_structural_diff_pct(self, is_macos: bool) -> f64 {
        if !is_macos {
            return match self {
                Self::InitialClassic => 3.0,
                Self::InitialModern => 3.5,
                Self::WorkbenchShellMenusPalette => 17.5,
                Self::ActivityViews => 12.5,
                Self::EditorsFindDiff => 17.0,
                Self::PanelSplitTerminal => 14.0,
                Self::FloatingModalPrefs => 19.0,
            };
        }
        match self {
            Self::InitialClassic => 0.75,
            Self::InitialModern => 1.6,
            Self::WorkbenchShellMenusPalette => 15.5,
            Self::ActivityViews => 10.5,
            Self::EditorsFindDiff => 15.0,
            Self::PanelSplitTerminal => 12.0,
            Self::FloatingModalPrefs => 17.0,
        }
    }
}

/// Runs full-window `1280×800` unmasked pixel comparison comparing `golden` vs `actual`.
///
/// Rejects any non-`1280×800` input explicitly so partial ROI crops can never silently bypass
/// full-window coverage.
#[must_use]
pub fn pixel_check_full_window(
    golden: RgbView<'_>,
    actual: RgbView<'_>,
    glyph_boxes: &[GlyphBox],
) -> DualAuditMetrics {
    let mut metrics = audit_dual(golden, actual, glyph_boxes);
    if golden.width != FULL_WINDOW_WIDTH || golden.height != FULL_WINDOW_HEIGHT {
        metrics.passed = false;
        metrics.failure_reasons.insert(
            0,
            format!(
                "golden must be full-window {FULL_WINDOW_WIDTH}x{FULL_WINDOW_HEIGHT}, got {}x{}",
                golden.width, golden.height
            ),
        );
    }
    if actual.width != FULL_WINDOW_WIDTH || actual.height != FULL_WINDOW_HEIGHT {
        metrics.passed = false;
        metrics.failure_reasons.insert(
            0,
            format!(
                "actual must be full-window {FULL_WINDOW_WIDTH}x{FULL_WINDOW_HEIGHT}, got {}x{}",
                actual.width, actual.height
            ),
        );
    }
    metrics
}

/// Runs full-window `1280×800` unmasked pixel comparison with two-sided tight glyph-ink exclusion
/// (`golden_boxes` on `golden`, `actual_boxes` on `actual`). Thresholds remain strictly unchanged.
#[must_use]
pub fn pixel_check_full_window_with_actual_boxes(
    golden: RgbView<'_>,
    actual: RgbView<'_>,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> DualAuditMetrics {
    let mut metrics = audit_dual_two_sided(golden, actual, golden_boxes, actual_boxes);
    if golden.width != FULL_WINDOW_WIDTH || golden.height != FULL_WINDOW_HEIGHT {
        metrics.passed = false;
        metrics.failure_reasons.insert(
            0,
            format!(
                "golden must be full-window {FULL_WINDOW_WIDTH}x{FULL_WINDOW_HEIGHT}, got {}x{}",
                golden.width, golden.height
            ),
        );
    }
    if actual.width != FULL_WINDOW_WIDTH || actual.height != FULL_WINDOW_HEIGHT {
        metrics.passed = false;
        metrics.failure_reasons.insert(
            0,
            format!(
                "actual must be full-window {FULL_WINDOW_WIDTH}x{FULL_WINDOW_HEIGHT}, got {}x{}",
                actual.width, actual.height
            ),
        );
    }
    metrics
}

/// Renders a standalone full-window diff heatmap PNG for `pixel-check` mismatches.
///
/// - Structural mismatch pixels (`> 3/255` outside tight glyph ink + `1px` AA ring): bright red.
/// - Exempted glyph AA differences: faint amber.
/// - Matching pixels: dimmed copy of `actual` (`40%`) for spatial orientation.
#[must_use]
pub fn render_diff_heatmap(
    golden: &RgbImage,
    actual: &RgbImage,
    glyph_boxes: &[GlyphBox],
) -> RgbImage {
    render_diff_heatmap_two_sided(golden, actual, glyph_boxes, &[])
}

/// Renders a full-window diff heatmap PNG using two-sided tight glyph-ink exclusion.
#[must_use]
pub fn render_diff_heatmap_two_sided(
    golden: &RgbImage,
    actual: &RgbImage,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> RgbImage {
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    let g_view = RgbView { width: golden.width, height: golden.height, data: &golden.data };
    let a_view = RgbView { width: actual.width, height: actual.height, data: &actual.data };
    let exclude = if actual_boxes.is_empty() {
        build_tight_ink_exclusion(g_view, a_view, w, h, golden_boxes)
    } else {
        build_two_sided_tight_ink_exclusion(g_view, a_view, w, h, golden_boxes, actual_boxes)
    };
    let wu = w as usize;
    let mut out = RgbImage::filled(w, h, [0, 0, 0]);

    for y in 0..h {
        for x in 0..w {
            let in_g = x < golden.width && y < golden.height;
            let in_a = x < actual.width && y < actual.height;
            let gp = if in_g { golden.pixel(x, y) } else { [0, 0, 0] };
            let ap = if in_a { actual.pixel(x, y) } else { [0, 0, 0] };
            let d = if in_g && in_a { channel_diff(gp, ap) } else { 255 };
            let is_excl = exclude[y as usize * wu + x as usize];
            let px = if d > MAX_STRUCTURAL_CHANNEL_DELTA && !is_excl {
                let t = (f32::from(d) / 48.0).clamp(0.65, 1.0);
                [
                    (f32::from(ap[0]) * (1.0 - t) + 255.0 * t) as u8,
                    (f32::from(ap[1]) * (1.0 - t) + 24.0 * t) as u8,
                    (f32::from(ap[2]) * (1.0 - t) + 24.0 * t) as u8,
                ]
            } else if d > MAX_STRUCTURAL_CHANNEL_DELTA && is_excl {
                [
                    (u16::from(ap[0]) / 2 + 80).min(255) as u8,
                    (u16::from(ap[1]) / 2 + 60).min(255) as u8,
                    ap[2] / 2,
                ]
            } else {
                [
                    ((u16::from(ap[0]) * 2) / 5) as u8,
                    ((u16::from(ap[1]) * 2) / 5) as u8,
                    ((u16::from(ap[2]) * 2) / 5) as u8,
                ]
            };
            out.set_pixel(x, y, px);
        }
    }
    out
}

/// Declarative full-window dual-runner step suite loaded from `specs/ui-steps/*.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UiStepSuite {
    /// Schema revision (currently `1`).
    pub schema_version: u32,
    /// Unique suite identifier.
    pub suite: String,
    /// Human-readable description of the states verified.
    pub description: String,
    /// Target viewport dimensions (`[width, height]`, must be `[1280, 800]`).
    pub viewport: [u32; 2],
    /// Ordered modes covered by this suite.
    pub modes: Vec<String>,
    /// Shared setup steps executed before the first capture.
    #[serde(default)]
    pub setup: Vec<UiStepAction>,
    /// Ordered full-window capture frames.
    pub frames: Vec<UiStepFrame>,
}

/// Single full-window capture frame inside a [`UiStepSuite`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UiStepFrame {
    /// Unique frame identifier across the suite.
    pub frame_id: String,
    /// What this full-window capture verifies.
    pub description: String,
    /// Actions executed immediately before capturing the `1280×800` window.
    pub steps: Vec<UiStepAction>,
    /// Optional teardown actions run after capturing.
    #[serde(default)]
    pub teardown: Vec<UiStepAction>,
}

/// Single declarative interaction step executed by both live Electron and headless `WorkbenchApp`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct UiStepAction {
    /// Action verb (`open_file`, `ensure_activity_view`, `expand_explorer_folder`, `run_command`,
    /// `click`, `right_click`, `move_to`, `type_text`, `key_press`, `hover_dwell_ms`, `capture_full_window`).
    pub action: String,
    /// Optional extra action payload preserved losslessly for both runners.
    #[serde(flatten)]
    pub params: serde_json::Map<String, Value>,
}

/// Allowed action verbs in `specs/ui-steps/*.json`.
pub const ALLOWED_STEP_ACTIONS: &[&str] = &[
    "open_file",
    "ensure_activity_view",
    "expand_explorer_folder",
    "run_command",
    "click",
    "right_click",
    "move_to",
    "mouse_down",
    "mouse_up",
    "scroll_wheel",
    "type_text",
    "key_press",
    "hover_dwell_ms",
    "capture_full_window",
];

/// Loads and validates a declarative `specs/ui-steps/*.json` suite file.
pub fn load_ui_step_suite(path: &Path) -> Result<UiStepSuite, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed reading ui-steps `{}`: {e}", path.display()))?;
    let suite: UiStepSuite = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid ui-steps JSON `{}`: {e}", path.display()))?;
    validate_ui_step_suite(&suite)?;
    Ok(suite)
}

/// Validates schema invariants on a [`UiStepSuite`].
pub fn validate_ui_step_suite(suite: &UiStepSuite) -> Result<(), String> {
    if suite.schema_version != 1 {
        return Err(format!("expected schema_version 1, got {}", suite.schema_version));
    }
    if suite.suite.trim().is_empty() {
        return Err("suite name must be non-empty".to_owned());
    }
    if suite.viewport != [FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT] {
        return Err(format!(
            "viewport must be [{FULL_WINDOW_WIDTH}, {FULL_WINDOW_HEIGHT}], got {:?}",
            suite.viewport
        ));
    }
    if suite.modes.is_empty() {
        return Err("modes must be non-empty".to_owned());
    }
    if suite.frames.is_empty() {
        return Err("frames must be non-empty".to_owned());
    }
    for step in &suite.setup {
        validate_action("setup", step)?;
    }
    let mut seen_ids = std::collections::BTreeSet::new();
    for frame in &suite.frames {
        if frame.frame_id.trim().is_empty() {
            return Err("frame_id must be non-empty".to_owned());
        }
        if !seen_ids.insert(frame.frame_id.as_str()) {
            return Err(format!("duplicate frame_id `{}`", frame.frame_id));
        }
        let has_capture = frame.steps.iter().any(|s| s.action == "capture_full_window");
        if !has_capture {
            return Err(format!(
                "frame `{}` must include a `capture_full_window` step",
                frame.frame_id
            ));
        }
        for s in frame.steps.iter().chain(frame.teardown.iter()) {
            validate_action(&frame.frame_id, s)?;
        }
    }
    Ok(())
}

fn validate_action(ctx: &str, step: &UiStepAction) -> Result<(), String> {
    if !ALLOWED_STEP_ACTIONS.contains(&step.action.as_str()) {
        return Err(format!("{ctx}: unsupported step action `{}`", step.action));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn as_view(img: &RgbImage) -> RgbView<'_> {
        RgbView { width: img.width, height: img.height, data: &img.data }
    }

    #[test]
    fn full_window_identical_and_1lsb_noise_passes() {
        let g = RgbImage::filled(FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT, [0x12, 0x13, 0x14]);
        let a = RgbImage::filled(FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT, [0x13, 0x13, 0x15]);
        let m = pixel_check_full_window(as_view(&g), as_view(&a), &[]);
        assert!(m.passed, "expected pass, got {:?}", m.failure_reasons);
        assert_eq!(m.structural_total_pixels, FULL_WINDOW_PIXELS);
        assert_eq!(m.structural_diff_pixels, 0);
    }

    #[test]
    fn full_window_rejects_partial_crop_dimensions() {
        let g = RgbImage::filled(320, 120, [0x12, 0x13, 0x14]);
        let a = RgbImage::filled(320, 120, [0x12, 0x13, 0x14]);
        let m = pixel_check_full_window(as_view(&g), as_view(&a), &[]);
        assert!(!m.passed, "partial crop must be rejected by full-window pixel_check");
        assert!(m.failure_reasons.iter().any(|r| r.contains("1280x800")));
    }

    #[test]
    fn full_window_structural_rect_mismatch_fails_and_heatmap_marks_red() {
        let g = RgbImage::filled(FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT, [0x12, 0x13, 0x14]);
        let mut a = RgbImage::filled(FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT, [0x12, 0x13, 0x14]);
        // Simulate 40px sidebar width regression (100x200 = 20,000 px > 0.5% of 1,024,000).
        for y in 35..235 {
            for x in 308..408 {
                a.set_pixel(x, y, [0x20, 0x22, 0x25]);
            }
        }
        let m = pixel_check_full_window(as_view(&g), as_view(&a), &[]);
        assert!(!m.passed, "sidebar width drift must fail full-window pixel_check");
        assert_eq!(m.structural_diff_pixels, 20_000);
        let heatmap = render_diff_heatmap(&g, &a, &[]);
        let mismatch_px = heatmap.pixel(350, 100);
        assert!(mismatch_px[0] > 170 && mismatch_px[1] < 60, "expected red heatmap px, got {mismatch_px:?}");
    }

    #[test]
    fn smoke_ui_steps_json_loads_and_validates() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../specs/ui-steps/smoke.steps.json");
        let suite = load_ui_step_suite(&path).expect("smoke.steps.json should be valid");
        assert_eq!(suite.viewport, [1280, 800]);
        assert!(suite.frames.len() >= 4);
    }
}
