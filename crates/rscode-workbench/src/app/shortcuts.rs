use crate::{
    ActivityView, BufferId, ChordOutcome, CommandId, CursorMotion, EDITOR_TAB_WIDTH,
    EditCommand, EditorGroup, Key, KeyMods, KeyStroke, KeyToken, TabKind, Ui, WorkbenchApp,
    is_editor_override_shortcut, is_terminal_passthrough_shortcut, is_text_editing_shortcut,
};

impl WorkbenchApp {
    pub(crate) fn text_input_owns_focus(&self) -> bool {
        self.quick_input_open
            || (self.preferences_modal_open() && self.editor_groups.modal.is_none())
            || self.terminal_rename_active()
            || (self.rename_popup.open && self.rename_popup.focused)
            || (self.find_widget.open && self.find_widget.input_focused)
            || (self.side_bar_visible
                && self.activity_view == ActivityView::Search
                && self.search_view.input_focused)
            || (self.side_bar_visible
                && self.activity_view == ActivityView::SourceControl
                && self.scm_view.commit_input_focused)
            || self.debug.input_owns_focus(
                self.side_bar_visible,
                self.activity_view,
                self.panel_visible,
                self.panel_tab,
            )
            || self.explorer_inline.as_ref().is_some_and(|e| e.focused)
            || (self.settings_editor.input_focused
                && self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                    .is_some_and(|t| t.kind == TabKind::SettingsEditor))
            || self.keybindings_editor_owns_focus()
    }

    fn execute_keybinding(&mut self, cmd: CommandId, stroke: KeyStroke) {
        // The shared Cmd+Enter binding must never commit from an unrelated text field.
        if cmd == CommandId::GIT_COMMIT
            && stroke == KeyStroke::new(KeyMods::primary(self.keymap.platform()), KeyToken::Enter)
            && self.pending_chord_banner.is_none()
            && !(self.side_bar_visible && self.activity_view == ActivityView::SourceControl
                && self.scm_view.commit_input_focused)
        {
            self.pending_chord_banner = None;
            return;
        }
        // searchActionsBase.ts:123: Find in Files collapses Replace. Show Search preserves it.
        // The pinned keymap routes both through VIEW_SEARCH.
        if cmd == CommandId::VIEW_SEARCH
            && self.pending_chord_banner.is_none()
            && stroke.key == KeyToken::Char('f')
            && stroke.mods == KeyMods::primary(self.keymap.platform()) | KeyMods::SHIFT
        {
            self.search_view.replace_expanded = false;
            self.search_view.focus_replace_pending = false;
        }
        self.pending_chord_banner = None;
        self.execute_command(cmd);
    }

    pub(crate) fn poll_shortcuts(&mut self, ui: &Ui<'_>) {
        if (self.keybindings_editor.modal_open
            || self.editor_groups.active_group().and_then(EditorGroup::active_tab_ref).is_some_and(|t| t.kind == TabKind::KeybindingsEditor))
            && self.keybindings_editor.recording.is_some()
        {
            return;
        }
        let ctx = self.when_context();

        if ui.key_pressed(Key::Escape) {
            if self.keymap.pending_prefix().is_some() {
                let esc = KeyStroke::new(KeyMods::empty(), KeyToken::Escape);
                let _ = self.keymap.dispatch(esc, ctx);
                self.pending_chord_banner = None;
                return;
            }
            if self.quick_input_open { self.close_quick_input(true); return; }
            if self.group_more_menu_open.is_some() {
                self.group_more_menu_open = None;
                return;
            }
            if self.rename_popup.open {
                self.rename_popup.close();
                self.focus_editor_pending = true;
                return;
            }
            if self.completion_popup.open {
                self.completion_popup.close();
                return;
            }
            if self.references_popup.open {
                self.references_popup.close();
                return;
            }
            if self.hover_card.open || self.hover_card.pending_req_id.is_some() {
                self.hover_card.close();
                return;
            }
            if self.explorer_inline.is_some() {
                self.explorer_inline = None;
                self.focus_editor_pending = true;
                return;
            }
            if ctx.contains(crate::WhenContext::EDITOR_FOCUS | crate::WhenContext::HAS_MULTI_CURSOR)
            {
                if let Some(entry) = self.active_buffer_entry_mut() {
                    let mut sels = entry.buffer.selections().clone();
                    sels.collapse_to_primary();
                    entry.buffer.set_selections(sels);
                }
                self.sync_active_metadata();
                return;
            }
            if self.find_widget.open {
                self.find_widget.close();
                self.focus_editor_pending = true;
                return;
            }
        }

        // Do not swallow Cmd/Ctrl+C/X/V/Z/A/Shift+Z/Y when a text_input owns focus.
        self.chord_consumed_text_this_frame = false;
        if ctx.contains(crate::WhenContext::IN_KEYBINDINGS_EDITOR) && self.poll_binding_row_keys(ui, ctx) {
            self.chord_consumed_text_this_frame = true;
            return;
        }
        let input_focused = self.text_input_owns_focus();
        let term_focused = ctx.contains(crate::WhenContext::TERMINAL_FOCUS);
        let chord_pending = self.keymap.pending_prefix().is_some();
        let mut pressed_stroke = None;
        for &(stroke, shortcut) in &self.candidates {
            if (input_focused || term_focused) && !chord_pending && is_text_editing_shortcut(stroke)
            {
                continue;
            }
            if term_focused && !chord_pending && is_terminal_passthrough_shortcut(stroke) {
                continue;
            }
            let pressed = ui.shortcut_pressed(shortcut)
                || (chord_pending && ui.input().shortcuts.contains(&shortcut))
                || (!input_focused
                    && !term_focused
                    && is_editor_override_shortcut(stroke)
                    && ui.input().shortcuts.contains(&shortcut));
            if pressed {
                pressed_stroke = Some(stroke);
                break;
            }
        }

        if let Some(stroke) = pressed_stroke {
            match self.keymap.dispatch(stroke, ctx) {
                ChordOutcome::Matched(cmd) => {
                    self.chord_consumed_text_this_frame = true;
                    self.execute_keybinding(cmd, stroke);
                }
                ChordOutcome::PendingSecondKey { prefix_display } => {
                    self.chord_consumed_text_this_frame = true;
                    self.pending_chord_banner = Some(format!(
                        "({prefix_display}) was pressed. Waiting for second key of chord..."
                    ));
                }
                ChordOutcome::CanceledPending | ChordOutcome::Unmatched => {
                    self.pending_chord_banner = None;
                }
            }
        }
    }

