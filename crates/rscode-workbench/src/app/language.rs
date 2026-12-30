use crate::{
    BufferId, EDITOR_LINE_HEIGHT, EDITOR_TAB_WIDTH, EditorGroup, EditorLayout, LanguageId,
    NavLocation, Path, PositionEncoding, Rect, WorkbenchApp, WorkspaceIndex, apply_lsp_text_edits,
    char_idx_to_lsp_position, editor_canvas, fs, lsp_position_to_char_idx, refactor,
    relativize_path,
};

impl WorkbenchApp {
    /// Triggers an LSP completion request at the active editor caret (`Ctrl+Space` or `.` / `::`).
    pub fn trigger_completion(&mut self) {
        let Some((buf_id, pos, char_idx, lang)) = self.active_lsp_cursor() else {
            return;
        };
        // Scan backward across identifier chars so mid-word `Ctrl+Space` filters and replaces the prefix.
        let trigger_char_idx = self.buffers.get(&buf_id).map_or(char_idx, |entry| {
            let rope = entry.buffer.rope();
            let mut idx = char_idx.min(rope.len_chars());
            while idx > 0 {
                let ch = rope.char(idx - 1);
                if ch.is_alphanumeric() || ch == '_' {
                    idx -= 1;
                } else {
                    break;
                }
            }
            idx
        });
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        let req_id = match &self.lsp_supervisor {
            Some(sup) => {
                let _ = lang;
                sup.request_completion(buf_id, pos)
            }
            None => return,
        };
        if let Some(req_id) = req_id {
            self.completion_popup.begin_request(
                req_id,
                buf_id,
                trigger_char_idx,
                (win_x, win_y),
                line_h,
            );
        }
    }

