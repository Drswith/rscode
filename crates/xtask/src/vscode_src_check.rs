//! Local read-only `$VSCODE_SRC` (`Code - OSS 1.151.1`, `MIT`) verification,
//! 13-subsystem CSS/token reconciliation against `ref-dom-boxes.json`, and
//! coverage-ledger path auditing (`ADR-0011` Decision 0 / `DRS-355`).
//!
//! Zero external crates beyond `xtask`'s existing dependencies (`anyhow`, `serde`, `serde_json`).

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;

use crate::ledger_check::{DEFAULT_LEDGER_REL_PATH, parse_ledger_toml};

/// Required upstream `Code - OSS` version tag.
pub const REQUIRED_VSCODE_VERSION: &str = "1.151.1";
/// Default relative path to the live-Electron reference DOM box dump.
pub const DEFAULT_REF_DOM_REL_PATH: &str = "specs/vscode-1.151.1-ref/ref-dom-boxes.json";
/// Default relative output path for the reconciliation report JSON.
pub const DEFAULT_OUT_REL_PATH: &str = "target/vscode-src-check/reconciliation.json";

const BOX_PROPS: &[&str] = &[
    "height",
    "min-height",
    "max-height",
    "width",
    "min-width",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "border",
    "border-width",
    "border-radius",
    "gap",
    "line-height",
    "font-size",
];

struct SubsystemSpec {
    id: &'static str,
    label: &'static str,
    anchors: &'static [&'static str],
    css_sources: &'static [&'static str],
    token_prefixes: &'static [&'static str],
    dom_refs: &'static [(&'static str, &'static str)],
    adr_relocation_note: Option<&'static str>,
}

