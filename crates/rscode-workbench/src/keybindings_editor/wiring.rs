//! `WorkbenchApp` hot-reload wiring, action dispatch, tab management, and live `WhenContext`
//! evaluation for the Keyboard Shortcuts Editor (`DRS-321`).

use std::fs;
use std::path::PathBuf;

use rscode_core::LineEnding;
use rscode_syntax::LanguageId;
use rscode_workspace::{
    CommandId, ExtensionKeybindingSpec, KeyChord, KeybindingMutation, KeybindingSource,
    KeybindingsWatchEvent, KeychordMachine, WhenContext,
};

use crate::editor_groups::{EditorGroupNode, EditorTab, TabKind};
use crate::notifications::{NotificationProgress, NotificationSeverity, NotificationSource};
use crate::{DiffSource, WorkbenchApp, to_cpui_shortcut};

use super::io::{
    KeybindingsIoEvent, KeybindingsIoRequest, KeybindingsIoWorker, handle_import_vscode,
    mutate_editor_binding, write_atomic,
};
use super::record::RecordKeysState;
use super::{
    EditWhenState, KEYBINDINGS_EDITOR_VIRTUAL_PATH, KeybindingsEditorAction,
};

impl WorkbenchApp {
    /// Returns the active User `keybindings.json` path (if configured).
    #[must_use]
    pub fn keybindings_file_path(&self) -> Option<PathBuf> {
        self.keybindings_path.clone()
    }

    /// Rebuilds `self.keymap` and `self.candidates` atomically using the 3-layer stack:
    /// `System defaults -> .vsix contributes.keybindings -> User keybindings.json`.
    pub fn rebuild_keymap(&mut self) {
        let ext_specs = self.collect_extension_keybindings();
        let platform = self.keymap.platform();
        let (machine, warn) = KeychordMachine::rebuild_layered(
            platform,
            &ext_specs,
            self.user_keybindings_jsonc.as_deref(),
            &self.commands,
        );
        self.candidates = machine
            .candidate_strokes()
            .into_iter()
            .map(|s| (s, to_cpui_shortcut(s)))
            .collect();
        self.keymap = machine;
        self.keymap_revision = self.keymap_revision.wrapping_add(1).max(1);
        self.keybindings_editor.mark_dirty();
        if let Some(msg) = warn {
            self.keybindings_editor.status_banner = Some((true, msg));
        }
    }

    /// Updates the in-memory user `keybindings.json` document and hot-rebuilds the keymap.
    pub fn apply_user_keybindings_jsonc(&mut self, raw_jsonc: Option<String>) {
        if self.settings_editor.list_json.is_some()
            && self.settings_editor.list_json == self.keybindings_path
            && self.user_keybindings_jsonc != raw_jsonc
        {
            self.release_list_json();
        }
        self.user_keybindings_jsonc = raw_jsonc;
        self.rebuild_keymap();
    }

    /// Returns the monotonic keymap revision (bumped on every `rebuild_keymap()` call).
    #[must_use]
    pub fn keymap_revision(&self) -> u64 {
        self.keymap_revision
    }

    /// Collects enabled `.vsix` `contributes.keybindings` entries for layer 2 evaluation.
    fn collect_extension_keybindings(&self) -> Vec<ExtensionKeybindingSpec> {
        let mut out = Vec::new();
        for rec in &self.extensions.installed {
            if rec.disabled {
                continue;
            }
            let ext_id = rec.pkg.id.to_string();
            for kb in &rec.pkg.contributes.keybindings {
                if kb.command.trim().is_empty() || kb.key.trim().is_empty() {
                    continue;
                }
                out.push(ExtensionKeybindingSpec {
                    extension_id: ext_id.clone(),
                    command: kb.command.clone(),
                    key: kb.key.clone(),
                    mac: kb.mac.clone(),
                    linux: kb.linux.clone(),
                    win: kb.win.clone(),
                    when: kb.when.clone(),
                });
            }
        }
        out
    }