    /// Accepts the completion candidate at `original_index` and applies its edits (including `additional_text_edits`).
    pub fn accept_completion_item(&mut self, original_index: usize) -> bool {
        let Some(buf_id) = self.completion_popup.buffer_id else {
            self.completion_popup.close();
            return false;
        };
        let Some(entry) = self.completion_popup.items.get(original_index) else {
            self.completion_popup.close();
            return false;
        };
        let item = entry.item.clone();
        let trigger_char_idx = self.completion_popup.trigger_char_idx;
        self.completion_popup.close();

        let (encoding, caret_char_idx) = {
            let Some(buf_entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let enc = self
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(buf_entry.language));
            (enc, buf_entry.buffer.selections().primary().head)
        };

        let mut edits: Vec<lsp_types::TextEdit> = Vec::new();
        if let Some(additional) = item.additional_text_edits {
            edits.extend(additional);
        }
        if let Some(text_edit) = item.text_edit {
            match text_edit {
                lsp_types::CompletionTextEdit::Edit(e) => edits.push(e),
                lsp_types::CompletionTextEdit::InsertAndReplace(ir) => {
                    edits.push(lsp_types::TextEdit {
                        range: ir.insert,
                        new_text: ir.new_text,
                    });
                }
            }
        } else {
            let new_text = item.insert_text.unwrap_or(item.label);
            let Some(buf_entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let replace_start = trigger_char_idx.min(caret_char_idx);
            let start_pos = char_idx_to_lsp_position(buf_entry.buffer.rope(), replace_start, encoding);
            let end_pos = char_idx_to_lsp_position(buf_entry.buffer.rope(), caret_char_idx, encoding);
            edits.push(lsp_types::TextEdit {
                range: lsp_types::Range::new(start_pos, end_pos),
                new_text,
            });
        }

        self.apply_lsp_edits_to_buffer(buf_id, &edits)
    }

    /// Triggers a pure-CPU LSP hover request at the active editor caret (`Cmd/Ctrl+K Cmd/Ctrl+I`).
    pub fn trigger_hover(&mut self) {
        let Some((buf_id, pos, char_idx, _)) = self.active_lsp_cursor() else {
            return;
        };
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_hover(buf_id, pos)
        {
            self.hover_card
                .begin_request(req_id, char_idx, (win_x, win_y), line_h);
        }
    }

    /// Triggers LSP go-to-definition at the active editor caret (`F12` or `Cmd/Ctrl+Click`).
    pub fn trigger_definition(&mut self) {
        let Some((buf_id, pos, _, _)) = self.active_lsp_cursor() else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_definition(buf_id, pos)
        {
            self.pending_def_req_id = Some(req_id);
        }
    }

    /// Triggers LSP find-references at the active editor caret (`Shift+F12`).
    pub fn trigger_references(&mut self) {
        let Some((buf_id, pos, char_idx, _)) = self.active_lsp_cursor() else {
            return;
        };
        let symbol = self
            .buffers
            .get(&buf_id)
            .map(|e| {
                let wr = e.buffer.word_range_at(char_idx);
                e.buffer.rope().slice(wr.start..wr.end).to_string()
            })
            .unwrap_or_default();
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_references(buf_id, pos, true)
        {
            self.references_popup.pending_req_id = Some(req_id);
            self.references_popup.title = symbol;
        }
    }

    /// Opens the inline `F2` rename popup seeded with the identifier under the active caret.
    pub fn trigger_rename(&mut self) {
        let Some((buf_id, pos, char_idx, _)) = self.active_lsp_cursor() else {
            return;
        };
        let current_name = self
            .buffers
            .get(&buf_id)
            .map(|e| {
                let wr = e.buffer.word_range_at(char_idx);
                e.buffer.rope().slice(wr.start..wr.end).to_string()
            })
            .unwrap_or_default();
        let (win_x, win_y, line_h) = self.caret_window_pos_for_active();
        self.rename_popup.open_at(buf_id, pos, current_name.clone(), (win_x, win_y), line_h);
        self.trigger_prepare_rename(buf_id, pos, current_name);
    }

    /// Submits the active inline rename input as a `textDocument/rename` request.
    pub fn submit_rename(&mut self) {
        let new_name = self.rename_popup.input.trim().to_owned();
        let (Some(buf_id), Some(pos)) = (self.rename_popup.buffer_id, self.rename_popup.position)
        else {
            self.rename_popup.close();
            return;
        };
        self.rename_popup.close();
        if new_name.is_empty() {
            return;
        }
        if let Some(sup) = &self.lsp_supervisor
            && let Some(req_id) = sup.request_rename_preview(buf_id, pos, new_name)
        {
            self.rename_popup.pending_req_id = Some(req_id);
        }
        self.focus_editor_pending = true;
    }

    /// Triggers LSP whole-document formatting for the active buffer (`Shift+Alt+F`).
    pub fn trigger_format_document(&mut self) {
        let Some(buf_id) = self.active_buffer_id() else {
            return;
        };
        if let Some(sup) = &self.lsp_supervisor {
            let _ = sup.request_formatting(buf_id, EDITOR_TAB_WIDTH, true);
        }
    }

    /// Navigates backward along the `F12` / `Cmd+Click` jump stack (`Ctrl+-` / `Alt+Left`).
    pub fn navigate_back(&mut self) {
        let current = self.current_nav_location();
        let Some(target) = self.nav_history.go_back(current) else {
            return;
        };
        if self.open_file_with_history(&target.path, false, false, None) {
            self.goto_line_in_active_tab(target.line_1, Some(target.col_1));
        }
    }

    /// Navigates forward along the jump stack (`Ctrl+Shift+-` / `Alt+Right`).
    pub fn navigate_forward(&mut self) {
        let current = self.current_nav_location();
        let Some(target) = self.nav_history.go_forward(current) else {
            return;
        };
        if self.open_file_with_history(&target.path, false, false, None) {
            self.goto_line_in_active_tab(target.line_1, Some(target.col_1));
        }
    }

    pub(crate) fn current_nav_location(&self) -> Option<NavLocation> {
        let tab = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)?;
        Some(NavLocation::new(
            tab.rel_path.clone(),
            tab.cursor_line,
            tab.cursor_col,
        ))
    }

    pub(crate) fn active_lsp_cursor(&self) -> Option<(BufferId, lsp_types::Position, usize, LanguageId)> {
        let buf_id = self.active_buffer_id()?;
        let entry = self.buffers.get(&buf_id)?;
        let char_idx = entry.buffer.selections().primary().head;
        let enc = self
            .lsp_supervisor
            .as_ref()
            .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
        let pos = char_idx_to_lsp_position(entry.buffer.rope(), char_idx, enc);
        Some((buf_id, pos, char_idx, entry.language))
    }

