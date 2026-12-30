//! M6 V1.3 refactoring, code actions, workspace symbols, inlay hints, tasks UI,
//! and macOS CLI PATH command helper.

pub mod code_actions;
pub mod rename_preview;
pub mod symbols_inlay;
pub mod tasks_ui;

use std::path::{Path, PathBuf};

pub use code_actions::{
    CodeActionEntry, CodeActionMenuAction, CodeActionMenuState, extract_workspace_edit,
    render_code_action_menu,
};
pub use rename_preview::{
    RenameFilePreview, RenameLineDiff, RenamePreviewAction, RenamePreviewState,
    RenameRollbackBatch, RenameRollbackEntry, apply_rename_preview, rollback_rename_batch,
};
pub use symbols_inlay::{
    CachedInlayHint, InlayHintStore, WorkspaceSymbolEntry, WorkspaceSymbolHit,
    WorkspaceSymbolIndex, build_symbol_index_from_lsp, paint_gutter_lightbulb,
    paint_inlay_hints_viewport, paint_line_inlay_hints, shift_segments_col_offset,
};
pub use tasks_ui::{
    TaskOutputEntry, TasksUiState, render_output_panel, task_diagnostic_to_lsp,
};

/// Result of attempting to install the `rscode` shell command symlink into `PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathInstallResult {
    /// Whether the target symlink now points to the intended executable.
    pub ok: bool,
    /// Target symlink path (e.g. `/usr/local/bin/rscode`).
    pub target_link: PathBuf,
    /// Human-readable status or actionable error message.
    pub message: String,
    /// Exact macOS command disabling press-and-hold character picker for Vim/key repeat.
    pub press_and_hold_hint: &'static str,
}

use crate::WorkbenchApp;
use crate::quick_input::{QuickInputAction, QuickInputItem, QuickInputMode};
use rscode_lsp::{LspEvent, PositionEncoding};
use rscode_workspace::{TaskReveal, TaskRunner, WorkspaceIndex, default_build_task};

/// M6 V1.3 WorkbenchApp wiring (kept out of `lib.rs` to ratchet the monolith downward).
impl WorkbenchApp {
    /// Returns the dual-pane multi-file Rename Preview modal state (`M6-AC1`).
    #[must_use]
    pub fn rename_preview(&self) -> &RenamePreviewState {
        &self.rename_preview
    }

    /// Mutable access to the Rename Preview modal state for headless tests.
    pub fn rename_preview_mut_for_test(&mut self) -> &mut RenamePreviewState {
        &mut self.rename_preview
    }

    /// Populates and opens the dual-pane Rename Preview modal from an LSP `WorkspaceEdit`.
    pub fn open_rename_preview_for_edit(
        &mut self,
        new_name: String,
        edit: &lsp_types::WorkspaceEdit,
    ) {
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let sup_ref = self.lsp_supervisor.as_ref();
        self.rename_preview.open_from_workspace_edit(
            new_name,
            edit,
            root,
            &self.buffers,
            &self.path_to_buffer,
            |lang| sup_ref.map_or(PositionEncoding::Utf16, |s| s.position_encoding(lang)),
        );
    }

    /// Looks up the open `BufferId` associated with workspace-relative `rel_path`.
    #[must_use]
    pub fn buffer_id_for_rel_path(&self, rel_path: &Path) -> Option<rscode_core::BufferId> {
        self.path_to_buffer.get(rel_path).copied()
    }

    /// Returns `(text, is_dirty)` for an open buffer ID.
    #[must_use]
    pub fn buffer_text_and_dirty(&self, buf_id: rscode_core::BufferId) -> Option<(String, bool)> {
        self.buffers
            .get(&buf_id)
            .map(|e| (e.buffer.text(), e.buffer.is_dirty()))
    }

    /// Returns the floating Quick Fix / CodeAction menu state (`M6-AC2`).
    #[must_use]
    pub fn code_action_menu(&self) -> &CodeActionMenuState {
        &self.code_action_menu
    }

    /// Mutable access to the Quick Fix / CodeAction menu state for headless tests.
    pub fn code_action_menu_mut_for_test(&mut self) -> &mut CodeActionMenuState {
        &mut self.code_action_menu
    }

