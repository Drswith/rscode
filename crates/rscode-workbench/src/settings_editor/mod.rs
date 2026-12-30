//! Zero-zombie-switch table-driven `Settings Editor` state, filter parser, and row model
//! (`DRS-315`, `ADR-0004` Decision B).
//!
//! Enforces the 3-tier honesty gate strictly:
//! - [`SettingSupportTier::WiredAndTested`]: interactive control matching `SettingValueType`.
//! - [`SettingSupportTier::PlannedUnwired`]: hidden from default category browsing; read-only
//!   `Planned — 当前版本暂未接线` badge when searched or filtered via `@unsupported`.
//! - [`SettingSupportTier::IgnoredPureCpu`]: hidden from default category browsing; read-only
//!   `Unsupported in pure-CPU runtime` badge when searched or filtered via `@unsupported`.

mod actions;
mod filter;
pub(crate) mod io_worker;
pub mod render;
mod row_render;
pub mod sync;
mod widgets;
mod workspace_file;

pub use sync::SETTINGS_EDITOR_VIRTUAL_PATH;

use rscode_workspace::{
    ExtensionConfigProperty, ExtensionConfigSchema, MergedSettingDescriptor, ResolvedSettings,
    RootId, SettingScope, SettingSupportTier, merge_extension_configs,
};
use serde_json::{Map, Value};

/// Active configuration target tab inside the Settings Editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SettingsScopeTab {
    /// Global user `settings.json`.
    #[default]
    User,
    /// Workspace-local `<root>/.vscode/settings.json` (or `.code-workspace` `"settings"`).
    Workspace,
    /// Multi-root folder-local `<folder>/.vscode/settings.json` (`Resource` settings only).
    Folder,
}

impl SettingsScopeTab {
    /// Display label for the scope tab button.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Workspace => "Workspace",
            Self::Folder => "Folder",
        }
    }
}

/// Structured modifier filters parsed from the Settings Editor search bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedSearchFilter {
    /// Show only keys explicitly modified in the active scope (or active `@lang:`).
    pub modified_only: bool,
    /// Restrict results to extension-contributed settings matching this ID substring.
    pub ext_filter: Option<String>,
    /// Restrict results to `LanguageOverridable` entries and scope edits to `"[<lang>]"`.
    pub lang_filter: Option<String>,
    /// Reveal `Tier B` (`PlannedUnwired`) and `Tier C` (`IgnoredPureCpu`) read-only cards.
    pub include_unsupported: bool,
    /// Lowercase free-text search terms matched against key, title, category, description, tags.
    pub terms: Vec<String>,
}

impl ParsedSearchFilter {
    /// Parses `@modified`, `@ext:<id>`, `@lang:<id>`, `@unsupported`, and free-text terms.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let mut out = Self::default();
        for tok in raw.split_whitespace() {
            let lower = tok.to_ascii_lowercase();
            if lower == "@modified" {
                out.modified_only = true;
            } else if lower == "@unsupported" {
                out.include_unsupported = true;
            } else if let Some(rest) = tok.strip_prefix("@ext:").or_else(|| tok.strip_prefix("@EXT:")) {
                let id = rest.trim().to_ascii_lowercase();
                if !id.is_empty() {
                    out.ext_filter = Some(id);
                }
            } else if let Some(rest) = tok
                .strip_prefix("@lang:")
                .or_else(|| tok.strip_prefix("@LANG:"))
            {
                let lang = rest
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_ascii_lowercase();
                if !lang.is_empty() {
                    out.lang_filter = Some(lang);
                }
            } else {
                out.terms.push(lower);
            }
        }
        out
    }

    /// Returns `true` when any free-text or modifier filter narrows the catalog.
    #[must_use]
    pub fn has_query(&self) -> bool {
        self.modified_only
            || self.ext_filter.is_some()
            || self.lang_filter.is_some()
            || self.include_unsupported
            || !self.terms.is_empty()
    }
}

