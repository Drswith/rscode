//! Bidirectional lossless JSONC CST synchronization, VS Code import, and `WorkbenchApp`
//! tab wiring for the `Settings Editor` (`DRS-315`).

use std::fs;
use std::path::{Path, PathBuf};

use rscode_core::{BufferId, EditCommand, LineEnding, TextBuffer};
use rscode_syntax::{LanguageId, SyntaxRequest};
use rscode_workspace::settings::{mutate_jsonc_setting, parse_jsonc_object};
use rscode_workspace::{
    ResolvedSettings, WorkspaceIndex, is_application_scoped, read_vscode_user_settings,
};
use serde_json::{Map, Value};

use crate::editor_groups::{EditorGroupNode, EditorTab, TabKind};
use crate::settings_editor::workspace_file::{
    mutate_setting_for_path, parse_workspace_settings_map,
};
use crate::settings_editor::{SettingsEditorAction, SettingsEditorState, SettingsScopeTab};
use crate::WorkbenchApp;

/// Canonical virtual identifier stored on `TabKind::SettingsEditor` tabs.
pub const SETTINGS_EDITOR_VIRTUAL_PATH: &str = "rscode://settings";

pub(super) struct PendingJson {
    buffer: BufferId,
    group: u64,
    tab: Option<u64>,
    modal: bool,
}

impl WorkbenchApp {
    pub(crate) fn use_modal_editors(&self) -> bool {
        self.resolved_settings.effective_value("workbench.editor.useModal", None)
            .as_ref().and_then(Value::as_str) != Some("off")
    }

    pub(crate) fn cancel_preferences_json_request(&mut self) {
        self.settings_editor.pending_json = None;
    }

    /// Opens the floating `1.151.1` `Settings` modal by default (focusing a docked tab if one exists).
    ///
    /// Performs **zero disk I/O and zero JSONC parsing** on the UI thread by reading pre-parsed
    /// maps directly from [`ResolvedSettings`].
    pub fn open_settings_editor(&mut self) {
        if !self.prepare_preferences_list(TabKind::SettingsEditor) {
            return;
        }
        if !self.use_modal_editors() || find_settings_editor_tab(&self.editor_groups.root).is_some() {
            self.dock_settings_editor_to_tab();
            return;
        }
        self.settings_editor.user_raw = self.resolved_settings.user_raw().clone();
        self.settings_editor.workspace_raw = self.resolved_settings.workspace_raw().clone();
        self.keybindings_editor.modal_open = false;
        self.settings_editor.modal_open = true;
        self.terminal_focused = false;
        self.focus_editor_pending = false;
        self.settings_editor.focus_search_pending = true;
        self.settings_editor.mark_dirty();
    }

