//! Machine-readable DOM geometry & CSS token truth extractor for Vanilla VS Code `1.151.1` (`MIT`).
//!
//! Reads `/Applications/Visual Studio Code.app/Contents/Resources/app/out/vs/workbench/workbench.desktop.main.css`
//! purely from disk (never launching GUI processes) and validates or emits
//! `specs/vscode-1.151.1-dom-metrics.json` with deterministic key ordering.
//! When the local VS Code stylesheet is absent (e.g. Linux/Windows CI), `--verify`
//! deterministically validates the committed JSON spec offline.

mod components;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub use components::build_canonical_spec;

/// Relative path from workspace root to the committed DOM metrics contract.
pub const DEFAULT_DOM_SPEC_REL_PATH: &str = "specs/vscode-1.151.1-dom-metrics.json";

/// Default static CSS path for a local macOS Vanilla VS Code `1.151.1` installation.
pub const DEFAULT_VSCODE_CSS_PATH: &str =
    "/Applications/Visual Studio Code.app/Contents/Resources/app/out/vs/workbench/workbench.desktop.main.css";

/// Canonical list of required component keys enforced by `--verify` and CI geometry gates.
pub const REQUIRED_COMPONENTS: &[&str] = &[
    "title_bar",
    "command_center",
    "layout_controls",
    "menu_bar_classic",
    "menu_bar_compact",
    "floating_menu",
    "floating_menu_row",
    "floating_menu_check_gutter",
    "floating_menu_separator",
    "activity_bar",
    "activity_bar_item",
    "explorer_tree_row",
    "pane_header",
    "editor_group_header",
    "editor_tab_connected",
    "editor_tab_pill",
    "editor_tab_classic",
    "breadcrumbs",
    "panel_header",
    "panel_composite_tab",
    "status_bar",
    "status_bar_item",
    "quick_input",
    "input_box",
    "sash",
    "drop_overlay",
    "notification_toast",
    "notifications_center",
    "settings_control",
    "scrollbar",
    "pane_stack_header",
    "checkbox",
    "select_box",
];

/// Top-level JSON contract committed to `specs/vscode-1.151.1-dom-metrics.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DomMetricsSpec {
    /// Contract format version.
    pub schema_version: u32,
    /// Upstream clean-room baseline identifier.
    pub source_baseline: String,
    /// Basename of the parsed stylesheet (no machine-local path).
    pub extracted_from: String,
    /// Global design tokens extracted/verified from upstream CSS.
    pub tokens: GlobalTokens,
    /// Deterministic CSS probe results confirming selector presence in `1.151.1`.
    pub css_probes: Vec<CssProbe>,
    /// Per-component geometry and `--vscode-*` color token mappings (33 components).
    pub components: BTreeMap<String, ComponentMetrics>,
}

/// Global corner radius and stroke tokens shared across `vsc_ui` primitives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlobalTokens {
    /// `--vscode-cornerRadius-small` (`4px`).
    pub corner_radius_small_px: f32,
    /// `--vscode-cornerRadius-medium` (`6px`).
    pub corner_radius_medium_px: f32,
    /// `--vscode-cornerRadius-large` (`8px`).
    pub corner_radius_large_px: f32,
    /// `--vscode-strokeThickness` (`1px`).
    pub stroke_thickness_px: f32,
    /// `--vscode-sash-size` (`4px`).
    pub sash_size_px: f32,
    /// `--pane-header-size` (`22px`).
    pub pane_header_size_px: f32,
    /// `--modern-ui-floating-card-margin` (`4px`).
    pub floating_card_spacing_px: f32,
}

/// Static CSS selector/declaration probe verified against `workbench.desktop.main.css`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CssProbe {
    /// Logical component or token name.
    pub name: String,
    /// Literal CSS fragment matched inside `workbench.desktop.main.css`.
    pub needle: String,
    /// Whether the probe matched when extracted from the local stylesheet.
    pub matched: bool,
}

/// Per-component metrics across all 3 chrome modes plus semantic color token keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentMetrics {
    /// Representative upstream CSS selector.
    pub selector: String,
    /// Mode-specific geometry (`modern_default`, `modern_compact`, `classic`).
    pub modes: ModeMetricsMap,
    /// Semantic role -> `--vscode-*` CSS custom property name.
    pub color_tokens: BTreeMap<String, String>,
}