/// Interactive editor control state cached per visible `Tier A` row (zero steady-frame alloc).
#[derive(Clone, Debug)]
pub enum RowWidgetState {
    /// Boolean checkbox value.
    Bool(bool),
    /// Enum dropdown index + precomputed `(index, label)` pairs.
    Enum {
        /// Selected index in `options`.
        selected: usize,
        /// Static option pairs for `ui.select`.
        options: Vec<(usize, &'static str)>,
    },
    /// Validated integer input.
    Int {
        /// Editable draft text.
        draft: String,
        /// Inclusive lower bound, if declared.
        min: Option<i64>,
        /// Inclusive upper bound, if declared.
        max: Option<i64>,
        /// Inline validation error shown when commit fails.
        error: Option<String>,
    },
    /// Validated floating-point input.
    Float {
        /// Editable draft text.
        draft: String,
        /// Inclusive lower bound, if declared.
        min: Option<f64>,
        /// Inclusive upper bound, if declared.
        max: Option<f64>,
        /// Inline validation error shown when commit fails.
        error: Option<String>,
    },
    /// Free-form string input.
    String {
        /// Editable draft text.
        draft: String,
    },
    /// List of strings with add/remove controls.
    StringArray {
        /// Current list entries.
        items: Vec<String>,
        /// Draft text for adding a new entry.
        add_draft: String,
    },
    /// Structured JSON object/array preview with `"Edit in settings.json"` button.
    Object {
        /// Compact single-line JSON summary.
        preview: String,
    },
    /// Read-only card (Tier B `Planned`, Tier C `Unsupported`, or `Application` in `Workspace`).
    ReadOnly,
}

/// Cached display row built when query, scope, category, extensions, or settings change.
#[derive(Clone, Debug)]
pub struct SettingsEditorRow {
    /// Dotted setting identifier (e.g. `"editor.tabSize"`).
    pub key: String,
    /// Category heading (e.g. `"Text Editor"`).
    pub category: String,
    /// Key-derived category displayed alongside the title, separate from the TOC.
    pub display_category: String,
    /// Short human-readable title.
    pub title: String,
    /// Single-line description.
    pub description: String,
    /// 3-tier honesty classification.
    pub tier: SettingSupportTier,
    /// Security and layer scope.
    pub scope: SettingScope,
    /// Source extension ID (`None` for built-in descriptors).
    pub source_extension: Option<String>,
    /// Pre-formatted scope/lang header label (e.g. `"[rust] · editor.tabSize"`).
    pub meta_label: String,
    /// Whether this key is explicitly overridden in the active scope (or active `@lang:`).
    pub modified_in_active_scope: bool,
    /// Whether this row is blocked as `Application` scope inside the `Workspace` tab.
    pub blocked_application_scope: bool,
    /// Whether this row is blocked as non-resource (`Window`/`Application`) in `Folder` scope.
    pub blocked_folder_scope: bool,
    /// Whether this row matches the `highlighted_key` jump target.
    pub highlighted: bool,
    /// Current widget state (strictly `ReadOnly` for Tier B/C and blocked rows).
    pub widget: RowWidgetState,
}

impl SettingsEditorRow {
    /// Returns `true` if this row renders an interactive editor control.
    #[must_use]
    pub const fn is_interactive(&self) -> bool {
        matches!(self.tier, SettingSupportTier::WiredAndTested)
            && !self.blocked_application_scope
            && !self.blocked_folder_scope
            && !matches!(self.widget, RowWidgetState::ReadOnly)
    }

    /// Returns the honesty badge text for read-only Tier B / Tier C rows.
    #[must_use]
    pub const fn unsupported_badge(&self) -> Option<&'static str> {
        match self.tier {
            SettingSupportTier::WiredAndTested => None,
            SettingSupportTier::PlannedUnwired => Some("Planned — 当前版本暂未接线"),
            SettingSupportTier::IgnoredPureCpu => Some("Unsupported in pure-CPU runtime"),
        }
    }
}