const SUBSYSTEMS: &[SubsystemSpec] = &[
    SubsystemSpec {
        id: "floating_menu",
        label: "Floating menus, submenus, separators, keycaps",
        anchors: &[
            "src/vs/base/browser/ui/menu/menu.ts",
            "src/vs/base/browser/ui/menu/menubar.ts",
            "src/vs/base/browser/ui/menu/menubar.css",
            "src/vs/base/browser/ui/keybindingLabel/keybindingLabel.css",
            "src/vs/base/browser/ui/keybindingLabel/keybindingLabel.ts",
            "src/vs/base/test/browser/ui/menu/menu.test.ts",
        ],
        css_sources: &[
            "src/vs/base/browser/ui/menu/menu.ts",
            "src/vs/base/browser/ui/menu/menubar.css",
            "src/vs/base/browser/ui/keybindingLabel/keybindingLabel.css",
        ],
        token_prefixes: &["menu.", "menubar.", "keybindingLabel."],
        dom_refs: &[("command_palette", "keybinding_key")],
        adr_relocation_note: Some(
            "In 1.151.1, menu.css is emitted inline inside src/vs/base/browser/ui/menu/menu.ts",
        ),
    },
    SubsystemSpec {
        id: "hover_tooltip",
        label: "Hover tooltips, border, inline shortcuts",
        anchors: &[
            "src/vs/base/browser/ui/hover/hoverWidget.css",
            "src/vs/base/browser/ui/hover/hoverWidget.ts",
            "src/vs/platform/hover/browser/hover.css",
            "src/vs/editor/contrib/hover/browser/hover.css",
        ],
        css_sources: &[
            "src/vs/base/browser/ui/hover/hoverWidget.css",
            "src/vs/platform/hover/browser/hover.css",
        ],
        token_prefixes: &["editorHoverWidget.", "widget."],
        dom_refs: &[("hover_tooltip", "hover"), ("hover_tooltip", "hover_content")],
        adr_relocation_note: Some(
            "In 1.151.1, hover service CSS lives under platform/hover/browser/ and editor/contrib/hover/browser/",
        ),
    },
    SubsystemSpec {
        id: "scrollbars",
        label: "Flush-edge overlay scrollbars and fade state machine",
        anchors: &[
            "src/vs/base/browser/ui/scrollbar/media/scrollbars.css",
            "src/vs/base/browser/ui/scrollbar/scrollableElement.ts",
            "src/vs/base/test/browser/ui/scrollbar/scrollableElement.test.ts",
        ],
        css_sources: &["src/vs/base/browser/ui/scrollbar/media/scrollbars.css"],
        token_prefixes: &["scrollbar", "scrollbarSlider."],
        dom_refs: &[("initial", "scrollbar_vertical")],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "titlebar_command_center",
        label: "Title bar, Command Center, layout controls",
        anchors: &[
            "src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css",
            "src/vs/workbench/browser/parts/titlebar/titlebarPart.ts",
            "src/vs/workbench/browser/parts/titlebar/commandCenterControl.ts",
            "src/vs/workbench/contrib/modernUI/browser/media/titlebar.css",
            "src/vs/workbench/contrib/modernUI/browser/media/commandCenter.css",
        ],
        css_sources: &[
            "src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css",
            "src/vs/workbench/contrib/modernUI/browser/media/titlebar.css",
            "src/vs/workbench/contrib/modernUI/browser/media/commandCenter.css",
        ],
        token_prefixes: &["titleBar.", "commandCenter.", "modernUI."],
        dom_refs: &[
            ("initial", "titlebar"),
            ("initial", "titlebar_center"),
            ("initial", "command_center"),
            ("initial", "command_center_quick_pick"),
        ],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "modern_shell_activity_tabs",
        label: "Modern shell cards, Activity Bar, connected editor tabs",
        anchors: &[
            "src/vs/workbench/browser/media/style.css",
            "src/vs/workbench/browser/parts/activitybar/media/activitybarpart.css",
            "src/vs/workbench/browser/parts/editor/media/editortabscontrol.css",
            "src/vs/workbench/contrib/modernUI/browser/media/tabs.css",
            "src/vs/workbench/contrib/modernUI/browser/media/connectedEditorTabs.css",
            "src/vs/workbench/contrib/modernUI/browser/media/activityBar.css",
        ],
        css_sources: &[
            "src/vs/workbench/browser/media/style.css",
            "src/vs/workbench/browser/parts/activitybar/media/activitybarpart.css",
            "src/vs/workbench/browser/parts/editor/media/editortabscontrol.css",
            "src/vs/workbench/contrib/modernUI/browser/media/tabs.css",
            "src/vs/workbench/contrib/modernUI/browser/media/connectedEditorTabs.css",
        ],
        token_prefixes: &[
            "activityBar.",
            "modernActivityBar.",
            "tab.",
            "modernTab.",
            "modernEditorTab.",
            "statusBar.",
        ],
        dom_refs: &[
            ("initial", "activitybar"),
            ("initial", "activitybar_active_item"),
            ("initial", "editor"),
            ("initial", "tabs_container"),
            ("initial", "active_tab"),
            ("initial", "statusbar"),
        ],
        adr_relocation_note: Some(
            "In 1.151.1, tabsTitleControl.css is split into editortabscontrol.css and modernUI/browser/media/tabs.css",
        ),
    },
    SubsystemSpec {
        id: "breadcrumbs_picker",
        label: "Breadcrumbs bar and file/symbol dropdown tree picker",
        anchors: &[
            "src/vs/workbench/browser/parts/editor/media/breadcrumbscontrol.css",
            "src/vs/workbench/browser/parts/editor/breadcrumbsPicker.ts",
            "src/vs/base/test/browser/ui/breadcrumbs/breadcrumbsWidget.test.ts",
        ],
        css_sources: &["src/vs/workbench/browser/parts/editor/media/breadcrumbscontrol.css"],
        token_prefixes: &["breadcrumb.", "breadcrumbPicker."],
        dom_refs: &[
            ("initial", "breadcrumbs"),
            ("breadcrumb_picker", "picker"),
            ("breadcrumb_picker", "picker_row"),
        ],
        adr_relocation_note: Some(
            "Exact filename case in 1.151.1 is lowercase breadcrumbscontrol.css",
        ),
    },
    SubsystemSpec {
        id: "quick_input",
        label: "QuickInput command palette, highlights, split keycaps",
        anchors: &[
            "src/vs/platform/quickinput/browser/media/quickInput.css",
            "src/vs/platform/quickinput/browser/quickInputList.ts",
            "src/vs/platform/quickinput/test/browser/quickinput.test.ts",
        ],
        css_sources: &["src/vs/platform/quickinput/browser/media/quickInput.css"],
        token_prefixes: &["quickInput.", "quickInputList.", "pickerGroup."],
        dom_refs: &[
            ("command_palette", "widget"),
            ("command_palette", "input"),
            ("command_palette", "first_row"),
            ("command_palette", "keybinding_key"),
        ],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "explorer_paneview",
        label: "Explorer accordion stack (Folders, Outline, Timeline)",
        anchors: &[
            "src/vs/workbench/contrib/files/browser/media/explorerviewlet.css",
            "src/vs/base/browser/ui/splitview/paneview.css",
            "src/vs/workbench/contrib/modernUI/browser/media/paneHeaders.css",
            "src/vs/workbench/contrib/files/test/browser/explorerView.test.ts",
        ],
        css_sources: &[
            "src/vs/workbench/contrib/files/browser/media/explorerviewlet.css",
            "src/vs/base/browser/ui/splitview/paneview.css",
            "src/vs/workbench/contrib/modernUI/browser/media/paneHeaders.css",
        ],
        token_prefixes: &["sideBar", "list.", "tree."],
        dom_refs: &[
            ("view_explorer", "sidebar"),
            ("view_explorer", "sidebar_title"),
            ("view_explorer", "pane_header"),
        ],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "activity_contribs",
        label: "Search, Source Control, Run & Debug, Extensions views",
        anchors: &[
            "src/vs/workbench/contrib/search/browser/media/searchview.css",
            "src/vs/workbench/contrib/scm/browser/media/scm.css",
            "src/vs/workbench/contrib/debug/browser/media/debugViewlet.css",
            "src/vs/workbench/contrib/extensions/browser/media/extensionsViewlet.css",
            "src/vs/workbench/contrib/extensions/browser/media/extension.css",
        ],
        css_sources: &[
            "src/vs/workbench/contrib/search/browser/media/searchview.css",
            "src/vs/workbench/contrib/scm/browser/media/scm.css",
            "src/vs/workbench/contrib/debug/browser/media/debugViewlet.css",
            "src/vs/workbench/contrib/extensions/browser/media/extensionsViewlet.css",
        ],
        token_prefixes: &["input.", "badge.", "extension", "search"],
        dom_refs: &[
            ("view_search", "search_input"),
            ("view_scm", "sidebar_title"),
            ("view_debug", "debug_welcome"),
            ("view_extensions", "pane_header"),
        ],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "editor_find_widget",
        label: "Embedded editor Find & Replace widget",
        anchors: &[
            "src/vs/editor/contrib/find/browser/findWidget.css",
            "src/vs/editor/contrib/find/browser/findWidget.ts",
            "src/vs/editor/contrib/find/test/browser/findController.test.ts",
        ],
        css_sources: &["src/vs/editor/contrib/find/browser/findWidget.css"],
        token_prefixes: &["editorWidget.", "inputOption.", "editor.find"],
        dom_refs: &[("initial", "editor_lines")],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "preferences_modals",
        label: "Floating modal Settings, Keyboard Shortcuts, recorder",
        anchors: &[
            "src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css",
            "src/vs/workbench/contrib/preferences/browser/media/keybindingsEditor.css",
            "src/vs/workbench/browser/parts/editor/media/modalEditorPart.css",
            "src/vs/workbench/contrib/preferences/test/browser/settingsEditor2.test.ts",
        ],
        css_sources: &[
            "src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css",
            "src/vs/workbench/contrib/preferences/browser/media/keybindingsEditor.css",
            "src/vs/workbench/browser/parts/editor/media/modalEditorPart.css",
        ],
        token_prefixes: &["settings.", "keybindingTable.", "modalEditor"],
        dom_refs: &[
            ("settings_editor", "settings_header"),
            ("settings_editor", "settings_toc"),
            ("keybindings_editor", "search"),
            ("keybindings_editor", "row"),
            ("keybindings_editor", "keybinding_key"),
        ],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "panel_split_terminal",
        label: "Bottom panel tabs and side-by-side Split Terminal sash",
        anchors: &[
            "src/vs/workbench/browser/parts/panel/media/panelpart.css",
            "src/vs/workbench/contrib/terminal/browser/media/terminal.css",
            "src/vs/workbench/contrib/modernUI/browser/media/connectedPaneTabs.css",
            "src/vs/base/test/browser/ui/sash/sash.test.ts",
        ],
        css_sources: &[
            "src/vs/workbench/browser/parts/panel/media/panelpart.css",
            "src/vs/workbench/contrib/terminal/browser/media/terminal.css",
            "src/vs/workbench/contrib/modernUI/browser/media/connectedPaneTabs.css",
        ],
        token_prefixes: &["panel.", "panelTitle.", "terminal."],
        dom_refs: &[
            ("panel_terminal", "panel"),
            ("panel_terminal", "panel_title"),
            ("split_terminal", "terminal_group"),
            ("split_terminal", "terminal_sash"),
        ],
        adr_relocation_note: None,
    },
    SubsystemSpec {
        id: "notifications",
        label: "Notification Toast cards and Notification Center",
        anchors: &[
            "src/vs/workbench/browser/parts/notifications/media/notificationsToasts.css",
            "src/vs/workbench/browser/parts/notifications/media/notificationsCenter.css",
            "src/vs/workbench/contrib/modernUI/browser/media/notificationsDialogs.css",
            "src/vs/workbench/test/browser/notificationsToasts.test.ts",
        ],
        css_sources: &[
            "src/vs/workbench/browser/parts/notifications/media/notificationsToasts.css",
            "src/vs/workbench/browser/parts/notifications/media/notificationsCenter.css",
            "src/vs/workbench/contrib/modernUI/browser/media/notificationsDialogs.css",
        ],
        token_prefixes: &["notification", "button."],
        dom_refs: &[
            ("notifications_toast", "toast"),
            ("notifications_toast", "primary_btn"),
            ("notifications_empty", "center_header"),
        ],
        adr_relocation_note: None,
    },
];

