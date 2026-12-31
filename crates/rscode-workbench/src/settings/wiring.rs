//! `WorkbenchApp` hot-rewiring entry points for `ResolvedSettings`, background settings
//! watcher attachment, auto-save lifecycle, scroll clamping, and Explorer delete confirmation.

use std::path::{Path, PathBuf};
use std::time::Instant;

use rscode_syntax::LanguageId;
use rscode_workspace::{ResolvedSettings, SettingsError, SettingsWatcher, TypedSettingValue};

use crate::editor_canvas::EditorLayout;
use super::runtime::{
    AutoSaveMode, EffectiveEditorSettings, EffectiveTerminalSettings, language_id_to_setting_key,
};
use crate::{WorkbenchApp, editor_canvas};

const ALL_LANGUAGES: [LanguageId; 12] = [
    LanguageId::Rust,
    LanguageId::TypeScript,
    LanguageId::Tsx,
    LanguageId::JavaScript,
    LanguageId::Python,
    LanguageId::Toml,
    LanguageId::Json,
    LanguageId::Markdown,
    LanguageId::Bash,
    LanguageId::Css,
    LanguageId::Html,
    LanguageId::PlainText,
];

impl WorkbenchApp {
    /// Returns the immutable 4-layer [`ResolvedSettings`] snapshot currently active.
    #[must_use]
    pub fn resolved_settings(&self) -> &ResolvedSettings {
        &self.resolved_settings
    }

    /// Returns the monotonic settings revision (bumped on every `apply_resolved_settings` call).
    #[must_use]
    pub fn settings_revision(&self) -> u64 {
        self.settings_revision
    }

    /// Returns the cached effective editor settings for `lang` (zero allocation, `O(1)`).
    #[must_use]
    pub fn editor_settings_for_lang(&self, lang: LanguageId) -> &EffectiveEditorSettings {
        self.lang_editor_settings
            .get(&lang)
            .unwrap_or(&self.default_editor_settings)
    }

    /// Returns the cached effective editor settings for the active buffer (or defaults).
    #[must_use]
    pub fn active_editor_settings(&self) -> &EffectiveEditorSettings {
        self.active_buffer_entry()
            .map(|e| self.editor_settings_for_lang(e.language))
            .unwrap_or(&self.default_editor_settings)
    }

    /// Returns the cached effective integrated terminal settings.
    #[must_use]
    pub fn terminal_settings(&self) -> &EffectiveTerminalSettings {
        &self.terminal_settings
    }

    /// Enables or disables `editor.formatOnSave` at runtime across default and cached language settings.
    pub fn set_format_on_save(&mut self, enabled: bool) {
        self.settings.format_on_save = enabled;
        self.default_editor_settings.format_on_save = enabled;
        for eff in self.lang_editor_settings.values_mut() {
            eff.format_on_save = enabled;
        }
    }

    /// Returns the active [`AutoSaveMode`] derived from `files.autoSave` and `files.autoSaveDelay`.
    #[must_use]
    pub fn auto_save_mode(&self) -> AutoSaveMode {
        self.auto_save.mode()
    }

    /// Parses JSONC `User` and `Workspace` settings layers and hot-rewires the entire workbench.
    pub fn apply_settings_jsonc(
        &mut self,
        user_jsonc: Option<&str>,
        workspace_jsonc: Option<&str>,
    ) -> Result<(), SettingsError> {
        let resolved = ResolvedSettings::from_jsonc_layers(user_jsonc, workspace_jsonc)?;
        self.apply_resolved_settings(resolved);
        Ok(())
    }

