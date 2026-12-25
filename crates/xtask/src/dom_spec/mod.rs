//! Live Electron DOM truth loader & SHA-256 crop verifier for Vanilla VS Code `1.151.1` (`MIT`).
//!
//! Strictly deserializes, queries, and verifies `specs/vscode-1.151.1-live-dom.json` and the
//! 48 cropped golden PNGs (`3 modes x 16 regions`) captured by `scripts/capture-vscode-live-truth.mjs`.
//! Never generates, guesses, or hardcodes synthetic DOM geometry or color values.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::checksum::sha256_bytes;

/// Relative path from workspace root to the committed live Electron DOM truth JSON.
pub const DEFAULT_DOM_SPEC_REL_PATH: &str = "specs/vscode-1.151.1-live-dom.json";

/// Required capture engine identifier proving live Playwright Electron provenance.
pub const REQUIRED_CAPTURE_ENGINE: &str = "playwright-electron-live";

/// Required upstream VS Code baseline version.
pub const REQUIRED_VSCODE_VERSION: &str = "1.151.1";

/// Required benchmark modes (`3` modes x `16` regions = `48` golden crops).
pub const REQUIRED_MODES: &[&str] = &[
    "dark_2026_modern",
    "light_2026_modern",
    "dark_modern_classic",
];

/// Required core UI regions captured in every benchmark mode (`ADR-0006` Hard Lock 1).
pub const REQUIRED_REGIONS: &[&str] = &[
    "titlebar_command_center_idle",
    "titlebar_command_center_hover",
    "titlebar_layout_controls",
    "activity_bar_idle_and_hover",
    "floating_context_menu_open_and_hover",
    "quick_input_command_palette",
    "explorer_tree_and_pane_headers",
    "editor_tabs_modern_and_classic",
    "editor_breadcrumbs_bar",
    "editor_find_widget",
    "panel_tab_bar_and_terminal_list",
    "search_and_extensions_sidebar_inputs",
    "status_bar_idle_and_hover",
    "keybindings_editor_rows_and_kbd",
    "notification_toast_card",
    "hover_tooltip_card",
];

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Top-level JSON contract emitted by `scripts/capture-vscode-live-truth.mjs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveDomSpec {
    /// Contract format version (`2`).
    pub schema_version: u32,
    /// Must equal `"playwright-electron-live"`.
    pub capture_engine: String,
    /// Actual `app.getVersion()` reported by the launched VS Code binary.
    pub vscode_version: String,
    /// Actual `process.versions.electron`.
    pub electron_version: String,
    /// Actual `process.versions.chrome`.
    pub chrome_version: String,
    /// Actual `process.versions.node`.
    pub node_version: String,
    /// Repo-relative path to the capture script.
    pub script_path: String,
    /// Lowercase hex SHA-256 of the capture script when the spec was produced.
    pub script_sha256: String,
    /// Fixed capture viewport (`1280x800`, `device_pixel_ratio == 1`).
    pub viewport: ViewportSpec,
    /// Ordered list of all 16 region identifiers.
    pub region_ids: Vec<String>,
    /// Measured live DOM truth keyed by mode identifier.
    pub modes: BTreeMap<String, LiveModeSpec>,
}

/// Captured viewport geometry and DPI scaling factor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewportSpec {
    /// Inner viewport width in CSS pixels.
    pub width: u32,
    /// Inner viewport height in CSS pixels.
    pub height: u32,
    /// Device pixel ratio (must be `1.0` for 1:1 CSS px <-> PNG px).
    pub device_pixel_ratio: f64,
}

/// Live DOM truth for a single theme + Modern UI mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveModeSpec {
    /// Mode key (e.g. `dark_2026_modern`).
    pub id: String,
    /// Exact `workbench.colorTheme` label.
    pub color_theme: String,
    /// Value of `workbench.experimental.modernUI`.
    pub modern_ui: bool,
    /// Actual viewport confirmed in renderer process.
    pub viewport: ViewportSpec,
    /// `.monaco-workbench` class list snapshot.
    pub workbench_classes: String,
    /// Resolved `--vscode-*` CSS custom properties read from renderer.
    pub css_vars: BTreeMap<String, String>,
    /// All 16 captured UI regions.
    pub regions: BTreeMap<String, LiveRegionSpec>,
}

/// Measured region bounding box, sub-node snapshots, and verified golden crop metadata.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveRegionSpec {
    /// Primary DOM rect in CSS pixels.
    pub rect: DomRect,
    /// Sub-node DOM rects, computed styles, and parent-composited sRGB `#RRGGBB` swatches.
    pub nodes: BTreeMap<String, serde_json::Value>,
    /// Repo-relative path to the cropped golden PNG.
    pub crop_path: String,
    /// Integer pixel crop rectangle inside the 1280x800 viewport.
    pub crop_rect: CropRect,
    /// Lowercase hex SHA-256 of the crop PNG bytes.
    pub crop_sha256: String,
    /// Exact byte length of the crop PNG file.
    pub crop_bytes: u64,
}

