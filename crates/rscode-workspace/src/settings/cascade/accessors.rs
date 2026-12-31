//! Exhaustive typed setting accessors on [`ResolvedSettings`].

use serde_json::{Map, Value};

use super::{ResolvedSettings, TypedSettingValue};

/// Platform default monospace font size matching `Code - OSS 1.151.1`
/// (`src/vs/editor/common/config/fontInfo.ts:239` & `terminalConfiguration.ts:44`).
pub const DEFAULT_MONO_FONT_SIZE: i64 = if cfg!(target_os = "macos") { 12 } else { 14 };

/// Platform default editor font family matching `Code - OSS 1.151.1`
/// (`src/vs/editor/common/config/fontInfo.ts:222-236`).
pub const DEFAULT_EDITOR_FONT_FAMILY: &str = if cfg!(target_os = "macos") {
    "Menlo, Monaco, 'Courier New', monospace"
} else if cfg!(target_os = "windows") {
    "Consolas, 'Courier New', monospace"
} else {
    "'Droid Sans Mono', monospace"
};

impl ResolvedSettings {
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
            "editor.tokenColorCustomizations" => {
                TypedSettingValue::Json(Value::Object(self.editor_token_color_customizations()))
            }

            // Files (6)
            "files.autoSave" => TypedSettingValue::String(self.files_auto_save()),
            "files.autoSaveDelay" => TypedSettingValue::Int(self.files_auto_save_delay()),
            "files.autoSaveWorkspaceFilesOnly" => TypedSettingValue::Bool(self.files_auto_save_workspace_files_only()),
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
            "workbench.colorCustomizations" => {
                TypedSettingValue::Json(Value::Object(self.workbench_color_customizations()))
            }
            "workbench.editor.enablePreview" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "workbench.editor.closeEmptyGroups" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "workbench.editor.tabActionReserveSpace" => {
                TypedSettingValue::Bool(self.workbench_tab_action_reserve_space())
            }
            "workbench.experimental.modernUI" => TypedSettingValue::Bool(self.workbench_modern_ui()),
            "workbench.experimental.enableFrozenViews" => {
                TypedSettingValue::Bool(self.workbench_enable_frozen_views())
            }
            "workbench.experimental.modernUIEditorTabStyle" => {
                TypedSettingValue::String(self.workbench_modern_ui_tab_style())
            }
            "workbench.experimental.modernUIUppercaseViewHeaders" => {
                TypedSettingValue::Bool(self.workbench_modern_ui_uppercase_view_headers())
            }
            "workbench.activityBar.compact" => {
                TypedSettingValue::Bool(self.workbench_activity_bar_compact())
            }
            "workbench.activityBar.location" => {
                TypedSettingValue::String(self.workbench_activity_bar_location())
            }
            "workbench.sideBar.location" => {
                TypedSettingValue::String(self.workbench_side_bar_location())
            }
            "workbench.panel.defaultLocation" => {
                TypedSettingValue::String(self.workbench_panel_default_location())
            }
            "workbench.panel.alignment" => {
                TypedSettingValue::String(self.workbench_panel_alignment())
            }
            "workbench.statusBar.visible" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "workbench.sizeCustomizations" => {
                TypedSettingValue::Json(Value::Object(self.workbench_size_customizations()))
            }

            // Window (3)
            "window.commandCenter" => TypedSettingValue::Bool(self.window_command_center()),
            "window.menuBarVisibility" => {
                TypedSettingValue::String(self.window_menu_bar_visibility())
            }
            "window.density.layout" => TypedSettingValue::String(self.window_density_layout()),

            // Terminal (9)
            "terminal.integrated.fontSize" => TypedSettingValue::Int(self.terminal_font_size()),
            "terminal.integrated.lineHeight" => TypedSettingValue::Float(self.float_or(key, None, 1.2)),
            "terminal.integrated.scrollback" => TypedSettingValue::Int(self.int_or(key, None, 10_000)),
            "terminal.integrated.cursorStyle" => {
                TypedSettingValue::String(self.string_or(key, None, "block"))
            }
            "terminal.integrated.cursorBlinking" => {
                TypedSettingValue::Bool(self.terminal_cursor_blinking())
            }
            "terminal.integrated.tabs.location" => {
                TypedSettingValue::String(self.terminal_tabs_location())
            }
            "terminal.integrated.shell.osx" => TypedSettingValue::String(self.string_or(key, None, "")),
            "terminal.integrated.shell.linux" => TypedSettingValue::String(self.string_or(key, None, "")),
            "terminal.integrated.shell.windows" => {
                TypedSettingValue::String(self.string_or(key, None, ""))
            }

