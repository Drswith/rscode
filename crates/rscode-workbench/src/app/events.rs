use crate::{
    Arc, AutoSaveMode, BufferId, CompletionPopupState, DiagnosticsStore, DiffSource, EditDelta,
    HoverCardState, LspEvent, LspSupervisor, Path, PathBuf, ReferencesPopupState, RenamePopupState,
    ResolvedReferenceItem, SyntaxRequest, WorkbenchApp, WorkbenchSettings, WorkspaceIndex,
    empty_syntax_snapshot, fs, relativize_display_path, status_bar, ts_edit_to_input_edit,
    uri_to_path,
};

impl WorkbenchApp {
    /// Attaches a custom [`LspSupervisor`] (e.g., backed by a mock server in integration tests),
    /// replacing any previous instance and sending `didOpen` for currently open buffers.
    pub fn attach_lsp_supervisor(&mut self, supervisor: LspSupervisor) {
        let open_ids: Vec<BufferId> = self.buffers.iter().filter(|(_, e)| e.buffer.path().is_some_and(Path::is_absolute)).map(|(&id, e)| { supervisor.notify_did_open(&e.buffer, e.language); id }).collect();
        self.lsp_supervisor = Some(supervisor);
        for id in open_ids { self.request_inlay_hints_for_buffer(id); }
    }

    /// Returns a reference to the attached [`LspSupervisor`], if any.
    #[must_use]
    pub fn lsp_supervisor(&self) -> Option<&LspSupervisor> {
        self.lsp_supervisor.as_ref()
    }

    /// Returns a reference to the workspace [`DiagnosticsStore`].
    #[must_use]
    pub fn diagnostics(&self) -> &DiagnosticsStore {
        &self.diagnostics
    }

    /// Returns loaded [`WorkbenchSettings`].
    #[must_use]
    pub fn settings(&self) -> &WorkbenchSettings {
        &self.settings
    }

    /// Returns the last warm completion request round-trip latency in milliseconds.
    #[must_use]
    pub fn last_completion_latency_ms(&self) -> Option<f64> {
        self.last_completion_latency_ms
    }

    /// Returns the current [`CompletionPopupState`].
    #[must_use]
    pub fn completion_popup(&self) -> &CompletionPopupState {
        &self.completion_popup
    }

    /// Returns the current [`HoverCardState`].
    #[must_use]
    pub fn hover_card(&self) -> &HoverCardState {
        &self.hover_card
    }

    /// Returns the current [`ReferencesPopupState`].
    #[must_use]
    pub fn references_popup(&self) -> &ReferencesPopupState {
        &self.references_popup
    }

    /// Returns the current [`RenamePopupState`].
    #[must_use]
    pub fn rename_popup(&self) -> &RenamePopupState {
        &self.rename_popup
    }

    /// Returns the depth of the navigation back stack (`F12` / `Ctrl+-`).
    #[must_use]
    pub fn nav_back_len(&self) -> usize {
        self.nav_history.back_len()
    }

    /// Returns the depth of the navigation forward stack (`Ctrl+Shift+-`).
    #[must_use]
    pub fn nav_forward_len(&self) -> usize {
        self.nav_history.forward_len()
    }

    /// Returns a mutable reference to [`DiagnosticsStore`] (for deterministic snapshot/UI tests).
    #[doc(hidden)]
    pub fn diagnostics_mut_for_test(&mut self) -> &mut DiagnosticsStore {
        &mut self.diagnostics
    }

    /// Returns a mutable reference to [`CompletionPopupState`] (for deterministic snapshot tests).
    #[doc(hidden)]
    pub fn completion_popup_mut_for_test(&mut self) -> &mut CompletionPopupState {
        &mut self.completion_popup
    }

    /// Returns a mutable reference to [`HoverCardState`] (for deterministic snapshot tests).
    #[doc(hidden)]
    pub fn hover_card_mut_for_test(&mut self) -> &mut HoverCardState {
        &mut self.hover_card
    }

