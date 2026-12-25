//! 4-layer settings cascade (`Default -> User -> Workspace -> LanguageOverride`) with
//! strict `Application`-scope security isolation and read-only host VS Code import.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::SettingsError;
use super::cst::parse_jsonc_object;
use super::schema::{SETTING_DESCRIPTORS, is_application_scoped};

/// Layer identifier in the 4-tier settings evaluation cascade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsLayer {
    /// Built-in static defaults from [`SETTING_DESCRIPTORS`].
    Default,
    /// User-global `settings.json`.
    User,
    /// Workspace-local `<root>/.vscode/settings.json`.
    Workspace,
    /// Language-specific override block such as `"[rust]"`.
    LanguageOverride,
}

/// Structured warning emitted when a security-sensitive key is blocked from a workspace layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityWarning {
    /// Blocked setting key (e.g. `"git.path"` or `"lsp.servers"`).
    pub key: String,
    /// Layer that attempted to set the restricted key.
    pub layer: SettingsLayer,
    /// Human-readable reason explaining why the override was ignored.
    pub reason: String,
}

/// Strongly-typed value returned by [`ResolvedSettings::get_typed_value`] for every
/// [`super::SettingSupportTier::WiredAndTested`] descriptor.
#[derive(Clone, Debug, PartialEq)]
pub enum TypedSettingValue {
    /// Boolean value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Floating-point value.
    Float(f64),
    /// String value.
    String(String),
    /// List of strings.
    StringArray(Vec<String>),
    /// Structured JSON object or non-string array (e.g. `editor.rulers`).
    Json(Value),
}

/// Immutable resolved settings snapshot produced off the UI thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedSettings {
    defaults: Map<String, Value>,
    user_raw: Map<String, Value>,
    workspace_raw: Map<String, Value>,
    user_top: Map<String, Value>,
    user_lang: BTreeMap<String, Map<String, Value>>,
    workspace_top: Map<String, Value>,
    workspace_lang: BTreeMap<String, Map<String, Value>>,
    security_warnings: Vec<SecurityWarning>,
}

impl ResolvedSettings {
    /// Builds a [`ResolvedSettings`] snapshot from raw JSONC source strings.
    pub fn from_jsonc_layers(
        user_jsonc: Option<&str>,
        workspace_jsonc: Option<&str>,
    ) -> Result<Self, SettingsError> {
        let user_map = match user_jsonc {
            Some(src) => parse_jsonc_object(src)?,
            None => Map::new(),
        };
        let workspace_map = match workspace_jsonc {
            Some(src) => parse_jsonc_object(src)?,
            None => Map::new(),
        };
        Ok(Self::from_maps(user_map, workspace_map))
    }

