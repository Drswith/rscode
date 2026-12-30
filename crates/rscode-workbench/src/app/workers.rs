use crate::{
    BufferId, DiffSource, DiffTabState, EditorGroup, EditorTab, GitScmWorker, LanguageId,
    LineEnding, LspSupervisor, Path, Rope, ScmViewState, SyntaxRequest, SyntaxWorker, TabKind,
    Waker, WorkbenchApp, read_head_blob, read_index_blob, resolve_git_dir,
};

impl WorkbenchApp {
    pub(crate) fn ensure_workers(&mut self, waker: Waker) {
        if !self.waker_installed {
            if let Ok(mut guard) = self.shared_waker.lock() {
                *guard = Some(waker.clone());
            }
            self.waker_installed = true;
            if let Some(instance) = &self.single_instance {
                instance.wake_with(waker);
            }
        }
        if self.settings_watcher.is_none()
            && (self.settings_path.is_some() || self.live_pty_enabled)
        {
            let ws_root = self.workspace_index.as_ref().map(|i| i.root().to_path_buf());
            self.settings_watcher = Some(rscode_workspace::SettingsWatcher::spawn(
                self.settings_path.clone(),
                ws_root,
                self.make_wake_cb(),
            ));
        }
        if self.keybindings_watcher.is_none()
            && let Some(kb_path) = self.keybindings_path.clone()
        {
            self.keybindings_watcher = Some(rscode_workspace::KeybindingsWatcher::spawn(
                kb_path,
                self.make_wake_cb(),
            ));
        }
        if self.syntax_worker.is_none() {
            self.syntax_worker = Some(SyntaxWorker::spawn(self.make_wake_cb()));
            // Seed ParseFull into the worker for all currently open buffers so subsequent
            // incremental edits always hit a valid parse tree.
            for (&buf_id, entry) in &self.buffers {
                if let Some(path) = entry.buffer.path()
                    && self.submit_textmate_parse(
                        buf_id,
                        entry.buffer.version(),
                        path,
                        entry.buffer.rope(),
                    )
                {
                    self.worker_seeded_buffers.insert(buf_id);
                } else if let Some(worker) = &self.syntax_worker {
                    worker.send(SyntaxRequest::ParseFull {
                        buffer_id: buf_id,
                        version: entry.buffer.version(),
                        language: entry.language,
                        rope: entry.buffer.rope().clone(),
                    });
                    self.worker_seeded_buffers.insert(buf_id);
                }
            }
        }
        if self.lsp_supervisor.is_none()
            && let Some(index) = &self.workspace_index
        {
            let root = index.root().to_path_buf();
            let specs = self.settings.build_lsp_specs();
            let sup = LspSupervisor::with_specs(root, specs, self.make_wake_cb());
            for entry in self.buffers.values() {
                if entry.buffer.path().is_some_and(Path::is_absolute) {
                    sup.notify_did_open(&entry.buffer, entry.language);
                }
            }
            self.lsp_supervisor = Some(sup);
        }
        if self.git_scm_worker.is_none() {
            self.maybe_start_git_scm_worker();
        }
        if self.cursor_blink.needs_worker() {
            self.cursor_blink.ensure_worker(self.make_wake_cb());
        }
    }

    pub(crate) fn maybe_start_git_scm_worker(&mut self) {
        if self.git_scm_worker.is_some() || self.scm_view.git_probed {
            return;
        }
        let Some(root) = self.workspace_index.as_ref().map(|i| i.root().to_path_buf()) else {
            return;
        };
        if !self.git_enabled {
            return;
        }
        self.scm_view.git_probed = true;
        self.scm_view.has_git_repo = resolve_git_dir(&root).is_some(); if !self.scm_view.has_git_repo { return; }
        if let Ok(worker) = GitScmWorker::open(root, self.make_wake_cb()) {
            worker.set_autorefresh(self.git_autorefresh);
            worker.set_git_program(self.git_program.clone());
            self.git_scm_worker = Some(worker);
        }
    }

