use crate::{
    BufferId, DiffSource, DiffTabState, EditCommand, EditDelta, EditorGroupNode,
    EolMode, FindWidgetAction, HashMap, LanguageId, Path, PathBuf, Range, Selection, SelectionSet,
    SyntaxRequest, TabKind, WorkbenchApp, apply_save_transforms,
};

impl WorkbenchApp {
    pub(crate) fn auto_save_buffer_allowed(&self, buf_id: BufferId) -> bool {
        if !self.resolved_settings.files_auto_save_workspace_files_only() {
            return true;
        }
        let Some(path) = self.buffer_abs_path(buf_id) else {
            return false;
        };
        let Ok(path) = std::fs::canonicalize(path) else {
            return false;
        };
        self.multi_root.workspace.roots().iter()
            .map(|root| root.root_path.as_path())
            .chain(self.workspace_index.iter().map(|index| index.root()))
            .any(|root| std::fs::canonicalize(root).is_ok_and(|root| path.starts_with(root)))
    }

    pub(crate) fn apply_editor_command(&mut self, cmd: EditCommand) -> bool {
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let delta = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            entry.buffer.apply_edit(cmd)
        };
        if delta.changed {
            self.finish_editor_edit(buf_id, &delta);
        }
        delta.changed
    }

    pub(crate) fn finish_editor_edit(&mut self, buf_id: BufferId, delta: &EditDelta) {
        self.cursor_blink.notify_activity();
        self.auto_save
            .on_buffer_edited(buf_id, std::time::Instant::now());
        self.last_edit_was_rename_batch = false;
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_change(&entry.buffer, delta);
            self.request_inlay_hints_for_buffer(buf_id);
        }
        self.submit_syntax_delta(buf_id, delta);
        self.find_widget.mark_dirty();
        self.sync_dirty_tabs(buf_id);
        self.scroll_primary_caret_into_view();
        self.sync_active_metadata();
    }

    // A working copy may be visible in more than one group, including a non-active tab.
    fn sync_dirty_tabs(&mut self, buf_id: BufferId) {
        let Some(entry) = self.buffers.get(&buf_id) else { return };
        if let Some((path, _)) = self.path_to_buffer.iter().find(|(_, id)| **id == buf_id) {
            Self::set_dirty_for_path_in_node(
                &mut self.editor_groups.root, &self.diff_tabs, path, entry.buffer.is_dirty(),
            );
        }
    }

    /// Saves the active buffer atomically to disk, emits `didSave`, and triggers formatting when
    /// `editor.formatOnSave` is enabled.
    pub fn save_active_buffer(&mut self) -> bool {
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let saved = self.save_buffer_by_id(buf_id);
        if saved
            && let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_save(&entry.buffer);
            let eff = self.editor_settings_for_lang(entry.language);
            if eff.format_on_save
                && !self.saving_after_format
                && let Some(req_id) = sup.request_formatting(buf_id, eff.render.tab_width, eff.insert_spaces)
            {
                self.pending_format_on_save_reqs.insert(req_id);
            }
        }
        saved
    }

    pub(crate) fn save_buffer_by_id(&mut self, buf_id: BufferId) -> bool {
        self.save_buffer_by_id_with_overwrite(buf_id, false)
    }

    pub(crate) fn save_buffer_by_id_with_overwrite(
        &mut self,
        buf_id: BufferId,
        allow_external_overwrite: bool,
    ) -> bool {
        self.auto_save.clear_buffer(buf_id);
        if !allow_external_overwrite
            && let Some(path) = self.buffer_abs_path(buf_id)
            && let Ok(disk_bytes) = std::fs::read(&path)
            && let Some(entry) = self.buffers.get(&buf_id)
            && !entry.buffer.disk_bytes_match_saved_baseline(&disk_bytes)
        {
            let mtime = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());
            if let Some(entry) = self.buffers.get_mut(&buf_id) {
                entry.external_conflict = Some((disk_bytes, mtime));
                entry.refresh_gutter_diff();
            }
            if let Some(rel) = self.path_to_buffer.iter().find(|(_, id)| **id == buf_id).map(|(p, _)| p.clone()) {
                self.set_dirty_for_path(&rel, true);
            }
            return false;
        }
        let (trim_ws, insert_final_nl, eol) = match self.buffers.get(&buf_id) {
            Some(entry) => {
                let eff = self.editor_settings_for_lang(entry.language);
                (eff.trim_trailing_whitespace, eff.insert_final_newline, eff.eol)
            }
            None => return false,
        };
        let save_res = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            if trim_ws || insert_final_nl || eol != EolMode::Auto {
                let original = entry.buffer.rope().to_string();
                let transformed = apply_save_transforms(&original, trim_ws, insert_final_nl, eol);
                if transformed != original {
                    let end = entry.buffer.rope().len_chars();
                    entry.buffer.apply_edit(EditCommand::ReplaceRanges {
                        edits: vec![(0..end, transformed)],
                    });
                }
            }
            if entry.buffer.path().is_some_and(Path::is_absolute) {
                entry.buffer.save_atomic(None)
            } else if let Some(index) = &self.workspace_index
                && let Some(rel) = entry.buffer.path().map(Path::to_path_buf)
            {
                let abs = index.root().join(rel);
                entry.buffer.save_atomic(Some(&abs))
            } else {
                entry.buffer.mark_saved();
                Ok(())
            }
        };
        match save_res {
            Ok(()) => {
                if let Some(entry) = self.buffers.get_mut(&buf_id) {
                    entry.external_conflict = None;
                    entry.refresh_gutter_diff();
                }
                self.sync_dirty_tabs(buf_id);
                self.last_settings_error = None;
                self.sync_settings_on_buffer_save(buf_id);
                self.record_local_history_after_save(buf_id);
                self.refresh_git_scm();
                self.sync_active_metadata();
                true
            }
            Err(err) => {
                self.last_settings_error = Some(err.to_string());
                false
            }
        }
    }

    pub(crate) fn set_dirty_for_path(&mut self, rel_path: &Path, is_dirty: bool) {
        Self::set_dirty_for_path_in_node(
            &mut self.editor_groups.root,
            &self.diff_tabs,
            rel_path,
            is_dirty,
        );
    }

    pub(crate) fn set_dirty_for_path_in_node(
        node: &mut EditorGroupNode,
        diff_tabs: &HashMap<u64, DiffTabState>,
        rel_path: &Path,
        is_dirty: bool,
    ) {
        match node {
            EditorGroupNode::Leaf(group) => {
                for tab in &mut group.tabs {
                    if tab.rel_path == rel_path {
                        let writable = match tab.kind {
                            TabKind::Text => true,
                            TabKind::Diff { diff_id } => diff_tabs
                                .get(&diff_id)
                                .is_some_and(|d| d.source == DiffSource::WorkingTree),
                            TabKind::Terminal { .. } | TabKind::MarkdownPreview | TabKind::SvgPreview | TabKind::SettingsEditor | TabKind::KeybindingsEditor | TabKind::ExtensionDetail { .. } => false,
                        };
                        if !writable {
                            continue;
                        }
                        if is_dirty {
                            tab.mark_dirty();
                        } else {
                            tab.is_dirty = false;
                        }
                    }
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::set_dirty_for_path_in_node(first, diff_tabs, rel_path, is_dirty);
                Self::set_dirty_for_path_in_node(second, diff_tabs, rel_path, is_dirty);
            }
        }
    }

    pub(crate) fn undo_active_buffer(&mut self) {
        if self.last_edit_was_rename_batch && self.undo_last_rename_batch() {
            return;
        }
        let Some(buf_id) = self.active_buffer_id() else {
            return;
        };
        let Some(delta) = self.buffers.get_mut(&buf_id).and_then(|e| e.buffer.undo()) else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_change(&entry.buffer, &delta);
        }
        self.submit_syntax_delta(buf_id, &delta);
        self.find_widget.mark_dirty();
        self.sync_dirty_tabs(buf_id);
        self.scroll_primary_caret_into_view();
        self.refresh_open_diff_tabs();
        self.sync_active_metadata();
    }

    pub(crate) fn redo_active_buffer(&mut self) {
        let Some(buf_id) = self.active_buffer_id() else {
            return;
        };
        let Some(delta) = self.buffers.get_mut(&buf_id).and_then(|e| e.buffer.redo()) else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            sup.notify_did_change(&entry.buffer, &delta);
        }
        self.submit_syntax_delta(buf_id, &delta);
        self.find_widget.mark_dirty();
        self.sync_dirty_tabs(buf_id);
        self.scroll_primary_caret_into_view();
        self.refresh_open_diff_tabs();
        self.sync_active_metadata();
    }

    pub(crate) fn open_find_widget(&mut self, expand_replace: bool) {
        let seed = self
            .active_buffer_entry()
            .and_then(|e| {
                let p = e.buffer.selections().primary();
                // findController.ts: Find seeds from the current word, Replace only from a selection.
                let range = if p.is_caret() && !expand_replace {
                    e.buffer.word_range_at(p.head)
                } else {
                    p.start()..p.end()
                };
                (!range.is_empty()).then(|| e.buffer.rope().slice(range).to_string())
            })
            .filter(|s| !s.contains('\n'));
        let seed = seed.map(|query| if self.find_widget.is_regex { regex::escape(&query) } else { query });
        self.find_widget.open_widget(expand_replace, seed);
        if let Some(buf_id) = self.active_buffer_id()
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            self.find_widget.refresh_for_buffer(&entry.buffer);
        }
    }

    pub(crate) fn jump_to_find_match(&mut self, range: Range<usize>) {
        if let Some(entry) = self.active_buffer_entry_mut() {
            entry
                .buffer
                .set_selections(SelectionSet::single(Selection::range(
                    range.start,
                    range.end,
                )));
        }
        self.scroll_primary_caret_into_view();
        self.sync_active_metadata();
    }

    pub(crate) fn apply_find_action(&mut self, action: FindWidgetAction) {
        match action {
            FindWidgetAction::None => {}
            FindWidgetAction::Close => {
                self.find_widget.close();
                self.focus_editor_pending = true;
            }
            FindWidgetAction::QueryChanged => {
                if let Some(id) = self.active_buffer_id()
                    && let Some(entry) = self.buffers.get(&id)
                {
                    self.find_widget.refresh_for_buffer(&entry.buffer);
                    if let Some(range) = self.find_widget.matches().get(self.find_widget.active_match).cloned() {
                        self.jump_to_find_match(range);
                    }
                }
            }
            FindWidgetAction::NextMatch => {
                if let Some(buf_id) = self.active_buffer_id()
                    && let Some(entry) = self.buffers.get(&buf_id)
                {
                    self.find_widget.refresh_for_buffer(&entry.buffer);
                }
                if let Some(range) = self.find_widget.step_next() {
                    self.jump_to_find_match(range);
                }
            }
            FindWidgetAction::PrevMatch => {
                if let Some(buf_id) = self.active_buffer_id()
                    && let Some(entry) = self.buffers.get(&buf_id)
                {
                    self.find_widget.refresh_for_buffer(&entry.buffer);
                }
                if let Some(range) = self.find_widget.step_prev() {
                    self.jump_to_find_match(range);
                }
            }
            FindWidgetAction::ToggleScope => {
                if let Some(id) = self.active_buffer_id()
                    && let Some(entry) = self.buffers.get(&id) {
                    self.find_widget.toggle_scope(&entry.buffer);
                }
            }
            FindWidgetAction::ReplaceCurrent | FindWidgetAction::ReplaceAll => {
                let Some(id) = self.active_buffer_id() else { return; };
                let Some(entry) = self.buffers.get_mut(&id) else { return; };
                match self.find_widget.replace(&mut entry.buffer, action == FindWidgetAction::ReplaceAll) {
                    Ok(Some(delta)) if delta.changed => self.finish_editor_edit(id, &delta),
                    Ok(_) => {}
                    Err(err) => self.find_widget.error = Some(err),
                }
            }
        }
    }

    /// Closes all tabs matching `rel_path` across every group and prunes any emptied splits.
    pub fn close_tabs_for_path(&mut self, rel_path: &Path) {
        Self::close_matching_tabs_in_node(&mut self.editor_groups.root, rel_path);
        if self.editor_groups.modal.as_ref().is_some_and(|g| g.tabs.iter().any(|t| t.rel_path == rel_path)) {
            self.close_modal_json();
        }
        self.close_buffer_if_unreferenced(rel_path);
        self.editor_groups.prune_empty_groups(self.close_empty_groups);
        self.prune_unreferenced_diff_tabs();
        self.sync_active_metadata();
    }

    pub(crate) fn path_is_open_in_node(node: &EditorGroupNode, rel_path: &Path) -> bool {
        match node {
            EditorGroupNode::Leaf(group) => group.tabs.iter().any(|t| t.rel_path == rel_path),
            EditorGroupNode::Split { first, second, .. } => {
                Self::path_is_open_in_node(first, rel_path)
                    || Self::path_is_open_in_node(second, rel_path)
            }
        }
    }

    pub(crate) fn close_buffer_if_unreferenced(&mut self, rel_path: &Path) {
        if Self::path_is_open_in_node(&self.editor_groups.root, rel_path)
            || self.editor_groups.modal.as_ref().is_some_and(|g| g.tabs.iter().any(|t| t.rel_path == rel_path))
        {
            return;
        }
        if let Some(buf_id) = self.path_to_buffer.remove(rel_path) {
            if let Some(sup) = &self.lsp_supervisor {
                sup.notify_did_close(buf_id);
            }
            self.buffers.remove(&buf_id);
            self.inlay_hints.remove_buffer(buf_id);
            self.worker_seeded_buffers.remove(&buf_id);
            if let Some(worker) = &self.syntax_worker {
                worker.send(SyntaxRequest::CloseBuffer { buffer_id: buf_id });
            }
            if self.completion_popup.buffer_id == Some(buf_id) {
                self.completion_popup.close();
            }
        }
    }

    pub(crate) fn close_matching_tabs_in_node(node: &mut EditorGroupNode, rel_path: &Path) {
        match node {
            EditorGroupNode::Leaf(group) => {
                group.tabs.retain(|t| t.rel_path != rel_path);
                if group.active_tab >= group.tabs.len() {
                    group.active_tab = group.tabs.len().saturating_sub(1);
                }
            }
            EditorGroupNode::Split { first, second, .. } => {
                Self::close_matching_tabs_in_node(first, rel_path);
                Self::close_matching_tabs_in_node(second, rel_path);
            }
        }
    }

    pub(crate) fn rename_open_tabs(&mut self, old_rel: &Path, new_rel: &Path, abs_new: Option<PathBuf>) {
        // A folder rename also moves any open children, including unsaved buffers.
        let children: Vec<_> = self.path_to_buffer.keys()
            .filter(|path| path.as_path() != old_rel && path.starts_with(old_rel))
            .cloned()
            .collect();
        for child in children {
            let suffix = child.strip_prefix(old_rel).expect("child of renamed folder");
            self.rename_open_file(&child, &new_rel.join(suffix), abs_new.as_ref().map(|p| p.join(suffix)));
        }
        self.rename_open_file(old_rel, new_rel, abs_new);
        self.last_synced_breadcrumbs_key = None;
        self.sync_active_metadata();
    }

    fn rename_open_file(&mut self, old_rel: &Path, new_rel: &Path, abs_new: Option<PathBuf>) {
        if let Some(buf_id) = self.path_to_buffer.remove(old_rel) {
            self.path_to_buffer.insert(new_rel.to_path_buf(), buf_id);
            if let Some(entry) = self.buffers.get_mut(&buf_id) {
                entry.buffer.set_path(abs_new);
                entry.invalidate_breadcrumbs();
                entry.language = LanguageId::from_path(new_rel);
            }
        }
        let new_title = new_rel
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("untitled")
            .to_owned();
        let groups = &mut self.editor_groups;
        for id in groups.leaf_ids().into_iter().chain(groups.modal.as_ref().map(|g| g.id)) {
            if let Some(group) = groups.find_group_mut(id) {
                for tab in &mut group.tabs {
                    if tab.rel_path == old_rel {
                        tab.rel_path = new_rel.to_path_buf();
                        tab.title.clone_from(&new_title);
                        tab.language = LanguageId::from_path(new_rel);
                    }
                }
            }
        }
    }
}