/// Options controlling `cargo xtask vscode-src-check`.
#[derive(Clone, Debug)]
pub struct VscodeSrcCheckOptions {
    /// Repository workspace root.
    pub workspace_root: PathBuf,
    /// Optional explicit `$VSCODE_SRC` override (`--vscode-src`).
    pub vscode_src: Option<PathBuf>,
    /// Optional explicit output JSON path (`--out`).
    pub out_path: Option<PathBuf>,
}

/// Summary returned by [`run_vscode_src_check`].
#[derive(Clone, Debug, Serialize)]
pub struct VscodeSrcCheckReport {
    /// Verified schema version.
    pub schema_version: u32,
    /// Resolved `$VSCODE_SRC` directory path.
    pub vscode_src_dir: String,
    /// Verified `package.json` version.
    pub vscode_version: String,
    /// Whether `LICENSE.txt` passed MIT header verification.
    pub license_mit_verified: bool,
    /// Whether `src/vs/` has no user write bits (read-only lock).
    pub src_vs_read_only: bool,
    /// Total subsystem anchors checked (all must pass with exact case).
    pub anchors_checked: usize,
    /// Broken subsystem anchor paths (always `0` on success).
    pub anchors_broken: usize,
    /// Total `registerColor(...)` definitions indexed across VS Code theme files.
    pub total_color_tokens_indexed: usize,
    /// Total CSS box-model declarations extracted across the 13 subsystems.
    pub total_css_metrics_extracted: usize,
    /// Reconciliation entries for all 13 `rscode-workbench` subsystems.
    pub subsystems: Vec<SubsystemReport>,
    /// Coverage ledger path resolution summary.
    pub ledger: LedgerPathReport,
}