    /// Attaches a custom [`GitScmWorker`] (e.g. for deterministic integration tests).
    pub fn attach_git_scm_worker(&mut self, worker: GitScmWorker) {
        self.git_scm_worker = Some(worker);
    }

    /// Triggers an asynchronous Git SCM snapshot refresh, if a worker is attached.
    pub fn refresh_git_scm(&mut self) {
        if !self.git_enabled {
            return;
        }
        if self.git_scm_worker.is_none() {
            self.maybe_start_git_scm_worker();
        }
        if self.git_autorefresh
            && let Some(worker) = &self.git_scm_worker
        {
            worker.refresh();
        }
    }

    /// Returns a reference to the Source Control sidebar state.
    #[must_use]
    pub fn scm_view(&self) -> &ScmViewState {
        &self.scm_view
    }

    /// Returns a mutable reference to the Source Control sidebar state.
    pub fn scm_view_mut(&mut self) -> &mut ScmViewState {
        &mut self.scm_view
    }

    /// Returns the active [`DiffTabState`] if the active tab is a Diff editor.
    #[must_use]
    pub fn active_diff_tab(&self) -> Option<&DiffTabState> {
        let TabKind::Diff { diff_id } = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)?
            .kind
        else {
            return None;
        };
        self.diff_tabs.get(&diff_id)
    }

    /// Returns a mutable reference to the active [`DiffTabState`] if the active tab is a Diff editor.
    pub fn active_diff_tab_mut(&mut self) -> Option<&mut DiffTabState> {
        let TabKind::Diff { diff_id } = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)?
            .kind
        else {
            return None;
        };
        self.diff_tabs.get_mut(&diff_id)
    }

    /// Returns `true` if `buf_id` currently has an unresolved external on-disk modification conflict.
    #[must_use]
    pub fn buffer_external_conflict(&self, buf_id: BufferId) -> bool {
        self.buffers
            .get(&buf_id)
            .is_some_and(|e| e.external_conflict.is_some())
    }

    /// Opens (or refreshes) a pure-CPU Diff editor tab for `rel_path`.
    ///
    /// - When `staged == false`: compares Git Index (falling back to `HEAD` when absent/untracked)
    ///   against the live editable working-tree buffer so multi-hunk `Stage Hunk`/`Revert Hunk`
    ///   always produce valid `git apply --unidiff-zero` patches.
    /// - When `staged == true`: compares `HEAD` (left read-only) vs Git index blob (right read-only).
    pub fn open_diff_tab(&mut self, rel_path: &Path, staged: bool, preview: bool) -> Option<u64> {
        let root = self.workspace_index.as_ref()?.root().to_path_buf();

        let (source, left_title, right_title, left_bytes, right_override, live_right_rope, live_right_ver) =
            if staged {
                let head_bytes = read_head_blob(&root, rel_path).unwrap_or_default();
                let idx_bytes = read_index_blob(&root, rel_path).unwrap_or_default();
                let idx_text = String::from_utf8_lossy(&idx_bytes).replace("\r\n", "\n");
                (
                    DiffSource::Staged,
                    "HEAD".to_owned(),
                    "Index".to_owned(),
                    head_bytes,
                    Some(Rope::from_str(&idx_text)),
                    None,
                    1,
                )
            } else {
                // Use the staged index blob as baseline so Working Tree hunk patches match what
                // `git apply --cached` expects; fall back to HEAD when untracked/missing from index.
                let base_bytes = read_index_blob(&root, rel_path)
                    .or_else(|_| read_head_blob(&root, rel_path))
                    .unwrap_or_default();
                // Ensure the file is loaded as a live editable buffer so right-pane typing works.
                let abs = root.join(rel_path);
                if !self.path_to_buffer.contains_key(rel_path) && abs.is_file() {
                    let _ = self.open_buffer_from_disk(rel_path);
                }
                let (r_rope, r_ver) = self
                    .path_to_buffer
                    .get(rel_path)
                    .and_then(|id| self.buffers.get(id))
                    .map(|e| (e.buffer.rope().clone(), e.buffer.version()))
                    .unwrap_or_else(|| (Rope::new(), 1));
                (
                    DiffSource::WorkingTree,
                    "Index".to_owned(),
                    "Working Tree".to_owned(),
                    base_bytes,
                    None,
                    Some(r_rope),
                    r_ver,
                )
            };

        let left_text = String::from_utf8_lossy(&left_bytes).replace("\r\n", "\n");
        let left_rope = Rope::from_str(&left_text);

        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let mut state = DiffTabState::new(
            diff_id,
            rel_path.to_path_buf(),
            source,
            left_title.clone(),
            right_title.clone(),
            left_rope,
            right_override,
            live_right_rope.as_ref(),
        );
        state.recompute_if_needed(live_right_rope.as_ref(), live_right_ver);
        self.diff_tabs.insert(diff_id, state);

        let file_name = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("diff");
        let title = if staged {
            format!("{file_name} (Index)")
        } else {
            format!("{file_name} (Working Tree)")
        };
        let lang = LanguageId::from_path(rel_path);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path: rel_path.to_path_buf(),
            language: lang,
            kind: TabKind::Diff { diff_id },
            is_preview: preview,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![
                rel_path.to_string_lossy().into_owned(),
                format!("{left_title} ↔ {right_title}"),
            ],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_grid_group_mut() {
            group.open_or_focus(tab, preview);
        }
        self.prune_unreferenced_diff_tabs();
        self.terminal_focused = false;
        self.editor_focused = false;
        self.diff_focused = true;
        self.focus_diff_pending = true;
        Some(diff_id)
    }

    /// Opens a read-only diff tab comparing `<commit_hash>^:<rel_path>` vs `<commit_hash>:<rel_path>`.
    pub(super) fn open_commit_diff_tab(&mut self, diff: rscode_workspace::GitCommitDiff) -> Option<u64> {
        let rscode_workspace::GitCommitDiff { commit_hash, rel_path, left_bytes, right_bytes } = diff;
        let left_text = String::from_utf8_lossy(&left_bytes).replace("\r\n", "\n");
        let right_text = String::from_utf8_lossy(&right_bytes).replace("\r\n", "\n");
        let short = &commit_hash[..commit_hash.len().min(7)];
        let left_title = format!("{short}^");
        let right_title = short.to_owned();

        let state = DiffTabState::new(
            self.next_diff_id,
            rel_path.clone(),
            DiffSource::Timeline,
            left_title,
            right_title,
            Rope::from_str(&left_text),
            Some(Rope::from_str(&right_text)),
            None,
        );
        let file_name = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("diff");
        let title = format!("{file_name} ({short})");
        Some(self.open_readonly_diff(state, title))
    }

    pub(crate) fn open_readonly_diff(&mut self, mut state: DiffTabState, title: String) -> u64 {
        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        state.id = diff_id;
        let rel_path = state.rel_path.clone();
        let pair = if state.source == DiffSource::Comparison {
            format!("({} ↔ {})", state.left_title, state.right_title)
        } else {
            format!("{} ↔ {}", state.left_title, state.right_title)
        };
        self.diff_tabs.insert(diff_id, state);
        let lang = LanguageId::from_path(&rel_path);
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path: rel_path.to_path_buf(),
            language: lang,
            kind: TabKind::Diff { diff_id },
            is_preview: true,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![
                rel_path.to_string_lossy().into_owned(),
                pair,
            ],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_grid_group_mut() {
            group.open_or_focus(tab, true);
        }
        self.prune_unreferenced_diff_tabs();
        self.terminal_focused = false;
        self.editor_focused = false;
        self.diff_focused = true;
        self.focus_diff_pending = true;
        diff_id
    }
}
