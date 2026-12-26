//! Authoritative `1.0px` DOM bounding-box geometry & `2/255` surface RGB swatch report
//! (`ADR-0012` Lock 3).
//!
//! Reads the three live-Electron truth manifests directly — zero hand-tuned constants:
//! - `specs/vscode-1.151.1-ref/ref-dom-boxes.json`
//! - `specs/vscode-1.151.1-live-dom.json`
//! - `specs/vscode-1.151.1-ui-pairs.json` (including Suite `08` measured DOM probes)
//!
//! Emits `target/visual-audit/dom-geometry-report.json` with exact `x/y/w/h` tolerance (`<= 1.0px`)
//! and per-channel RGB swatch tolerance (`<= 2/255`) checks across all 3 modes.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::dom_spec::REQUIRED_MODES;

/// Maximum permitted bounding-box delta on `x`, `y`, `width`, or `height` (`ADR-0012` Lock 3).
pub const MAX_DOM_BOX_DELTA_PX: f64 = 1.0;
/// Maximum permitted per-channel surface RGB delta (`ADR-0012` Lock 3).
pub const MAX_SWATCH_CHANNEL_DELTA: u8 = 2;

/// Axis-aligned DOM rect in logical CSS pixels (`1x`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxRect {
    /// Left X coordinate.
    pub x: f64,
    /// Top Y coordinate.
    pub y: f64,
    /// Width in pixels.
    pub width: f64,
    /// Height in pixels.
    pub height: f64,
}

impl BoxRect {
    /// Returns `(dx, dy, dw, dh)` signed deltas (`actual - expected`).
    #[must_use]
    pub fn signed_deltas(self, expected: Self) -> (f64, f64, f64, f64) {
        (
            round2(self.x - expected.x),
            round2(self.y - expected.y),
            round2(self.width - expected.width),
            round2(self.height - expected.height),
        )
    }

    /// Returns the worst absolute delta across `x`, `y`, `width`, and `height`.
    #[must_use]
    pub fn max_abs_delta(self, expected: Self) -> f64 {
        (self.x - expected.x)
            .abs()
            .max((self.y - expected.y).abs())
            .max((self.width - expected.width).abs())
            .max((self.height - expected.height).abs())
    }
}

/// One measured bounding-box geometry contract entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxGeometryEntry {
    /// Mode ID (`dark_2026_modern`, `light_2026_modern`, `dark_modern_classic`).
    pub mode: String,
    /// Logical component contract name (e.g. `scm_commit_input`, `ext_icon_slot_0`).
    pub contract_id: String,
    /// Source JSON file & frame/state key that produced `expected_rect`.
    pub source_ref: String,
    /// Live Electron `1.151.1` measured rect.
    pub expected_rect: BoxRect,
    /// Optional `rscode` measured rect (populated when actual probe JSON is present).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_rect: Option<BoxRect>,
    /// Signed `(dx, dy, dw, dh)` deltas when `actual_rect` is present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_xywh: Option<[f64; 4]>,
    /// Worst absolute delta across `x/y/w/h` in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_abs_delta_px: Option<f64>,
    /// `Some(true)` if within `<= 1.0px`, `Some(false)` if violated, `None` if reference-only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
}

/// One per-channel RGB surface swatch contract entry (`<= 2/255`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwatchDeltaEntry {
    /// Mode ID.
    pub mode: String,
    /// Surface identifier (e.g. `titlebar_bg`, `menu_bg`, `editor_tab_hover_bg`).
    pub surface_id: String,
    /// Source JSON ref where the expected live Electron hex was measured.
    pub source_ref: String,
    /// Authoritative live Electron hex color (`#RRGGBB`).
    pub expected_hex: String,
    /// Optional measured `rscode` hex color (`#RRGGBB`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_hex: Option<String>,
    /// Maximum single-channel RGB delta (`0..=255`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_channel_delta: Option<u8>,
    /// `Some(true)` if `max_channel_delta <= 2`, `Some(false)` if violated, `None` if reference-only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
}