/// Per-subsystem reconciliation result.
#[derive(Clone, Debug, Serialize)]
pub struct SubsystemReport {
    /// Stable subsystem identifier.
    pub id: String,
    /// Human-readable subsystem description.
    pub label: String,
    /// Verified upstream anchor paths relative to `$VSCODE_SRC`.
    pub anchors: Vec<String>,
    /// Total CSS box-model declarations extracted for this subsystem.
    pub css_metric_count: usize,
    /// Sampled CSS box-model declarations.
    pub css_samples: Vec<CssMetric>,
    /// Total `registerColor(...)` tokens matching this subsystem.
    pub token_count: usize,
    /// Sampled `registerColor(...)` token definitions.
    pub tokens: Vec<ColorTokenDef>,
    /// Cross-checked `ref-dom-boxes.json` nodes.
    pub ref_dom_nodes: Vec<RefDomNodeCheck>,
    /// Optional note where `1.151.1` relocated or renamed an ADR-0011 table path.
    pub adr_relocation_note: Option<String>,
}

/// Extracted CSS box-model declaration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CssMetric {
    /// Source file relative to `$VSCODE_SRC`.
    pub source: String,
    /// CSS selector scope.
    pub selector: String,
    /// Box-model CSS property name.
    pub property: String,
    /// Normalized CSS property value.
    pub value: String,
}

/// Extracted `registerColor(...)` token definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ColorTokenDef {
    /// Theme color token identifier (e.g. `titleBar.activeBackground`).
    pub id: String,
    /// Raw upstream default inheritance expression.
    pub default_expr: String,
    /// Source file relative to `$VSCODE_SRC`.
    pub source: String,
}

/// Live-DOM box reference cross-checked against extracted static CSS.
#[derive(Clone, Debug, Serialize)]
pub struct RefDomNodeCheck {
    /// State key inside `ref-dom-boxes.json`.
    pub state: String,
    /// Node key inside that state.
    pub node: String,
    /// Measured bounding width in CSS pixels.
    pub width: f64,
    /// Measured bounding height in CSS pixels.
    pub height: f64,
    /// Computed CSS `padding`.
    pub padding: String,
    /// Computed CSS `margin`.
    pub margin: String,
    /// Computed CSS `borderRadius`.
    pub border_radius: String,
    /// Computed CSS `fontSize`.
    pub font_size: String,
    /// Static CSS values that match key computed metrics.
    pub matched_css_values: Vec<String>,
}

/// Ledger path verification summary.
#[derive(Clone, Debug, Serialize)]
pub struct LedgerPathReport {
    /// Repository-relative ledger path.
    pub ledger_path: String,
    /// Total ledger entries audited.
    pub total_units: usize,
    /// Units resolving to an exact-case file/dir inside `$VSCODE_SRC`.
    pub resolved_units: usize,
    /// Units not found verbatim inside `$VSCODE_SRC`.
    pub unresolved_units: usize,
    /// Unresolved counts grouped by classification.
    pub unresolved_by_category: BTreeMap<String, usize>,
    /// Detailed list of unresolved ledger entries.
    pub unresolved_entries: Vec<UnresolvedLedgerEntry>,
}

/// Categorized unresolved ledger entry.
#[derive(Clone, Debug, Serialize)]
pub struct UnresolvedLedgerEntry {
    /// Ledger unit ID.
    pub id: String,
    /// Honest coverage state recorded in the ledger.
    pub state: String,
    /// Classification explaining why the path is absent verbatim in `$VSCODE_SRC`.
    pub category: String,
}