    /// Updates the completion popup fuzzy filter directly (for headless integration tests).
    #[doc(hidden)]
    pub fn type_filter_for_test(&mut self, filter: &str) {
        self.completion_popup.update_filter(filter.to_owned());
    }

    /// Sets the inline rename popup input text directly (for headless integration tests).
    #[doc(hidden)]
    pub fn set_rename_input_for_test(&mut self, text: &str) {
        self.rename_popup.input = text.to_owned();
    }

    /// Returns the current LSP status bar message, if any.
    #[must_use]
    pub fn lsp_status_message(&self) -> Option<&str> {
        self.lsp_status_message.as_deref()
    }

    /// Non-blocking drain of background `SyntaxWorker` snapshots, `WorkspaceIndex` events,
    /// active `SearchJobHandle` matches, live PTY terminal output, and `LspEvent`s.
    pub fn poll_background_updates(&mut self) {
        let _ = self.cursor_blink.poll();
        self.poll_settings_io_events();
        self.poll_keybindings_updates();
        self.poll_locale_worker();
        self.poll_settings_import_worker();
        status_bar::pickers::poll_branch_picker_updates(self);
        self.poll_timeline_updates();
        if let Some(watcher) = &self.settings_watcher
            && let Some(evt) = watcher.poll()
        {
            match evt {
                rscode_workspace::SettingsWatchEvent::Reloaded(resolved) => {
                    self.apply_resolved_settings(resolved);
                }
                rscode_workspace::SettingsWatchEvent::Error(err) => {
                    self.last_settings_error = Some(err);
                }
            }
        }
        if self.auto_save.mode() != AutoSaveMode::Off {
            self.auto_save
                .drain_due(std::time::Instant::now(), &mut self.auto_save_due_buf);
            if !self.auto_save_due_buf.is_empty() {
                let due = std::mem::take(&mut self.auto_save_due_buf);
                for buf_id in &due {
                    if self.buffers.get(buf_id).is_some_and(|e| e.buffer.is_dirty())
                        && self.auto_save_buffer_allowed(*buf_id)
                    {
                        let _ = self.save_buffer_by_id(*buf_id);
                    }
                }
                self.auto_save_due_buf = due;
                self.auto_save_due_buf.clear();
            }
        }
        self.poll_extensions_updates();
        self.poll_ext_ui_updates();
        self.poll_remote_updates();
        if let Some(worker) = &self.syntax_worker {
            for snap in worker.drain_snapshots() {
                if let Some(entry) = self.buffers.get_mut(&snap.buffer_id)
                    && snap.version >= entry.syntax.version
                {
                    entry.syntax = snap;
                }
            }
        }
        // Update open buffers and tree focus before the watcher reconciles the same rename.
        if self.multi_root.explorer_job.as_ref().is_some_and(|job| job.before_watch) {
            self.poll_explorer_job();
        }
        if let Some(index) = &mut self.workspace_index {
            self.modified_paths_scratch.clear();
            let _ = index.poll_updates_with_paths(&mut self.modified_paths_scratch);
            if !self.modified_paths_scratch.is_empty() {
                let paths = std::mem::take(&mut self.modified_paths_scratch);
                for rel in &paths {
                    let _ = self.reconcile_external_disk_path(rel);
                }
                self.modified_paths_scratch = paths;
                self.modified_paths_scratch.clear();
                self.refresh_git_scm();
            }
        }
        let mut scm_updated = false;
        self.poll_multi_root_git();
        self.poll_multi_root_search();
        if let Some(worker) = &mut self.git_scm_worker {
            if let Some(snap) = worker.poll_snapshot() {
                self.git_branch.clone_from(&snap.branch);
                self.scm_view.set_snapshot(snap);
                scm_updated = true;
            }
            // The worker already woke this frame. Only status snapshots invalidate baselines.
            if let Some(hist) = worker.poll_history() {
                self.scm_view.set_history(hist);
            }
            if let Some(details) = worker.poll_commit_details() {
                self.scm_view.set_commit_details(details);
            }
            if let Some(err) = worker.poll_error() {
                let msg = err.to_string();
                self.scm_view.error_message = Some(msg.clone());
                self.scm_view.status_message = None;
                self.route_git_error(msg);
            }
        }
        if let Some(diff) = self.git_scm_worker.as_mut().and_then(|w| w.poll_commit_diff()) {
            let _ = self.open_commit_diff_tab(diff);
        }
        if scm_updated {
            let status_map = self.scm_view.explorer_git_statuses();
            if let Some(index) = &mut self.workspace_index {
                let _ = index.set_git_statuses(status_map);
            }
            // Only explicit whole-file discards can replace unsaved text.
            if !self.pending_discard_reload.is_empty() {
                let pending: Vec<PathBuf> = self.pending_discard_reload.drain().collect();
                let root_opt = self.workspace_index.as_ref().map(|i| i.root().to_path_buf());
                for rel in pending {
                    if let Some(root) = &root_opt {
                        let abs = root.join(&rel);
                        if abs.is_file() {
                            if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                                && let Ok(disk_bytes) = fs::read(&abs)
                            {
                                let (new_ver, new_rope, lang) = {
                                    let entry = self.buffers.get_mut(&buf_id).expect("buffer exists");
                                    entry.external_conflict = None;
                                    entry.buffer.accept_external_disk_bytes(&disk_bytes);
                                    entry.refresh_gutter_diff();
                                    let ver = entry.buffer.version();
                                    let rope = entry.buffer.rope().clone();
                                    let lang = entry.language;
                                    entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, lang));
                                    (ver, rope, lang)
                                };
                                if let Some(worker) = &self.syntax_worker {
                                    worker.send(SyntaxRequest::ParseFull {
                                        buffer_id: buf_id,
                                        version: new_ver,
                                        language: lang,
                                        rope: new_rope,
                                    });
                                }
                                if let Some(sup) = &self.lsp_supervisor
                                    && let Some(entry) = self.buffers.get(&buf_id)
                                {
                                    sup.notify_did_open(&entry.buffer, entry.language);
                                }
                                self.set_dirty_for_path(&rel, false);
                            }
                        } else {
                            // Untracked file was removed on discard.
                            self.close_tabs_for_path(&rel);
                        }
                    }
                }
            }
            // An SCM snapshot can be unrelated to the edit. The file watcher handles dirty conflicts.
            let wt_rels: Vec<PathBuf> = self
                .diff_tabs
                .values()
                .filter(|s| s.source == DiffSource::WorkingTree)
                .map(|s| s.rel_path.clone())
                .collect();
            for rel in wt_rels {
                if let Some(entry) = self.path_to_buffer.get(&rel).and_then(|id| self.buffers.get(id))
                    && !entry.buffer.is_dirty() && entry.external_conflict.is_none()
                {
                    let _ = self.reconcile_external_disk_path(&rel);
                }
            }
            self.reload_git_diff_baselines();
        }
        self.refresh_open_diff_tabs();
        let _ = self.search_view.poll_job();
        self.poll_terminal_spawns();
        for sess in &mut self.terminals {
            let _ = sess.drain_pty_output();
        }
        self.sync_terminal_titles();
        self.poll_task_picker();
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let _ = self.tasks_ui.poll_events(root, &mut self.diagnostics);
        self.poll_task_presentation();
        self.drain_task_and_lsp_events();
        self.poll_preview_updates();
        self.drain_dap_events();
        self.sync_active_metadata();
    }

    pub(crate) fn handle_lsp_event(&mut self, event: LspEvent) {
        match event {
            LspEvent::ServerStateChanged {
                language,
                ready,
                message,
                ..
            } => {
                if ready {
                    self.lsp_status_message = Some(format!("LSP: {} ready", language.display_name()));
                    self.request_inlay_hints_for_language(language);
                } else {
                    self.lsp_status_message = message.and_then(|msg| crate::explorer::format_lsp_status_message(language, &msg));
                }
            }
            LspEvent::DiagnosticsPublished { path, items, .. } => {
                let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                self.diagnostics.set_diagnostics(path, root, items);
            }
            LspEvent::CompletionResolved { req_id, items } => {
                let filter = self.completion_filter_from_active_buffer();
                if let Some(latency_ms) =
                    self.completion_popup
                        .set_items(req_id, items, filter, self.is_dark_theme)
                {
                    self.last_completion_latency_ms = Some(latency_ms);
                }
            }
            LspEvent::HoverResolved { req_id, blocks } => {
                self.hover_card.set_blocks(req_id, blocks);
            }
            LspEvent::LocationResolved { req_id, locations } => {
                if self.pending_def_req_id == Some(req_id) {
                    self.pending_def_req_id = None;
                    if let Some(loc) = locations.into_iter().next()
                        && let Some(path) = uri_to_path(&loc.uri)
                    {
                        self.jump_to_location(
                            &path,
                            loc.range.start.line,
                            loc.range.start.character,
                            true,
                        );
                    }
                } else if self.references_popup.pending_req_id == Some(req_id) {
                    self.references_popup.pending_req_id = None;
                    let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                    let mut items = Vec::with_capacity(locations.len());
                    for loc in locations {
                        let Some(path) = uri_to_path(&loc.uri) else {
                            continue;
                        };
                        let display_path = relativize_display_path(&path, root);
                        let preview = self.read_line_preview(&path, loc.range.start.line);
                        items.push(ResolvedReferenceItem {
                            path,
                            display_path,
                            line_0: loc.range.start.line,
                            col_utf16: loc.range.start.character,
                            line_1: loc.range.start.line.saturating_add(1),
                            col_1: loc.range.start.character.saturating_add(1),
                            preview,
                        });
                    }
                    self.references_popup.items = items;
                    self.references_popup.selected = 0;
                    self.references_popup.open = true;
                }
            }
            LspEvent::FormattingEdits {
                req_id,
                buffer_id,
                version,
                edits,
            } => {
                let is_format_on_save = self.pending_format_on_save_reqs.remove(&req_id);
                let version_matches = self
                    .buffers
                    .get(&buffer_id)
                    .is_some_and(|e| e.buffer.version() == version);
                if !version_matches {
                    return;
                }
                if !edits.is_empty() {
                    let _ = self.apply_lsp_edits_to_buffer(buffer_id, &edits);
                }
                if is_format_on_save && !edits.is_empty() {
                    self.saving_after_format = true;
                    let _ = self.save_buffer_by_id(buffer_id);
                    self.saving_after_format = false;
                }
            }
            LspEvent::WorkspaceEditApplied { req_id, edit, .. } => {
                if req_id.is_some() && self.rename_popup.pending_req_id == req_id {
                    self.rename_popup.pending_req_id = None;
                }
                self.apply_workspace_edit(&edit);
            }
            other => self.handle_extended_lsp_event(other),
        }
    }

    pub(crate) fn submit_syntax_delta(&mut self, buffer_id: BufferId, delta: &EditDelta) {
        if !delta.changed {
            return;
        }
        let Some(entry) = self.buffers.get(&buffer_id) else {
            return;
        };
        if let Some(path) = entry.buffer.path()
            && self.submit_textmate_parse(buffer_id, delta.version, path, entry.buffer.rope())
        {
            return;
        }
        let Some(worker) = &self.syntax_worker else {
            return;
        };
        if !self.worker_seeded_buffers.contains(&buffer_id) || delta.ts_edits.is_empty() {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id,
                version: delta.version,
                language: entry.language,
                rope: entry.buffer.rope().clone(),
            });
            self.worker_seeded_buffers.insert(buffer_id);
            return;
        }
        let edits: Vec<rscode_syntax::InputEdit> =
            delta.ts_edits.iter().map(ts_edit_to_input_edit).collect();
        if edits.len() == 1 {
            worker.send(SyntaxRequest::ParseIncremental {
                buffer_id,
                version: delta.version,
                rope: entry.buffer.rope().clone(),
                edit: edits[0],
            });
        } else {
            worker.send(SyntaxRequest::ParseIncrementalBatch {
                buffer_id,
                version: delta.version,
                rope: entry.buffer.rope().clone(),
                edits,
            });
        }
    }
}
