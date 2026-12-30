use crate::model::build_breadcrumbs_for_path;
use crate::{
    Arc, CliTarget, EDITOR_TAB_WIDTH, EditorGroup, EditorGroupNode, EditorGroups, EditorTab,
    OsString, Path, PathBuf, Rect, Selection, SelectionSet, SessionGroupNode, SessionSplitAxis,
    SessionTab, SingleInstance, SplitAxis, SyntaxRequest, TabKind, TerminalSession, TextBuffer,
    WorkbenchApp, WorkspaceIndex, empty_syntax_snapshot, fs, parse_cli_target, read_git_branch,
};

impl WorkbenchApp {
    /// Enables live OS PTY shell spawning for this workbench instance (used in desktop & E2E tests).
    pub fn enable_live_pty(&mut self) {
        self.live_pty_enabled = true;
        // Replace the deterministic seeded headless placeholder when switching to live mode.
        if self.terminals.len() == 1 && self.terminals[0].child_pid().is_none() {
            self.terminals.clear();
            self.active_terminal_idx = 0;
        }
    }

    /// Configures editor cursor blinking (`editor.cursorBlinking`). Default is `true`.
    pub fn set_editor_cursor_blinking(&mut self, enabled: bool) {
        self.cursor_blink.set_editor_blinking(enabled);
    }

    /// Configures terminal cursor blinking (`terminal.integrated.cursorBlinking`). Default is `false`.
    pub fn set_terminal_cursor_blinking(&mut self, enabled: bool) {
        self.cursor_blink.set_terminal_blinking(enabled);
    }

    /// Returns whether editor cursor blinking is enabled.
    #[must_use]
    pub fn editor_cursor_blinking(&self) -> bool {
        self.cursor_blink.editor_blink_enabled()
    }

    /// Returns whether terminal cursor blinking is enabled.
    #[must_use]
    pub fn terminal_cursor_blinking(&self) -> bool {
        self.cursor_blink.terminal_blink_enabled()
    }

    /// Returns the effective editor cursor blink visibility for the current frame.
    #[must_use]
    pub fn editor_cursor_blink_visible(&self) -> bool {
        self.cursor_blink.editor_cursor_visible()
    }

    /// Returns the effective terminal cursor blink visibility for the current frame.
    #[must_use]
    pub fn terminal_cursor_blink_visible(&self) -> bool {
        self.cursor_blink.terminal_cursor_visible()
    }

    /// Switches cursor blink into deterministic virtual-clock mode (no background thread).
    pub fn enable_virtual_cursor_blink_for_test(&mut self) {
        self.cursor_blink.enable_virtual_clock_for_test();
    }

    /// Advances the virtual cursor blink clock by `dt`, returning `true` if visibility changed.
    pub fn advance_cursor_blink(&mut self, dt: std::time::Duration) -> bool {
        self.cursor_blink.sync_focus(self.editor_focused, self.terminal_focused);
        self.cursor_blink.advance_virtual(dt)
    }

    /// Overrides host window active state for deterministic blur/focus cursor blink tests.
    pub fn set_window_active_for_test(&mut self, active: bool) {
        self.cursor_blink.set_window_active_for_test(active);
    }

    /// Returns the last laid-out rect of the header `Close Group` button for `group_id`.
    #[must_use]
    pub fn group_close_button_rect_for_test(&self, group_id: u64) -> Option<Rect> {
        self.group_close_rects
            .iter()
            .find(|(gid, _)| *gid == group_id)
            .map(|(_, r)| *r)
    }

    /// Returns the last laid-out rect of the header `More Actions` button for `group_id`.
    #[must_use]
    pub fn group_more_button_rect_for_test(&self, group_id: u64) -> Option<Rect> {
        self.group_more_rects
            .iter()
            .find(|(gid, _)| *gid == group_id)
            .map(|(_, r)| *r)
    }

    /// Releases buffers and diff tabs no longer referenced by any open tab after closing tabs.
    pub(crate) fn release_closed_tabs(&mut self, removed: Vec<EditorTab>) {
        self.prune_unreferenced_diff_tabs();
        for tab in removed {
            if let TabKind::Terminal { session_id } = tab.kind {
                self.tab_views.remove(&tab.id);
                if let Some(idx) = self.terminals.iter().position(|s| s.id == session_id) {
                    self.kill_terminal_at(idx);
                }
                continue;
            }
            if self.editor_groups.modal.as_ref().is_some_and(|group| {
                group.tabs.iter().any(|open| open.rel_path == tab.rel_path)
            }) {
                continue;
            }
            self.close_buffer_if_unreferenced(&tab.rel_path);
        }
        self.sync_active_metadata();
    }