    /// Loads `User` and `Workspace` settings files from disk (missing files treated as empty).
    pub fn load_from_paths(
        user_path: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> Result<Self, SettingsError> {
        let user_src = match user_path {
            Some(p) if p.is_file() => Some(fs::read_to_string(p)?),
            _ => None,
        };
        let ws_path = workspace_root.map(|r| r.join(".vscode").join("settings.json"));
        let ws_src = match ws_path {
            Some(p) if p.is_file() => Some(fs::read_to_string(p)?),
            _ => None,
        };
        Self::from_jsonc_layers(user_src.as_deref(), ws_src.as_deref())
    }

    /// Builds a [`ResolvedSettings`] snapshot from pre-parsed layer objects.
    #[must_use]
    pub fn from_maps(user_raw: Map<String, Value>, workspace_raw: Map<String, Value>) -> Self {
        let mut defaults = Map::new();
        for desc in SETTING_DESCRIPTORS {
            if let Ok(val) = serde_json::from_str::<Value>(desc.default_json) {
                defaults.insert(desc.key.to_owned(), val);
            }
        }

        let (user_top, user_lang) = split_language_overrides(user_raw.clone());
        let (raw_ws_top, raw_ws_lang) = split_language_overrides(workspace_raw.clone());

        let mut security_warnings = Vec::new();
        let mut workspace_top = Map::new();
        for (key, value) in raw_ws_top {
            if is_application_scoped(&key) {
                security_warnings.push(SecurityWarning {
                    key,
                    layer: SettingsLayer::Workspace,
                    reason: "Application-scoped setting ignored in workspace settings.json".to_owned(),
                });
                continue;
            }
            workspace_top.insert(key, value);
        }

        let mut workspace_lang = BTreeMap::new();
        for (lang_id, overrides) in raw_ws_lang {
            let mut filtered = Map::new();
            for (key, value) in overrides {
                if is_application_scoped(&key) {
                    security_warnings.push(SecurityWarning {
                        key: format!("[{lang_id}].{key}"),
                        layer: SettingsLayer::LanguageOverride,
                        reason: "Application-scoped setting ignored in workspace language override"
                            .to_owned(),
                    });
                    continue;
                }
                filtered.insert(key, value);
            }
            if !filtered.is_empty() {
                workspace_lang.insert(lang_id, filtered);
            }
        }

        Self {
            defaults,
            user_raw,
            workspace_raw,
            user_top,
            user_lang,
            workspace_top,
            workspace_lang,
            security_warnings,
        }
    }

    /// Returns the pre-parsed raw `User` JSONC object (zero disk I/O / parsing on UI thread).
    #[must_use]
    pub fn user_raw(&self) -> &Map<String, Value> {
        &self.user_raw
    }

    /// Returns the pre-parsed raw `Workspace` JSONC object (zero disk I/O / parsing on UI thread).
    #[must_use]
    pub fn workspace_raw(&self) -> &Map<String, Value> {
        &self.workspace_raw
    }

    /// Returns any security warnings generated while filtering `Workspace` settings.
    #[must_use]
    pub fn security_warnings(&self) -> &[SecurityWarning] {
        &self.security_warnings
    }

    /// Evaluates the effective JSON value for `key` (optionally scoped to `lang_id`).
    ///
    /// Scalars and arrays replace lower layers; JSON objects shallow-merge across layers
    /// (e.g. `files.exclude`, `workbench.colorCustomizations`).
    #[must_use]
    pub fn effective_value(&self, key: &str, lang_id: Option<&str>) -> Option<Value> {
        let mut acc: Option<Value> = None;

        if let Some(def) = self.defaults.get(key) {
            merge_layer(&mut acc, def);
        }
        if let Some(user_val) = self.user_top.get(key) {
            merge_layer(&mut acc, user_val);
        }
        if let Some(ws_val) = self.workspace_top.get(key) {
            merge_layer(&mut acc, ws_val);
        }

        if let Some(lang) = lang_id.map(normalize_lang_id) {
            if let Some(val) = self.user_lang.get(&lang).and_then(|m| m.get(key)) {
                merge_layer(&mut acc, val);
            }
            if let Some(val) = self.workspace_lang.get(&lang).and_then(|m| m.get(key)) {
                merge_layer(&mut acc, val);
            }
        }

        acc
    }

    /// Reports whether `key` was explicitly configured in `layer`.
    #[must_use]
    pub fn is_modified_in(&self, layer: SettingsLayer, key: &str) -> bool {
        match layer {
            SettingsLayer::Default => false,
            SettingsLayer::User => self.user_top.contains_key(key),
            SettingsLayer::Workspace => self.workspace_top.contains_key(key),
            SettingsLayer::LanguageOverride => {
                self.user_lang.values().any(|m| m.contains_key(key))
                    || self.workspace_lang.values().any(|m| m.contains_key(key))
            }
        }
    }

    /// Returns the highest-priority layer providing a value for `key`.
    #[must_use]
    pub fn layer_source(&self, key: &str, lang_id: Option<&str>) -> SettingsLayer {
        if let Some(lang) = lang_id.map(normalize_lang_id)
            && (self.workspace_lang.get(&lang).is_some_and(|m| m.contains_key(key))
                || self.user_lang.get(&lang).is_some_and(|m| m.contains_key(key)))
        {
            return SettingsLayer::LanguageOverride;
        }
        if self.workspace_top.contains_key(key) {
            return SettingsLayer::Workspace;
        }
        if self.user_top.contains_key(key) {
            return SettingsLayer::User;
        }
        SettingsLayer::Default
    }

    /// Exhaustive 1:1 typed accessor covering every `SettingSupportTier::WiredAndTested` key.
    ///
    /// Returns `None` for Tier B, Tier C, or unknown keys.
    #[must_use]
    pub fn get_typed_value(&self, key: &str, lang_id: Option<&str>) -> Option<TypedSettingValue> {
        let v = match key {
            // Text Editor (13)
            "editor.fontSize" => TypedSettingValue::Int(self.editor_font_size(lang_id)),
            "editor.lineHeight" => TypedSettingValue::Float(self.editor_line_height()),
            "editor.tabSize" => TypedSettingValue::Int(self.editor_tab_size(lang_id)),
            "editor.insertSpaces" => TypedSettingValue::Bool(self.editor_insert_spaces(lang_id)),
            "editor.wordWrap" => TypedSettingValue::String(self.editor_word_wrap(lang_id)),
            "editor.wordWrapColumn" => TypedSettingValue::Int(self.editor_word_wrap_column(lang_id)),
            "editor.cursorBlinking" => TypedSettingValue::String(self.editor_cursor_blinking(lang_id)),
            "editor.cursorStyle" => TypedSettingValue::String(self.editor_cursor_style(lang_id)),
            "editor.renderWhitespace" => TypedSettingValue::String(self.editor_render_whitespace(lang_id)),
            "editor.rulers" => TypedSettingValue::Json(self.effective_value(key, lang_id)?),
            "editor.formatOnSave" => TypedSettingValue::Bool(self.editor_format_on_save(lang_id)),
            "editor.lineNumbers" => TypedSettingValue::String(self.editor_line_numbers(lang_id)),
            "editor.inlayHints.enabled" => TypedSettingValue::String(self.string_or(key, lang_id, "on")),
            "editor.tokenColorCustomizations" => TypedSettingValue::Json(Value::Object(self.editor_token_color_customizations())),

            // Files (6)
            "files.autoSave" => TypedSettingValue::String(self.files_auto_save()),
            "files.autoSaveDelay" => TypedSettingValue::Int(self.files_auto_save_delay()),
            "files.trimTrailingWhitespace" => TypedSettingValue::Bool(self.bool_or(key, lang_id, false)),
            "files.insertFinalNewline" => TypedSettingValue::Bool(self.bool_or(key, lang_id, false)),
            "files.eol" => TypedSettingValue::String(self.string_or(key, lang_id, "auto")),
            "files.exclude" => TypedSettingValue::Json(Value::Object(self.files_exclude())),

            // Search (4)
            "search.exclude" => TypedSettingValue::Json(Value::Object(self.search_exclude())),
            "search.useIgnoreFiles" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "search.smartCase" => TypedSettingValue::Bool(self.bool_or(key, None, false)),
            "search.maxResults" => TypedSettingValue::Int(self.int_or(key, None, 20_000)),

            // Workbench (15)
            "workbench.colorTheme" => TypedSettingValue::String(self.workbench_color_theme()),
            "workbench.colorCustomizations" => TypedSettingValue::Json(Value::Object(self.workbench_color_customizations())),
            "workbench.editor.enablePreview" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "workbench.editor.closeEmptyGroups" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "workbench.editor.tabActionReserveSpace" => TypedSettingValue::Bool(self.workbench_tab_action_reserve_space()),
            "workbench.experimental.modernUI" => TypedSettingValue::Bool(self.workbench_modern_ui()),
            "workbench.experimental.modernUIEditorTabStyle" => TypedSettingValue::String(self.workbench_modern_ui_tab_style()),
            "workbench.experimental.modernUIUppercaseViewHeaders" => TypedSettingValue::Bool(self.workbench_modern_ui_uppercase_view_headers()),
            "workbench.activityBar.compact" => TypedSettingValue::Bool(self.workbench_activity_bar_compact()),
            "workbench.activityBar.location" => TypedSettingValue::String(self.workbench_activity_bar_location()),
            "workbench.sideBar.location" => TypedSettingValue::String(self.workbench_side_bar_location()),
            "workbench.panel.defaultLocation" => TypedSettingValue::String(self.workbench_panel_default_location()),
            "workbench.panel.alignment" => TypedSettingValue::String(self.workbench_panel_alignment()),
            "workbench.statusBar.visible" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "workbench.sizeCustomizations" => TypedSettingValue::Json(Value::Object(self.workbench_size_customizations())),

            // Window (3)
            "window.commandCenter" => TypedSettingValue::Bool(self.window_command_center()),
            "window.menuBarVisibility" => TypedSettingValue::String(self.window_menu_bar_visibility()),
            "window.density.layout" => TypedSettingValue::String(self.window_density_layout()),

            // Terminal (9)
            "terminal.integrated.fontSize" => TypedSettingValue::Int(self.terminal_font_size()),
            "terminal.integrated.lineHeight" => TypedSettingValue::Float(self.float_or(key, None, 1.2)),
            "terminal.integrated.scrollback" => TypedSettingValue::Int(self.int_or(key, None, 10_000)),
            "terminal.integrated.cursorStyle" => TypedSettingValue::String(self.string_or(key, None, "block")),
            "terminal.integrated.cursorBlinking" => TypedSettingValue::Bool(self.terminal_cursor_blinking()),
            "terminal.integrated.tabs.location" => TypedSettingValue::String(self.terminal_tabs_location()),
            "terminal.integrated.shell.osx" => TypedSettingValue::String(self.string_or(key, None, "")),
            "terminal.integrated.shell.linux" => TypedSettingValue::String(self.string_or(key, None, "")),
            "terminal.integrated.shell.windows" => TypedSettingValue::String(self.string_or(key, None, "")),

            // Git (3)
            "git.enabled" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "git.path" => TypedSettingValue::String(self.git_path()),
            "git.autorefresh" => TypedSettingValue::Bool(self.bool_or(key, None, true)),

            // Explorer (1)
            "explorer.confirmDelete" => TypedSettingValue::Bool(self.bool_or(key, None, true)),

            // Problems (2)
            "problems.visibility" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "problems.decorations.enabled" => TypedSettingValue::Bool(self.bool_or(key, None, true)),

            // LSP (1)
            "lsp.servers" => TypedSettingValue::Json(self.lsp_servers()),

            _ => return None,
        };
        Some(v)
    }

    // --- Convenience strongly-typed accessors ---
    /// Effective `editor.fontSize`.
    #[must_use] pub fn editor_font_size(&self, lang_id: Option<&str>) -> i64 { self.int_or("editor.fontSize", lang_id, 13) }
    /// Effective `editor.fontFamily`.
    #[must_use] pub fn editor_font_family(&self) -> String { self.string_or("editor.fontFamily", None, "Menlo, Monaco, 'Courier New', monospace") }
    /// Effective `editor.lineHeight`.
    #[must_use] pub fn editor_line_height(&self) -> f64 { self.float_or("editor.lineHeight", None, 0.0) }
    /// Effective `editor.tabSize`.
    #[must_use] pub fn editor_tab_size(&self, lang_id: Option<&str>) -> i64 { self.int_or("editor.tabSize", lang_id, 4) }
    /// Effective `editor.insertSpaces`.
    #[must_use] pub fn editor_insert_spaces(&self, lang_id: Option<&str>) -> bool { self.bool_or("editor.insertSpaces", lang_id, true) }
    /// Effective `editor.wordWrap`.
    #[must_use] pub fn editor_word_wrap(&self, lang_id: Option<&str>) -> String { self.string_or("editor.wordWrap", lang_id, "off") }
    /// Effective `editor.wordWrapColumn`.
    #[must_use] pub fn editor_word_wrap_column(&self, lang_id: Option<&str>) -> i64 { self.int_or("editor.wordWrapColumn", lang_id, 80) }
    /// Effective `editor.cursorBlinking`.
    #[must_use] pub fn editor_cursor_blinking(&self, lang_id: Option<&str>) -> String { self.string_or("editor.cursorBlinking", lang_id, "blink") }
    /// Effective `editor.cursorStyle`.
    #[must_use] pub fn editor_cursor_style(&self, lang_id: Option<&str>) -> String { self.string_or("editor.cursorStyle", lang_id, "line") }
    /// Effective `editor.renderWhitespace`.
    #[must_use] pub fn editor_render_whitespace(&self, lang_id: Option<&str>) -> String { self.string_or("editor.renderWhitespace", lang_id, "selection") }
    /// Effective `editor.formatOnSave`.
    #[must_use] pub fn editor_format_on_save(&self, lang_id: Option<&str>) -> bool { self.bool_or("editor.formatOnSave", lang_id, false) }
    /// Effective `editor.lineNumbers`.
    #[must_use] pub fn editor_line_numbers(&self, lang_id: Option<&str>) -> String { self.string_or("editor.lineNumbers", lang_id, "on") }
    /// Effective `files.autoSave`.
    #[must_use] pub fn files_auto_save(&self) -> String { self.string_or("files.autoSave", None, "off") }
    /// Effective `files.autoSaveDelay` in milliseconds.
    #[must_use] pub fn files_auto_save_delay(&self) -> i64 { self.int_or("files.autoSaveDelay", None, 1000) }
    /// Effective shallow-merged `files.exclude` map.
    #[must_use] pub fn files_exclude(&self) -> Map<String, Value> { self.effective_value("files.exclude", None).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    /// Effective shallow-merged `search.exclude` map.
    #[must_use] pub fn search_exclude(&self) -> Map<String, Value> { self.effective_value("search.exclude", None).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    /// Effective `workbench.colorTheme`.
    #[must_use] pub fn workbench_color_theme(&self) -> String { self.string_or("workbench.colorTheme", None, "Dark 2026") }
    /// Effective `workbench.iconTheme`.
    #[must_use] pub fn workbench_icon_theme(&self) -> String { self.string_or("workbench.iconTheme", None, "seti") }
    /// Effective shallow-merged `workbench.colorCustomizations` map.
    #[must_use] pub fn workbench_color_customizations(&self) -> Map<String, Value> { self.effective_value("workbench.colorCustomizations", None).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    /// Effective shallow-merged `editor.tokenColorCustomizations` map.
    #[must_use] pub fn editor_token_color_customizations(&self) -> Map<String, Value> { self.effective_value("editor.tokenColorCustomizations", None).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    /// Effective shallow-merged `workbench.sizeCustomizations` map.
    #[must_use] pub fn workbench_size_customizations(&self) -> Map<String, Value> { self.effective_value("workbench.sizeCustomizations", None).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
    /// Effective `workbench.experimental.modernUI`.
    #[must_use] pub fn workbench_modern_ui(&self) -> bool { self.bool_or("workbench.experimental.modernUI", None, true) }
    /// Effective `workbench.experimental.modernUIEditorTabStyle` (`"connected"` | `"pill"`).
    #[must_use] pub fn workbench_modern_ui_tab_style(&self) -> String { self.string_or("workbench.experimental.modernUIEditorTabStyle", None, "connected") }
    /// Effective `workbench.experimental.modernUIUppercaseViewHeaders`.
    #[must_use] pub fn workbench_modern_ui_uppercase_view_headers(&self) -> bool { self.bool_or("workbench.experimental.modernUIUppercaseViewHeaders", None, false) }
    /// Effective `workbench.editor.tabActionReserveSpace`.
    #[must_use] pub fn workbench_tab_action_reserve_space(&self) -> bool { self.bool_or("workbench.editor.tabActionReserveSpace", None, false) }
    /// Effective `workbench.activityBar.compact`.
    #[must_use] pub fn workbench_activity_bar_compact(&self) -> bool { self.bool_or("workbench.activityBar.compact", None, false) }
    /// Effective `workbench.activityBar.location` (`"default"` | `"top"` | `"bottom"` | `"hidden"`).
    #[must_use] pub fn workbench_activity_bar_location(&self) -> String { self.string_or("workbench.activityBar.location", None, "default") }
    /// Effective `workbench.sideBar.location` (`"left"` | `"right"`).
    #[must_use] pub fn workbench_side_bar_location(&self) -> String { self.string_or("workbench.sideBar.location", None, "left") }
    /// Effective `workbench.panel.defaultLocation` (`"bottom"` | `"top"` | `"left"` | `"right"`).
    #[must_use] pub fn workbench_panel_default_location(&self) -> String { self.string_or("workbench.panel.defaultLocation", None, "bottom") }
    /// Effective `workbench.panel.alignment` (`"center"` | `"justify"` | `"left"` | `"right"`).
    #[must_use] pub fn workbench_panel_alignment(&self) -> String { self.string_or("workbench.panel.alignment", None, "center") }
    /// Effective `window.commandCenter`.
    #[must_use] pub fn window_command_center(&self) -> bool { self.bool_or("window.commandCenter", None, true) }
    /// Effective `window.menuBarVisibility` (`"classic"` | `"compact"` | `"toggle"` | `"hidden"`).
    #[must_use] pub fn window_menu_bar_visibility(&self) -> String { self.string_or("window.menuBarVisibility", None, "classic") }
    /// Effective `window.density.layout`.
    #[must_use] pub fn window_density_layout(&self) -> String { self.string_or("window.density.layout", None, "default") }
    /// Effective `terminal.integrated.fontSize`.
    #[must_use] pub fn terminal_font_size(&self) -> i64 { self.int_or("terminal.integrated.fontSize", None, 13) }
    /// Effective `terminal.integrated.cursorBlinking`.
    #[must_use] pub fn terminal_cursor_blinking(&self) -> bool { self.bool_or("terminal.integrated.cursorBlinking", None, false) }
    /// Effective `terminal.integrated.tabs.location` (`"left"` | `"right"`).
    #[must_use] pub fn terminal_tabs_location(&self) -> String { self.string_or("terminal.integrated.tabs.location", None, "right") }
    /// Effective `git.path` (`Application` scope — User layer only).
    #[must_use] pub fn git_path(&self) -> String { self.string_or("git.path", None, "") }
    /// Effective `lsp.servers` (`Application` scope — User layer only).
    #[must_use] pub fn lsp_servers(&self) -> Value { self.object_or_empty("lsp.servers") }

    fn bool_or(&self, key: &str, lang_id: Option<&str>, fallback: bool) -> bool {
        self.effective_value(key, lang_id)
            .and_then(|v| v.as_bool())
            .unwrap_or(fallback)
    }

    fn int_or(&self, key: &str, lang_id: Option<&str>, fallback: i64) -> i64 {
        self.effective_value(key, lang_id)
            .and_then(|v| v.as_i64())
            .unwrap_or(fallback)
    }

    fn float_or(&self, key: &str, lang_id: Option<&str>, fallback: f64) -> f64 {
        self.effective_value(key, lang_id)
            .and_then(|v| v.as_f64())
            .unwrap_or(fallback)
    }

    fn string_or(&self, key: &str, lang_id: Option<&str>, fallback: &str) -> String {
        self.effective_value(key, lang_id)
            .and_then(|v| v.as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| fallback.to_owned())
    }

    fn object_or_empty(&self, key: &str) -> Value {
        self.effective_value(key, None)
            .filter(Value::is_object)
            .unwrap_or_else(|| Value::Object(Map::new()))
    }
}

/// Resolves `rscode`'s default user `settings.json` path (`$XDG_CONFIG_HOME/rscode/settings.json`
/// or platform config directory).
#[must_use]
pub fn default_user_settings_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("rscode").join("settings.json"));
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("rscode").join("settings.json"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("rscode")
                    .join("settings.json")
            })
    }
}