/// Actions emitted by [`render::render_settings_editor`] for `WorkbenchApp` to execute.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEditorAction {
    /// No user action this frame.
    None,
    /// Switch between `User`, `Workspace`, and `Folder` tabs.
    SelectScope(SettingsScopeTab),
    /// Select active root folder inside the `Folder` scope tab.
    SelectFolderRoot(RootId),
    /// Select a category filter (`None` = All).
    SelectCategory(Option<String>),
    /// Persist a new value for `key` via lossless CST mutation.
    SetValue {
        /// Target scope tab.
        scope: SettingsScopeTab,
        /// Optional `@lang:<id>` override block.
        lang: Option<String>,
        /// Dotted setting key.
        key: String,
        /// Validated JSON value to write.
        value: Value,
    },
    /// Remove `key` from active scope / `@lang:<id>` via `mutate_jsonc_setting(..., None)`.
    ResetSetting {
        /// Target scope tab.
        scope: SettingsScopeTab,
        /// Optional `@lang:<id>` override block.
        lang: Option<String>,
        /// Dotted setting key.
        key: String,
    },
    /// Jump from a blocked `Application`-scoped row in `Workspace` to `User` filtered on `key`.
    OpenInUserSettings(String),
    /// Open target `settings.json` in a text editor tab.
    OpenSettingsJson(SettingsScopeTab),
    /// Trigger read-only VS Code user settings import.
    ImportVsCodeSettings,
}

/// Persistent UI & cache state for the `TabKind::SettingsEditor` tab.
pub struct SettingsEditorState {
    /// Current search bar query string.
    pub query: String,
    /// Active `User` / `Workspace` scope tab.
    pub scope_tab: SettingsScopeTab,
    /// Selected category (`None` = All categories).
    pub selected_category: Option<String>,
    /// Optional key highlighted after clicking `"Open in User Settings"`.
    pub highlighted_key: Option<String>,
    /// Whether an input inside the Settings Editor currently owns keyboard focus.
    pub input_focused: bool,
    /// One-shot flag requesting focus on the top search bar.
    pub focus_search_pending: bool,
    /// Cached transient status / error banner text (cleared on next successful edit).
    pub status_banner: Option<(bool, String)>,
    /// Pre-parsed raw `User` JSONC map for accurate per-scope / per-`[lang]` modification badges.
    pub user_raw: Map<String, Value>,
    /// Pre-parsed raw `Workspace` JSONC map.
    pub workspace_raw: Map<String, Value>,
    /// Pre-parsed raw active `Folder` JSONC map (multi-root mode).
    pub folder_raw: Map<String, Value>,
    /// Whether the workbench is currently in multi-root mode (displays `Folder` tab).
    pub multi_root_mode: bool,
    /// Ordered `(root_id, display_name)` choices for the `Folder` scope picker.
    pub folder_choices: Vec<(RootId, String)>,
    /// Currently selected folder root inside the `Folder` scope tab.
    pub active_folder_root: Option<RootId>,
    /// In-memory fallback JSONC when `WorkbenchApp::settings_path` is `None`.
    pub memory_user_jsonc: String,
    /// In-memory fallback JSONC for workspace settings when no workspace root exists.
    pub memory_workspace_jsonc: String,
    /// In-memory fallback JSONC for active folder settings when no folder path exists.
    pub memory_folder_jsonc: String,
    /// Merged extension config descriptors cached from installed `.vsix` extensions.
    pub ext_descriptors: Vec<MergedSettingDescriptor>,
    /// Cached category list displayed in the left rail.
    pub categories: Vec<String>,
    /// Cached rows matching the current filter and scope.
    pub rows: Vec<SettingsEditorRow>,
    /// Parsed filter matching `synced_query`.
    pub parsed_filter: ParsedSearchFilter,
    /// Pre-formatted security warning lines shown when in `Workspace` tab.
    pub security_banner_lines: Vec<String>,
    /// Whether the floating VS Code `1.151.1` Settings modal is open.
    pub modal_open: bool,
    pub(crate) json_origin: Option<crate::editor_groups::TabKind>,
    pub(crate) json_maximized: bool,
    pub(crate) list_json: Option<std::path::PathBuf>,
    pending_json: Option<sync::PendingJson>,
    /// Whether the floating Settings modal is maximized.
    pub modal_maximized: bool,
    /// Monotonic local dirty flag forcing `rows` rebuild on next sync.
    pub dirty: bool,
    /// Last synced `WorkbenchApp::settings_revision`.
    pub synced_settings_revision: u64,
    /// Last synced query string.
    synced_query: String,
    search_due: Option<std::time::Duration>,
    /// Last synced scope tab.
    synced_scope: SettingsScopeTab,
    /// Last synced category selection.
    synced_category: Option<String>,
    /// Last synced installed extension count.
    synced_ext_count: usize,
    /// Last synced extension schemas signature hash.
    synced_ext_hash: u64,
}