    /// Hot-rewires editor, Diff, cursor blink, auto-save, index/search filters, terminal,
    /// explorer, git, and problems subsystems from an immutable [`ResolvedSettings`] snapshot.
    pub fn apply_resolved_settings(&mut self, resolved: ResolvedSettings) {
        if resolved.workbench_enable_frozen_views() {
            self.view_containers.enable_frozen_views();
            let tree_ids = self.ext_ui.tree_views.iter().map(|view| view.view_id.clone()).collect::<Vec<_>>();
            self.view_containers.sync_extension_trees(&tree_ids);
        } else {
            if self.view_containers.active_primary.is_frozen() {
                self.view_containers.set_active(&crate::view_containers::ViewContainerId::Explorer);
                self.activity_view = crate::ActivityView::Explorer;
            }
            if self.view_containers.active_secondary.as_ref().is_some_and(|id| id.is_frozen()) {
                self.view_containers.active_secondary = None;
                self.auxiliary_bar_visible = false;
            }
            if self.view_containers.active_panel.is_frozen() {
                self.view_containers.set_active(&crate::view_containers::ViewContainerId::Terminal);
                self.panel_tab = crate::PanelTab::Terminal;
                self.terminal_focused = true;
            }
        }
        let default_eff = EffectiveEditorSettings::from_resolved(&resolved, None);
        let mut lang_map = std::collections::HashMap::with_capacity(ALL_LANGUAGES.len());
        for lang in ALL_LANGUAGES {
            let key = language_id_to_setting_key(lang);
            lang_map.insert(lang, EffectiveEditorSettings::from_resolved(&resolved, Some(key)));
        }
        let term_eff = EffectiveTerminalSettings::from_resolved(&resolved);

        self.settings.format_on_save = default_eff.format_on_save;
        self.cursor_blink.set_editor_blinking(default_eff.cursor_blinking);
        self.cursor_blink.set_terminal_blinking(term_eff.cursor_blinking);
        self.auto_save.set_mode(AutoSaveMode::from_resolved(&resolved));

        self.workbench_enable_preview = match resolved.get_typed_value("workbench.editor.enablePreview", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.close_empty_groups = match resolved.get_typed_value("workbench.editor.closeEmptyGroups", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.status_bar_visible = match resolved.get_typed_value("workbench.statusBar.visible", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.explorer_confirm_delete = match resolved.get_typed_value("explorer.confirmDelete", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let compact_folders = resolved.explorer_compact_folders();
        if self.explorer_panes.ux.compact_folders != compact_folders {
            self.explorer_panes.ux.compact_folders = compact_folders;
            self.explorer_panes.ux.invalidate_filter_cache();
        }
        self.timeline_state
            .local_history_mut()
            .set_config(rscode_workspace::LocalHistoryConfig::from_resolved(&resolved));
        self.git_enabled = match resolved.get_typed_value("git.enabled", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.git_autorefresh = match resolved.get_typed_value("git.autorefresh", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let git_path = resolved.git_path();
        let next_git_program = if git_path.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(git_path.trim()))
        };
        self.git_program = next_git_program.clone();
        if !self.git_enabled {
            self.git_scm_worker = None;
        } else if let Some(worker) = &self.git_scm_worker {
            worker.set_autorefresh(self.git_autorefresh);
            worker.set_git_program(next_git_program);
        }
        self.problems_visibility = match resolved.get_typed_value("problems.visibility", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.problems_decorations_enabled =
            match resolved.get_typed_value("problems.decorations.enabled", None) {
                Some(TypedSettingValue::Bool(b)) => b,
                _ => true,
            };
        if let Ok(overrides) = serde_json::from_value::<
            std::collections::HashMap<String, super::LspServerOverride>,
        >(resolved.lsp_servers())
        {
            self.settings.lsp_servers = overrides;
        }

        // Hot-rewire `workbench.colorTheme`, `workbench.colorCustomizations`,
        // and `editor.tokenColorCustomizations`.
        let prev_had_theme_override = self
            .resolved_settings
            .is_modified_in(rscode_workspace::SettingsLayer::User, "workbench.colorTheme")
            || self.resolved_settings.is_modified_in(
                rscode_workspace::SettingsLayer::Workspace,
                "workbench.colorTheme",
            );
        let next_has_theme_override = resolved
            .is_modified_in(rscode_workspace::SettingsLayer::User, "workbench.colorTheme")
            || resolved.is_modified_in(
                rscode_workspace::SettingsLayer::Workspace,
                "workbench.colorTheme",
            );
        // An older worker or watcher snapshot must not undo a newer optimistic selection.
        let pending = |key| self.settings_io_worker.as_ref().is_some_and(|w| w.is_pending(key));
        let next_base_theme_id = if pending("workbench.colorTheme") {
            self.committed_theme_id.clone()
        } else if next_has_theme_override || prev_had_theme_override {
            resolved.workbench_color_theme()
        } else {
            self.active_theme_id.clone()
        };
        let color_cust_map = resolved.workbench_color_customizations();
        let token_cust_map = resolved.editor_token_color_customizations();
        let has_color_cust = !color_cust_map.is_empty();
        let has_token_cust = !token_cust_map.is_empty();
        let color_cust_val = has_color_cust.then_some(serde_json::Value::Object(color_cust_map));
        let token_cust_val = has_token_cust.then_some(serde_json::Value::Object(token_cust_map));
        if let Some(base_pkg) = self.theme_registry.get(&next_base_theme_id).cloned() {
            let next_pkg = base_pkg.with_customizations(
                color_cust_val.as_ref(),
                token_cust_val.as_ref(),
            );
            if self.committed_theme_id != next_pkg.id
                && (next_has_theme_override || prev_had_theme_override)
            {
                self.committed_theme_id = next_pkg.id.clone();
                self.settings.color_theme = next_pkg.id.clone();
            }
            let theme_changed = self.active_theme_id != next_pkg.id
                || self.is_dark_theme != next_pkg.is_dark
                || self.colors != next_pkg.colors
                || self.active_theme.syntax_table != next_pkg.syntax_table;
            if theme_changed {
                self.active_theme_id = next_pkg.id.clone();
                self.colors = next_pkg.colors.clone();
                self.is_dark_theme = next_pkg.is_dark;
                self.active_theme = next_pkg;
                self.theme_dirty = true;
            }
        }

        if !pending("window.density.layout") {
            self.shell_metrics = crate::shell_metrics::ShellMetrics::from_resolved(&resolved);
        }
        let modern_ui = self.shell_metrics.mode != crate::shell_metrics::ShellMode::Classic;
        if self.theme_dirty || self.vsc_palette.modern_ui != modern_ui {
            self.vsc_palette =
                crate::vsc_ui::VscPalette::from_workbench_colors(&self.colors, modern_ui);
            self.theme_dirty = true;
        }
        self.activity_bar_location = crate::layout::ActivityBarLocation::parse(
            &resolved.workbench_activity_bar_location(),
        );
        if !pending("workbench.sideBar.location") {
            self.side_bar_location =
                crate::layout::SideBarLocation::parse(&resolved.workbench_side_bar_location());
        }
        // Moving the panel changes runtime layout. An unrelated settings write
        // (for example moving the side bar) must not reapply the startup defaults.
        let changed = |key| self.resolved_settings.effective_value(key, None) != resolved.effective_value(key, None);
        if changed("workbench.panel.defaultLocation") {
            self.panel_location =
                crate::layout::PanelLocation::parse(&resolved.workbench_panel_default_location());
        }
        if changed("workbench.panel.alignment") && !pending("workbench.panel.alignment") {
            self.panel_alignment =
                crate::layout::PanelAlignment::parse(&resolved.workbench_panel_alignment());
        }
        if !pending("workbench.panel.showLabels") {
            self.view_containers.panel_bar.icons = resolved.effective_value("workbench.panel.showLabels", None)
                .and_then(|v| v.as_bool()) == Some(false);
        }
        if self.theme_dirty {
            self.refresh_terminal_palettes();
        }
        self.window_command_center = resolved.window_command_center();
        self.menu_bar_visibility =
            crate::menubar::MenuBarVisibility::parse(&resolved.window_menu_bar_visibility());

        let use_ignore_files = match resolved.get_typed_value("search.useIgnoreFiles", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let files_exclude = resolved.files_exclude();
        if let Some(index) = &mut self.workspace_index {
            let _ = index.set_exclude_filters(&files_exclude, use_ignore_files);
        }

        self.settings_editor.user_raw = resolved.user_raw().clone();
        self.settings_editor.workspace_raw = resolved.workspace_raw().clone();
        self.settings_editor.mark_dirty();

        self.default_editor_settings = default_eff;
        self.lang_editor_settings = lang_map;
        self.terminal_settings = term_eff;
        self.shell_preferences = crate::shell_metrics::ShellPreferences::from_resolved(&resolved);
        self.resolved_settings = resolved;
        self.settings_revision = self.settings_revision.wrapping_add(1).max(1);
        self.clamp_all_scroll_bounds();
        self.sync_active_metadata();
    }

    /// Attaches an off-thread [`SettingsWatcher`] monitoring `user_path` and
    /// `<workspace_root>/.vscode/settings.json` (zero disk I/O inside `ui()`).
    pub fn attach_settings_watcher(
        &mut self,
        user_path: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
    ) {
        let watcher = SettingsWatcher::spawn(user_path, workspace_root, self.make_wake_cb());
        watcher.trigger_reload();
        self.settings_watcher = Some(watcher);
    }

    /// Clamps scroll offsets across all open editor tab views and Diff tabs after font/line-height changes.
    pub fn clamp_all_scroll_bounds(&mut self) {
        let default_lh = self.default_editor_settings.render.line_height;
        for view in self.tab_views.values_mut() {
            let max_y = (view.last_rect.h * 100.0).max(0.0);
            view.scroll_y = view.scroll_y.clamp(0.0, max_y);
            view.scroll_x = view.scroll_x.max(0.0);
        }
        for diff_state in self.diff_tabs.values_mut() {
            let lh = self
                .path_to_buffer
                .get(&diff_state.rel_path)
                .and_then(|id| self.buffers.get(id))
                .map_or(default_lh, |e| {
                    self.lang_editor_settings
                        .get(&e.language)
                        .unwrap_or(&self.default_editor_settings)
                        .render
                        .line_height
                });
            diff_state.clamp_scroll(lh);
        }
        if let Some(entry) = self.active_buffer_entry() {
            let layout = EditorLayout::compute_with_metrics(
                entry.buffer.line_count(),
                self.last_cell_width,
                self.editor_settings_for_lang(entry.language).render.line_height,
                self.editor_settings_for_lang(entry.language).render.line_numbers,
            );
            let _ = layout;
        }
    }

    /// Saves all currently dirty open buffers (used by `files.autoSave = "onWindowChange"`).
    pub fn save_all_dirty_buffers(&mut self) -> usize {
        let dirty_ids: Vec<_> = self
            .buffers
            .iter()
            .filter(|(_, e)| e.buffer.is_dirty())
            .map(|(&id, _)| id)
            .collect();
        let mut count = 0_usize;
        for id in dirty_ids {
            if self.save_buffer_by_id(id) {
                count += 1;
            }
        }
        count
    }

    /// Triggers saving due `afterDelay` buffers at synthetic timestamp `now` (for deterministic tests).
    pub fn flush_auto_save_at(&mut self, now: Instant) -> usize {
        let mut due = Vec::new();
        self.auto_save.drain_due(now, &mut due);
        let mut saved = 0_usize;
        for buf_id in due {
            if self.buffers.get(&buf_id).is_some_and(|e| e.buffer.is_dirty())
                && self.save_buffer_by_id(buf_id)
            {
                saved += 1;
            }
        }
        saved
    }

    /// Records a synthetic edit time for `buf_id` in tests verifying `files.autoSave = "afterDelay"`.
    pub fn schedule_auto_save_for_test(&mut self, buf_id: rscode_core::BufferId, at: Instant) {
        self.auto_save.on_buffer_edited(buf_id, at);
    }

    /// Applies an [`rscode_core::EditCommand`] to the active buffer in integration tests.
    pub fn apply_edit_for_test(&mut self, cmd: rscode_core::EditCommand) -> bool {
        self.apply_editor_command(cmd)
    }

    /// Executes a pending Explorer delete confirmed by the user.
    pub fn confirm_explorer_delete(&mut self) -> bool {
        let Some(rel_path) = self.pending_explorer_delete.take() else {
            return false;
        };
        self.execute_explorer_delete(&rel_path)
    }

    /// Cancels a pending Explorer delete confirmation.
    pub fn cancel_explorer_delete(&mut self) {
        self.pending_explorer_delete = None;
    }

    /// Moves `rel_path` to OS trash (or removes from seeded workspace) and closes its tabs.
    pub(crate) fn execute_explorer_delete(&mut self, rel_path: &Path) -> bool {
        if let Some(index) = &mut self.workspace_index {
            match index.move_to_trash(rel_path) {
                Ok(()) => {
                    self.close_tabs_for_path(rel_path);
                    self.last_settings_error = None;
                    self.refresh_git_scm();
                    true
                }
                Err(err) => {
                    self.last_settings_error = Some(err.to_string());
                    false
                }
            }
        } else {
            self.explorer_nodes.retain(|n| n.rel_path != rel_path);
            self.close_tabs_for_path(rel_path);
            true
        }
    }

    /// Dispatches a simulated Explorer `MoveToTrash` action (used by behavioral tests).
    pub fn trigger_explorer_delete_for_test(&mut self, rel_path: PathBuf) {
        if self.explorer_confirm_delete {
            self.pending_explorer_delete = Some(rel_path);
        } else {
            let _ = self.execute_explorer_delete(&rel_path);
        }
    }

    /// Returns the active editor's `WordWrapMode` and computed wrap columns for `viewport_code_w`.
    #[must_use]
    pub fn active_wrap_columns(&self, viewport_code_w: f32) -> Option<u32> {
        let mode = self.active_editor_settings().render.word_wrap;
        editor_canvas::effective_wrap_columns(mode, viewport_code_w, self.last_cell_width)
    }

    /// Live-previews a theme by ID across all 6 workbench zones without writing to disk.
    pub fn preview_theme(&mut self, theme_id: &str) -> bool {
        let Some(base_pkg) = self.theme_registry.get(theme_id).cloned() else {
            return false;
        };
        let color_cust_map = self.resolved_settings.workbench_color_customizations();
        let token_cust_map = self.resolved_settings.editor_token_color_customizations();
        let color_cust_val = (!color_cust_map.is_empty())
            .then_some(serde_json::Value::Object(color_cust_map));
        let token_cust_val = (!token_cust_map.is_empty())
            .then_some(serde_json::Value::Object(token_cust_map));
        let pkg = base_pkg.with_customizations(color_cust_val.as_ref(), token_cust_val.as_ref());
        if self.active_theme_id != pkg.id
            || self.is_dark_theme != pkg.is_dark
            || self.colors != pkg.colors
            || self.active_theme.syntax_table != pkg.syntax_table
        {
            self.active_theme_id = pkg.id.clone();
            self.colors = pkg.colors.clone();
            self.is_dark_theme = pkg.is_dark;
            self.active_theme = pkg;
            let modern_ui = self.shell_metrics.mode != crate::shell_metrics::ShellMode::Classic;
            self.vsc_palette =
                crate::vsc_ui::VscPalette::from_workbench_colors(&self.colors, modern_ui);
            self.theme_dirty = true;
            self.refresh_terminal_palettes();
        }
        true
    }

    /// Commits a theme by ID and persists `"workbench.colorTheme"` via lossless JSONC CST
    /// (preserving all comments, `[lang]` overrides, and unrelated settings).
    pub fn commit_theme(&mut self, theme_id: &str) -> bool {
        if !self.preview_theme(theme_id) {
            return false;
        }
        self.committed_theme_id = theme_id.to_owned();
        self.settings.color_theme = self.committed_theme_id.clone();
        if self.settings_path.is_some() {
            if self.in_ui_frame {
                self.enqueue_setting_mutation(
                    crate::settings_editor::SettingsScopeTab::User,
                    None,
                    "workbench.colorTheme".to_owned(),
                    Some(serde_json::Value::String(self.committed_theme_id.clone())),
                );
            } else {
                match self.mutate_setting_in_scope(
                    crate::settings_editor::SettingsScopeTab::User,
                    None,
                    "workbench.colorTheme",
                    Some(serde_json::Value::String(self.committed_theme_id.clone())),
                ) {
                    Ok(()) => self.last_settings_error = None,
                    Err(err) => self.last_settings_error = Some(err),
                }
            }
        }
        true
    }

    /// Applies `files.exclude`, `search.exclude`, `search.useIgnoreFiles`, `search.smartCase`,
    /// and `search.maxResults` to a [`rscode_workspace::ProjectSearchQuery`].
    pub(crate) fn apply_search_settings_to_query(
        &self,
        query: &mut rscode_workspace::ProjectSearchQuery,
    ) {
        if self.search_view.use_exclude_settings {
            let files_excl = self.resolved_settings.files_exclude();
            let search_excl = self.resolved_settings.search_exclude();
            query.exclude_globs =
                rscode_workspace::search::merge_exclude_patterns(&query.exclude_globs, &files_excl);
            query.exclude_globs =
                rscode_workspace::search::merge_exclude_patterns(&query.exclude_globs, &search_excl);
            query.use_ignore_files = match self
                .resolved_settings
                .get_typed_value("search.useIgnoreFiles", None)
            {
                Some(TypedSettingValue::Bool(b)) => b,
                _ => true,
            };
        } else {
            query.use_ignore_files = false;
        }
        let smart_case = match self
            .resolved_settings
            .get_typed_value("search.smartCase", None)
        {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => false,
        };
        if smart_case && !self.search_view.case_sensitive {
            query.case_sensitive = query.pattern.chars().any(char::is_uppercase);
        }
        if let Some(TypedSettingValue::Int(max)) = self
            .resolved_settings
            .get_typed_value("search.maxResults", None)
            && max > 0
        {
            query.max_matches = max as usize;
        }
    }

    /// Starts or restarts a global streaming project search (`Cmd/Ctrl+Shift+F`).
    pub fn start_project_search(&mut self) {
        self.multi_root.search_job = None;
        self.search_view.multi_root_labels.clear();
        self.search_view.error = None;
        self.search_view.status_message = None;
        self.search_query.clone_from(&self.search_view.query);

        let multi_root = self.multi_root.workspace.roots().len() >= 2;
        if self.search_view.query.is_empty() || multi_root || self.workspace_index.is_none() {
            self.search_view.cancel_job();
            self.search_view.results.clear();
        }
        if self.search_view.query.is_empty() {
            return;
        }
        let mut query = self.search_view.build_query();
        self.apply_search_settings_to_query(&mut query);
        if multi_root {
            match self
                .multi_root
                .workspace
                .spawn_project_search(query, self.make_wake_cb())
            {
                Ok(handle) => self.multi_root.search_job = Some(handle),
                Err(err) => self.search_view.error = Some(err.to_string()),
            }
        } else if let Some(index) = &self.workspace_index {
            match index.spawn_project_search(query.clone(), self.make_wake_cb()) {
                Ok(handle) => self.search_view.restart_job(query, handle),
                Err(err) => {
                    self.search_view.cancel_job();
                    self.search_view.results.clear();
                    self.search_view.error = Some(err.to_string());
                }
            }
        } else {
            let sources: Vec<(PathBuf, String)> = self
                .workspace_files
                .iter()
                .map(|f| {
                    let text = if let Some(&buf_id) = self.path_to_buffer.get(&f.rel_path)
                        && let Some(entry) = self.buffers.get(&buf_id)
                    {
                        entry.buffer.rope().to_string()
                    } else {
                        crate::editor_groups::seeded_file_text(f)
                    };
                    (f.rel_path.clone(), text)
                })
                .collect();
            match crate::search_view::search_in_memory_sources(&query, &sources) {
                Ok(matches) => self.search_view.results.ingest(matches),
                Err(err) => self.search_view.error = Some(err),
            }
        }
    }

    /// Reverts the active preview back to `committed_theme_id`.
    pub fn revert_theme_preview(&mut self) {
        let committed = self.committed_theme_id.clone();
        self.preview_theme(&committed);
    }
}