/// Resolves the host VS Code user `settings.json` path for read-only import.
///
/// Never writes to VS Code's configuration directory.
#[must_use]
pub fn vscode_user_settings_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Code")
                    .join("User")
                    .join("settings.json")
            })
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| {
                PathBuf::from(dir)
                    .join("Code")
                    .join("User")
                    .join("settings.json")
            })
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(PathBuf::from(xdg).join("Code").join("User").join("settings.json"));
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("Code")
                    .join("User")
                    .join("settings.json")
            })
    }
}

/// Reads and parses the host VS Code user `settings.json` strictly read-only.
///
/// Returns `Ok(None)` when the host VS Code settings file does not exist.
pub fn read_vscode_user_settings() -> Result<Option<Map<String, Value>>, SettingsError> {
    let Some(path) = vscode_user_settings_path() else {
        return Ok(None);
    };
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)?;
    parse_jsonc_object(&raw).map(Some)
}

fn split_language_overrides(
    raw: Map<String, Value>,
) -> (Map<String, Value>, BTreeMap<String, Map<String, Value>>) {
    let mut top = Map::new();
    let mut lang_overrides = BTreeMap::new();
    for (key, value) in raw {
        if let Some(inner) = key.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
            && let Value::Object(map) = value
        {
            let lang = normalize_lang_id(inner);
            let entry = lang_overrides.entry(lang).or_insert_with(Map::new);
            for (k, v) in map {
                entry.insert(k, v);
            }
            continue;
        }
        top.insert(key, value);
    }
    (top, lang_overrides)
}

fn normalize_lang_id(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase()
}

fn merge_layer(acc: &mut Option<Value>, incoming: &Value) {
    match (acc.as_mut(), incoming) {
        (Some(Value::Object(base)), Value::Object(overlay)) => {
            for (k, v) in overlay {
                base.insert(k.clone(), v.clone());
            }
        }
        _ => *acc = Some(incoming.clone()),
    }
}