            // Git (3)
            "git.enabled" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "git.path" => TypedSettingValue::String(self.git_path()),
            "git.autorefresh" => TypedSettingValue::Bool(self.bool_or(key, None, true)),

            // Explorer (2)
            "explorer.confirmDelete" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "explorer.compactFolders" => TypedSettingValue::Bool(self.explorer_compact_folders()),

            // Local History (5)
            "workbench.localHistory.enabled" => TypedSettingValue::Bool(self.local_history_enabled()),
            "workbench.localHistory.mergeWindow" => {
                TypedSettingValue::Int(self.local_history_merge_window())
            }
            "workbench.localHistory.maxFileEntries" => {
                TypedSettingValue::Int(self.local_history_max_file_entries())
            }
            "workbench.localHistory.maxFileSize" => {
                TypedSettingValue::Int(self.local_history_max_file_size())
            }
            "workbench.localHistory.exclude" => {
                TypedSettingValue::Json(Value::Object(self.local_history_exclude()))
            }

            // Problems (2)
            "problems.visibility" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "problems.decorations.enabled" => TypedSettingValue::Bool(self.bool_or(key, None, true)),
            "editor.minimap.enabled" => TypedSettingValue::Bool(self.bool_or(key, None, true)),

            // LSP (1)
            "lsp.servers" => TypedSettingValue::Json(self.lsp_servers()),