/// Floating-point bounding box measured by `Element.getBoundingClientRect()`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomRect {
    /// Left edge in CSS pixels.
    pub x: f64,
    /// Top edge in CSS pixels.
    pub y: f64,
    /// Width in CSS pixels.
    pub width: f64,
    /// Height in CSS pixels.
    pub height: f64,
    /// Horizontal midpoint (`x + width / 2`).
    pub center_x: f64,
    /// Vertical midpoint (`y + height / 2`).
    pub center_y: f64,
}

/// Integer pixel crop rectangle inside the 1280x800 viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CropRect {
    /// Crop left edge in pixels.
    pub x: u32,
    /// Crop top edge in pixels.
    pub y: u32,
    /// Crop width in pixels.
    pub width: u32,
    /// Crop height in pixels.
    pub height: u32,
}

/// Options for running `cargo xtask extract-dom-spec`.
#[derive(Clone, Debug)]
pub struct ExtractDomSpecOptions {
    /// Workspace root containing `specs/vscode-1.151.1-live-dom.json` and `specs/golden-crops/`.
    pub workspace_root: PathBuf,
    /// Optional explicit spec JSON path override.
    pub spec_path: Option<PathBuf>,
    /// Must be `true`; Rust never fabricates DOM specs.
    pub verify: bool,
}

/// Outcome returned after verifying the committed live DOM truth spec and golden crops.
#[derive(Clone, Debug)]
pub struct ExtractDomSpecOutcome {
    /// Path to the verified live JSON spec.
    pub spec_path: PathBuf,
    /// Number of verified modes (`3`).
    pub mode_count: usize,
    /// Number of verified region crops (`48`).
    pub crop_count: usize,
    /// Actual Electron version recorded in the spec.
    pub electron_version: String,
    /// Actual VS Code version recorded in the spec.
    pub vscode_version: String,
}

/// Verifies `specs/vscode-1.151.1-live-dom.json` and all 48 golden crop PNG checksums.
pub fn run_extract_dom_spec(opts: &ExtractDomSpecOptions) -> Result<ExtractDomSpecOutcome> {
    if !opts.verify {
        bail!(
            "Rust DOM spec generation was deleted per ADR-0006 Hard Lock 1. \
             To recapture live Electron truth, run `node scripts/capture-vscode-live-truth.mjs`; \
             to verify committed assets, run `cargo xtask extract-dom-spec --verify`."
        );
    }

    let spec_path = opts
        .spec_path
        .clone()
        .unwrap_or_else(|| opts.workspace_root.join(DEFAULT_DOM_SPEC_REL_PATH));
    let spec = load_live_dom_spec(&spec_path)?;
    let crop_count = verify_live_crops(&opts.workspace_root, &spec)?;

    Ok(ExtractDomSpecOutcome {
        spec_path,
        mode_count: spec.modes.len(),
        crop_count,
        electron_version: spec.electron_version,
        vscode_version: spec.vscode_version,
    })
}

/// Loads and validates the structural provenance of `specs/vscode-1.151.1-live-dom.json`.
pub fn load_live_dom_spec(path: &Path) -> Result<LiveDomSpec> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read live DOM spec `{}`", path.display()))?;
    let spec: LiveDomSpec = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse live DOM spec `{}`", path.display()))?;
    validate_spec_metadata(&spec)?;
    Ok(spec)
}