/// Resolves `$VSCODE_SRC` using precedence: explicit flag -> `VSCODE_SRC` env -> `~/.cache/rscode/vscode-1.151.1`.
pub fn resolve_vscode_src_dir(flag: Option<&Path>, env_val: Option<&str>, home: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = flag {
        return Ok(p.to_path_buf());
    }
    if let Some(v) = env_val.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(PathBuf::from(v));
    }
    let home = home.ok_or_else(|| anyhow::anyhow!("cannot determine HOME for default VSCODE_SRC"))?;
    Ok(home.join(".cache").join("rscode").join(format!("vscode-{REQUIRED_VSCODE_VERSION}")))
}

/// Executes `cargo xtask vscode-src-check` and writes `reconciliation.json`.
pub fn run_vscode_src_check(opts: &VscodeSrcCheckOptions) -> Result<(VscodeSrcCheckReport, PathBuf)> {
    let env_src = env::var("VSCODE_SRC").ok();
    let home = env::var_os("HOME").map(PathBuf::from);
    let vscode_src = resolve_vscode_src_dir(opts.vscode_src.as_deref(), env_src.as_deref(), home.as_deref())?;
    let out_path = opts
        .out_path
        .clone()
        .unwrap_or_else(|| opts.workspace_root.join(DEFAULT_OUT_REL_PATH));

    let (version, license_ok, read_only) = verify_checkout(&vscode_src)?;
    let all_tokens = collect_register_colors(&vscode_src)?;
    let ref_dom_path = opts.workspace_root.join(DEFAULT_REF_DOM_REL_PATH);
    let ref_dom: Value = serde_json::from_str(
        &fs::read_to_string(&ref_dom_path)
            .with_context(|| format!("failed reading `{}`", ref_dom_path.display()))?,
    )
    .with_context(|| format!("failed parsing `{}`", ref_dom_path.display()))?;

    let mut anchors_checked = 0usize;
    let mut broken_anchors = Vec::new();
    let mut total_css_metrics = 0usize;
    let mut subsystem_reports = Vec::with_capacity(SUBSYSTEMS.len());

    for spec in SUBSYSTEMS {
        for anchor in spec.anchors {
            anchors_checked += 1;
            if !exact_case_exists(&vscode_src, anchor) {
                broken_anchors.push(format!("{}: {anchor}", spec.id));
            }
        }
        let mut metrics = Vec::new();
        for css_rel in spec.css_sources {
            let abs = vscode_src.join(css_rel);
            if abs.is_file() {
                let raw = fs::read_to_string(&abs)?;
                metrics.extend(extract_css_box_metrics(css_rel, &raw));
            }
        }
        total_css_metrics += metrics.len();
        let value_haystack = metrics
            .iter()
            .map(|m| m.value.as_str())
            .collect::<Vec<_>>()
            .join(" ");

        let tokens: Vec<ColorTokenDef> = all_tokens
            .iter()
            .filter(|t| spec.token_prefixes.iter().any(|p| t.id.starts_with(p)))
            .cloned()
            .collect();

        let ref_dom_nodes = spec
            .dom_refs
            .iter()
            .filter_map(|(state, node)| build_dom_check(&ref_dom, state, node, &value_haystack))
            .collect();

        subsystem_reports.push(SubsystemReport {
            id: spec.id.to_owned(),
            label: spec.label.to_owned(),
            anchors: spec.anchors.iter().map(|s| (*s).to_owned()).collect(),
            css_metric_count: metrics.len(),
            css_samples: metrics.into_iter().take(24).collect(),
            token_count: tokens.len(),
            tokens: tokens.into_iter().take(32).collect(),
            ref_dom_nodes,
            adr_relocation_note: spec.adr_relocation_note.map(str::to_owned),
        });
    }

    if !broken_anchors.is_empty() {
        bail!(
            "vscode-src-check failed: {} broken subsystem anchor(s):\n{}",
            broken_anchors.len(),
            broken_anchors.iter().map(|s| format!("  - {s}")).collect::<Vec<_>>().join("\n")
        );
    }

    let ledger = check_ledger_paths(&opts.workspace_root, &vscode_src)?;
    let report = VscodeSrcCheckReport {
        schema_version: 1,
        vscode_src_dir: vscode_src.display().to_string(),
        vscode_version: version,
        license_mit_verified: license_ok,
        src_vs_read_only: read_only,
        anchors_checked,
        anchors_broken: 0,
        total_color_tokens_indexed: all_tokens.len(),
        total_css_metrics_extracted: total_css_metrics,
        subsystems: subsystem_reports,
        ledger,
    };

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&out_path, serde_json::to_string_pretty(&report)?)
        .with_context(|| format!("failed writing `{}`", out_path.display()))?;
    Ok((report, out_path))
}