    pub(crate) fn caret_window_pos_for_active(&self) -> (f32, f32, f32) {
        let fallback_rect = self.last_layout.editor_content_rect;
        let fallback = (fallback_rect.x + 48.0, fallback_rect.y + 32.0, EDITOR_LINE_HEIGHT);
        let Some(tab) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
        else {
            return fallback;
        };
        let Some(&buf_id) = self.path_to_buffer.get(&tab.rel_path) else {
            return fallback;
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return fallback;
        };
        let view = self.tab_views.get(&tab.id);
        let (scroll_x, scroll_y, rect) =
            view.map_or((0.0, 0.0, Rect::default()), |v| (v.scroll_x, v.scroll_y, v.last_rect));
        let layout = EditorLayout::compute(entry.buffer.line_count(), self.last_cell_width);
        let hidden = view
            .map(|v| editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, &v.folded_lines))
            .unwrap_or_default();
        let local = editor_canvas::compute_ime_caret_local_rect(
            &entry.buffer,
            &layout,
            &hidden,
            scroll_x,
            scroll_y,
            "",
            None,
        );
        (rect.x + local.x, rect.y + local.y, local.h)
    }

    pub(crate) fn completion_filter_from_active_buffer(&self) -> String {
        let Some(buf_id) = self.completion_popup.buffer_id else {
            return String::new();
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return String::new();
        };
        let head = entry.buffer.selections().primary().head;
        let start = self.completion_popup.trigger_char_idx.min(head);
        let slice = entry.buffer.rope().slice(start..head);
        slice.to_string()
    }

    pub(crate) fn apply_lsp_edits_to_buffer(
        &mut self,
        buf_id: BufferId,
        edits: &[lsp_types::TextEdit],
    ) -> bool {
        let Some(delta) = ({
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return false;
            };
            let enc = self
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
            apply_lsp_text_edits(&mut entry.buffer, edits, enc)
        }) else {
            return false;
        };
        if delta.changed {
            self.last_edit_was_rename_batch = false;
            if let Some(sup) = &self.lsp_supervisor
                && let Some(entry) = self.buffers.get(&buf_id)
            {
                sup.notify_did_change(&entry.buffer, &delta);
                self.request_inlay_hints_for_buffer(buf_id);
            }
            self.submit_syntax_delta(buf_id, &delta);
            self.find_widget.mark_dirty();
            let rel_opt = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone());
            if let Some(rel) = rel_opt {
                self.set_dirty_for_path(&rel, true);
            }
            self.scroll_primary_caret_into_view();
            self.sync_active_metadata();
        }
        delta.changed
    }

    pub(crate) fn apply_workspace_edit(&mut self, edit: &lsp_types::WorkspaceEdit) {
        refactor::rename_preview::apply_workspace_edit_direct(self, edit);
    }

    pub(crate) fn jump_to_location(
        &mut self,
        path: &Path,
        line_0: u32,
        col_utf16: u32,
        push_history: bool,
    ) {
        if push_history
            && let Some(cur) = self.current_nav_location()
        {
            self.nav_history.record_jump(cur);
        }
        self.jump_to_location_in_group(path, line_0, col_utf16, None);
    }

    pub(crate) fn jump_to_location_in_group(
        &mut self, path: &Path, line_0: u32, col_utf16: u32, target: Option<u64>,
    ) {
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let rel = relativize_path(path, root);
        if !self.open_file_with_history(&rel, false, false, target) {
            return;
        }
        let col_1 = if let Some(entry) = self.active_buffer_entry() {
            let enc = self
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
            let pos = lsp_types::Position::new(line_0, col_utf16);
            let char_idx = lsp_position_to_char_idx(entry.buffer.rope(), pos, enc);
            let (_, vis_col) = editor_canvas::visual_cell_col_of_char(
                &entry.buffer,
                char_idx,
                EDITOR_TAB_WIDTH,
            );
            vis_col + 1
        } else {
            col_utf16 + 1
        };
        self.goto_line_in_active_tab(line_0 + 1, Some(col_1));
    }

    pub(crate) fn read_line_preview(&self, path: &Path, line_0: u32) -> String {
        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let rel = relativize_path(path, root);
        if let Some(&buf_id) = self.path_to_buffer.get(&rel)
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            if (line_0 as usize) < entry.buffer.line_count() as usize {
                return entry
                    .buffer
                    .line_cow_without_newline(line_0)
                    .trim()
                    .to_owned();
            }
            return String::new();
        }
        fs::read_to_string(path)
            .ok()
            .and_then(|s| s.lines().nth(line_0 as usize).map(|l| l.trim().to_owned()))
            .unwrap_or_default()
    }
}