/// Measured tab hover horizontal neighbor shift check (`0.0px` invariant).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabNeighborShiftEntry {
    /// Mode ID.
    pub mode: String,
    /// Inactive tab `rect.x` in idle frame `02_01_connected_tabs_idle`.
    pub idle_x: f64,
    /// Inactive tab `rect.x` in hover frame `02_02_inactive_tab_hover_close_x`.
    pub hover_x: f64,
    /// Measured live Electron shift (`hover_x - idle_x`).
    pub vscode_shift_px: f64,
}

/// Complete `dom-geometry-report.json` payload written by `cargo xtask visual-audit`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomGeometryReport {
    /// Schema revision (`1`).
    pub schema_version: u32,
    /// Hard bounding-box tolerance (`1.0px`).
    pub tolerance_px: f64,
    /// Hard per-channel RGB swatch tolerance (`2/255`).
    pub tolerance_channel: u8,
    /// Source manifests read to assemble this report.
    pub sources: Vec<String>,
    /// Total bounding-box contract entries extracted.
    pub total_box_entries: usize,
    /// Count of evaluated box entries passing `<= 1.0px`.
    pub evaluated_boxes_passed: usize,
    /// Count of evaluated box entries failing `> 1.0px`.
    pub evaluated_boxes_failed: usize,
    /// Total surface swatch entries extracted.
    pub total_swatch_entries: usize,
    /// Count of evaluated swatch entries passing `<= 2/255`.
    pub evaluated_swatches_passed: usize,
    /// Count of evaluated swatch entries failing `> 2/255`.
    pub evaluated_swatches_failed: usize,
    /// Live Electron tab-hover neighbor shift checks (`0.0px`).
    pub tab_neighbor_shifts: Vec<TabNeighborShiftEntry>,
    /// Bounding-box contract table.
    pub box_deltas: Vec<BoxGeometryEntry>,
    /// Surface RGB swatch contract table.
    pub swatch_deltas: Vec<SwatchDeltaEntry>,
}