impl Default for SettingsEditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsEditorState {
    /// Creates an empty, un-synced `SettingsEditorState` defaulting to the `User` tab.
    #[must_use]
    pub fn new() -> Self {
        Self {
            query: String::new(),
            scope_tab: SettingsScopeTab::User,
            selected_category: None,
            highlighted_key: None,
            input_focused: false,
            focus_search_pending: false,
            status_banner: None,
            user_raw: Map::new(),
            workspace_raw: Map::new(),
            folder_raw: Map::new(),
            multi_root_mode: false,
            folder_choices: Vec::new(),
            active_folder_root: None,
            memory_user_jsonc: String::new(),
            memory_workspace_jsonc: String::new(),
            memory_folder_jsonc: String::new(),
            ext_descriptors: Vec::new(),
            categories: Vec::new(),
            rows: Vec::new(),
            parsed_filter: ParsedSearchFilter::default(),
            security_banner_lines: Vec::new(),
            modal_open: false,
            json_origin: None,
            json_maximized: false,
            list_json: None,
            pending_json: None,
            modal_maximized: false,
            dirty: true,
            synced_settings_revision: 0,
            synced_query: String::new(),
            search_due: None,
            synced_scope: SettingsScopeTab::User,
            synced_category: None,
            synced_ext_count: 0,
            synced_ext_hash: 0,
        }
    }

    /// Marks the cached row list stale so the next `ensure_synced` rebuilds it.
    pub fn mark_dirty(&mut self) {
        self.search_due = None;
        self.dirty = true;
    }

    // settingsEditor2.ts:303–309,900,1993–2004,2079. Only text also waits for the search provider.
    fn schedule_search(&mut self, now: std::time::Duration) {
        let debounce = std::time::Duration::from_millis(200);
        let filter = ParsedSearchFilter::parse(&self.query);
        let provider = !filter.terms.is_empty() && filter.terms != ["@"];
        self.search_due = Some(now + debounce * if provider { 2 } else { 1 });
    }

    /// Rebuilds cached rows and category rail only when an input changed (zero steady-frame alloc).
    pub fn ensure_synced(
        &mut self,
        resolved: &ResolvedSettings,
        settings_revision: u64,
        ext_schemas: &[ExtensionConfigSchema],
        ext_count: usize,
        ext_hash: u64,
    ) {
        let needs_rebuild = self.dirty
            || self.synced_settings_revision != settings_revision
            || (self.search_due.is_none() && self.synced_query != self.query)
            || self.synced_scope != self.scope_tab
            || self.synced_category != self.selected_category
            || self.synced_ext_count != ext_count
            || self.synced_ext_hash != ext_hash;
        if !needs_rebuild {
            return;
        }

        if self.dirty || self.synced_ext_count != ext_count || self.synced_ext_hash != ext_hash {
            self.ext_descriptors = merge_extension_configs(ext_schemas)
                .into_iter()
                .filter(|d| d.source_extension.is_some())
                .collect();
        }

        if self.search_due.is_none() {
            self.synced_query.clone_from(&self.query);
            self.parsed_filter = ParsedSearchFilter::parse(&self.query);
        }
        self.categories = filter::collect_categories();
        self.security_banner_lines = resolved
            .security_warnings()
            .iter()
            .map(|w| format!("Blocked `{}` in Workspace: {}", w.key, w.reason))
            .collect();

        self.rows = filter::build_rows(
            resolved,
            &self.user_raw,
            &self.workspace_raw,
            &self.folder_raw,
            &self.ext_descriptors,
            self.scope_tab,
            &self.parsed_filter,
            self.selected_category.as_deref(),
            self.highlighted_key.as_deref(),
        );

        self.dirty = false;
        self.synced_settings_revision = settings_revision;
        self.synced_scope = self.scope_tab;
        self.synced_category.clone_from(&self.selected_category);
        self.synced_ext_count = ext_count;
        self.synced_ext_hash = ext_hash;
    }