    /// Returns the pure-CPU inlay hints store (`M6-AC3`).
    #[must_use]
    pub fn inlay_hints(&self) -> &InlayHintStore {
        &self.inlay_hints
    }

    /// Mutable access to the inlay hints store for headless tests.
    pub fn inlay_hints_mut_for_test(&mut self) -> &mut InlayHintStore {
        &mut self.inlay_hints
    }

    /// Returns the fast bitmask-prefiltered workspace symbol index (`M6-AC3`).
    #[must_use]
    pub fn workspace_symbols(&self) -> &WorkspaceSymbolIndex {
        &self.workspace_symbols
    }

    /// Replaces the workspace symbol index (used by LSP responses and headless benchmarks).
    pub fn set_workspace_symbols(&mut self, index: WorkspaceSymbolIndex) {
        self.workspace_symbols = index;
    }

    /// Returns the Tasks Runner UI state (`M6-AC4`).
    #[must_use]
    pub fn tasks_ui(&self) -> &TasksUiState {
        &self.tasks_ui
    }

    /// Mutable access to the Tasks Runner UI state for headless tests.
    pub fn tasks_ui_mut_for_test(&mut self) -> &mut TasksUiState {
        &mut self.tasks_ui
    }

    /// Returns the most recent macOS/CLI `PATH` installation result.
    #[must_use]
    pub fn last_path_install_result(&self) -> Option<&PathInstallResult> {
        self.last_path_install_result.as_ref()
    }

