use crate::{
    Arc, BufferEntry, BufferId, CommandId, DiffHeaderAction, DiffSource, DiffTabState,
    EditorGroupNode, EditorTab, ExternalChangeAction, HashSet, LanguageId, LineEnding, Path,
    PathBuf, Rope, ScmAction, SyntaxRequest, TabKind, TextBuffer, WorkbenchApp, build_hunk_patch,
    empty_syntax_snapshot, fs, read_head_blob, read_index_blob,
};

impl WorkbenchApp {
    /// Loads a disk file into `self.buffers` without replacing the active editor tab.
    pub(crate) fn open_buffer_from_disk(&mut self, rel_path: &Path) -> Option<BufferId> {
        let root = self.workspace_index.as_ref()?.root().to_path_buf();
        let abs = root.join(rel_path);
        let bytes = fs::read(&abs).ok()?;
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let lang = LanguageId::from_path(rel_path);
        let buf = TextBuffer::from_bytes_auto_detect(id, Some(abs), &bytes);
        let ver = buf.version();
        let rope = buf.rope().clone();
        let snap = self
            .extensions
            .hot_reload
            .highlight_if_matched(id, ver, rel_path, buf.rope())
            .unwrap_or_else(|| Arc::new(empty_syntax_snapshot(id, ver, lang)));
        let is_tm = self.extensions.hot_reload.matches_textmate_path(rel_path);
        self.path_to_buffer.insert(rel_path.to_path_buf(), id);
        self.buffers.insert(id, BufferEntry::new(buf, lang, snap));
        if !is_tm
            && let Some(worker) = &self.syntax_worker
        {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id: id,
                version: ver,
                language: lang,
                rope,
            });
            self.worker_seeded_buffers.insert(id);
        }
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&id)
        {
            sup.notify_did_open(&entry.buffer, entry.language);
        }
        Some(id)
    }

    /// Opens a dual-pane Diff tab comparing an in-memory dirty buffer against its modified disk bytes.
    pub fn open_external_conflict_diff(&mut self, buf_id: BufferId) -> Option<u64> {
        let (rel_path, mem_rope, disk_bytes) = {
            let entry = self.buffers.get(&buf_id)?;
            let (disk_bytes, _) = entry.external_conflict.clone()?;
            let rel = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone())?;
            (rel, entry.buffer.rope().clone(), disk_bytes)
        };
        // Conflict comparisons live in the main grid. Keep the edited file beside its diff.
        if self.editor_groups.modal.is_some() && self.active_buffer_id() == Some(buf_id) {
            self.dock_modal_json();
            self.editor_groups.modal.is_none().then_some(())?;
        }
        let disk_text = String::from_utf8_lossy(&disk_bytes).replace("\r\n", "\n");
        let disk_rope = Rope::from_str(&disk_text);

        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let state = DiffTabState::new(
            diff_id,
            rel_path.clone(),
            DiffSource::ExternalConflict,
            "Memory".to_owned(),
            "Disk".to_owned(),
            mem_rope,
            Some(disk_rope),
            None,
        );
        self.diff_tabs.insert(diff_id, state);

        let file_name = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let lang = LanguageId::from_path(&rel_path);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: format!("{file_name} (Memory ↔ Disk)"),
            rel_path,
            language: lang,
            kind: TabKind::Diff { diff_id },
            is_preview: true,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![file_name, "Memory ↔ Disk".to_owned()],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_grid_group_mut() {
            group.open_or_focus(tab, true);
        }
        self.prune_unreferenced_diff_tabs();
        self.diff_focused = true;
        self.focus_diff_pending = true;
        Some(diff_id)
    }

    pub(crate) fn collect_referenced_diff_ids(node: &EditorGroupNode, out: &mut HashSet<u64>) {
        match node {
            EditorGroupNode::Leaf(group) => {
                for tab in &group.tabs {
                    if let TabKind::Diff { diff_id } = tab.kind {
                        out.insert(diff_id);
                    }
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::collect_referenced_diff_ids(first, out);
                Self::collect_referenced_diff_ids(second, out);
            }
        }
    }

    pub(crate) fn prune_unreferenced_diff_tabs(&mut self) {
        if self.diff_tabs.is_empty() {
            return;
        }
        let mut live = HashSet::new();
        Self::collect_referenced_diff_ids(&self.editor_groups.root, &mut live);
        self.diff_tabs.retain(|id, _| live.contains(id));
    }

    /// Resolves an external disk conflict by reloading the on-disk bytes into memory.
    pub fn resolve_external_conflict_reload(&mut self, buf_id: BufferId) -> bool {
        let disk_bytes = self
            .buffers
            .get_mut(&buf_id)
            .and_then(|e| e.external_conflict.take().map(|(b, _)| b));
        let Some(bytes) = disk_bytes else {
            return false;
        };
        let (new_ver, new_rope, lang) = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            entry.buffer.accept_external_disk_bytes(&bytes);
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
        if let Some(rel) = self
            .path_to_buffer
            .iter()
            .find(|(_, id)| **id == buf_id)
            .map(|(p, _)| p.clone())
        {
            self.set_dirty_for_path(&rel, false);
        }
        self.find_widget.mark_dirty();
        self.sync_active_metadata();
        true
    }

    /// Resolves an external disk conflict by saving the in-memory buffer over the file on disk.
    pub fn resolve_external_conflict_overwrite(&mut self, buf_id: BufferId) -> bool {
        if let Some(entry) = self.buffers.get_mut(&buf_id) {
            entry.external_conflict = None;
        }
        self.save_buffer_by_id(buf_id)
    }

    /// Reconciles an externally modified workspace-relative file against any open buffer.
    pub fn reconcile_external_disk_path(&mut self, rel_path: &Path) -> Option<ExternalChangeAction> {
        let &buf_id = self.path_to_buffer.get(rel_path)?;
        let abs = if let Some(index) = &self.workspace_index {
            index.root().join(rel_path)
        } else {
            self.buffers.get(&buf_id)?.buffer.path()?.to_path_buf()
        };
        let disk_bytes = fs::read(&abs).ok()?;
        let disk_mtime = fs::metadata(&abs).ok().and_then(|m| m.modified().ok());
        let outcome = self
            .buffers
            .get_mut(&buf_id)?
            .buffer
            .reconcile_external_disk_change(disk_bytes, disk_mtime);
        match &outcome {
            Some(ExternalChangeAction::SilentReloaded) => {
                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                    entry.external_conflict = None;
                    entry.refresh_gutter_diff();
                    let ver = entry.buffer.version();
                    let lang = entry.language;
                    let rope = entry.buffer.rope().clone();
                    entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, lang));
                    if let Some(worker) = &self.syntax_worker {
                        worker.send(SyntaxRequest::ParseFull {
                            buffer_id: buf_id,
                            version: ver,
                            language: lang,
                            rope,
                        });
                    }
                    if let Some(sup) = &self.lsp_supervisor {
                        sup.notify_did_open(&entry.buffer, entry.language);
                    }
                }
                self.set_dirty_for_path(rel_path, false);
                self.find_widget.mark_dirty();
                self.sync_active_metadata();
            }
            Some(ExternalChangeAction::ConflictDetected {
                disk_bytes,
                disk_mtime,
            }) => {
                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                    entry.external_conflict = Some((disk_bytes.clone(), *disk_mtime));
                }
            }
            None => {}
        }
        outcome
    }

    /// Executes a [`ScmAction`] emitted by the Source Control sidebar.
    pub fn apply_scm_action(&mut self, action: ScmAction) {
        if self.handle_multi_root_scm_action(&action) {
            return;
        }
        match action {
            ScmAction::None => {}
            ScmAction::OpenHead(path) => {
                let head = self.scm_view.history().and_then(|history| history.head_hash.clone());
                if let (Some(worker), Some(hash)) = (&mut self.git_scm_worker, head) {
                    // The history viewer keeps both revisions read-only. HEAD is on the right.
                    worker.request_commit_diff(hash, path);
                } else {
                    self.route_git_error(format!("HEAD is unavailable for {}.", path.display()));
                }
            }
            ScmAction::Ignore(path) => self.show_ignore_rule(&path),
            ScmAction::RevealInExplorer(path) => self.reveal_explorer_resource(&path),
            ScmAction::RevealInFinder(path) => self.reveal_rel_path_in_status(&path),
            ScmAction::Commit => self.execute_command(CommandId::GIT_COMMIT),
            ScmAction::Refresh => self.execute_command(CommandId::GIT_REFRESH),
            ScmAction::Checkout if self.scm_checkout_available() => {
                self.open_quick_input(crate::QuickInputMode::BranchPicker, String::new());
            }
            ScmAction::StageAll => self.execute_command(CommandId::GIT_STAGE_ALL),
            ScmAction::UnstageAll => self.execute_command(CommandId::GIT_UNSTAGE_ALL),
            ScmAction::StageFile(rel) => {
                if let Some(worker) = &self.git_scm_worker {
                    worker.stage_file(rel);
                }
            }
            ScmAction::UnstageFile(rel) => {
                if let Some(worker) = &self.git_scm_worker {
                    worker.unstage_file(rel);
                }
            }
            ScmAction::RequestDiscard(rel) => {
                self.scm_view.request_discard(rel);
            }
            ScmAction::ConfirmDiscard(rel) => {
                self.scm_view.cancel_discard();
                if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    entry.external_conflict = None;
                }
                self.pending_discard_reload.insert(rel.clone());
                if let Some(worker) = &self.git_scm_worker {
                    worker.discard_changes(rel);
                }
            }
            ScmAction::CancelDiscard => {
                self.scm_view.cancel_discard();
            }
            ScmAction::OpenDiff { rel_path, staged } => {
                let _ = self.open_diff_tab(&rel_path, staged, true);
            }
            ScmAction::OpenFile(rel_path) => {
                let _ = self.open_file(&rel_path, false);
            }
            ScmAction::SelectCommit(hash) => {
                if self.scm_view.toggle_selected_commit(hash.clone())
                    && let Some(worker) = &self.git_scm_worker
                {
                    worker.request_commit_details(hash);
                }
            }
            ScmAction::OpenCommitDiff {
                commit_hash,
                rel_path,
            } => {
                if let Some(worker) = &mut self.git_scm_worker {
                    worker.request_commit_diff(commit_hash, rel_path);
                }
            }
            ScmAction::ExtensionCommand(cmd) => {
                self.invoke_extension_command(&cmd);
            }
            _ => {}
        }
    }

    /// Applies a [`DiffHeaderAction`] for `diff_id`.
    pub fn apply_diff_header_action(&mut self, diff_id: u64, action: DiffHeaderAction) {
        match action {
            DiffHeaderAction::None => {}
            DiffHeaderAction::ToggleInline => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    state.toggle_inline();
                }
            }
            DiffHeaderAction::PrevHunk => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    let _ = state.prev_change();
                }
            }
            DiffHeaderAction::NextHunk => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    let _ = state.next_change();
                }
            }
            DiffHeaderAction::StageHunk(hunk_idx) | DiffHeaderAction::RevertHunk(hunk_idx) => {
                let Some(patch) = self.working_tree_hunk_patch(diff_id, hunk_idx) else {
                    return;
                };
                if let Some(worker) = &self.git_scm_worker {
                    if matches!(action, DiffHeaderAction::StageHunk(_)) {
                        worker.stage_hunk_patch(patch);
                    } else {
                        // Reconcile disk changes normally. Only an explicit file discard forces a reload.
                        worker.revert_hunk_patch(patch);
                    }
                }
            }
        }
    }

    fn working_tree_hunk_patch(&mut self, diff_id: u64, hunk_idx: u32) -> Option<String> {
        let state = self.diff_tabs.get(&diff_id)?;
        if state.source != DiffSource::WorkingTree || state.right_rope_override.is_some()
            || self.git_scm_worker.as_ref()?.root() != self.workspace_index.as_ref()?.root()
        {
            return None;
        }
        let &buf_id = self.path_to_buffer.get(&state.rel_path)?;
        let entry = self.buffers.get(&buf_id)?;
        if entry.external_conflict.is_some() || self.scm_view.snapshot().is_some_and(|snapshot| {
            snapshot.working_tree.iter().any(|file| {
                file.rel_path == state.rel_path && file.status == rscode_workspace::GitFileStatus::Conflicted
            })
        }) {
            return None;
        }
        if entry.buffer.is_dirty() {
            let version = entry.buffer.version();
            if !self.save_buffer_by_id(buf_id) {
                return None;
            }
            // Format-on-save can renumber the blocks before the patch is built.
            if self.buffers.get(&buf_id)?.buffer.version() != version {
                self.route_git_error("Saving changed the diff. Select the block again.".into());
                return None;
            }
        }
        let state = self.diff_tabs.get(&diff_id)?;
        let right = self.buffers.get(&buf_id)?.buffer.rope();
        build_hunk_patch(&state.rel_path, &state.left_rope, right, hunk_idx)
    }

    pub(crate) fn reload_git_diff_baselines(&mut self) {
        let Some(root) = self.workspace_index.as_ref().map(|i| i.root().to_path_buf()) else {
            return;
        };
        let keys: Vec<u64> = self.diff_tabs.keys().copied().collect();
        for diff_id in keys {
            let Some((rel_path, source)) = self
                .diff_tabs
                .get(&diff_id)
                .map(|s| (s.rel_path.clone(), s.source))
            else {
                continue;
            };
            match source {
                DiffSource::WorkingTree => {
                    let base_bytes = read_index_blob(&root, &rel_path)
                        .or_else(|_| read_head_blob(&root, &rel_path))
                        .unwrap_or_default();
                    let base_text = String::from_utf8_lossy(&base_bytes).replace("\r\n", "\n");
                    let new_left = Rope::from_str(&base_text);
                    if let Some(state) = self.diff_tabs.get_mut(&diff_id)
                        && state.left_rope != new_left
                    {
                        state.set_left_rope(new_left);
                    }
                }
                DiffSource::Staged => {
                    let head_bytes = read_head_blob(&root, &rel_path).unwrap_or_default();
                    let idx_bytes = read_index_blob(&root, &rel_path).unwrap_or_default();
                    let head_text = String::from_utf8_lossy(&head_bytes).replace("\r\n", "\n");
                    let idx_text = String::from_utf8_lossy(&idx_bytes).replace("\r\n", "\n");
                    let new_left = Rope::from_str(&head_text);
                    let new_right = Rope::from_str(&idx_text);
                    if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                        if state.left_rope != new_left {
                            state.set_left_rope(new_left);
                        }
                        if state.right_rope_override.as_ref() != Some(&new_right) {
                            state.set_right_override(new_right);
                        }
                    }
                }
                DiffSource::ExternalConflict | DiffSource::Timeline | DiffSource::Comparison => {}
            }
        }
    }

    pub(crate) fn refresh_open_diff_tabs(&mut self) {
        for state in self.diff_tabs.values_mut() {
            if state.source == DiffSource::WorkingTree {
                let live = self
                    .path_to_buffer
                    .get(&state.rel_path)
                    .and_then(|id| self.buffers.get(id));
                if let Some(entry) = live {
                    state.recompute_if_needed(Some(entry.buffer.rope()), entry.buffer.version());
                } else {
                    state.recompute_if_needed(None, 0);
                }
            } else {
                state.recompute_if_needed(None, state.right_override_version);
            }
        }
    }

    /// Inserts a seeded deterministic 10,000-line Diff tab (for pure-CPU benchmarks/tests).
    #[doc(hidden)]
    pub fn open_synthetic_diff_tab_for_test(
        &mut self,
        title: &str,
        left_text: &str,
        right_text: &str,
    ) -> u64 {
        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let left_rope = Rope::from_str(left_text);
        let right_rope = Rope::from_str(right_text);
        let state = DiffTabState::new(
            diff_id,
            PathBuf::from(title),
            DiffSource::Staged,
            "HEAD".to_owned(),
            "Index".to_owned(),
            left_rope,
            Some(right_rope),
            None,
        );
        self.diff_tabs.insert(diff_id, state);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title: title.to_owned(),
            rel_path: PathBuf::from(title),
            language: LanguageId::Rust,
            kind: TabKind::Diff { diff_id },
            is_preview: false,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![title.to_owned(), "HEAD ↔ Index".to_owned()],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_grid_group_mut() {
            group.open_or_focus(tab, false);
        }
        self.diff_focused = true;
        self.focus_diff_pending = true;
        diff_id
    }
}