/// Builds a [`DomGeometryReport`] from the three authoritative live-Electron JSON specs and
/// optional measured `rscode` crop background hexes (`(mode, frame_id) -> "#RRGGBB"`).
pub fn build_dom_geometry_report(
    workspace_root: &Path,
    actual_crop_bgs: &[(String, String, String)],
    actual_rects: &[(String, String, BoxRect)],
) -> Result<DomGeometryReport> {
    let ref_boxes_rel = "specs/vscode-1.151.1-ref/ref-dom-boxes.json";
    let live_dom_rel = "specs/vscode-1.151.1-live-dom.json";
    let ui_pairs_rel = "specs/vscode-1.151.1-ui-pairs.json";

    let ref_boxes: Value = read_json(&workspace_root.join(ref_boxes_rel))?;
    let live_dom: Value = read_json(&workspace_root.join(live_dom_rel))?;
    let ui_pairs: Value = read_json(&workspace_root.join(ui_pairs_rel))?;

    let mut box_deltas = Vec::new();
    let mut swatch_deltas = Vec::new();
    let mut tab_neighbor_shifts = Vec::new();

    // 1. Six-zone shell geometry from ref-dom-boxes.json (`dark_2026_modern` initial state).
    let ref_mode = ref_boxes["mode"].as_str().unwrap_or("dark_2026_modern");
    for node_key in [
        "titlebar",
        "command_center",
        "activitybar",
        "sidebar",
        "editor",
        "statusbar",
    ] {
        if let Some(rect) = parse_rect(&ref_boxes["states"]["initial"]["nodes"][node_key]["rect"]) {
            push_box_entry(
                &mut box_deltas,
                ref_mode,
                &format!("shell.{node_key}"),
                &format!("{ref_boxes_rel}#states.initial.nodes.{node_key}"),
                rect,
                actual_rects,
            );
        }
    }
    if let Some(rect) = parse_rect(&ref_boxes["states"]["panel_open"]["nodes"]["panel"]["rect"]) {
        push_box_entry(
            &mut box_deltas,
            ref_mode,
            "shell.panel",
            &format!("{ref_boxes_rel}#states.panel_open.nodes.panel"),
            rect,
            actual_rects,
        );
    }

    // 2. Per-mode DOM probe boxes & surface swatches from live-dom.json and ui-pairs.json.
    for mode in REQUIRED_MODES {
        let mode_frames = &ui_pairs["modes"][mode]["frames"];

        // 2a. Tab hover pill geometry & 0.0px neighbor shift.
        if let (Some(idle_tab), Some(hover_tab)) = (
            parse_rect(&mode_frames["02_01_connected_tabs_idle"]["dom_probes"]["inactive_tab"]["rect"]),
            parse_rect(&mode_frames["02_02_inactive_tab_hover_close_x"]["dom_probes"]["inactive_tab"]["rect"]),
        ) {
            tab_neighbor_shifts.push(TabNeighborShiftEntry {
                mode: (*mode).to_owned(),
                idle_x: idle_tab.x,
                hover_x: hover_tab.x,
                vscode_shift_px: round2(hover_tab.x - idle_tab.x),
            });
            push_box_entry(
                &mut box_deltas,
                mode,
                "editor_tab.inactive_hover",
                &format!("{ui_pairs_rel}#02_02_inactive_tab_hover_close_x.inactive_tab"),
                hover_tab,
                actual_rects,
            );
        }

        // 2b. Panel tab hover pill (`07_01` & `08_06`).
        if let Some(rect) = parse_rect(&mode_frames["07_01_panel_tab_hover_and_switch"]["dom_probes"]["output_tab"]["rect"]) {
            push_box_entry(
                &mut box_deltas,
                mode,
                "panel_tab.inactive_hover",
                &format!("{ui_pairs_rel}#07_01_panel_tab_hover_and_switch.output_tab"),
                rect,
                actual_rects,
            );
        }

        // 2c. Suite 08 blindspot contracts (Search, SCM, Extensions, Debug, Tabs, Panel).
        let probe_specs: [(&str, &str, &str); 11] = [
            ("search.widget", "08_01_search_widget_replace_expanded", "search_widget"),
            ("search.toggle_replace", "08_01_search_widget_replace_expanded", "toggle_replace"),
            ("search.input", "08_01_search_widget_replace_expanded", "search_input"),
            ("search.replace_input", "08_01_search_widget_replace_expanded", "replace_input"),
            ("search.replace_all_btn", "08_01_search_widget_replace_expanded", "replace_all_btn"),
            ("scm.commit_input", "08_02_scm_commit_autogrow_and_split_button", "scm_editor"),
            ("scm.commit_split_button", "08_02_scm_commit_autogrow_and_split_button", "commit_button_dropdown"),
            ("scm.commit_chevron_button", "08_02_scm_commit_autogrow_and_split_button", "commit_dropdown_chevron"),
            ("extensions.icon_slot_0", "08_03_extensions_list_item_real_icon", "icon_0"),
            ("extensions.icon_container_0", "08_03_extensions_list_item_real_icon", "icon_container_0"),
            ("floating_menu.container", "02_03_tab_right_click_menu", "menu"),
        ];
        for (contract_id, frame_id, probe_name) in probe_specs {
            if let Some(rect) = parse_rect(&mode_frames[frame_id]["dom_probes"][probe_name]["rect"]) {
                push_box_entry(
                    &mut box_deltas,
                    mode,
                    contract_id,
                    &format!("{ui_pairs_rel}#{frame_id}.{probe_name}"),
                    rect,
                    actual_rects,
                );
            }
        }

        // 2d. Surface RGB swatches from live-dom.json & ui-pairs.json.
        struct SwatchSpec<'a> {
            surface_id: &'a str,
            key: &'a str,
            actual_bg_key: &'a str,
            live_node: Option<&'a str>,
            pair_probe: Option<&'a str>,
        }
        let swatch_specs: [SwatchSpec<'_>; 6] = [
            SwatchSpec { surface_id: "titlebar_bg", key: "titlebar_command_center_idle", actual_bg_key: "titlebar_bg", live_node: Some("titlebar"), pair_probe: None },
            SwatchSpec { surface_id: "editor_tab_hover_bg", key: "02_02_inactive_tab_hover_close_x", actual_bg_key: "02_02_inactive_tab_hover_close_x", live_node: None, pair_probe: Some("inactive_tab") },
            SwatchSpec { surface_id: "panel_tab_hover_bg", key: "07_01_panel_tab_hover_and_switch", actual_bg_key: "07_01_panel_tab_hover_and_switch", live_node: None, pair_probe: Some("output_tab") },
            SwatchSpec { surface_id: "floating_menu_bg", key: "03_01_ctx_titlebar_blank", actual_bg_key: "03_01_ctx_titlebar_blank", live_node: None, pair_probe: Some("menu") },
            SwatchSpec { surface_id: "search_sidebar_bg", key: "08_01_search_widget_replace_expanded", actual_bg_key: "08_01_search_widget_replace_expanded", live_node: None, pair_probe: Some("search_widget") },
            SwatchSpec { surface_id: "scm_sidebar_bg", key: "08_02_scm_commit_autogrow_and_split_button", actual_bg_key: "08_02_scm_commit_autogrow_and_split_button", live_node: None, pair_probe: Some("sidebar_title") },
        ];
        for SwatchSpec { surface_id, key, actual_bg_key, live_node, pair_probe } in swatch_specs {
            let (hex_opt, src_ref) = if let Some(node_name) = live_node {
                let hex = live_dom["modes"][mode]["regions"][key]["nodes"][node_name]["swatches"]["background_hex"]
                    .as_str()
                    .map(str::to_owned);
                (hex, format!("{live_dom_rel}#modes.{mode}.regions.{key}.nodes.{node_name}"))
            } else {
                let pname = pair_probe.unwrap_or("menu");
                let hex = mode_frames[key]["dom_probes"][pname]["swatches"]["background_hex"]
                    .as_str()
                    .map(str::to_owned);
                (hex, format!("{ui_pairs_rel}#modes.{mode}.frames.{key}.dom_probes.{pname}"))
            };
            if let Some(expected_hex) = hex_opt {
                let actual_hex = actual_crop_bgs
                    .iter()
                    .find(|(m, f, _)| m == mode && (f == actual_bg_key || f == key || f == surface_id))
                    .map(|(_, _, h)| h.clone());
                let (max_delta, passed) = match (&actual_hex, parse_hex_rgb(&expected_hex)) {
                    (Some(ah), Some(exp_rgb)) => match parse_hex_rgb(ah) {
                        Some(act_rgb) => {
                            let d = exp_rgb[0]
                                .abs_diff(act_rgb[0])
                                .max(exp_rgb[1].abs_diff(act_rgb[1]))
                                .max(exp_rgb[2].abs_diff(act_rgb[2]));
                            (Some(d), Some(d <= MAX_SWATCH_CHANNEL_DELTA))
                        }
                        None => (None, None),
                    },
                    _ => (None, None),
                };
                swatch_deltas.push(SwatchDeltaEntry {
                    mode: (*mode).to_owned(),
                    surface_id: surface_id.to_owned(),
                    source_ref: src_ref,
                    expected_hex,
                    actual_hex,
                    max_channel_delta: max_delta,
                    passed,
                });
            }
        }
    }

    let evaluated_boxes_passed = box_deltas.iter().filter(|e| e.passed == Some(true)).count();
    let evaluated_boxes_failed = box_deltas.iter().filter(|e| e.passed == Some(false)).count();
    let evaluated_swatches_passed = swatch_deltas.iter().filter(|e| e.passed == Some(true)).count();
    let evaluated_swatches_failed = swatch_deltas.iter().filter(|e| e.passed == Some(false)).count();

    Ok(DomGeometryReport {
        schema_version: 1,
        tolerance_px: MAX_DOM_BOX_DELTA_PX,
        tolerance_channel: MAX_SWATCH_CHANNEL_DELTA,
        sources: vec![
            ref_boxes_rel.to_owned(),
            live_dom_rel.to_owned(),
            ui_pairs_rel.to_owned(),
        ],
        total_box_entries: box_deltas.len(),
        evaluated_boxes_passed,
        evaluated_boxes_failed,
        total_swatch_entries: swatch_deltas.len(),
        evaluated_swatches_passed,
        evaluated_swatches_failed,
        tab_neighbor_shifts,
        box_deltas,
        swatch_deltas,
    })
}