    /// Attaches a `SingleInstance` handle drained inside `App::update()`.
    pub fn attach_single_instance(&mut self, instance: SingleInstance) {
        self.single_instance = Some(instance);
    }

    /// Drains any pending `SingleInstance` CLI activations, opens their targets relative to
    /// `activation.cwd()`, and returns the collected activation tokens for window focusing.
    pub fn poll_single_instance(&mut self) -> Vec<Option<String>> {
        let Some(instance) = self.single_instance.take() else {
            return Vec::new();
        };
        let activations: Vec<_> = instance.activations().collect();
        self.single_instance = Some(instance);
        let mut tokens = Vec::with_capacity(activations.len());
        for activation in activations {
            self.open_cli_targets(activation.args(), Some(activation.cwd()));
            tokens.push(activation.activation_token().map(ToOwned::to_owned));
        }
        tokens
    }

    /// Returns all currently open terminal sessions.
    #[must_use]
    pub fn terminals(&self) -> &[TerminalSession] {
        &self.terminals
    }

    /// Returns the active terminal if any.
    #[must_use]
    pub fn active_terminal(&self) -> Option<&TerminalSession> {
        self.terminals.get(self.active_terminal_idx)
    }

    /// Returns a mutable reference to the active terminal session, if any.
    pub fn active_terminal_mut(&mut self) -> Option<&mut TerminalSession> {
        self.terminals.get_mut(self.active_terminal_idx)
    }

    /// Creates a new wake callback connected to `shared_waker`.
    pub(crate) fn make_wake_cb(&self) -> Box<dyn Fn() + Send + Sync> {
        let ws = Arc::clone(&self.shared_waker);
        Box::new(move || { if let Ok(g) = ws.lock() && let Some(w) = g.as_ref() { w.wake(); } })
    }

