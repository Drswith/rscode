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
        self.explorer_confirm_delete = match resolved.get_typed_value("explorer.confirmDelete", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.git_autofetch = match resolved.get_typed_value("git.autofetch", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => false,
        };
        self.problems_visibility = match resolved.get_typed_value("problems.visibility", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        self.problems_decorations_enabled =
            match resolved.get_typed_value("problems.decorations.enabled", None) {
                Some(TypedSettingValue::Bool(b)) => b,
                _ => true,
            };

        let use_ignore_files = match resolved.get_typed_value("search.useIgnoreFiles", None) {
            Some(TypedSettingValue::Bool(b)) => b,
            _ => true,
        };
        let files_exclude = resolved.files_exclude();
        if let Some(index) = &mut self.workspace_index {
            let _ = index.set_exclude_filters(&files_exclude, use_ignore_files);
        }

        self.default_editor_settings = default_eff;
        self.lang_editor_settings = lang_map;
        self.terminal_settings = term_eff;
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
        let Some(pkg) = self.theme_registry.get(theme_id).cloned() else {
            return false;
        };
        if self.active_theme_id != pkg.id || self.is_dark_theme != pkg.is_dark {
            self.active_theme_id = pkg.id.clone();
            self.colors = pkg.colors.clone();
            self.is_dark_theme = pkg.is_dark;
            self.active_theme = pkg;
            self.theme_dirty = true;
            let term_palette = rscode_terminal::TerminalPalette::from_workbench_colors(&self.colors);
            for sess in &mut self.terminals {
                sess.set_palette(term_palette);
            }
        }
        true
    }

    /// Commits a theme by ID and persists `settings.json` when a settings path is configured.
    pub fn commit_theme(&mut self, theme_id: &str) -> bool {
        if !self.preview_theme(theme_id) {
            return false;
        }
        self.committed_theme_id = theme_id.to_owned();
        if let Some(path) = self.settings_path.as_deref() {
            self.settings.color_theme = self.committed_theme_id.clone();
            match super::save_settings(path, &self.settings) {
                Ok(()) => self.last_settings_error = None,
                Err(err) => self.last_settings_error = Some(err.to_string()),
            }
        }
        true
    }

    /// Reverts the active preview back to `committed_theme_id`.
    pub fn revert_theme_preview(&mut self) {
        let committed = self.committed_theme_id.clone();
        self.preview_theme(&committed);
    }
}