/// Geometry metrics indexed by workbench chrome mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeMetricsMap {
    /// `workbench.experimental.modernUI = true`, `window.density.layout = "default"`.
    pub modern_default: ModeMetrics,
    /// `workbench.experimental.modernUI = true`, `window.density.layout = "compact"`.
    pub modern_compact: ModeMetrics,
    /// `workbench.experimental.modernUI = false`.
    pub classic: ModeMetrics,
}

/// Box-model geometry metrics in logical CSS pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeMetrics {
    /// Fixed or expected rendered height (when defined).
    pub height_px: Option<f32>,
    /// Fixed or expected rendered width (when defined).
    pub width_px: Option<f32>,
    /// Minimum width constraint (when defined).
    pub min_width_px: Option<f32>,
    /// Maximum width constraint (when defined).
    pub max_width_px: Option<f32>,
    /// Horizontal padding per side.
    pub padding_x_px: f32,
    /// Vertical padding per side.
    pub padding_y_px: f32,
    /// Flex/grid spacing between children or adjacent cards.
    pub gap_px: f32,
    /// Corner radius in logical pixels.
    pub corner_radius_px: f32,
    /// Stroke/border thickness in logical pixels.
    pub border_px: f32,
    /// Font size in logical pixels (when text-bearing).
    pub font_size_px: Option<f32>,
}

/// Options for running `cargo xtask extract-dom-spec`.
#[derive(Clone, Debug)]
pub struct ExtractDomSpecOptions {
    /// Workspace root containing `specs/vscode-1.151.1-dom-metrics.json`.
    pub workspace_root: PathBuf,
    /// Optional explicit CSS stylesheet path override.
    pub css_path: Option<PathBuf>,
    /// Optional explicit output JSON path override.
    pub out_path: Option<PathBuf>,
    /// When `true`, verify the committed JSON spec instead of overwriting it.
    pub verify: bool,
}

/// Outcome returned after extracting or verifying the DOM metrics contract.
#[derive(Clone, Debug)]
pub struct ExtractDomSpecOutcome {
    /// Path to the spec JSON file that was written or verified.
    pub spec_path: PathBuf,
    /// Number of component entries in the spec.
    pub component_count: usize,
    /// Whether the local VS Code CSS file was present and verified.
    pub css_verified: bool,
    /// Number of CSS probes that matched (0 when offline).
    pub probes_matched: usize,
}

/// Runs `extract-dom-spec` (or `--verify` deterministic offline mode).
pub fn run_extract_dom_spec(opts: &ExtractDomSpecOptions) -> Result<ExtractDomSpecOutcome> {
    let spec_path = opts
        .out_path
        .clone()
        .unwrap_or_else(|| opts.workspace_root.join(DEFAULT_DOM_SPEC_REL_PATH));
    let css_path = opts
        .css_path
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_VSCODE_CSS_PATH));

    let canonical = build_canonical_spec();
    let css_text = if css_path.is_file() {
        Some(
            fs::read_to_string(&css_path)
                .with_context(|| format!("failed to read VS Code CSS `{}`", css_path.display()))?,
        )
    } else {
        None
    };

    let (css_verified, probes_matched) = if let Some(css) = css_text.as_deref() {
        let matched = css_probes_matched(css, &canonical.css_probes);
        verify_css_extracts(css)?;
        (true, matched)
    } else {
        (false, 0)
    };

    if opts.verify {
        let raw = fs::read_to_string(&spec_path)
            .with_context(|| format!("failed to read committed spec `{}`", spec_path.display()))?;
        let parsed: DomMetricsSpec = serde_json::from_str(&raw)
            .with_context(|| format!("invalid JSON in `{}`", spec_path.display()))?;
        validate_spec_completeness(&parsed)?;
        if parsed != canonical {
            bail!(
                "committed DOM spec `{}` drifted from canonical VS Code 1.151.1 spec; re-run `cargo xtask extract-dom-spec`",
                spec_path.display()
            );
        }
        return Ok(ExtractDomSpecOutcome {
            spec_path,
            component_count: parsed.components.len(),
            css_verified,
            probes_matched,
        });
    }

    let mut out_spec = canonical;
    if let Some(css) = css_text.as_deref() {
        for probe in &mut out_spec.css_probes {
            probe.matched = css.contains(&probe.needle);
        }
    }
    validate_spec_completeness(&out_spec)?;
    if let Some(parent) = spec_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create `{}`", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(&out_spec)? + "\n";
    fs::write(&spec_path, json)
        .with_context(|| format!("failed to write `{}`", spec_path.display()))?;

    Ok(ExtractDomSpecOutcome {
        spec_path,
        component_count: out_spec.components.len(),
        css_verified,
        probes_matched,
    })
}