    /// Opens the floating `1.151.1` `Keyboard Shortcuts` modal (`Cmd/Ctrl+K Cmd/Ctrl+S`),
    /// focusing an existing docked tab if already open.
    pub fn open_keybindings_editor(&mut self) {
        if !self.prepare_preferences_list(TabKind::KeybindingsEditor) {
            return;
        }
        if !self.use_modal_editors() || find_keybindings_tab(&self.editor_groups.root).is_some() {
            self.dock_keybindings_editor_to_tab();
            return;
        }
        self.settings_editor.modal_open = false;
        self.keybindings_editor.modal_open = true;
        self.terminal_focused = false;
        self.focus_editor_pending = false;
        self.keybindings_editor.focus_search_pending = true;
        self.keybindings_editor.mark_dirty();
    }

    /// Docks the `Keyboard Shortcuts` editor into an editor-group tab and closes the modal.
    pub fn dock_keybindings_editor_to_tab(&mut self) {
        self.cancel_preferences_json_request();
        self.release_list_json();
        self.settings_editor.modal_open = false;
        self.keybindings_editor.modal_open = false;
        if let Some((gid, idx)) = find_keybindings_tab(&self.editor_groups.root) {
            self.editor_groups.focus_group(gid);
            if let Some(group) = self.editor_groups.root.find_group_mut(gid) {
                group.active_tab = idx;
            }
            self.terminal_focused = false;
            self.focus_editor_pending = false;
            self.keybindings_editor.focus_search_pending = true;
            self.keybindings_editor.mark_dirty();
            self.sync_active_metadata();
            return;
        }
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: "Keyboard Shortcuts".to_owned(),
            rel_path: PathBuf::from(KEYBINDINGS_EDITOR_VIRTUAL_PATH),
            language: LanguageId::Json,
            kind: TabKind::KeybindingsEditor,
            is_preview: false,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec!["Preferences".to_owned(), "Keyboard Shortcuts".to_owned()],
        };
        if let Some(group) = self.editor_groups.root.find_group_mut(self.editor_groups.active_group_id) {
            group.open_or_focus(tab, false);
        }
        self.terminal_focused = false;
        self.focus_editor_pending = false;
        self.keybindings_editor.focus_search_pending = true;
        self.keybindings_editor.mark_dirty();
        self.sync_active_metadata();
    }

    fn ensure_kb_io_worker(&mut self) -> &KeybindingsIoWorker {
        if self.keybindings_io_worker.is_none() {
            self.keybindings_io_worker = Some(KeybindingsIoWorker::spawn(self.make_wake_cb()));
        }
        self.keybindings_io_worker.as_ref().expect("just created")
    }

    fn can_write_keybindings(&mut self) -> bool {
        let dirty = self.keybindings_path.as_deref()
            .and_then(|path| self.cached_preferences_document(path))
            .and_then(|(_, id)| self.buffers.get(&id))
            .is_some_and(|entry| entry.buffer.is_dirty());
        if dirty {
            self.notifications.push(
                NotificationSeverity::Error,
                "Unable to write because the keybindings configuration file has unsaved changes. \
                 Please save it first and then try again.".into(),
                NotificationSource::System("Keyboard Shortcuts".into()),
                NotificationProgress::None,
                Vec::new(),
                Vec::new(),
                false,
                None,
            );
        }
        !dirty
    }

    /// Dispatches a mutation against `keybindings.json` off the UI thread.
    pub fn apply_keybindings_editor_action(&mut self, action: KeybindingsEditorAction) {
        // A single rebind may dispatch both an unbind and an update.
        if matches!(action,
            KeybindingsEditorAction::CommitBinding { .. }
            | KeybindingsEditorAction::RemoveBinding { .. }
            | KeybindingsEditorAction::ResetBinding { .. }
            | KeybindingsEditorAction::CommitWhen { .. }
        ) && !self.can_write_keybindings() {
            return;
        }
        match action {
            KeybindingsEditorAction::None => {}
            KeybindingsEditorAction::StartRecord(cmd, prev_chord) => {
                let label = self
                    .commands
                    .get(cmd)
                    .map_or_else(
                        || {
                            crate::quick_input::ref_command_catalog()
                                .get(cmd.0)
                                .map_or_else(|| cmd.0.to_owned(), |e| e.palette_label.clone())
                        },
                        |d| d.palette_label(),
                    );
                let state = &self.keybindings_editor;
                let raw_when = state.rows.get(state.selected_row)
                    .filter(|row| state.has_selection && row.command == cmd
                        && prev_chord.is_none_or(|chord| row.chord == Some(chord)))
                    .map(|row| row.raw_when.clone())
                    .or_else(|| self.keymap.rules().iter().rev()
                        .find(|r| r.command == cmd && prev_chord.is_none_or(|c| r.chord == c))
                        .map(|r| r.raw_when.clone()))
                    .unwrap_or_default();
                self.keybindings_editor.editing_when = None;
                self.keybindings_editor.record_filter_active = false;
                self.keybindings_editor.focus_search_pending = false;
                self.keybindings_editor.recording = Some(RecordKeysState::start(
                    cmd,
                    label,
                    prev_chord,
                    raw_when,
                ));
            }
            KeybindingsEditorAction::CommitBinding {
                command,
                previous_chord,
                new_chord,
                when,
            } => {
                let mutation = if let Some(old) = previous_chord {
                    KeybindingMutation::Update {
                        match_key: Some(old.to_jsonc_spec()),
                        match_command: command.0.to_owned(),
                        new_key: new_chord.to_jsonc_spec(),
                        new_when: when.clone(),
                        clear_when: false,
                    }
                } else {
                    // An update with no key would overwrite another shortcut for the command.
                    KeybindingMutation::Add {
                        key: new_chord.to_jsonc_spec(),
                        command: command.0.to_owned(),
                        when: when.clone(),
                    }
                };
                self.commit_kb_mutation(mutation, previous_chord, command, when);
            }
            KeybindingsEditorAction::RemoveBinding {
                command,
                chord,
                source,
            } => {
                let mutation = KeybindingMutation::Unbind {
                    key: chord.to_jsonc_spec(),
                    command: command.0.to_owned(),
                    when: None,
                    unbind_lower_layer: source != KeybindingSource::User,
                };
                self.dispatch_kb_mutation(mutation);
            }
            KeybindingsEditorAction::ResetBinding { command } => {
                self.dispatch_kb_mutation(KeybindingMutation::ResetCommand {
                    command: command.0.to_owned(),
                });
            }
            KeybindingsEditorAction::StartEditWhen {
                command,
                chord,
                current_when,
            } => {
                let command_label = self
                    .commands
                    .get(command)
                    .map_or_else(
                        || {
                            crate::quick_input::ref_command_catalog()
                                .get(command.0)
                                .map_or_else(|| command.0.to_owned(), |e| e.palette_label.clone())
                        },
                        |d| d.palette_label(),
                    );
                self.keybindings_editor.recording = None;
                self.keybindings_editor.editing_when = Some(EditWhenState {
                    command,
                    command_label,
                    key_chord: chord,
                    draft: current_when,
                });
            }
            KeybindingsEditorAction::CommitWhen {
                command,
                key_chord,
                new_when,
            } => {
                let trimmed = new_when.trim();
                let when_opt = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                self.dispatch_kb_mutation(KeybindingMutation::UpdateWhen {
                    match_key: key_chord.to_jsonc_spec(),
                    match_command: command.0.to_owned(),
                    new_when: when_opt,
                });
            }
            KeybindingsEditorAction::CopyCommandId(cmd) => {
                self.clipboard_mirror = Some(cmd.0.to_owned());
                self.keybindings_editor.status_banner =
                    Some((false, format!("Copied `{}`", cmd.0)));
            }
            KeybindingsEditorAction::ShowSame(chord) => {
                self.keybindings_editor.query = format!("\"{}\"", chord.to_jsonc_spec());
                self.keybindings_editor.scroll_y = 0.;
                self.keybindings_editor.mark_dirty();
            }
            KeybindingsEditorAction::OpenKeybindingsJson => self.open_keybindings_json_command(),
        }
    }

    fn commit_kb_mutation(
        &mut self,
        mutation: KeybindingMutation,
        previous_chord: Option<KeyChord>,
        command: CommandId,
        when: Option<String>,
    ) {
        if let Some(prev) = previous_chord
            && self
                .keymap
                .rules()
                .iter()
                .any(|r| r.command == command && r.chord == prev && r.source != KeybindingSource::User)
        {
            self.dispatch_kb_mutation(KeybindingMutation::Unbind {
                key: prev.to_jsonc_spec(),
                command: command.0.to_owned(),
                when: when.clone(),
                unbind_lower_layer: true,
            });
        }
        self.dispatch_kb_mutation(mutation);
    }

    fn dispatch_kb_mutation(&mut self, mutation: KeybindingMutation) {
        let platform = self.keymap.platform();
        if self.in_ui_frame {
            let path = self.keybindings_path.clone();
            let fallback_jsonc = self
                .user_keybindings_jsonc
                .clone()
                .unwrap_or_else(|| "[\n]\n".to_owned());
            self.ensure_kb_io_worker().send(KeybindingsIoRequest::Mutate {
                path,
                fallback_jsonc,
                mutation,
                platform,
            });
        } else {
            let src = self
                .keybindings_path
                .as_deref()
                .and_then(|p| fs::read_to_string(p).ok())
                .or_else(|| self.user_keybindings_jsonc.clone())
                .unwrap_or_else(|| "[\n]\n".to_owned());
            match mutate_editor_binding(&src, mutation, platform) {
                Ok(updated) => {
                    if let Some(p) = self.keybindings_path.as_deref()
                        && let Err(err) = write_atomic(p, &updated)
                    {
                        self.keybindings_editor.status_banner = Some((true, err.to_string()));
                        return;
                    }
                    self.keybindings_editor.status_banner = None;
                    self.apply_user_keybindings_jsonc(Some(updated));
                }
                Err(err) => {
                    self.keybindings_editor.status_banner = Some((true, err.to_string()));
                }
            }
        }
    }

    /// Opens User `keybindings.json` in an editable text tab (off-thread when inside `ui()`).
    pub(crate) fn open_keybindings_json_command(&mut self) {
        self.cancel_preferences_json_request();
        let Some(path) = self.keybindings_path.clone() else {
            self.keybindings_editor.status_banner = Some((
                true,
                "No user keybindings.json path configured".to_owned(),
            ));
            return;
        };
        // preferencesService.ts opens the editable file in the main grid for side-by-side defaults.
        let beside_defaults = self.resolved_settings
            .effective_value("workbench.settings.openDefaultKeybindings", None)
            .and_then(|v| v.as_bool()).unwrap_or(false);
        let modal = !beside_defaults && self.use_modal_editors()
            && find_keybindings_tab(&self.editor_groups.root).is_none();
        if self.open_cached_preferences_json(&path, modal).is_some() {
            return;
        }
        let fallback_jsonc = self
            .user_keybindings_jsonc
            .clone()
            .unwrap_or_else(|| "[\n]\n".to_owned());
        if self.in_ui_frame {
            let buffer_id = self.request_preferences_json(modal);
            self.ensure_kb_io_worker().send(KeybindingsIoRequest::OpenJson {
                buffer_id,
                path,
                fallback_jsonc,
            });
        } else {
            if !path.is_file()
                && let Err(err) = write_atomic(&path, &fallback_jsonc)
            {
                self.keybindings_editor.status_banner = Some((true, err.to_string()));
                return;
            }
            let _ = self.open_external_settings_buffer(&path, modal);
        }
    }

    /// Imports host VS Code `keybindings.json` strictly read-only (off-thread when inside `ui()`).
    pub(crate) fn import_vscode_keybindings_command(&mut self) {
        if !self.can_write_keybindings() {
            return;
        }
        let path = self.keybindings_path.clone();
        let fallback_jsonc = self
            .user_keybindings_jsonc
            .clone()
            .unwrap_or_else(|| "[\n]\n".to_owned());
        if self.in_ui_frame {
            self.ensure_kb_io_worker().send(KeybindingsIoRequest::ImportVsCode {
                path,
                fallback_jsonc,
            });
        } else {
            match handle_import_vscode(path.as_deref(), &fallback_jsonc) {
                KeybindingsIoEvent::Updated { raw_jsonc, status } => {
                    self.keybindings_editor.status_banner = status;
                    self.apply_user_keybindings_jsonc(Some(raw_jsonc));
                }
                KeybindingsIoEvent::Error(msg) => {
                    self.keybindings_editor.status_banner = Some((true, msg));
                }
                KeybindingsIoEvent::JsonReady(..) => {}
            }
        }
    }

    /// Drains completed events from `keybindings_watcher` and `keybindings_io_worker`.
    pub(crate) fn poll_keybindings_updates(&mut self) {
        if let Some(watcher) = &self.keybindings_watcher
            && let Some(evt) = watcher.poll()
        {
            match evt {
                KeybindingsWatchEvent::Reloaded(raw_jsonc) => {
                    self.apply_user_keybindings_jsonc(raw_jsonc);
                }
                KeybindingsWatchEvent::Error(err) => {
                    self.keybindings_editor.status_banner = Some((true, err));
                }
            }
        }
        loop {
            let evt = match &self.keybindings_io_worker {
                Some(w) => w.poll(),
                None => return,
            };
            let Some(evt) = evt else { return };
            match evt {
                KeybindingsIoEvent::Updated { raw_jsonc, status } => {
                    self.keybindings_editor.status_banner = status;
                    self.apply_user_keybindings_jsonc(Some(raw_jsonc));
                }
                KeybindingsIoEvent::JsonReady(path, buffer) => {
                    if self.keybindings_path.as_ref() == Some(&path) && self.finish_preferences_json(&path, *buffer) {
                        self.keybindings_editor.status_banner = None;
                    }
                }
                KeybindingsIoEvent::Error(msg) => {
                    self.keybindings_editor.status_banner = Some((true, msg));
                }
            }
        }
    }

    /// Syncs `keybindings_editor` cached rows when the active tab is `KeybindingsEditor`.
    pub(crate) fn sync_keybindings_editor_for_render(&mut self) {
        if self.keybindings_editor.modal_open || self.editor_groups.active_group()
            .and_then(|group| group.active_tab_ref()).is_some_and(|tab| tab.kind == TabKind::KeybindingsEditor)
        {
            self.keybindings_editor.row_context = self.when_context();
        }
        self.keybindings_editor.ensure_synced(
            &self.keymap,
            &self.commands,
            self.keymap_revision,
        );
    }

    /// Returns `true` when `keybindings_editor` owns keyboard input (search, when edit, or record).
    pub(crate) fn keybindings_editor_owns_focus(&self) -> bool {
        let on_tab = self
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.kind == TabKind::KeybindingsEditor);
        on_tab
            && (self.keybindings_editor.search_focused
                || self.keybindings_editor.recording.is_some()
                || self.keybindings_editor.editing_when.is_some())
    }

    /// Computes live [`WhenContext`] flags across all workbench zones (`DRS-321`).
    pub(crate) fn compute_live_when_context(
        &self,
        tab: Option<&crate::EditorTab>,
        entry: Option<&crate::BufferEntry>,
    ) -> WhenContext {
        let mut ctx = WhenContext::empty();
        use crate::focus_zone::{FocusZone, current_focus_zone};
        use crate::ViewContainerId;
        let diff = tab.and_then(|t| match t.kind {
            TabKind::Diff { diff_id } => self.diff_tabs.get(&diff_id),
            _ => None,
        });
        let zone = current_focus_zone();
        let sidebar = self.side_bar_visible && !self.zen_mode;
        let panel = self.panel_visible && !self.zen_mode;
        let terminal = self.terminal_focused && !self.zen_mode
            && self.view_visible(&ViewContainerId::Terminal);
        let explorer = !self.zen_mode && self.view_visible(&ViewContainerId::Explorer)
            && (zone == FocusZone::Explorer || (zone == FocusZone::Editor && tab.is_none()));
        let other_view = (zone == FocusZone::Panel && panel)
            || (!self.zen_mode && match zone {
                FocusZone::Search => self.view_visible(&ViewContainerId::Search),
                FocusZone::Scm => self.view_visible(&ViewContainerId::SourceControl),
                _ => false,
            });
        if self.quick_input_open {
            ctx |= WhenContext::QUICK_INPUT_OPEN;
        } else if !self.text_input_owns_focus() {
            if terminal {
                ctx |= WhenContext::TERMINAL_FOCUS;
            } else if explorer {
                // listCommands.ts:875: list.find and editor Replace share Cmd+Alt+F on macOS.
                ctx |= WhenContext::EXPLORER_FOCUS;
            } else if !other_view {
                if let Some(diff) = diff {
                    ctx |= WhenContext::DIFF_EDITOR_FOCUS;
                    if diff.source == DiffSource::WorkingTree && entry.is_some() {
                        ctx |= WhenContext::EDITOR_FOCUS;
                    }
                } else if tab.is_some_and(|t| t.kind == TabKind::Text) && entry.is_some() {
                    ctx |= WhenContext::EDITOR_FOCUS;
                }
            }
        }
        if self.find_widget.open {
            ctx |= WhenContext::FIND_WIDGET_OPEN;
        }
        if self.completion_popup.open {
            ctx |= WhenContext::COMPLETION_OPEN;
        }
        if self.code_action_menu.open {
            ctx |= WhenContext::CODE_ACTION_OPEN;
        }
        if sidebar {
            ctx |= WhenContext::SIDEBAR_VISIBLE;
        }
        if !self.zen_mode && self.view_visible(&ViewContainerId::Search) {
            ctx |= WhenContext::SEARCH_VIEWLET_VISIBLE;
        }
        if self.panel_visible && !self.zen_mode {
            ctx |= WhenContext::PANEL_VISIBLE;
        }
        if self.auxiliary_bar_visible && !self.zen_mode {
            ctx |= WhenContext::AUXILIARY_BAR_VISIBLE;
        }
        if self.live_pty_enabled || !self.terminals.is_empty() {
            ctx |= WhenContext::TERMINAL_PROCESS_SUPPORTED;
        }
        if self.debug.is_session_active() {
            ctx |= WhenContext::DEBUG_IN_PROGRESS;
        }
        if !self.preferences_modal_open()
            && tab.is_some_and(|t| t.kind == TabKind::Text
                || diff.is_some_and(|d| d.source == DiffSource::WorkingTree))
            && let Some(entry) = entry
        {
            let selections = entry.buffer.selections();
            ctx.set(WhenContext::HAS_MULTI_CURSOR, selections.is_multi());
            ctx.set(WhenContext::EDITOR_HAS_SELECTION, selections.has_selection());
        }
        if self.settings_editor.modal_open {
            ctx |= WhenContext::IN_SETTINGS_EDITOR | WhenContext::EDITOR_READONLY;
        }
        if self.keybindings_editor.modal_open {
            ctx |= WhenContext::IN_KEYBINDINGS_EDITOR | WhenContext::EDITOR_READONLY;
        }
        if let Some(tab) = tab {
            ctx.set(WhenContext::ACTIVE_EDITOR_IS_PINNED, tab.is_sticky);
            match tab.kind {
                TabKind::SettingsEditor => {
                    ctx |= WhenContext::IN_SETTINGS_EDITOR | WhenContext::EDITOR_READONLY;
                }
                TabKind::KeybindingsEditor => {
                    ctx |= WhenContext::IN_KEYBINDINGS_EDITOR | WhenContext::EDITOR_READONLY;
                }
                TabKind::MarkdownPreview | TabKind::SvgPreview | TabKind::ExtensionDetail { .. } => {
                    ctx |= WhenContext::EDITOR_READONLY;
                }
                TabKind::Diff { .. } => {
                    if diff.is_some_and(|d| d.source != DiffSource::WorkingTree) {
                        ctx |= WhenContext::EDITOR_READONLY;
                    }
                }
                TabKind::Text => {}
            }
        }
        ctx
    }
}

fn find_keybindings_tab(node: &EditorGroupNode) -> Option<(u64, usize)> {
    match node {
        EditorGroupNode::Leaf(g) => g
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::KeybindingsEditor)
            .map(|idx| (g.id, idx)),
        EditorGroupNode::Split { first, second, .. } => {
            find_keybindings_tab(first).or_else(|| find_keybindings_tab(second))
        }
    }
}