    pub(crate) fn restore_session_groups(&mut self, node: &SessionGroupNode, active_group_index: usize) {
        let mut next_group_id = 1_u64;
        let mut leaves: Vec<(u64, Vec<SessionTab>, usize)> = Vec::new();
        let mut next_tab_id = 1_u64;
        let restored = self.build_group_node_from_session(
            node,
            &mut next_group_id,
            &mut next_tab_id,
            &mut leaves,
        );
        if leaves.is_empty() {
            return;
        }
        let has_any_tab = leaves.iter().any(|(_, tabs, _)| !tabs.is_empty());
        if !has_any_tab {
            return;
        }
        let target_active = leaves
            .get(active_group_index)
            .or_else(|| leaves.first())
            .map_or(1, |(gid, _, _)| *gid);
        self.editor_groups = EditorGroups {
            root: restored,
            active_group_id: target_active,
            group_mru: leaves.iter().map(|(id, _, _)| *id)
                .filter(|&id| id != target_active).chain(std::iter::once(target_active)).collect(),
            modal: None,
            next_group_id,
            next_tab_id,
        };
        self.editor_group_count = self.editor_groups.leaf_count();

        // Apply saved cursor line:col for each restored tab's open buffer.
        for (_, tabs, _) in leaves {
            for st in tabs {
                let rel = self.normalize_to_workspace_rel(&st.rel_path);
                if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    let line_0 = st.cursor_line.saturating_sub(1);
                    let col_0 = st.cursor_col.saturating_sub(1);
                    let max_line = entry.buffer.line_count().saturating_sub(1);
                    let char_idx = entry.buffer.char_index_at_visual_col(
                        line_0.min(max_line),
                        col_0,
                        EDITOR_TAB_WIDTH,
                    );
                    entry
                        .buffer
                        .set_selections(SelectionSet::single(Selection::caret(char_idx)));
                }
            }
        }
        self.sync_active_metadata();
    }

    pub(crate) fn normalize_to_workspace_rel(&self, path: &Path) -> PathBuf {
        if let Some(index) = &self.workspace_index
            && path.is_absolute()
            && let Ok(rel) = path.strip_prefix(index.root())
        {
            return rel.to_path_buf();
        }
        path.to_path_buf()
    }

    pub(crate) fn build_group_node_from_session(
        &mut self,
        node: &SessionGroupNode,
        next_group_id: &mut u64,
        next_tab_id: &mut u64,
        leaves: &mut Vec<(u64, Vec<SessionTab>, usize)>,
    ) -> EditorGroupNode {
        match node {
            SessionGroupNode::Leaf { tabs, active_tab, locked } => {
                let gid = *next_group_id;
                *next_group_id += 1;
                let mut built_tabs = Vec::new();
                for st in tabs {
                    let rel = self.normalize_to_workspace_rel(&st.rel_path);
                    let Some(buf_id) = self.load_buffer_if_needed(&rel) else {
                        continue;
                    };
                    let Some(entry) = self.buffers.get(&buf_id) else {
                        continue;
                    };
                    let title = rel
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("untitled")
                        .to_owned();
                    let tab_id = *next_tab_id;
                    *next_tab_id += 1;
                    let crumbs = build_breadcrumbs_for_path(
                        &rel,
                        &entry.syntax,
                        st.cursor_line.saturating_sub(1),
                    );
                    built_tabs.push(EditorTab {
                        id: tab_id,
                        title,
                        rel_path: rel,
                        language: entry.language,
                        kind: TabKind::Text,
                        is_preview: st.is_preview && !st.is_sticky,
                        is_sticky: st.is_sticky,
                        is_dirty: entry.buffer.is_dirty(),
                        cursor_line: st.cursor_line.max(1),
                        cursor_col: st.cursor_col.max(1),
                        line_ending: entry.buffer.line_ending(),
                        breadcrumbs: crumbs,
                    });
                    self.tab_views.entry(tab_id).or_default();
                }
                let active_idx = if built_tabs.is_empty() {
                    0
                } else {
                    (*active_tab).min(built_tabs.len() - 1)
                };
                leaves.push((gid, tabs.clone(), active_idx));
                EditorGroupNode::Leaf(EditorGroup {
                    id: gid,
                    is_locked: *locked,
                    tabs: built_tabs,
                    active_tab: active_idx,
                })
            }
            SessionGroupNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let e_axis = match axis {
                    SessionSplitAxis::Horizontal => SplitAxis::Horizontal,
                    SessionSplitAxis::Vertical => SplitAxis::Vertical,
                };
                let first_node = Box::new(self.build_group_node_from_session(
                    first,
                    next_group_id,
                    next_tab_id,
                    leaves,
                ));
                let second_node = Box::new(self.build_group_node_from_session(
                    second,
                    next_group_id,
                    next_tab_id,
                    leaves,
                ));
                EditorGroupNode::Split {
                    axis: e_axis,
                    ratio: ratio.clamp(0.15, 0.85),
                    first: first_node,
                    second: second_node,
                }
            }
        }
    }

    /// Opens a single parsed CLI target (`.code-workspace`, directory, or file with optional `:line:col`).
    pub fn open_cli_target(&mut self, target: &CliTarget) {
        if target
            .path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("code-workspace"))
            && target.path.is_file()
        {
            let _ = self.open_workspace_file(&target.path);
            return;
        }
        if target.path.is_dir() {
            let root = target.path.clone();
            if let Ok(index) = WorkspaceIndex::open(root.clone(), self.make_wake_cb()) {
                self.git_branch = read_git_branch(index.root());
                self.replace_workspace_roots(rscode_workspace::MultiRootWorkspace::single_folder(
                    root.clone(),
                ));
                self.workspace_index = Some(index);
                self.workspace_paths = vec![root];
                self.search_view.cancel_job();
                self.search_view.results.clear();
                self.git_scm_worker = None;
                self.scm_view.clear_snapshot();
                self.maybe_start_git_scm_worker();
            }
            return;
        }
        let open_path = if let Some(index) = &self.workspace_index
            && let Ok(rel) = target.path.strip_prefix(index.root())
        {
            rel.to_path_buf()
        } else if target.path.is_absolute() && self.workspace_index.is_none() {
            if let Some(parent) = target.path.parent()
                && parent.is_dir()
                && let Ok(index) = WorkspaceIndex::open(parent.to_path_buf(), self.make_wake_cb())
            {
                let rel = target
                    .path
                    .strip_prefix(parent)
                    .unwrap_or(&target.path)
                    .to_path_buf();
                self.git_branch = read_git_branch(index.root());
                self.workspace_index = Some(index);
                self.workspace_paths = vec![parent.to_path_buf()];
                self.git_scm_worker = None;
                self.scm_view.clear_snapshot();
                self.maybe_start_git_scm_worker();
                rel
            } else {
                target.path.clone()
            }
        } else {
            target.path.clone()
        };
        if self.open_file(&open_path, false)
            && let Some(line) = target.line
        {
            self.goto_line_in_active_tab(line, target.col);
        }
    }

    /// Resolves and opens raw CLI argument strings relative to `cwd` (including `--add <dir>`).
    pub fn open_cli_targets(&mut self, raw_args: &[OsString], cwd: Option<&Path>) {
        let mut iter = raw_args.iter();
        while let Some(arg) = iter.next() {
            if let Some(s) = arg.to_str() {
                if s == "--add" {
                    if let Some(dir_os) = iter.next() {
                        let t = parse_cli_target(Path::new(dir_os), cwd);
                        if t.path.is_dir() {
                            self.add_root_folder(t.path, None);
                        }
                    }
                    continue;
                }
                if let Some(rest) = s.strip_prefix("--add=") {
                    if !rest.is_empty() {
                        let t = parse_cli_target(Path::new(rest), cwd);
                        if t.path.is_dir() {
                            self.add_root_folder(t.path, None);
                        }
                    }
                    continue;
                }
            }
            let target = parse_cli_target(Path::new(arg), cwd);
            self.open_cli_target(&target);
        }
    }

    /// Executes atomic cross-file batch replace over current undismissed search results.
    ///
    /// Returns the total number of replacements applied.
    pub fn execute_project_replace_all(&mut self) -> usize {
        self.search_view.cancel_job();
        if self.search_view.query.is_empty() || self.search_view.results.total_matches() == 0 {
            return 0;
        }
        let mut query = self.search_view.build_query();
        self.apply_search_settings_to_query(&mut query);
        let replacement = self.search_view.replace_text.clone();
        let preserve_case = self.search_view.preserve_case;
        if let Some(index) = &self.workspace_index {
            let root = index.root().to_path_buf();
            match rscode_workspace::search::apply_project_batch_replace_with_options(
                &root,
                self.search_view.results.groups(),
                &query,
                &replacement,
                preserve_case,
            ) {
                Ok(report) => {
                    // Reload any open clean buffers modified on disk and trigger ParseFull + diff refresh.
                    for rel_path in &report.modified_paths {
                        if let Some(&buf_id) = self.path_to_buffer.get(rel_path) {
                            let abs = root.join(rel_path);
                            let is_clean = self
                                .buffers
                                .get(&buf_id)
                                .is_some_and(|e| !e.buffer.is_dirty());
                            if is_clean && let Ok(bytes) = fs::read(&abs) {
                                let new_buf =
                                    TextBuffer::from_bytes_auto_detect(buf_id, Some(abs), &bytes);
                                let new_ver = new_buf.version();
                                let new_rope = new_buf.rope().clone();
                                let lang = self.buffers[&buf_id].language;
                                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                                    entry.buffer = new_buf;
                                    entry.syntax = Arc::new(empty_syntax_snapshot(
                                        buf_id, new_ver, lang,
                                    ));
                                    entry.refresh_gutter_diff();
                                }
                                if let Some(worker) = &self.syntax_worker {
                                    worker.send(SyntaxRequest::ParseFull {
                                        buffer_id: buf_id,
                                        version: new_ver,
                                        language: lang,
                                        rope: new_rope,
                                    });
                                }
                            }
                        }
                    }
                    self.search_view.results.clear();
                    self.search_view.error = None;
                    self.search_view.status_message = Some(format!(
                        "Replaced {} occurrences across {} files",
                        report.replacements_applied, report.files_modified
                    ));
                    self.find_widget.mark_dirty();
                    self.sync_active_metadata();
                    report.replacements_applied
                }
                Err(err) => {
                    self.search_view.error = Some(err.to_string());
                    0
                }
            }
        } else {
            // In-memory batch replace strictly over undismissed matches, honoring `preserve_case`.
            let mut total = 0_usize;
            let mut files = 0_usize;
            let groups: Vec<(PathBuf, Vec<rscode_workspace::SearchMatch>)> = self
                .search_view
                .results
                .groups()
                .iter()
                .map(|g| (g.rel_path.clone(), g.matches.clone()))
                .collect();
            for (rel, matches) in groups {
                let count = self.replace_in_memory_matches(&rel, &matches, &query, &replacement, preserve_case);
                if count > 0 {
                    total += count;
                    files += 1;
                }
            }
            self.search_view.results.clear();
            self.search_view.status_message = Some(format!(
                "Replaced {total} occurrences across {files} files"
            ));
            self.find_widget.mark_dirty();
            self.sync_active_metadata();
            total
        }
    }
}