    /// Returns whether `key` is explicitly set in `scope` (optionally inside `"[lang]"`).
    #[must_use]
    pub fn is_modified_in_scope(
        user_raw: &Map<String, Value>,
        workspace_raw: &Map<String, Value>,
        folder_raw: &Map<String, Value>,
        scope: SettingsScopeTab,
        lang: Option<&str>,
        key: &str,
    ) -> bool {
        let map = match scope {
            SettingsScopeTab::User => user_raw,
            SettingsScopeTab::Workspace => workspace_raw,
            SettingsScopeTab::Folder => folder_raw,
        };
        if let Some(lang_id) = lang {
            let section = format!("[{lang_id}]");
            map.get(&section)
                .and_then(Value::as_object)
                .is_some_and(|obj| obj.contains_key(key))
        } else {
            map.contains_key(key)
        }
    }

    /// Converts `.vsix` `ConfigurationContribution` slices into `ExtensionConfigSchema` entries.
    #[must_use]
    pub fn collect_extension_schemas(
        extensions: &crate::extensions::ExtensionsState,
    ) -> (Vec<ExtensionConfigSchema>, u64) {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let mut schemas = Vec::new();
        let mut hasher = DefaultHasher::new();
        for rec in &extensions.installed {
            if rec.disabled {
                continue;
            }
            let ext_id = rec.pkg.id.to_string();
            for cfg in &rec.pkg.contributes.configuration {
                if cfg.properties.is_empty() {
                    continue;
                }
                ext_id.hash(&mut hasher);
                let mut props = Vec::with_capacity(cfg.properties.len());
                for (key, prop) in &cfg.properties {
                    key.hash(&mut hasher);
                    props.push(ExtensionConfigProperty {
                        key: key.clone(),
                        description: prop.effective_description().to_owned(),
                        schema_type: prop.primary_type().map(ToOwned::to_owned),
                        default: prop.default.clone(),
                        enum_options: prop
                            .enum_values
                            .iter()
                            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                            .collect(),
                        minimum: prop.minimum,
                        maximum: prop.maximum,
                        scope: prop.scope.clone(),
                        tags: prop.tags.clone(),
                    });
                }
                let title = cfg.title.clone().unwrap_or_else(|| ext_id.clone());
                schemas.push(ExtensionConfigSchema {
                    extension_id: ext_id.clone(),
                    title,
                    properties: props,
                });
            }
        }
        (schemas, hasher.finish())
    }
}


#[test]
fn settings_search_keeps_common_rows_until_debounce_expires() {
    let mut state = SettingsEditorState::new();
    let resolved = ResolvedSettings::from_maps(Default::default(), Default::default());
    state.ensure_synced(&resolved, 1, &[], 0, 0);
    assert_eq!(state.rows[0].key, "editor.fontSize");
    let delay = std::time::Duration::from_millis(200);
    state.query.push_str("@modified");
    state.schedule_search(std::time::Duration::ZERO);
    assert_eq!(state.search_due, Some(delay));
    state.query = "minimap".into();
    state.schedule_search(delay);
    assert_eq!(state.search_due, Some(delay * 3));
    state.ensure_synced(&resolved, 2, &[], 0, 0);
    assert_eq!(state.rows[0].key, "editor.fontSize");
    state.search_due = None;
    state.ensure_synced(&resolved, 2, &[], 0, 0);
    assert_eq!(state.rows[0].key, "editor.minimap.enabled");
}

#[test]
fn row_metadata_separates_navigation_groups_from_key_prefixes() {
    let mut state = SettingsEditorState::new();
    let resolved = ResolvedSettings::from_maps(Default::default(), Default::default());
    state.ensure_synced(&resolved, 1, &[], 0, 0);
    let row = |key| state.rows.iter().find(|r| r.key == key).unwrap();
    assert_eq!(row("editor.fontSize").category, "Text Editor");
    assert_eq!(row("editor.fontSize").display_category, "Editor");
    assert_eq!(row("editor.fontSize").description, "Controls the font size in pixels.");
    assert!(row("editor.formatOnSave").description.contains("Files: Auto Save"));
    assert!(row("files.autoSaveDelay").description.contains("Files: Auto Save"));
    assert_eq!(row("editor.minimap.enabled").display_category, "Editor › Minimap");
    assert_eq!(row("editor.minimap.enabled").title, "Enabled");
}