fn verify_checkout(root: &Path) -> Result<(String, bool, bool)> {
    let pkg_path = root.join("package.json");
    let pkg_raw = fs::read_to_string(&pkg_path)
        .with_context(|| format!("missing `{}`; run ./scripts/bootstrap-vscode-src.sh", pkg_path.display()))?;
    let pkg: Value = serde_json::from_str(&pkg_raw)?;
    let version = pkg.get("version").and_then(Value::as_str).unwrap_or("").to_owned();
    if version != REQUIRED_VSCODE_VERSION {
        bail!("VSCODE_SRC version mismatch: expected `{REQUIRED_VSCODE_VERSION}`, got `{version}`");
    }
    let lic = fs::read_to_string(root.join("LICENSE.txt")).unwrap_or_default();
    let license_ok = lic.contains("MIT License") || lic.contains("Permission is hereby granted");
    if !license_ok {
        bail!("VSCODE_SRC LICENSE.txt missing MIT header in `{}`", root.display());
    }
    let vs_dir = root.join("src/vs");
    if !vs_dir.is_dir() {
        bail!("VSCODE_SRC missing `src/vs/` directory in `{}`", root.display());
    }
    let read_only = check_tree_read_only(&vs_dir)?;
    if !read_only {
        bail!("VSCODE_SRC `src/vs/` is writable; run `chmod -R a-w {}/src`", root.display());
    }
    Ok((version, license_ok, read_only))
}

fn check_tree_read_only(dir: &Path) -> Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(dir)?;
        if !meta.file_type().is_symlink() && (meta.permissions().mode() & 0o200 != 0) {
            return Ok(false);
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let em = fs::symlink_metadata(&path)?;
            if em.file_type().is_symlink() {
                continue;
            }
            if em.permissions().mode() & 0o200 != 0 {
                return Ok(false);
            }
            if em.is_dir() && !check_tree_read_only(&path)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    #[cfg(not(unix))]
    {
        Ok(!fs::metadata(dir)?.permissions().readonly() == false)
    }
}

/// Case-sensitive path existence check (avoids macOS APFS false positives).
pub fn exact_case_exists(root: &Path, rel: &str) -> bool {
    let mut cur = root.to_path_buf();
    for comp in Path::new(rel).components() {
        let Component::Normal(seg) = comp else {
            continue;
        };
        let Some(target) = seg.to_str() else {
            return false;
        };
        let Ok(entries) = fs::read_dir(&cur) else {
            return false;
        };
        let matched = entries
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_str() == Some(target));
        if !matched {
            return false;
        }
        cur.push(target);
    }
    true
}