/// Loads exported `rscode` bounding-box probes (`dom-actual-rects.json`).
#[must_use]
pub fn load_actual_rects_json(path: &Path) -> Vec<(String, String, BoxRect)> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|v| {
            Some((
                v.get("mode")?.as_str()?.to_owned(),
                v.get("contract_id")?.as_str()?.to_owned(),
                parse_rect(v.get("rect")?)?,
            ))
        })
        .collect()
}

/// Loads exported `rscode` surface swatch probes (`dom-actual-swatches.json`).
#[must_use]
pub fn load_actual_swatches_json(path: &Path) -> Vec<(String, String, String)> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|v| {
            Some((
                v.get("mode")?.as_str()?.to_owned(),
                v.get("surface_id")?.as_str()?.to_owned(),
                v.get("hex")?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// Writes `dom-geometry-report.json` under `out_dir` and returns its path.
pub fn write_dom_geometry_report(out_dir: &Path, report: &DomGeometryReport) -> Result<std::path::PathBuf> {
    fs::create_dir_all(out_dir)
        .with_context(|| format!("failed creating `{}`", out_dir.display()))?;
    let path = out_dir.join("dom-geometry-report.json");
    let json = serde_json::to_string_pretty(report)?;
    fs::write(&path, json).with_context(|| format!("failed writing `{}`", path.display()))?;
    Ok(path)
}

fn push_box_entry(
    out: &mut Vec<BoxGeometryEntry>,
    mode: &str,
    contract_id: &str,
    source_ref: &str,
    expected_rect: BoxRect,
    actual_rects: &[(String, String, BoxRect)],
) {
    let actual_rect = actual_rects
        .iter()
        .find(|(m, id, _)| m == mode && id == contract_id)
        .map(|(_, _, r)| *r);
    let (delta_xywh, max_abs_delta_px, passed) = match actual_rect {
        Some(act) => {
            let (dx, dy, dw, dh) = act.signed_deltas(expected_rect);
            let worst = round2(act.max_abs_delta(expected_rect));
            (Some([dx, dy, dw, dh]), Some(worst), Some(worst <= MAX_DOM_BOX_DELTA_PX))
        }
        None => (None, None, None),
    };
    out.push(BoxGeometryEntry {
        mode: mode.to_owned(),
        contract_id: contract_id.to_owned(),
        source_ref: source_ref.to_owned(),
        expected_rect,
        actual_rect,
        delta_xywh,
        max_abs_delta_px,
        passed,
    });
}

fn read_json(path: &Path) -> Result<Value> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed reading `{}`", path.display()))?;
    serde_json::from_str(&raw).with_context(|| format!("failed parsing JSON `{}`", path.display()))
}

fn parse_rect(v: &Value) -> Option<BoxRect> {
    Some(BoxRect {
        x: v.get("x")?.as_f64()?,
        y: v.get("y")?.as_f64()?,
        width: v.get("width")?.as_f64()?,
        height: v.get("height")?.as_f64()?,
    })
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

#[inline]
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_rect_tolerance_enforces_1px_ceiling() {
        let exp = BoxRect { x: 48.0, y: 35.0, width: 300.0, height: 26.0 };
        let ok = BoxRect { x: 48.5, y: 34.5, width: 301.0, height: 25.0 };
        let bad = BoxRect { x: 48.0, y: 35.0, width: 300.0, height: 28.0 };
        assert!(ok.max_abs_delta(exp) <= MAX_DOM_BOX_DELTA_PX);
        assert!(bad.max_abs_delta(exp) > MAX_DOM_BOX_DELTA_PX);
    }
}