/// Loads and validates `specs/vscode-1.151.1-dom-metrics.json` from `path`.
pub fn load_dom_spec(path: &Path) -> Result<DomMetricsSpec> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read DOM spec `{}`", path.display()))?;
    let spec: DomMetricsSpec = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse DOM spec `{}`", path.display()))?;
    validate_spec_completeness(&spec)?;
    Ok(spec)
}

/// Validates that all 30+ required component entries exist and have valid metrics.
pub fn validate_spec_completeness(spec: &DomMetricsSpec) -> Result<()> {
    if spec.schema_version != 1 {
        bail!("unsupported DOM spec schema_version {}", spec.schema_version);
    }
    if spec.components.len() < 30 {
        bail!(
            "DOM spec must define at least 30 components, got {}",
            spec.components.len()
        );
    }
    for &key in REQUIRED_COMPONENTS {
        if !spec.components.contains_key(key) {
            bail!("DOM spec missing required component `{key}`");
        }
    }
    for (name, comp) in &spec.components {
        if comp.color_tokens.is_empty() {
            bail!("DOM spec component `{name}` has empty color_tokens");
        }
        for (role, tok) in &comp.color_tokens {
            if !tok.starts_with("--vscode-") {
                bail!("DOM spec component `{name}` role `{role}` must use `--vscode-*` token, got `{tok}`");
            }
        }
    }
    let gutter = &spec.components["floating_menu_check_gutter"];
    if gutter.modes.modern_default.width_px != Some(20.0) {
        bail!("floating_menu_check_gutter width_px must be 20.0");
    }
    Ok(())
}

fn css_probes_matched(css: &str, probes: &[CssProbe]) -> usize {
    probes.iter().filter(|p| css.contains(&p.needle)).count()
}

fn verify_css_extracts(css: &str) -> Result<()> {
    if let Some(sash) = extract_px_value(css, "--vscode-sash-size:")
        && (sash - 4.0).abs() > 0.5
    {
        bail!("unexpected --vscode-sash-size in VS Code CSS: {sash}px");
    }
    if let Some(pane) = extract_px_value(css, "--pane-header-size:")
        && (pane - 22.0).abs() > 0.5
    {
        bail!("unexpected --pane-header-size in VS Code CSS: {pane}px");
    }
    Ok(())
}

fn extract_px_value(css: &str, key: &str) -> Option<f32> {
    let start = css.find(key)? + key.len();
    let rest = css[start..].trim_start();
    let px_pos = rest.find("px")?;
    if px_pos > 12 {
        return None;
    }
    rest[..px_pos].trim().parse::<f32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_spec_has_33_components_and_valid_tokens() {
        let spec = build_canonical_spec();
        assert_eq!(spec.components.len(), 33);
        validate_spec_completeness(&spec).unwrap();
        assert_eq!(spec.tokens.corner_radius_small_px, 4.0);
        assert_eq!(spec.tokens.corner_radius_medium_px, 6.0);
        assert_eq!(
            spec.components["floating_menu_check_gutter"].modes.modern_default.width_px,
            Some(20.0)
        );
    }

    #[test]
    fn extract_px_value_parses_css_custom_properties() {
        assert_eq!(extract_px_value(":root{--vscode-sash-size: 4px;}", "--vscode-sash-size:"), Some(4.0));
        assert_eq!(extract_px_value("--pane-header-size: 22px;", "--pane-header-size:"), Some(22.0));
        assert_eq!(extract_px_value("no match", "--pane-header-size:"), None);
    }
}