/// Extracts CSS box-model declarations from `.css` files (or inline CSS blocks in `.ts`).
pub fn extract_css_box_metrics(source_rel: &str, raw: &str) -> Vec<CssMetric> {
    let text = if source_rel.ends_with(".ts") {
        // Focus on inline CSS template blocks inside menu.ts rather than TS code braces.
        raw.lines()
            .filter(|l| {
                let t = l.trim();
                t.starts_with('.')
                    || t.starts_with(':')
                    || t.contains('{')
                    || t.contains('}')
                    || BOX_PROPS.iter().any(|p| t.starts_with(p))
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        raw.to_owned()
    };
    let mut out = Vec::new();
    let mut selector = String::new();
    let mut depth = 0usize;
    let mut pending = String::new();
    for ch in text.chars() {
        match ch {
            '{' => {
                if depth == 0 {
                    selector = collapse_ws(pending.trim());
                }
                pending.clear();
                depth += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                pending.clear();
            }
            ';' if depth >= 1 => {
                if let Some((prop, val)) = pending.split_once(':') {
                    let prop = prop.trim().to_ascii_lowercase();
                    if BOX_PROPS.contains(&prop.as_str()) {
                        let val = collapse_ws(val.trim());
                        if !val.is_empty() && selector.len() <= 160 && !selector.contains("=>") {
                            out.push(CssMetric {
                                source: source_rel.to_owned(),
                                selector: selector.clone(),
                                property: prop,
                                value: val,
                            });
                        }
                    }
                }
                pending.clear();
            }
            _ => pending.push(ch),
        }
    }
    out
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collect_register_colors(vscode_src: &Path) -> Result<Vec<ColorTokenDef>> {
    let mut files = Vec::new();
    for rel in [
        "src/vs/workbench/common/theme.ts",
        "src/vs/workbench/contrib/preferences/common/settingsEditorColorRegistry.ts",
        "src/vs/workbench/contrib/preferences/browser/keybindingsEditor.ts",
    ] {
        let p = vscode_src.join(rel);
        if p.is_file() {
            files.push(p);
        }
    }
    let colors_dir = vscode_src.join("src/vs/platform/theme/common/colors");
    if colors_dir.is_dir() {
        for entry in fs::read_dir(&colors_dir)? {
            let p = entry?.path();
            if p.extension().and_then(|s| s.to_str()) == Some("ts") {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut out = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(vscode_src)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let raw = fs::read_to_string(&path)?;
        out.extend(parse_register_colors(&rel, &raw));
    }
    Ok(out)
}

/// Parses `registerColor('<id>', <defaultExpr>, ...)` definitions from TypeScript source.
pub fn parse_register_colors(source_rel: &str, raw: &str) -> Vec<ColorTokenDef> {
    let mut out = Vec::new();
    let needle = "registerColor(";
    let mut idx = 0;
    while let Some(pos) = raw[idx..].find(needle) {
        let start = idx + pos + needle.len();
        idx = start;
        let rest = raw[start..].trim_start();
        let Some(quote) = rest.chars().next().filter(|c| *c == '\'' || *c == '"') else {
            continue;
        };
        let after_q = &rest[1..];
        let Some(end_q) = after_q.find(quote) else {
            continue;
        };
        let id = after_q[..end_q].to_owned();
        let after_id = after_q[end_q + 1..].trim_start();
        let Some(after_comma) = after_id.strip_prefix(',') else {
            continue;
        };
        let expr = extract_first_arg(after_comma.trim_start());
        out.push(ColorTokenDef {
            id,
            default_expr: collapse_ws(expr),
            source: source_rel.to_owned(),
        });
    }
    out
}

fn extract_first_arg(s: &str) -> &str {
    let (mut paren, mut brace, mut bracket) = (0usize, 0usize, 0usize);
    let (mut in_s, mut in_d) = (false, false);
    for (i, ch) in s.char_indices() {
        match ch {
            '\'' if !in_d => in_s = !in_s,
            '"' if !in_s => in_d = !in_d,
            '(' if !in_s && !in_d => paren += 1,
            ')' if !in_s && !in_d => {
                if paren == 0 {
                    return s[..i].trim();
                }
                paren -= 1;
            }
            '{' if !in_s && !in_d => brace += 1,
            '}' if !in_s && !in_d => brace = brace.saturating_sub(1),
            '[' if !in_s && !in_d => bracket += 1,
            ']' if !in_s && !in_d => bracket = bracket.saturating_sub(1),
            ',' if !in_s && !in_d && paren == 0 && brace == 0 && bracket == 0 => {
                return s[..i].trim();
            }
            _ => {}
        }
    }
    s.trim()
}

fn build_dom_check(ref_dom: &Value, state: &str, node: &str, css_haystack: &str) -> Option<RefDomNodeCheck> {
    let entry = ref_dom.pointer(&format!("/states/{state}/nodes/{node}"))?;
    let width = entry.pointer("/rect/width").and_then(Value::as_f64).unwrap_or(0.0);
    let height = entry.pointer("/rect/height").and_then(Value::as_f64).unwrap_or(0.0);
    let padding = entry.pointer("/style/padding").and_then(Value::as_str).unwrap_or("").to_owned();
    let margin = entry.pointer("/style/margin").and_then(Value::as_str).unwrap_or("").to_owned();
    let border_radius = entry.pointer("/style/borderRadius").and_then(Value::as_str).unwrap_or("").to_owned();
    let font_size = entry.pointer("/style/fontSize").and_then(Value::as_str).unwrap_or("").to_owned();
    let mut matched = Vec::new();
    for cand in [format!("{height:.0}px"), border_radius.clone(), font_size.clone()] {
        if cand != "0px" && !cand.is_empty() && css_haystack.contains(&cand) && !matched.contains(&cand) {
            matched.push(cand);
        }
    }
    Some(RefDomNodeCheck {
        state: state.to_owned(),
        node: node.to_owned(),
        width,
        height,
        padding,
        margin,
        border_radius,
        font_size,
        matched_css_values: matched,
    })
}

fn check_ledger_paths(workspace_root: &Path, vscode_src: &Path) -> Result<LedgerPathReport> {
    let ledger_path = workspace_root.join(DEFAULT_LEDGER_REL_PATH);
    let raw = fs::read_to_string(&ledger_path)
        .with_context(|| format!("failed reading `{}`", ledger_path.display()))?;
    let units = parse_ledger_toml(&raw)?;
    let mut resolved = 0usize;
    let mut by_cat: BTreeMap<String, usize> = BTreeMap::new();
    let mut unresolved = Vec::new();

    for u in &units {
        let candidates = [
            u.id.clone(),
            format!("{}.ts", u.id),
            format!("{}.tsx", u.id),
            format!("{}.js", u.id),
            format!("{}.css", u.id),
            format!("{}.json", u.id),
            format!("{}/index.ts", u.id),
        ];
        if candidates.iter().any(|c| exact_case_exists(vscode_src, c)) {
            resolved += 1;
        } else {
            let cat = classify_unresolved_ledger_id(&u.id);
            *by_cat.entry(cat.to_owned()).or_insert(0) += 1;
            unresolved.push(UnresolvedLedgerEntry {
                id: u.id.clone(),
                state: u.state.as_str().to_owned(),
                category: cat.to_owned(),
            });
        }
    }
    Ok(LedgerPathReport {
        ledger_path: DEFAULT_LEDGER_REL_PATH.to_owned(),
        total_units: units.len(),
        resolved_units: resolved,
        unresolved_units: unresolved.len(),
        unresolved_by_category: by_cat,
        unresolved_entries: unresolved,
    })
}

/// Classifies an unresolved coverage ledger ID for honest reporting.
pub fn classify_unresolved_ledger_id(id: &str) -> &'static str {
    if id.starts_with("extensions/language-pack-") {
        "external_open_vsx_language_pack"
    } else if id.starts_with("src/vs/workbench/contrib/lsp/")
        || id.starts_with("src/vs/workbench/services/wasm/")
    {
        "rscode_internal_extension"
    } else {
        "relocated_or_legacy_upstream_path"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_vscode_src_with_flag_then_env_then_home_precedence() {
        let home = Path::new("/home/dev");
        assert_eq!(
            resolve_vscode_src_dir(Some(Path::new("/opt/vscode")), Some("/env/vscode"), Some(home)).unwrap(),
            PathBuf::from("/opt/vscode")
        );
        assert_eq!(
            resolve_vscode_src_dir(None, Some("/env/vscode"), Some(home)).unwrap(),
            PathBuf::from("/env/vscode")
        );
        assert_eq!(
            resolve_vscode_src_dir(None, Some("   "), Some(home)).unwrap(),
            PathBuf::from("/home/dev/.cache/rscode/vscode-1.151.1")
        );
    }

    #[test]
    fn extracts_css_box_model_metrics() {
        let css = ".monaco-hover { padding: 4px 8px; border-radius: 3px; color: red; }\n\
                   .pane-header { height: 28px; font-size: 11px; gap: 4px; }";
        let metrics = extract_css_box_metrics("test.css", css);
        assert!(metrics.iter().any(|m| m.selector == ".monaco-hover" && m.property == "padding" && m.value == "4px 8px"));
        assert!(metrics.iter().any(|m| m.selector == ".pane-header" && m.property == "height" && m.value == "28px"));
        assert!(!metrics.iter().any(|m| m.property == "color"));
    }

    #[test]
    fn parses_register_color_inheritance_expressions() {
        let ts = r#"
export const TAB_DIVIDER = registerColor('tab.divider', TAB_BORDER, localize('a', "b"));
export const TITLE_BG = registerColor('titleBar.activeBackground', { dark: '#3C3C3C', light: '#DDDDDD' }, localize('c', "d"));
export const CMD_BORDER = registerColor('commandCenter.inactiveBorder', transparent(TITLE_FG, .25), localize('e', "f"));
"#;
        let tokens = parse_register_colors("theme.ts", ts);
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens[0].id, "tab.divider");
        assert_eq!(tokens[0].default_expr, "TAB_BORDER");
        assert_eq!(tokens[1].id, "titleBar.activeBackground");
        assert_eq!(tokens[1].default_expr, "{ dark: '#3C3C3C', light: '#DDDDDD' }");
        assert_eq!(tokens[2].id, "commandCenter.inactiveBorder");
        assert_eq!(tokens[2].default_expr, "transparent(TITLE_FG, .25)");
    }

    #[test]
    fn classifies_unresolved_ledger_entries_honestly() {
        assert_eq!(
            classify_unresolved_ledger_id("extensions/language-pack-zh-hans"),
            "external_open_vsx_language_pack"
        );
        assert_eq!(
            classify_unresolved_ledger_id("src/vs/workbench/contrib/lsp/client"),
            "rscode_internal_extension"
        );
        assert_eq!(
            classify_unresolved_ledger_id("src/vs/workbench/browser/parts/editor/tabsTitleControl"),
            "relocated_or_legacy_upstream_path"
        );
    }

    #[test]
    fn exact_case_exists_rejects_case_mismatch() {
        let dir = env::temp_dir().join(format!("rscode-vsc-case-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/vs")).unwrap();
        fs::write(dir.join("src/vs/breadcrumbscontrol.css"), ".x {}").unwrap();
        assert!(exact_case_exists(&dir, "src/vs/breadcrumbscontrol.css"));
        assert!(!exact_case_exists(&dir, "src/vs/breadcrumbsControl.css"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_checkout_rejects_wrong_version_and_missing_mit() {
        let dir = env::temp_dir().join(format!("rscode-vsc-ver-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/vs")).unwrap();
        fs::write(dir.join("package.json"), r#"{"version":"1.99.0"}"#).unwrap();
        fs::write(dir.join("LICENSE.txt"), "MIT License").unwrap();
        assert!(verify_checkout(&dir).unwrap_err().to_string().contains("version mismatch"));
        fs::write(dir.join("package.json"), r#"{"version":"1.151.1"}"#).unwrap();
        fs::write(dir.join("LICENSE.txt"), "GPL").unwrap();
        assert!(verify_checkout(&dir).unwrap_err().to_string().contains("MIT header"));
        let _ = fs::remove_dir_all(&dir);
    }
}