    /// Triggers `textDocument/codeAction` Quick Fix at the active caret / selection (`Cmd/Ctrl+.`).
    pub fn trigger_code_actions(&mut self) {
        let Some((buf_id, pos, _, _)) = self.active_lsp_cursor() else {
            return;
        };
        let range = lsp_types::Range::new(pos, pos);
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let diags = self
            .buffers
            .get(&buf_id)
            .and_then(|e| e.buffer.path())
            .map(|p| {
                self.diagnostics
                    .diagnostics_for_path(p, root)
                    .iter()
                    .filter(|d| d.range.start.line <= pos.line && d.range.end.line >= pos.line)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_code_actions(buf_id, range, diags)
        {
            self.code_action_menu
                .begin_request(req_id, buf_id, (win_x, win_y), line_h);
        }
    }

    /// Applies the selected CodeAction entry's `WorkspaceEdit` (if present) and closes the menu.
    pub fn apply_code_action(&mut self, index: usize) -> bool {
        let Some(entry) = self.code_action_menu.entries.get(index).cloned() else {
            self.code_action_menu.close();
            return false;
        };
        self.code_action_menu.close();
        self.focus_editor_pending = true;
        if let Some(edit) = extract_workspace_edit(&entry.raw) {
            self.apply_workspace_edit(edit);
            return true;
        }
        false
    }

    /// Applies all checked files in the Rename Preview modal and pushes an atomic rollback batch.
    pub fn apply_rename_preview_batch(&mut self) -> bool {
        if !self.rename_preview.open {
            return false;
        }
        let preview = std::mem::take(&mut self.rename_preview);
        let sup_ref = self.lsp_supervisor.as_ref();
        let (batch, deltas, dirty_paths) = apply_rename_preview(
            &preview,
            &mut self.buffers,
            &self.path_to_buffer,
            |lang| sup_ref.map_or(PositionEncoding::Utf16, |s| s.position_encoding(lang)),
        );
        let applied = !batch.entries.is_empty();
        for (buf_id, delta) in deltas {
            if let Some(sup) = &self.lsp_supervisor
                && let Some(entry) = self.buffers.get(&buf_id)
            {
                sup.notify_did_change(&entry.buffer, &delta);
            }
            self.submit_syntax_delta(buf_id, &delta);
        }
        for rel in dirty_paths {
            self.set_dirty_for_path(&rel, true);
        }
        if applied {
            self.rename_preview.rollback_stack.push(batch);
            self.last_edit_was_rename_batch = true;
            self.find_widget.mark_dirty();
            self.scroll_primary_caret_into_view();
            self.refresh_open_diff_tabs();
            self.sync_active_metadata();
        }
        self.focus_editor_pending = true;
        applied
    }

    /// Atomically rolls back the most recent multi-file Rename Preview batch (`0` byte drift).
    pub fn undo_last_rename_batch(&mut self) -> bool {
        let Some(batch) = self.rename_preview.rollback_stack.pop() else {
            return false;
        };
        let (deltas, dirty_updates) = rollback_rename_batch(&batch, &mut self.buffers);
        for (buf_id, delta) in deltas {
            if let Some(sup) = &self.lsp_supervisor
                && let Some(entry) = self.buffers.get(&buf_id)
            {
                sup.notify_did_change(&entry.buffer, &delta);
            }
            self.submit_syntax_delta(buf_id, &delta);
        }
        for (rel, was_dirty) in dirty_updates {
            self.set_dirty_for_path(&rel, was_dirty);
        }
        self.last_edit_was_rename_batch = false;
        self.find_widget.mark_dirty();
        self.refresh_open_diff_tabs();
        self.sync_active_metadata();
        true
    }

    /// Toggles virtual pure-CPU inlay hint rendering in the editor viewport.
    pub fn toggle_inlay_hints(&mut self) {
        let enabled = self.inlay_hints.toggle();
        if enabled {
            self.request_inlay_hints_for_all_open();
        }
        self.lsp_status_message = Some(if enabled {
            "Inlay Hints: On".to_owned()
        } else {
            "Inlay Hints: Off".to_owned()
        });
    }

    /// Requests `textDocument/inlayHint` for `buf_id` when inlay hints are enabled.
    pub(crate) fn request_inlay_hints_for_buffer(&self, buf_id: rscode_core::BufferId) {
        if !self.inlay_hints.enabled {
            return;
        }
        let (Some(sup), Some(entry)) = (&self.lsp_supervisor, self.buffers.get(&buf_id)) else {
            return;
        };
        if !self.editor_settings_for_lang(entry.language).inlay_hints_enabled {
            return;
        }
        let end_line = entry.buffer.line_count().saturating_sub(1);
        let range = lsp_types::Range::new(
            lsp_types::Position::new(0, 0),
            lsp_types::Position::new(end_line, u32::MAX / 2),
        );
        let _ = sup.request_inlay_hints(buf_id, range);
    }

    /// Requests `textDocument/inlayHint` for all open buffers matching `language`.
    pub(crate) fn request_inlay_hints_for_language(&self, language: rscode_syntax::LanguageId) {
        if !self.inlay_hints.enabled || self.lsp_supervisor.is_none() {
            return;
        }
        for (&buf_id, entry) in &self.buffers {
            if entry.language == language {
                self.request_inlay_hints_for_buffer(buf_id);
            }
        }
    }

    /// Requests `textDocument/inlayHint` for every currently open buffer.
    pub(crate) fn request_inlay_hints_for_all_open(&self) {
        if !self.inlay_hints.enabled || self.lsp_supervisor.is_none() {
            return;
        }
        for &buf_id in self.buffers.keys() {
            self.request_inlay_hints_for_buffer(buf_id);
        }
    }

    /// Queries the attached LSP server for `workspace/symbol` matches and tracks the latest request ID.
    pub fn request_workspace_symbols_live(&mut self, query: &str) {
        if let Some(sup) = &self.lsp_supervisor {
            self.pending_workspace_symbols_req_id =
                sup.request_workspace_symbols(query.to_owned());
        }
    }

    /// Sends `textDocument/prepareRename` for the active rename popup and records its seed text.
    pub(crate) fn trigger_prepare_rename(&mut self, buf_id: rscode_core::BufferId, pos: lsp_types::Position, seed: String) {
        self.rename_prepare_seed = seed;
        self.pending_prepare_rename_req_id = self
            .lsp_supervisor
            .as_ref()
            .and_then(|sup| sup.request_prepare_rename(buf_id, pos));
    }

    /// Renders M6 floating CodeAction Quick Fix menu and dual-pane Rename Preview modal.
    pub(crate) fn render_m6_overlays(
        &mut self,
        ui: &mut cpui::Ui<'_>,
        win_size: (f32, f32),
        viewport: cpui::Rect,
    ) {
        let code_action_res = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            render_code_action_menu(
                ui,
                &mut self.code_action_menu,
                viewport,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        match code_action_res {
            CodeActionMenuAction::None => {}
            CodeActionMenuAction::Apply(idx) => {
                let _ = self.apply_code_action(idx);
            }
            CodeActionMenuAction::Close => {
                self.code_action_menu.close();
                self.focus_editor_pending = true;
            }
        }
        let rename_preview_res = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            rename_preview::render_rename_preview_modal(
                ui,
                &mut self.rename_preview,
                win_size,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        match rename_preview_res {
            RenamePreviewAction::None => {}
            RenamePreviewAction::Apply => {
                let _ = self.apply_rename_preview_batch();
            }
            RenamePreviewAction::Cancel => {
                self.rename_preview.close();
                self.focus_editor_pending = true;
            }
        }
    }

    /// Runs the default build task (`Cmd/Ctrl+Shift+B`), streaming output to `OUTPUT`
    /// and forwarding Problem Matcher diagnostics straight into `PROBLEMS`.
    pub fn run_default_build_task(&mut self) -> bool {
        let Some(root) = self.task_root().map(Path::to_owned) else {
            return false;
        };
        self.tasks_ui.refresh_tasks(&root);
        let Some(task) = default_build_task(&self.tasks_ui.tasks).cloned() else {
            self.lsp_status_message = Some("No workspace tasks detected".to_owned());
            return false;
        };
        self.run_task_definition(&task, &root);
        true
    }

    /// Spawns `task` in `root` and applies its output presentation policy.
    pub fn run_task_definition(&mut self, task: &rscode_workspace::TaskDefinition, root: &Path) {
        let wake = self.make_wake_cb();
        let handle = TaskRunner::spawn(task, root, wake);
        self.tasks_ui.attach_handle(handle);
        match task.presentation.reveal {
            TaskReveal::Always => {
                if task.presentation.close && !self.panel_visible {
                    self.tasks_ui.restore_hidden_tab = Some(self.panel_tab);
                }
                self.reveal_task_output();
            }
            TaskReveal::Silent => self.tasks_ui.reveal_on_failure = true,
            TaskReveal::Never => {}
        }
    }

    fn reveal_task_output(&mut self) {
        self.panel_visible = true;
        self.panel_tab = crate::PanelTab::Output;
        self.view_containers.set_active(&crate::ViewContainerId::Output);
        self.terminal_focused = false;
    }

    pub(crate) fn poll_task_presentation(&mut self) {
        // Switching away transfers ownership, even if the user returns before completion.
        if self.tasks_ui.restore_hidden_tab.is_some()
            && (!self.panel_visible
                || self.panel_tab != crate::PanelTab::Output
                || self.view_containers.active_panel != crate::ViewContainerId::Output
                || self.tasks_ui.selected_channel() != tasks_ui::DEFAULT_OUTPUT_CHANNELS[0])
        {
            self.tasks_ui.restore_hidden_tab = None;
        }
        let Some(success) = self.tasks_ui.finished_success.take() else { return };
        if !success && self.tasks_ui.reveal_on_failure {
            self.reveal_task_output();
        } else if let Some(previous) = self.tasks_ui.restore_hidden_tab.take() {
            self.panel_visible = false;
            self.panel_tab = previous;
            self.view_containers.set_active(&crate::ViewContainerId::from_panel_tab(previous));
        }
    }

    /// Installs the `rscode` shell command symlink into `/usr/local/bin/rscode` (macOS/Unix).
    pub fn install_path_command(&mut self) -> PathInstallResult {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("rscode"));
        let target = PathBuf::from("/usr/local/bin/rscode");
        self.install_path_command_to(&exe, &target)
    }

    /// Injectable variant of [`Self::install_path_command`] for deterministic unit tests.
    pub fn install_path_command_to(
        &mut self,
        cli_binary: &Path,
        target_link: &Path,
    ) -> PathInstallResult {
        let res = install_cli_command_symlink(cli_binary, target_link);
        self.lsp_status_message = Some(res.message.clone());
        self.last_path_install_result = Some(res.clone());
        res
    }

    /// Handles M6 `LspEvent` variants routed from `WorkbenchApp::handle_lsp_event`.
    pub(crate) fn handle_m6_lsp_event(&mut self, event: LspEvent) {
        match event {
            LspEvent::PrepareRenameResolved {
                req_id,
                range,
                placeholder,
            } => {
                if self.pending_prepare_rename_req_id == Some(req_id) {
                    self.pending_prepare_rename_req_id = None;
                    if self.rename_popup.open && self.rename_popup.input == self.rename_prepare_seed {
                        if let Some(ph) = placeholder {
                            self.rename_popup.input = ph.clone();
                            self.rename_prepare_seed = ph;
                        } else if let Some(r) = range
                            && let Some(buf_id) = self.rename_popup.buffer_id
                            && let Some(entry) = self.buffers.get(&buf_id)
                        {
                            let enc = self
                                .lsp_supervisor
                                .as_ref()
                                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
                            let s = rscode_lsp::lsp_position_to_char_idx(entry.buffer.rope(), r.start, enc);
                            let e = rscode_lsp::lsp_position_to_char_idx(entry.buffer.rope(), r.end, enc);
                            if e > s {
                                let sliced = entry.buffer.rope().slice(s..e).to_string();
                                self.rename_popup.input = sliced.clone();
                                self.rename_prepare_seed = sliced;
                            }
                        }
                    }
                }
            }
            LspEvent::RenamePreviewReady {
                req_id,
                new_name,
                edit,
            } => {
                if self.rename_popup.pending_req_id == Some(req_id) {
                    self.rename_popup.pending_req_id = None;
                }
                let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                let sup_ref = self.lsp_supervisor.as_ref();
                self.rename_preview.open_from_workspace_edit(
                    new_name,
                    &edit,
                    root,
                    &self.buffers,
                    &self.path_to_buffer,
                    |lang| sup_ref.map_or(PositionEncoding::Utf16, |s| s.position_encoding(lang)),
                );
            }
            LspEvent::CodeActionsResolved { req_id, actions } => {
                self.code_action_menu.set_actions(req_id, actions);
            }
            LspEvent::WorkspaceSymbolsResolved { req_id, symbols } => {
                if self
                    .pending_workspace_symbols_req_id
                    .is_some_and(|expected| expected != req_id)
                {
                    return;
                }
                if self.pending_workspace_symbols_req_id == Some(req_id) {
                    self.pending_workspace_symbols_req_id = None;
                }
                let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                self.workspace_symbols = build_symbol_index_from_lsp(symbols, root);
            }
            LspEvent::InlayHintsResolved {
                buffer_id, hints, ..
            } => {
                self.inlay_hints.set_hints(buffer_id, hints);
            }
            _ => {}
        }
    }

    /// Builds Quick Input rows for `WorkspaceSymbols` (`#`) and `TaskPicker` modes.
    pub(crate) fn m6_quick_input_items(&self, mode: QuickInputMode, needle: &str) -> Vec<QuickInputItem> {
        match mode {
            QuickInputMode::WorkspaceSymbols => {
                let mut items: Vec<QuickInputItem> = self
                    .workspace_symbols
                    .search(needle, 100)
                    .into_iter()
                    .map(|hit| {
                        QuickInputItem::new(
                            hit.name,
                            if hit.container.is_empty() {
                                hit.display_path
                            } else {
                                format!("{} — {}", hit.container, hit.display_path)
                            },
                            format!("Ln {}", hit.line_0 + 1),
                            QuickInputAction::OpenLocation {
                                path: hit.path,
                                line_0: hit.line_0,
                                col_utf16: hit.col_utf16,
                            },
                        )
                    })
                    .collect();
                if items.is_empty() {
                    let needle_lower = needle.to_ascii_lowercase();
                    for file in &self.workspace_files {
                        for sym in &file.symbols {
                            if needle_lower.is_empty()
                                || sym.name.to_ascii_lowercase().contains(&needle_lower)
                            {
                                items.push(QuickInputItem::new(
                                    sym.name.clone(),
                                    file.rel_path.to_string_lossy().into_owned(),
                                    format!("Ln {}", sym.line),
                                    QuickInputAction::OpenLocation {
                                        path: file.rel_path.clone(),
                                        line_0: sym.line.saturating_sub(1),
                                        col_utf16: 0,
                                    },
                                ));
                            }
                        }
                    }
                }
                items
            }
            QuickInputMode::TaskPicker => {
                let needle_lower = needle.to_ascii_lowercase();
                self.tasks_ui
                    .tasks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        needle_lower.is_empty()
                            || t.label.to_ascii_lowercase().contains(&needle_lower)
                            || t.command.to_ascii_lowercase().contains(&needle_lower)
                    })
                    .map(|(idx, t)| {
                        let user = self.tasks_ui.user_start.is_some_and(|start| idx >= start);
                        QuickInputItem::new(
                            t.label.clone(),
                            if user {
                                "User".to_owned()
                            } else if t.args.is_empty() {
                                t.command.clone()
                            } else {
                                format!("{} {}", t.command, t.args.join(" "))
                            },
                            if user { String::new() } else { format!("{:?}", t.source) },
                            QuickInputAction::RunTask(idx, self.tasks_ui.task_generation),
                        )
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// Exact macOS `defaults write` command to disable `ApplePressAndHoldEnabled` for `rscode`.
pub const MACOS_PRESS_AND_HOLD_HINT: &str =
    "defaults write io.github.drswith.rscode ApplePressAndHoldEnabled -bool false";

/// Installs or verifies the `rscode` shell command symlink at `target_link` -> `cli_binary`.
///
/// Accepts injectable paths so unit tests can verify symlink creation, idempotence, and
/// safe error reporting without touching `/usr/local/bin`.
#[must_use]
pub fn install_cli_command_symlink(cli_binary: &Path, target_link: &Path) -> PathInstallResult {
    if !cli_binary.exists() {
        return PathInstallResult {
            ok: false,
            target_link: target_link.to_path_buf(),
            message: format!(
                "Shell Command: binary not found at {}",
                cli_binary.display()
            ),
            press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
        };
    }

    if let Ok(existing) = std::fs::read_link(target_link)
        && existing == cli_binary
    {
        return PathInstallResult {
            ok: true,
            target_link: target_link.to_path_buf(),
            message: format!(
                "Shell Command: 'rscode' already installed at {}",
                target_link.display()
            ),
            press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
        };
    }

    #[cfg(unix)]
    {
        if let Some(parent) = target_link.parent()
            && !parent.exists()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            return PathInstallResult {
                ok: false,
                target_link: target_link.to_path_buf(),
                message: format!(
                    "Shell Command: cannot create {} ({err}). Run: sudo ln -sf '{}' '{}'",
                    parent.display(),
                    cli_binary.display(),
                    target_link.display()
                ),
                press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
            };
        }
        if target_link.symlink_metadata().is_ok()
            && let Err(err) = std::fs::remove_file(target_link)
        {
            return PathInstallResult {
                ok: false,
                target_link: target_link.to_path_buf(),
                message: format!(
                    "Shell Command: cannot replace {} ({err}). Run: sudo ln -sf '{}' '{}'",
                    target_link.display(),
                    cli_binary.display(),
                    target_link.display()
                ),
                press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
            };
        }
        match std::os::unix::fs::symlink(cli_binary, target_link) {
            Ok(()) => PathInstallResult {
                ok: true,
                target_link: target_link.to_path_buf(),
                message: format!(
                    "Shell Command: 'rscode' installed at {}",
                    target_link.display()
                ),
                press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
            },
            Err(err) => PathInstallResult {
                ok: false,
                target_link: target_link.to_path_buf(),
                message: format!(
                    "Shell Command: permission denied installing {} ({err}). Run: sudo ln -sf '{}' '{}'",
                    target_link.display(),
                    cli_binary.display(),
                    target_link.display()
                ),
                press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
            },
        }
    }

    #[cfg(not(unix))]
    {
        PathInstallResult {
            ok: false,
            target_link: target_link.to_path_buf(),
            message: format!(
                "Shell Command: add '{}' to PATH manually on this platform.",
                cli_binary.parent().unwrap_or(cli_binary).display()
            ),
            press_and_hold_hint: MACOS_PRESS_AND_HOLD_HINT,
        }
    }
}