            _ => return None,
        };
        Some(v)
    }

    /// Effective `editor.fontSize`.
    #[must_use]
    pub fn editor_font_size(&self, lang_id: Option<&str>) -> i64 {
        self.int_or("editor.fontSize", lang_id, DEFAULT_MONO_FONT_SIZE)
    }
    /// Effective `editor.fontFamily`.
    #[must_use]
    pub fn editor_font_family(&self) -> String {
        self.string_or("editor.fontFamily", None, DEFAULT_EDITOR_FONT_FAMILY)
    }
    /// Effective `editor.lineHeight`.
    #[must_use]
    pub fn editor_line_height(&self) -> f64 {
        self.float_or("editor.lineHeight", None, 0.0)
    }
    /// Effective `editor.tabSize`.
    #[must_use]
    pub fn editor_tab_size(&self, lang_id: Option<&str>) -> i64 {
        self.int_or("editor.tabSize", lang_id, 4)
    }
    /// Effective `editor.insertSpaces`.
    #[must_use]
    pub fn editor_insert_spaces(&self, lang_id: Option<&str>) -> bool {
        self.bool_or("editor.insertSpaces", lang_id, true)
    }
    /// Effective `editor.wordWrap`.
    #[must_use]
    pub fn editor_word_wrap(&self, lang_id: Option<&str>) -> String {
        self.string_or("editor.wordWrap", lang_id, "off")
    }
    /// Effective `editor.wordWrapColumn`.
    #[must_use]
    pub fn editor_word_wrap_column(&self, lang_id: Option<&str>) -> i64 {
        self.int_or("editor.wordWrapColumn", lang_id, 80)
    }
    /// Effective `editor.cursorBlinking`.
    #[must_use]
    pub fn editor_cursor_blinking(&self, lang_id: Option<&str>) -> String {
        self.string_or("editor.cursorBlinking", lang_id, "blink")
    }
    /// Effective `editor.cursorStyle`.
    #[must_use]
    pub fn editor_cursor_style(&self, lang_id: Option<&str>) -> String {
        self.string_or("editor.cursorStyle", lang_id, "line")
    }
    /// Effective `editor.renderWhitespace`.
    #[must_use]
    pub fn editor_render_whitespace(&self, lang_id: Option<&str>) -> String {
        self.string_or("editor.renderWhitespace", lang_id, "selection")
    }
    /// Effective `editor.formatOnSave`.
    #[must_use]
    pub fn editor_format_on_save(&self, lang_id: Option<&str>) -> bool {
        self.bool_or("editor.formatOnSave", lang_id, false)
    }
    /// Effective `editor.lineNumbers`.
    #[must_use]
    pub fn editor_line_numbers(&self, lang_id: Option<&str>) -> String {
        self.string_or("editor.lineNumbers", lang_id, "on")
    }
    /// Effective `files.autoSave`.
    #[must_use]
    pub fn files_auto_save(&self) -> String {
        self.string_or("files.autoSave", None, "off")
    }
    /// Effective `files.autoSaveDelay` in milliseconds.
    #[must_use]
    pub fn files_auto_save_delay(&self) -> i64 {
        self.int_or("files.autoSaveDelay", None, 1000)
    }
    /// Effective `files.autoSaveWorkspaceFilesOnly`.
    #[must_use]
    pub fn files_auto_save_workspace_files_only(&self) -> bool {
        self.bool_or("files.autoSaveWorkspaceFilesOnly", None, false)
    }
    /// Effective shallow-merged `files.exclude` map.
    #[must_use]
    pub fn files_exclude(&self) -> Map<String, Value> {
        self.effective_value("files.exclude", None)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }
    /// Effective shallow-merged `search.exclude` map.
    #[must_use]
    pub fn search_exclude(&self) -> Map<String, Value> {
        self.effective_value("search.exclude", None)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }
    /// Effective `workbench.colorTheme`.
    #[must_use]
    pub fn workbench_color_theme(&self) -> String {
        self.string_or("workbench.colorTheme", None, "Dark 2026")
    }
    /// Effective `workbench.iconTheme`.
    #[must_use]
    pub fn workbench_icon_theme(&self) -> String {
        self.string_or("workbench.iconTheme", None, "seti")
    }
    /// Effective shallow-merged `workbench.colorCustomizations` map.
    #[must_use]
    pub fn workbench_color_customizations(&self) -> Map<String, Value> {
        self.effective_value("workbench.colorCustomizations", None)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }
    /// Effective shallow-merged `editor.tokenColorCustomizations` map.
    #[must_use]
    pub fn editor_token_color_customizations(&self) -> Map<String, Value> {
        self.effective_value("editor.tokenColorCustomizations", None)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }
    /// Effective shallow-merged `workbench.sizeCustomizations` map.
    #[must_use]
    pub fn workbench_size_customizations(&self) -> Map<String, Value> {
        self.effective_value("workbench.sizeCustomizations", None)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }
    /// Effective `workbench.experimental.modernUI`.
    #[must_use]
    pub fn workbench_modern_ui(&self) -> bool {
        self.bool_or("workbench.experimental.modernUI", None, true)
    }
    /// Effective `workbench.experimental.enableFrozenViews`.
    #[must_use]
    pub fn workbench_enable_frozen_views(&self) -> bool {
        self.bool_or("workbench.experimental.enableFrozenViews", None, false)
    }
    /// Effective `workbench.experimental.modernUIEditorTabStyle` (`"connected"` | `"pill"`).
    #[must_use]
    pub fn workbench_modern_ui_tab_style(&self) -> String {
        self.string_or("workbench.experimental.modernUIEditorTabStyle", None, "pill")
    }
    /// Effective `workbench.experimental.modernUIUppercaseViewHeaders`.
    #[must_use]
    pub fn workbench_modern_ui_uppercase_view_headers(&self) -> bool {
        self.bool_or("workbench.experimental.modernUIUppercaseViewHeaders", None, false)
    }
    /// Effective `workbench.editor.tabActionReserveSpace`.
    #[must_use]
    pub fn workbench_tab_action_reserve_space(&self) -> bool {
        self.bool_or("workbench.editor.tabActionReserveSpace", None, false)
    }
    /// Effective `workbench.activityBar.compact`.
    #[must_use]
    pub fn workbench_activity_bar_compact(&self) -> bool {
        self.bool_or("workbench.activityBar.compact", None, false)
    }
    /// Effective `workbench.activityBar.location` (`"default"` | `"top"` | `"bottom"` | `"hidden"`).
    #[must_use]
    pub fn workbench_activity_bar_location(&self) -> String {
        self.string_or("workbench.activityBar.location", None, "default")
    }
    /// Effective `workbench.sideBar.location` (`"left"` | `"right"`).
    #[must_use]
    pub fn workbench_side_bar_location(&self) -> String {
        self.string_or("workbench.sideBar.location", None, "left")
    }
    /// Effective `workbench.panel.defaultLocation` (`"bottom"` | `"top"` | `"left"` | `"right"`).
    #[must_use]
    pub fn workbench_panel_default_location(&self) -> String {
        self.string_or("workbench.panel.defaultLocation", None, "bottom")
    }
    /// Effective `workbench.panel.alignment` (`"center"` | `"justify"` | `"left"` | `"right"`).
    #[must_use]
    pub fn workbench_panel_alignment(&self) -> String {
        self.string_or("workbench.panel.alignment", None, "center")
    }
    /// Effective `window.commandCenter`.
    #[must_use]
    pub fn window_command_center(&self) -> bool {
        self.bool_or("window.commandCenter", None, true)
    }
    /// Effective `window.menuBarVisibility` (`"classic"` | `"compact"` | `"toggle"` | `"hidden"`).
    #[must_use]
    pub fn window_menu_bar_visibility(&self) -> String {
        self.string_or("window.menuBarVisibility", None, "classic")
    }
    /// Effective `window.density.layout`.
    #[must_use]
    pub fn window_density_layout(&self) -> String {
        self.string_or("window.density.layout", None, "default")
    }
    /// Effective `terminal.integrated.fontSize`.
    #[must_use]
    pub fn terminal_font_size(&self) -> i64 {
        self.int_or("terminal.integrated.fontSize", None, DEFAULT_MONO_FONT_SIZE)
    }
    /// Effective `terminal.integrated.cursorBlinking`.
    #[must_use]
    pub fn terminal_cursor_blinking(&self) -> bool {
        self.bool_or("terminal.integrated.cursorBlinking", None, false)
    }
    /// Effective `terminal.integrated.tabs.location` (`"left"` | `"right"`).
    #[must_use]
    pub fn terminal_tabs_location(&self) -> String {
        self.string_or("terminal.integrated.tabs.location", None, "right")
    }
    /// Effective `explorer.compactFolders` (default `true`).
    #[must_use]
    pub fn explorer_compact_folders(&self) -> bool {
        self.bool_or("explorer.compactFolders", None, true)
    }
    /// Effective `workbench.localHistory.enabled` (default `true`).
    #[must_use]
    pub fn local_history_enabled(&self) -> bool {
        self.bool_or("workbench.localHistory.enabled", None, true)
    }
    /// Effective `workbench.localHistory.mergeWindow` in seconds (default `10`).
    #[must_use]
    pub fn local_history_merge_window(&self) -> i64 {
        self.int_or("workbench.localHistory.mergeWindow", None, 10)
    }
    /// Effective `workbench.localHistory.maxFileEntries` per file (default `50`).
    #[must_use]
    pub fn local_history_max_file_entries(&self) -> i64 {
        self.int_or("workbench.localHistory.maxFileEntries", None, 50)
    }
    /// Effective `workbench.localHistory.maxFileSize` in KB (default `256`).
    #[must_use]
    pub fn local_history_max_file_size(&self) -> i64 {
        self.int_or("workbench.localHistory.maxFileSize", None, 256)
    }
    /// Effective `workbench.localHistory.exclude` glob map.
    #[must_use]
    pub fn local_history_exclude(&self) -> Map<String, Value> {
        self.effective_value("workbench.localHistory.exclude", None)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_else(default_local_history_exclude)
    }
    /// Effective `git.path` (`Application` scope — User layer only).
    #[must_use]
    pub fn git_path(&self) -> String {
        self.string_or("git.path", None, "")
    }
    /// Effective `lsp.servers` (`Application` scope — User layer only).
    #[must_use]
    pub fn lsp_servers(&self) -> Value {
        self.object_or_empty("lsp.servers")
    }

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

fn default_local_history_exclude() -> Map<String, Value> {
    let mut map = Map::new();
    for pat in [
        "**/.git/objects/**",
        "**/.git/subtree-cache/**",
        "**/node_modules/*/**",
        "**/.hg/store/**",
        "**/target/**",
    ] {
        map.insert(pat.to_owned(), Value::Bool(true));
    }
    map
}