/// Validates live Electron provenance fields, viewport invariants, and required modes/regions.
pub fn validate_spec_metadata(spec: &LiveDomSpec) -> Result<()> {
    if spec.schema_version != 2 {
        bail!("unsupported live DOM spec schema_version {}", spec.schema_version);
    }
    if spec.capture_engine != REQUIRED_CAPTURE_ENGINE {
        bail!(
            "invalid capture_engine `{}`; expected `{REQUIRED_CAPTURE_ENGINE}`",
            spec.capture_engine
        );
    }
    if spec.vscode_version != REQUIRED_VSCODE_VERSION {
        bail!(
            "invalid vscode_version `{}`; expected `{REQUIRED_VSCODE_VERSION}`",
            spec.vscode_version
        );
    }
    if spec.electron_version.trim().is_empty() {
        bail!("live DOM spec has empty electron_version");
    }
    if !is_sha256_hex(&spec.script_sha256) {
        bail!("live DOM spec script_sha256 is not valid 64-char lowercase hex");
    }
    if spec.viewport.width != 1280
        || spec.viewport.height != 800
        || (spec.viewport.device_pixel_ratio - 1.0).abs() > f64::EPSILON
    {
        bail!("live DOM spec viewport must be 1280x800 at device_pixel_ratio 1.0");
    }
    for &mode in REQUIRED_MODES {
        let Some(mode_spec) = spec.modes.get(mode) else {
            bail!("live DOM spec missing required mode `{mode}`");
        };
        if (mode_spec.viewport.device_pixel_ratio - 1.0).abs() > f64::EPSILON {
            bail!("mode `{mode}` device_pixel_ratio must be 1.0");
        }
        for &region in REQUIRED_REGIONS {
            let Some(reg) = mode_spec.regions.get(region) else {
                bail!("mode `{mode}` missing required region `{region}`");
            };
            let expected_rel = format!("specs/golden-crops/{mode}/{region}.png");
            if reg.crop_path != expected_rel {
                bail!(
                    "mode `{mode}` region `{region}` crop_path `{}` != `{expected_rel}`",
                    reg.crop_path
                );
            }
            if !is_sha256_hex(&reg.crop_sha256) {
                bail!("mode `{mode}` region `{region}` has invalid crop_sha256");
            }
            if reg.rect.width <= 0.0 || reg.rect.height <= 0.0 {
                bail!("mode `{mode}` region `{region}` has non-positive rect");
            }
        }
    }
    Ok(())
}

/// Verifies all 48 golden crop PNG files exist, are valid PNGs, and match SHA-256 checksums.
pub fn verify_live_crops(workspace_root: &Path, spec: &LiveDomSpec) -> Result<usize> {
    let mut verified = 0usize;
    for &mode in REQUIRED_MODES {
        let mode_spec = spec
            .modes
            .get(mode)
            .with_context(|| format!("missing mode `{mode}`"))?;
        for &region in REQUIRED_REGIONS {
            let reg = mode_spec
                .regions
                .get(region)
                .with_context(|| format!("missing region `{region}` in mode `{mode}`"))?;
            let abs = workspace_root.join(&reg.crop_path);
            let bytes = fs::read(&abs)
                .with_context(|| format!("failed to read golden crop `{}`", abs.display()))?;
            if bytes.len() as u64 != reg.crop_bytes {
                bail!(
                    "crop byte size mismatch for `{}`: disk={} spec={}",
                    reg.crop_path,
                    bytes.len(),
                    reg.crop_bytes
                );
            }
            if !bytes.starts_with(PNG_MAGIC) {
                bail!("golden crop `{}` is not a valid PNG file", reg.crop_path);
            }
            let digest = sha256_bytes(&bytes);
            if digest != reg.crop_sha256 {
                bail!(
                    "crop SHA-256 mismatch for `{}`: disk={digest} spec={}",
                    reg.crop_path,
                    reg.crop_sha256
                );
            }
            verified += 1;
        }
    }
    Ok(verified)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_matrix_is_3_by_16() {
        assert_eq!(REQUIRED_MODES.len(), 3);
        assert_eq!(REQUIRED_REGIONS.len(), 16);
    }

    #[test]
    fn rejects_non_verify_mode() {
        let err = run_extract_dom_spec(&ExtractDomSpecOptions {
            workspace_root: PathBuf::from("."),
            spec_path: None,
            verify: false,
        })
        .unwrap_err();
        assert!(err.to_string().contains("deleted per ADR-0006"));
    }

    #[test]
    fn validates_sha256_hex_format() {
        let good = "a".repeat(64);
        let upper = "A".repeat(64);
        assert!(is_sha256_hex(&good));
        assert!(!is_sha256_hex(&upper));
        assert!(!is_sha256_hex("deadbeef"));
    }
}