    /// Docks the `Settings` editor into a standard editor-group tab and closes the floating modal.
    pub fn dock_settings_editor_to_tab(&mut self) {
        self.cancel_preferences_json_request();
        self.release_list_json();
        self.settings_editor.modal_open = false;
        self.keybindings_editor.modal_open = false;
        self.settings_editor.user_raw = self.resolved_settings.user_raw().clone();
        self.settings_editor.workspace_raw = self.resolved_settings.workspace_raw().clone();
        if let Some((gid, idx)) = find_settings_editor_tab(&self.editor_groups.root) {
            self.editor_groups.focus_group(gid);
            if let Some(group) = self.editor_groups.root.find_group_mut(gid) {
                group.active_tab = idx;
            }
            self.terminal_focused = false;
            self.focus_editor_pending = false;
            self.settings_editor.focus_search_pending = true;
            self.settings_editor.mark_dirty();
            self.sync_active_metadata();
            return;
        }

        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: "Settings".to_owned(),
            rel_path: PathBuf::from(SETTINGS_EDITOR_VIRTUAL_PATH),
            language: LanguageId::Json,
            kind: TabKind::SettingsEditor,
            is_preview: false,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec!["Preferences".to_owned(), "Settings".to_owned()],
        };
        if let Some(group) = self.editor_groups.root.find_group_mut(self.editor_groups.active_group_id) {
            group.open_or_focus(tab, false);
        }
        self.terminal_focused = false;
        self.focus_editor_pending = false;
        self.settings_editor.focus_search_pending = true;
        self.settings_editor.mark_dirty();
        self.sync_active_metadata();
    }

    /// Returns the filesystem path for `scope` (`User`, `Workspace`, or `Folder`) when configured.
    #[must_use]
    pub fn settings_file_path(&self, scope: SettingsScopeTab) -> Option<PathBuf> {
        match scope {
            SettingsScopeTab::User => self.settings_path.clone(),
            SettingsScopeTab::Workspace => {
                if self.multi_root.workspace.is_multi_root_mode() {
                    match self.multi_root.workspace.mode() {
                        rscode_workspace::WorkspaceMode::WorkspaceFile(p) => Some(p.clone()),
                        _ => None,
                    }
                } else {
                    self.workspace_index
                        .as_ref()
                        .map(|idx| idx.root().join(".vscode").join("settings.json"))
                }
            }
            SettingsScopeTab::Folder => self
                .settings_editor
                .active_folder_root
                .and_then(|rid| self.multi_root.workspace.root(rid))
                .map(|r| r.root_path.join(".vscode").join("settings.json")),
        }
    }

    /// Opens User settings in the preferences editor and other scopes in the workspace.
    ///
    /// Creates an empty `{}` file if missing so users can immediately edit JSONC.
    pub fn open_settings_json(&mut self, scope: SettingsScopeTab) -> bool {
        if self.in_ui_frame {
            self.open_settings_json_async(scope);
            return self.settings_file_path(scope).is_some();
        }
        self.cancel_preferences_json_request();
        let Some(abs_path) = self.settings_file_path(scope) else {
            self.settings_editor.status_banner = Some((
                true,
                match scope {
                    SettingsScopeTab::User => "No user settings.json path configured".to_owned(),
                    SettingsScopeTab::Workspace => "No workspace folder open".to_owned(),
                    SettingsScopeTab::Folder => "No workspace folder selected".to_owned(),
                },
            ));
            return false;
        };

        let modal = scope == SettingsScopeTab::User && self.settings_json_modal();
        if scope == SettingsScopeTab::User && let Some(opened) = self.open_cached_preferences_json(&abs_path, modal) {
            return opened;
        }
        if !abs_path.is_file() {
            if let Some(parent) = abs_path.parent()
                && let Err(err) = fs::create_dir_all(parent)
            {
                self.last_settings_error = Some(err.to_string());
                self.settings_editor.status_banner = Some((true, err.to_string()));
                return false;
            }
            let initial = match scope {
                SettingsScopeTab::User => non_empty_or_default(&self.settings_editor.memory_user_jsonc),
                SettingsScopeTab::Workspace => {
                    non_empty_or_default(&self.settings_editor.memory_workspace_jsonc)
                }
                SettingsScopeTab::Folder => {
                    non_empty_or_default(&self.settings_editor.memory_folder_jsonc)
                }
            };
            if let Err(err) = fs::write(&abs_path, initial) {
                self.last_settings_error = Some(err.to_string());
                self.settings_editor.status_banner = Some((true, err.to_string()));
                return false;
            }
        }

        // Prefer workspace-relative path when opening `.vscode/settings.json`.
        let tab_path = if scope == SettingsScopeTab::Workspace
            && let Some(root) = self.workspace_index.as_ref().map(WorkspaceIndex::root)
            && let Ok(rel) = abs_path.strip_prefix(root)
        {
            rel.to_path_buf()
        } else {
            abs_path.clone()
        };

        let opened = if !modal && self.workspace_index.is_some() {
            self.open_file(&tab_path, false)
        } else {
            self.open_external_settings_buffer(&abs_path, modal)
        };
        if opened {
            self.settings_editor.status_banner = None;
        }
        opened
    }

    /// Mutates (or removes when `value == None`) a single setting key via lossless JSONC CST,
    /// refreshes `ResolvedSettings`, and updates any open `settings.json` buffer.
    pub fn mutate_setting_in_scope(
        &mut self,
        scope: SettingsScopeTab,
        lang_override: Option<&str>,
        key: &str,
        value: Option<Value>,
    ) -> Result<(), String> {
        if scope == SettingsScopeTab::Workspace && is_application_scoped(key) {
            let msg = format!("`{key}` has Application scope and cannot be set in Workspace settings");
            self.settings_editor.status_banner = Some((true, msg.clone()));
            return Err(msg);
        }
        if scope == SettingsScopeTab::Folder
            && (is_application_scoped(key) || rscode_workspace::is_window_scoped(key))
        {
            let msg = format!("`{key}` is not supported in Folder scope");
            self.settings_editor.status_banner = Some((true, msg.clone()));
            return Err(msg);
        }

        let target_path = self.settings_file_path(scope);
        let source = self.read_layer_jsonc_source(scope, target_path.as_deref());
        let updated = mutate_setting_for_path(
            &source,
            target_path.as_deref(),
            lang_override,
            key,
            value.as_ref(),
        )
        .inspect_err(|msg| {
            self.settings_editor.status_banner = Some((true, msg.clone()));
            self.last_settings_error = Some(msg.clone());
        })?;

        if let Some(path) = target_path.as_deref() {
            write_atomic_text(path, &updated).map_err(|err| {
                let msg = err.to_string();
                self.settings_editor.status_banner = Some((true, msg.clone()));
                self.last_settings_error = Some(msg.clone());
                msg
            })?;
            self.refresh_open_settings_buffer(path, &updated);
        } else {
            match scope {
                SettingsScopeTab::User => self.settings_editor.memory_user_jsonc = updated.clone(),
                SettingsScopeTab::Workspace => {
                    self.settings_editor.memory_workspace_jsonc = updated.clone();
                }
                SettingsScopeTab::Folder => {
                    self.settings_editor.memory_folder_jsonc = updated.clone();
                }
            }
        }

        let (user_src, ws_src) = self.load_both_layer_sources();
        if self.multi_root.workspace.is_multi_root_mode() {
            let folder_path = self.settings_file_path(SettingsScopeTab::Folder);
            let folder_src =
                self.read_layer_jsonc_source(SettingsScopeTab::Folder, folder_path.as_deref());
            self.apply_layers_5_and_sync_editor(&user_src, &ws_src, &folder_src)?;
        } else {
            self.apply_layers_and_sync_editor(&user_src, &ws_src)?;
        }
        self.last_settings_error = None;
        self.settings_editor.status_banner = None;
        Ok(())
    }

    /// Imports host VS Code user settings strictly read-only into `rscode` User settings
    /// using lossless CST node updates so existing comments and keys stay intact.
    pub fn import_vscode_settings(&mut self) -> Result<usize, String> {
        let imported = read_vscode_user_settings().map_err(|err| {
            let msg = err.to_string();
            self.settings_editor.status_banner = Some((true, msg.clone()));
            msg
        })?;
        let Some(entries) = imported else {
            let msg = "No host VS Code settings.json found".to_owned();
            self.settings_editor.status_banner = Some((false, msg));
            return Ok(0);
        };
        let count = self.merge_map_into_user_settings(&entries)?;
        self.settings_editor.status_banner = Some((
            false,
            format!("Imported {count} setting(s) from VS Code"),
        ));
        Ok(count)
    }

    /// Merges a parsed JSON object into User `settings.json` via lossless CST updates.
    pub fn merge_map_into_user_settings(&mut self, entries: &Map<String, Value>) -> Result<usize, String> {
        let target_path = self.settings_file_path(SettingsScopeTab::User);
        let mut text = self.read_layer_jsonc_source(SettingsScopeTab::User, target_path.as_deref());
        let mut count = 0_usize;
        for (key, value) in entries {
            text = mutate_jsonc_setting(&text, &[key.as_str()], Some(value))
                .map_err(|err| err.to_string())?;
            count += 1;
        }
        if let Some(path) = target_path.as_deref() {
            write_atomic_text(path, &text).map_err(|err| err.to_string())?;
            self.refresh_open_settings_buffer(path, &text);
        } else {
            self.settings_editor.memory_user_jsonc = text;
        }
        let (user_src, ws_src) = self.load_both_layer_sources();
        if self.multi_root.workspace.is_multi_root_mode() {
            let folder_path = self.settings_file_path(SettingsScopeTab::Folder);
            let folder_src =
                self.read_layer_jsonc_source(SettingsScopeTab::Folder, folder_path.as_deref());
            self.apply_layers_5_and_sync_editor(&user_src, &ws_src, &folder_src)?;
        } else {
            self.apply_layers_and_sync_editor(&user_src, &ws_src)?;
        }
        Ok(count)
    }

    /// Refreshes `ResolvedSettings` and `Settings Editor` widgets after saving a `settings.json` buffer.
    pub(crate) fn sync_settings_on_buffer_save(&mut self, buf_id: BufferId) {
        let Some(saved_abs) = self.buffer_abs_path(buf_id) else {
            return;
        };
        let user_match = self
            .settings_file_path(SettingsScopeTab::User)
            .is_some_and(|p| paths_match(&p, &saved_abs));
        let ws_match = self
            .settings_file_path(SettingsScopeTab::Workspace)
            .is_some_and(|p| paths_match(&p, &saved_abs));
        let folder_match = self
            .settings_file_path(SettingsScopeTab::Folder)
            .is_some_and(|p| paths_match(&p, &saved_abs));
        if !user_match && !ws_match && !folder_match {
            return;
        }
        let (user_src, ws_src) = self.load_both_layer_sources();
        let res = if self.multi_root.workspace.is_multi_root_mode() {
            let folder_path = self.settings_file_path(SettingsScopeTab::Folder);
            let folder_src =
                self.read_layer_jsonc_source(SettingsScopeTab::Folder, folder_path.as_deref());
            self.apply_layers_5_and_sync_editor(&user_src, &ws_src, &folder_src)
        } else {
            self.apply_layers_and_sync_editor(&user_src, &ws_src)
        };
        if let Err(err) = res {
            self.settings_editor.status_banner = Some((true, err));
        } else {
            self.settings_editor.status_banner = None;
        }
    }

    /// Applies an emitted [`SettingsEditorAction`] against workbench state (zero UI-thread I/O).
    pub(crate) fn apply_settings_editor_action(&mut self, action: SettingsEditorAction) {
        match action {
            SettingsEditorAction::None => {}
            SettingsEditorAction::SelectScope(scope) => {
                self.settings_editor.scope_tab = scope;
                self.settings_editor.highlighted_key = None;
                self.settings_editor.mark_dirty();
            }
            SettingsEditorAction::SelectFolderRoot(rid) => {
                self.settings_editor.active_folder_root = Some(rid);
                self.multi_root.active_settings_folder_root = Some(rid);
                self.settings_editor.folder_raw = self
                    .multi_root
                    .folder_settings_raw
                    .get(&rid)
                    .cloned()
                    .unwrap_or_default();
                self.settings_editor.mark_dirty();
            }
            SettingsEditorAction::SelectCategory(cat) => {
                self.settings_editor.selected_category = cat;
                self.settings_editor.mark_dirty();
            }
            SettingsEditorAction::SetValue {
                scope,
                lang,
                key,
                value,
            } => {
                self.enqueue_setting_mutation(scope, lang, key, Some(value));
            }
            SettingsEditorAction::ResetSetting { scope, lang, key } => {
                self.enqueue_setting_mutation(scope, lang, key, None);
            }
            SettingsEditorAction::OpenInUserSettings(key) => {
                self.settings_editor.scope_tab = SettingsScopeTab::User;
                self.settings_editor.selected_category = None;
                self.settings_editor.highlighted_key = Some(key.clone());
                self.settings_editor.query = key;
                self.settings_editor.mark_dirty();
            }
            SettingsEditorAction::OpenSettingsJson(scope) => {
                self.open_settings_json_async(scope);
            }
            SettingsEditorAction::ImportVsCodeSettings => {
                self.import_vscode_settings_async();
            }
        }
    }

    /// Forces a synchronous rebuild of `settings_editor.rows` in integration tests.
    pub fn sync_settings_editor_for_test(&mut self) {
        let (ext_schemas, ext_hash) =
            SettingsEditorState::collect_extension_schemas(&self.extensions);
        let ext_count = self.extensions.installed.len();
        self.settings_editor.ensure_synced(
            &self.resolved_settings,
            self.settings_revision,
            &ext_schemas,
            ext_count,
            ext_hash,
        );
    }

    /// Renders a `Settings Editor` tab leaf inside `group_view.rs`.
    pub(crate) fn sync_settings_editor_for_render(&mut self) {
        if !self.settings_editor.modal_open
            && find_settings_editor_tab(&self.editor_groups.root).is_none()
        {
            return;
        }
        self.sync_settings_editor_for_test();
    }

    fn apply_layers_and_sync_editor(&mut self, user_src: &str, ws_src: &str) -> Result<(), String> {
        let user_map = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
        let ws_map = parse_jsonc_object(ws_src).map_err(|e| e.to_string())?;
        let resolved = ResolvedSettings::from_maps(user_map.clone(), ws_map.clone());
        self.settings_editor.user_raw = user_map;
        self.settings_editor.workspace_raw = ws_map;
        self.settings_editor.mark_dirty();
        self.apply_resolved_settings(resolved);
        Ok(())
    }

    fn apply_layers_5_and_sync_editor(
        &mut self,
        user_src: &str,
        ws_src: &str,
        folder_src: &str,
    ) -> Result<(), String> {
        let ws_path = self.settings_file_path(SettingsScopeTab::Workspace);
        let user_map = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
        let ws_map = parse_workspace_settings_map(ws_src, ws_path.as_deref())?;
        let folder_map = parse_jsonc_object(folder_src).map_err(|e| e.to_string())?;
        let resolved = ResolvedSettings::from_maps_5(
            user_map.clone(),
            ws_map.clone(),
            folder_map.clone(),
        );
        self.settings_editor.user_raw = user_map;
        self.settings_editor.workspace_raw = ws_map.clone();
        if self.multi_root.workspace.is_multi_root_mode() {
            self.multi_root.workspace.replace_workspace_settings(ws_map);
        }
        self.settings_editor.folder_raw = folder_map.clone();
        if let Some(rid) = self.settings_editor.active_folder_root {
            self.multi_root.folder_settings_raw.insert(rid, folder_map);
            self.multi_root
                .folder_settings_jsonc
                .insert(rid, folder_src.to_owned());
        }
        self.settings_editor.mark_dirty();
        self.apply_resolved_settings(resolved);
        Ok(())
    }

    fn load_both_layer_sources(&self) -> (String, String) {
        let user_path = self.settings_file_path(SettingsScopeTab::User);
        let ws_path = self.settings_file_path(SettingsScopeTab::Workspace);
        (
            self.read_layer_jsonc_source(SettingsScopeTab::User, user_path.as_deref()),
            self.read_layer_jsonc_source(SettingsScopeTab::Workspace, ws_path.as_deref()),
        )
    }

    fn read_layer_jsonc_source(&self, scope: SettingsScopeTab, target_path: Option<&Path>) -> String {
        if let Some(path) = target_path {
            if let Some(buf_text) = self.open_buffer_text_for_path(path) {
                return buf_text;
            }
            if path.is_file()
                && let Ok(raw) = fs::read_to_string(path)
            {
                return raw;
            }
            return "{\n}\n".to_owned();
        }
        match scope {
            SettingsScopeTab::User => {
                non_empty_or_default(&self.settings_editor.memory_user_jsonc).to_owned()
            }
            SettingsScopeTab::Workspace => {
                non_empty_or_default(&self.settings_editor.memory_workspace_jsonc).to_owned()
            }
            SettingsScopeTab::Folder => {
                non_empty_or_default(&self.settings_editor.memory_folder_jsonc).to_owned()
            }
        }
    }

    pub(super) fn open_buffer_text_for_path(&self, target: &Path) -> Option<String> {
        for (&id, entry) in &self.buffers {
            if let Some(abs) = self.buffer_abs_path(id) {
                let matched = if self.in_ui_frame {
                    abs == target
                } else {
                    paths_match(&abs, target)
                };
                if matched {
                    return Some(entry.buffer.rope().to_string());
                }
            }
        }
        None
    }

    pub(super) fn refresh_open_settings_buffer(&mut self, target: &Path, new_text: &str) {
        let matching: Vec<BufferId> = self
            .buffers
            .keys()
            .copied()
            .filter(|&id| {
                self.buffer_abs_path(id)
                    .is_some_and(|abs| paths_match(&abs, target))
            })
            .collect();
        for buf_id in matching {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                continue;
            };
            let current = entry.buffer.rope().to_string();
            if current != new_text {
                let end = entry.buffer.rope().len_chars();
                entry.buffer.apply_edit(EditCommand::ReplaceRanges {
                    edits: vec![(0..end, new_text.to_owned())],
                });
                entry.buffer.mark_saved();
                if let Some(worker) = &self.syntax_worker {
                    worker.send(SyntaxRequest::ParseFull {
                        buffer_id: buf_id,
                        version: entry.buffer.version(),
                        language: entry.language,
                        rope: entry.buffer.rope().clone(),
                    });
                }
            }
            let rel = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone());
            if let Some(rel) = rel {
                self.set_dirty_for_path(&rel, false);
            }
        }
    }

    pub(super) fn buffer_abs_path(&self, buf_id: BufferId) -> Option<PathBuf> {
        let entry = self.buffers.get(&buf_id)?;
        if let Some(p) = entry.buffer.path() {
            if p.is_absolute() {
                return Some(p.to_path_buf());
            }
            if let Some(root) = self.workspace_index.as_ref().map(WorkspaceIndex::root) {
                return Some(root.join(p));
            }
            return Some(p.to_path_buf());
        }
        None
    }

    pub(super) fn settings_json_modal(&self) -> bool {
        self.use_modal_editors() && find_settings_editor_tab(&self.editor_groups.root).is_none()
    }

    pub(crate) fn request_preferences_json(&mut self, modal: bool) -> BufferId {
        let buffer = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        self.settings_editor.pending_json = Some(PendingJson {
            buffer,
            group: self.editor_groups.active_group_id,
            tab: self.editor_groups.active_group().and_then(|g| g.active_tab_ref()).map(|t| t.id),
            modal,
        });
        buffer
    }

    pub(crate) fn finish_preferences_json(&mut self, path: &Path, buf: TextBuffer) -> bool {
        let Some(target) = self.settings_editor.pending_json.take_if(|r| r.buffer == buf.id()) else {
            return false;
        };
        let Some(group) = self.editor_groups.root.find_group(target.group) else {
            return false;
        };
        let active = target.group == self.editor_groups.active_group_id;
        if self.editor_groups.modal.is_some()
            || group.active_tab_ref().map(|t| t.id) != target.tab
            || (!active && self.preferences_modal_open())
        {
            return false;
        }
        self.show_external_settings_buffer(path, buf, target.group, active && target.modal)
    }

    pub(crate) fn open_cached_preferences_json(&mut self, path: &Path, modal: bool) -> Option<bool> {
        if self.editor_groups.modal.is_some() {
            return Some(false);
        }
        let (path, id) = self.cached_preferences_document(path)?;
        let modal = modal && (self.preferences_modal_open()
            || !Self::path_is_open_in_node(&self.editor_groups.root, &path));
        Some(self.show_preferences_buffer(path, id, self.editor_groups.active_group_id, modal))
    }

    pub(crate) fn cached_preferences_document(&self, path: &Path) -> Option<(PathBuf, BufferId)> {
        let (path, &id) = self.path_to_buffer.get_key_value(path).or_else(|| {
            let relative = path.strip_prefix(self.workspace_index.as_ref()?.root()).ok()?;
            self.path_to_buffer.get_key_value(relative)
        })?;
        Some((path.clone(), id))
    }

    pub(crate) fn open_external_settings_buffer(&mut self, abs_path: &Path, modal: bool) -> bool {
        let Ok(bytes) = fs::read(abs_path) else {
            return false;
        };
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let buf = TextBuffer::from_bytes_auto_detect(id, Some(abs_path.to_path_buf()), &bytes);
        self.show_external_settings_buffer(abs_path, buf, self.editor_groups.active_group_id, modal)
    }

    pub(super) fn show_external_settings_buffer(
        &mut self,
        abs_path: &Path,
        buf: TextBuffer,
        group_id: u64,
        modal: bool,
    ) -> bool {
        if let Some((path, id)) = self.cached_preferences_document(abs_path) {
            return self.show_preferences_buffer(path, id, group_id, modal);
        }
        let id = self.cache_local_document(abs_path, buf, LanguageId::Json);
        self.show_preferences_buffer(abs_path.to_path_buf(), id, group_id, modal)
    }

    fn show_preferences_buffer(&mut self, path: PathBuf, buf_id: BufferId, group_id: u64, modal: bool) -> bool {
        let Some(entry) = self.buffers.get(&buf_id) else { return false };
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.json")
            .to_owned();
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab_width = self.editor_settings_for_lang(entry.language).render.tab_width;
        let (cursor_line, cursor_col) = entry.buffer.primary_cursor_line_col_1based(tab_width);
        let tab = EditorTab {
            id: tab_id,
            breadcrumbs: vec!["Preferences".to_owned(), title.clone()],
            title,
            rel_path: path,
            language: LanguageId::Json,
            kind: TabKind::Text,
            is_preview: false,
            is_sticky: false,
            is_dirty: entry.buffer.is_dirty(),
            cursor_line,
            cursor_col,
            line_ending: entry.buffer.line_ending(),
        };
        if modal {
            return self.show_preferences_json(tab);
        }
        if let Some(group) = self.editor_groups.root.find_group_mut(group_id) {
            group.open_or_focus(tab, false);
            if group.active_tab_ref().is_some_and(|tab| tab.id == tab_id) {
                self.tab_views.entry(tab_id).or_default();
            }
        }
        if group_id != self.editor_groups.active_group_id {
            return true;
        }
        self.terminal_focused = false;
        self.focus_editor_pending = true;
        self.sync_active_metadata();
        true
    }
}

fn find_settings_editor_tab(node: &EditorGroupNode) -> Option<(u64, usize)> {
    match node {
        EditorGroupNode::Leaf(group) => group
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::SettingsEditor)
            .map(|idx| (group.id, idx)),
        EditorGroupNode::Split { first, second, .. } => {
            find_settings_editor_tab(first).or_else(|| find_settings_editor_tab(second))
        }
    }
}

fn non_empty_or_default(src: &str) -> &str {
    if src.trim().is_empty() { "{\n}\n" } else { src }
}

fn write_atomic_text(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    fs::write(&tmp_path, text)?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}