    pub(crate) fn poll_shortcuts_while_quick_input_open(&mut self, ui: &Ui<'_>) {
        let mut pressed_stroke = None;
        for &(stroke, shortcut) in &self.candidates {
            if is_text_editing_shortcut(stroke) {
                continue;
            }
            if ui.shortcut_pressed(shortcut) {
                pressed_stroke = Some(stroke);
                break;
            }
        }
        if let Some(stroke) = pressed_stroke {
            match self.keymap.dispatch(stroke, self.when_context()) {
                ChordOutcome::Matched(cmd) => {
                    self.execute_keybinding(cmd, stroke);
                }
                ChordOutcome::PendingSecondKey { prefix_display } => {
                    self.pending_chord_banner = Some(format!(
                        "({prefix_display}) was pressed. Waiting for second key of chord..."
                    ));
                }
                ChordOutcome::CanceledPending | ChordOutcome::Unmatched => {
                    self.pending_chord_banner = None;
                }
            }
        }
    }

    pub(crate) fn handle_diff_right_pane_typing(&mut self, ui: &mut Ui<'_>, buf_id: BufferId) {
        if self.chord_consumed_text_this_frame {
            self.chord_consumed_text_this_frame = false;
            return;
        }
        let mut changed = false;
        let mut delta_opt = None;
        if let Some(entry) = self.buffers.get_mut(&buf_id) {
            let text_in = ui.input().text.clone();
            if !text_in.is_empty() && !ui.input().command {
                let delta = entry.buffer.apply_edit(EditCommand::InsertText(text_in));
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            if ui.take_key(Key::Enter) {
                let delta = entry.buffer.apply_edit(EditCommand::InsertNewline);
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            if ui.take_key(Key::Backspace) {
                let delta = entry.buffer.apply_edit(EditCommand::Backspace);
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            if ui.take_key(Key::Delete) {
                let delta = entry.buffer.apply_edit(EditCommand::DeleteForward);
                changed |= delta.changed;
                if delta.changed {
                    delta_opt = Some(delta);
                }
            }
            let shift = ui.input().shift;
            if ui.take_key(Key::Left) {
                entry.buffer.move_cursors(CursorMotion::Left, shift, EDITOR_TAB_WIDTH);
            }
            if ui.take_key(Key::Right) {
                entry.buffer.move_cursors(CursorMotion::Right, shift, EDITOR_TAB_WIDTH);
            }
            if ui.take_key(Key::Up) {
                entry.buffer.move_cursors(CursorMotion::Up, shift, EDITOR_TAB_WIDTH);
            }
            if ui.take_key(Key::Down) {
                entry.buffer.move_cursors(CursorMotion::Down, shift, EDITOR_TAB_WIDTH);
            }
        }
        if changed {
            if let Some(delta) = delta_opt {
                if let Some(sup) = &self.lsp_supervisor
                    && let Some(entry) = self.buffers.get(&buf_id)
                {
                    sup.notify_did_change(&entry.buffer, &delta);
                }
                self.submit_syntax_delta(buf_id, &delta);
            }
            let rel = self
                .path_to_buffer
                .iter()
                .find(|(_, id)| **id == buf_id)
                .map(|(p, _)| p.clone());
            if let Some(rel) = rel {
                self.set_dirty_for_path(&rel, true);
            }
            self.refresh_open_diff_tabs();
        }
    }
}
