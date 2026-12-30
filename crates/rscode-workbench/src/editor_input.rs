//! Editor viewport pointer hit-testing, IME preedit, clipboard, and keyboard input handling.

use std::ops::Range;

use cpui::{CursorIcon, Key, KeyCode, Rect, Ui};
use rscode_core::{CursorMotion, EditCommand, Selection, SelectionSet};
use rscode_lsp::{PositionEncoding, char_idx_to_lsp_position};

use crate::editor_canvas::{self, EditorHitTarget, EditorLayout};
use crate::editor_groups::EditorGroup;
use crate::settings::runtime::AutoClosingMode;
use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(crate) fn handle_editor_input(
        &mut self,
        ui: &mut Ui<'_>,
        group_id: u64,
        tab_id: u64,
        resp: &cpui::Response,
    ) -> (String, Option<Range<usize>>) {
        let mut preedit = String::new();
        let mut preedit_cursor = None;

        let is_active_group = self.editor_groups.active_group().is_some_and(|g| g.id == group_id);
        let rect = resp.rect();
        let confirming = self.pending_close_group.is_some();
        if let Some(view) = self.tab_views.get_mut(&tab_id) {
            view.last_rect = rect;
            if confirming {
                view.drag_anchor = None;
            }
        }
        if confirming {
            self.hover_card.dwell_target = None;
        }
        if (self.preferences_modal_open() && self.editor_groups.modal.as_ref().is_none_or(|g| g.id != group_id))
            || (!confirming && self.handle_vertical_scrollbar(ui, group_id, tab_id, resp))
        {
            return (preedit, preedit_cursor);
        }

        // Mouse wheel scrolling (tracks hover inside this pane, honoring word wrap visual rows).
        if !confirming && resp.hovered() && (ui.input().scroll != 0.0 || ui.input().scroll_x != 0.0) {
            let cell_w = self.last_cell_width.max(1.0);
            let (visual_rows, line_h) = self
                .editor_groups
                .find_group(group_id)
                .and_then(EditorGroup::active_tab_ref)
                .and_then(|t| self.path_to_buffer.get(&t.rel_path))
                .and_then(|id| self.buffers.get(id))
                .map_or((1, self.default_editor_settings.render.line_height), |e| {
                    let eff = self.editor_settings_for_lang(e.language);
                    let line_h = eff.render.line_height;
                    let wrap_mode = eff.render.word_wrap;
                    let tab_width = eff.render.tab_width;
                    let line_numbers = eff.render.line_numbers;
                    let rows = if wrap_mode != editor_canvas::WordWrapMode::Off {
                        let layout = EditorLayout::compute_with_metrics(
                            e.buffer.line_count(),
                            cell_w,
                            line_h,
                            line_numbers,
                        );
                        let code_w =
                            layout.code_width(rect.w, &eff.render);
                        if let Some(cols) =
                            editor_canvas::effective_wrap_columns(wrap_mode, code_w, cell_w)
                        {
                            let folded = self
                                .tab_views
                                .get(&tab_id)
                                .map_or(&self.empty_folds, |v| &v.folded_lines);
                            let hidden = editor_canvas::hidden_ranges_from_folds(
                                &e.syntax.folds,
                                folded,
                            );
                            editor_canvas::total_visual_rows_for_buffer(
                                &e.buffer, &hidden, cols, tab_width,
                            )
                        } else {
                            e.buffer.line_count()
                        }
                    } else {
                        e.buffer.line_count()
                    };
                    (rows, line_h)
                });
            let max_scroll_y = ((visual_rows as f32 * line_h) - rect.h * 0.5).max(0.0);
            if let Some(view) = self.tab_views.get_mut(&tab_id) {
                view.scroll_y = (view.scroll_y + ui.input().scroll).clamp(0.0, max_scroll_y);
                view.scroll_x = (view.scroll_x + ui.input().scroll_x).max(0.0);
            }
        }

        // Mouse pointer hit-testing: fold click, caret, Alt+Click, Shift+Click, drag, double/triple click.
        if let Some((px, py)) = ui.pointer()
            && rect.contains(px, py)
        {
            let local_x = px - rect.x;
            let local_y = py - rect.y;
            if let Some(tab) = self.editor_groups.find_group(group_id).and_then(EditorGroup::active_tab_ref)
                && let Some(&buf_id) = self.path_to_buffer.get(&tab.rel_path)
            {
                let (scroll_x, scroll_y) = self
                    .tab_views
                    .get(&tab_id)
                    .map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let ((hit, glyph_line), line_h, code_x) = {
                    let entry = &self.buffers[&buf_id];
                    let eff = self.editor_settings_for_lang(entry.language);
                    let folded = self.tab_views.get(&tab_id).map(|v| &v.folded_lines);
                    let hidden = folded
                        .map(|f| editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, f))
                        .unwrap_or_default();
                    let layout = EditorLayout::compute_with_metrics(
                        entry.buffer.line_count(),
                        self.last_cell_width,
                        eff.render.line_height,
                        eff.render.line_numbers,
                    );
                    let code_w = layout.code_width(rect.w, &eff.render);
                    let wrap_cols = editor_canvas::effective_wrap_columns(
                        eff.render.word_wrap,
                        code_w,
                        self.last_cell_width,
                    );
                    let target = editor_canvas::pointer_target(
                        &entry.buffer,
                        &layout,
                        &entry.syntax.folds,
                        &hidden,
                        scroll_x,
                        scroll_y,
                        local_x,
                        local_y,
                        eff.render.tab_width,
                        wrap_cols,
                    );
                    (target, eff.render.line_height, layout.code_origin_x)
                };

                if resp.hovered() {
                    if glyph_line.is_some() || matches!(hit, EditorHitTarget::FoldChevron { .. }) {
                        ui.set_cursor(CursorIcon::Pointer);
                        self.hover_card.dwell_target = None;
                    } else if local_x < code_x {
                        // lineNumbers.css and margin.css use the arrow throughout the gutter.
                        // Use the same metrics as hit testing after zoom, folding or a split.
                        ui.set_cursor(CursorIcon::Default);
                        self.hover_card.dwell_target = None;
                    } else {
                        ui.set_cursor(CursorIcon::Text);
                        if !confirming && self.lsp_supervisor.is_some()
                            && !self.text_input_owns_focus()
                            && !self.completion_popup.open
                            && !self.references_popup.open
                            && !self.rename_popup.open
                            && !ui.input().down
                            && let EditorHitTarget::Text { char_idx } = hit
                        {
                            let word_info = self.buffers.get(&buf_id).and_then(|entry| {
                                let wr = entry.buffer.word_range_at(char_idx);
                                if wr.start >= wr.end {
                                    return None;
                                }
                                let enc = self
                                    .lsp_supervisor
                                    .as_ref()
                                    .map_or(PositionEncoding::Utf16, |s| {
                                        s.position_encoding(entry.language)
                                    });
                                let pos = char_idx_to_lsp_position(entry.buffer.rope(), wr.start, enc);
                                Some((wr.start, pos))
                            });
                            if let Some((word_start, hover_pos)) = word_info {
                                let now = std::time::Instant::now();
                                let should_fire = match self.hover_card.dwell_target {
                                    Some((prev_start, started_at)) if prev_start == word_start => {
                                        !self.hover_card.dwell_dismissed
                                            && now.duration_since(started_at)
                                                >= std::time::Duration::from_millis(320)
                                            && self.hover_card.char_idx != Some(word_start)
                                    }
                                    _ => {
                                        self.hover_card.dwell_target = Some((word_start, now));
                                        self.hover_card.dwell_dismissed = false;
                                        false
                                    }
                                };
                                if should_fire
                                    && let Some(sup) = &self.lsp_supervisor
                                    && let Some(req_id) = sup.request_hover(buf_id, hover_pos)
                                {
                                    self.hover_card
                                        .begin_request(req_id, word_start, (px, py), line_h);
                                }
                            } else {
                                self.hover_card.dwell_target = None;
                            }
                        }
                    }
                } else if self.lsp_supervisor.is_some() {
                    self.hover_card.dwell_target = None;
                }

                // A save prompt leaves the underlying pointer shape visible, but owns input.
                if confirming {
                    return (preedit, preedit_cursor);
                }

                // contextmenu.ts: preserve all cursors when any selection contains the click.
                if resp.secondary_clicked() && local_x >= code_x
                    && let EditorHitTarget::Text { char_idx } = hit
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    ui.focus(resp);
                    self.editor_groups.focus_group(group_id);
                    self.terminal_focused = false;
                    if !entry.buffer.selections().as_slice().iter().any(|s| (s.start()..=s.end()).contains(&char_idx)) {
                        entry.buffer.set_selections(SelectionSet::single(Selection::caret(char_idx)));
                    }
                    self.sync_active_metadata();
                } else if ui.input().pressed && resp.hovered() {
                    let path = tab.rel_path.clone();
                    self.editor_groups.focus_group(group_id);
                    self.terminal_focused = false;
                    if let Some(line) = glyph_line {
                        self.toggle_breakpoint_at(&path, line + 1);
                        return (preedit, preedit_cursor);
                    }
                    match hit {
                        EditorHitTarget::FoldChevron { line } => {
                            let view = self.tab_views.entry(tab_id).or_default();
                            if !view.folded_lines.remove(&line) {
                                view.folded_lines.insert(line);
                            }
                        }
                        EditorHitTarget::Text { char_idx } => {
                            let alt_held = ui.input().shortcuts.iter().any(|s| s.mods.alt);
                            let mod_held = ui.input().command
                                || ui.input().shortcuts.iter().any(|s| {
                                    if cfg!(target_os = "macos") { s.mods.cmd } else { s.mods.ctrl }
                                });
                            let shift_held = ui.input().shift;
                            if let Some(entry) = self.buffers.get_mut(&buf_id) {
                                if alt_held {
                                    let mut sels = entry.buffer.selections().clone();
                                    sels.push_and_make_primary(Selection::caret(char_idx));
                                    entry.buffer.set_selections(sels);
                                } else if shift_held {
                                    let anchor = entry.buffer.selections().primary().anchor;
                                    entry
                                        .buffer
                                        .set_selections(SelectionSet::single(Selection::range(anchor, char_idx)));
                                } else {
                                    entry
                                        .buffer
                                        .set_selections(SelectionSet::single(Selection::caret(char_idx)));
                                }
                            }
                            self.tab_views.entry(tab_id).or_default().drag_anchor = Some(char_idx);
                            self.sync_active_metadata();
                            if mod_held && !alt_held && !shift_held && self.lsp_supervisor.is_some() {
                                self.trigger_definition();
                            }
                        }
                    }
                } else if resp.clicked() {
                    let clicks = resp.clicks();
                    if let EditorHitTarget::Text { char_idx } = hit
                        && let Some(entry) = self.buffers.get_mut(&buf_id)
                    {
                        if clicks >= 3 {
                            let pt = entry.buffer.char_to_point(char_idx);
                            let r = entry.buffer.line_range_at(pt.line);
                            entry
                                .buffer
                                .set_selections(SelectionSet::single(Selection::range(r.start, r.end)));
                            self.sync_active_metadata();
                        } else if clicks == 2 {
                            let r = entry.buffer.word_range_at(char_idx);
                            entry
                                .buffer
                                .set_selections(SelectionSet::single(Selection::range(r.start, r.end)));
                            self.sync_active_metadata();
                        }
                    }
                } else if ui.input().down
                    && let Some(anchor) = self.tab_views.get(&tab_id).and_then(|v| v.drag_anchor)
                    && let EditorHitTarget::Text { char_idx } = hit
                    && char_idx != anchor
                {
                    if let Some(entry) = self.buffers.get_mut(&buf_id) {
                        entry
                            .buffer
                            .set_selections(SelectionSet::single(Selection::range(anchor, char_idx)));
                    }
                    self.sync_active_metadata();
                }

                if ui.input().released
                    && let Some(view) = self.tab_views.get_mut(&tab_id)
                {
                    view.drag_anchor = None;
                }
            }
        }

        if confirming || !is_active_group || crate::vsc_ui::action::keyboard_focus().is_some() {
            return (preedit, preedit_cursor);
        }

        if let Some(ime) = ui.ime_on(resp) {
            self.editor_focused = true;
            preedit = ime.preedit().to_owned();
            preedit_cursor = ime.preedit_cursor();
            let committed = ime.text().to_owned();
            let pasted = ime.pasted();

            if !self.text_input_owns_focus() && !self.chord_consumed_text_this_frame {
                if pasted {
                    let text = if committed.is_empty() { ui.clipboard_text() } else { Some(committed) };
                    self.paste_editor_text(text);
                } else if !committed.is_empty() {
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Editor);
                    let is_dot = committed == ".";
                    let is_colon = committed == ":";
                    let (auto_close, quick_sug) = {
                        let eff = self.active_editor_settings();
                        (eff.auto_closing_brackets, eff.quick_suggestions)
                    };
                    let handled = auto_close != AutoClosingMode::Never
                        && committed.chars().count() == 1
                        && self.try_auto_close_or_surround(&committed);
                    if !handled {
                        let _ = self.apply_editor_command(EditCommand::InsertText(committed.clone()));
                    }
                    if self.lsp_supervisor.is_some() && quick_sug {
                        let is_double_colon = is_colon
                            && self.active_buffer_entry().is_some_and(|e| {
                                let head = e.buffer.selections().primary().head;
                                if head < 2 {
                                    return false;
                                }
                                e.buffer.rope().slice(head - 2..head).chars().collect::<String>() == "::"
                            });
                        if is_dot || is_double_colon {
                            self.trigger_completion();
                        } else if self.completion_popup.open {
                            let filter = self.completion_filter_from_active_buffer();
                            self.completion_popup.update_filter(filter);
                        }
                    }
                    self.hover_card.close();
                }
            }

            if let Some(entry) = self.active_buffer_entry() {
                let eff = self.editor_settings_for_lang(entry.language);
                let view = self.tab_views.get(&tab_id);
                let (scroll_x, scroll_y) = view.map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let hidden = view
                    .map(|v| editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, &v.folded_lines))
                    .unwrap_or_default();
                let layout = EditorLayout::compute_with_metrics(
                    entry.buffer.line_count(),
                    self.last_cell_width,
                    eff.render.line_height,
                    eff.render.line_numbers,
                );
                let local_caret = editor_canvas::compute_ime_caret_local_rect_with_tab(
                    &entry.buffer,
                    &layout,
                    &hidden,
                    scroll_x,
                    scroll_y,
                    &preedit,
                    preedit_cursor.clone(),
                    eff.render.tab_width,
                );
                ui.set_ime_caret(resp, local_caret);
                self.last_ime_window_rect = Some(Rect::new(
                    rect.x + local_caret.x,
                    rect.y + local_caret.y,
                    local_caret.w,
                    local_caret.h,
                ));
            }
        }

        if resp.focused() && !self.text_input_owns_focus() {
            self.editor_focused = true;
            let shortcuts = ui.input().shortcuts.clone();
            for s in &shortcuts {
                let is_mod = if cfg!(target_os = "macos") { s.mods.cmd } else { s.mods.ctrl };
                if is_mod && !s.mods.alt && !s.mods.shift {
                    match s.key {
                        KeyCode::Char('c') => self.copy_editor_text(Some(ui), false),
                        KeyCode::Char('x') => self.copy_editor_text(Some(ui), true),
                        _ => {}
                    }
                }
            }

            let shift_held = ui.input().shift;
            let alt_held = shortcuts.iter().any(|s| s.mods.alt);
            let cmd_held = shortcuts.iter().any(|s| {
                if cfg!(target_os = "macos") { s.mods.cmd } else { s.mods.ctrl }
            });

            if self.completion_popup.open {
                if ui.key_pressed_on(resp, Key::Down) {
                    self.completion_popup.select_next();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Up) {
                    self.completion_popup.select_prev();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Enter) || ui.key_pressed_on(resp, Key::Tab) {
                    if let Some(orig_idx) = self.completion_popup.selected_item_index() {
                        let _ = self.accept_completion_item(orig_idx);
                    } else {
                        self.completion_popup.close();
                    }
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Escape) {
                    self.completion_popup.close();
                    return (preedit, preedit_cursor);
                }
            } else if self.references_popup.open {
                if ui.key_pressed_on(resp, Key::Down) {
                    self.references_popup.select_next();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Up) {
                    self.references_popup.select_prev();
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Enter) {
                    let idx = self.references_popup.selected;
                    if let Some(item) = self.references_popup.items.get(idx).cloned() {
                        self.references_popup.close();
                        self.jump_to_location(&item.path, item.line_0, item.col_utf16, true);
                    }
                    return (preedit, preedit_cursor);
                }
                if ui.key_pressed_on(resp, Key::Escape) {
                    self.references_popup.close();
                    return (preedit, preedit_cursor);
                }
            }

            if ui.key_pressed_on(resp, Key::Enter) {
                let _ = self.apply_editor_command(EditCommand::InsertNewline);
            }
            if ui.key_pressed_on(resp, Key::Backspace) {
                let _ = self.apply_editor_command(EditCommand::Backspace);
                if self.completion_popup.open {
                    let head = self
                        .active_buffer_entry()
                        .map_or(0, |e| e.buffer.selections().primary().head);
                    if head < self.completion_popup.trigger_char_idx {
                        self.completion_popup.close();
                    } else {
                        let filter = self.completion_filter_from_active_buffer();
                        self.completion_popup.update_filter(filter);
                    }
                }
            }
            if ui.key_pressed_on(resp, Key::Delete) {
                let _ = self.apply_editor_command(EditCommand::DeleteForward);
            }
            if ui.key_pressed_on(resp, Key::Tab) {
                let (tab_width, insert_spaces) = {
                    let eff = self.active_editor_settings();
                    (eff.render.tab_width as u8, eff.insert_spaces)
                };
                if shift_held {
                    let _ = self.apply_editor_command(EditCommand::Outdent { spaces: tab_width });
                } else if self.completion_popup.open || !self.try_expand_snippet_on_tab() {
                    if insert_spaces {
                        let _ = self.apply_editor_command(EditCommand::Indent { spaces: tab_width });
                    } else {
                        let _ = self.apply_editor_command(EditCommand::InsertText("\t".to_owned()));
                    }
                }
            }

            let mut motion = None;
            if ui.key_pressed_on(resp, Key::Left) {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::LineHome
                } else if alt_held || (cmd_held && !cfg!(target_os = "macos")) {
                    CursorMotion::WordLeft
                } else {
                    CursorMotion::Left
                });
            } else if ui.key_pressed_on(resp, Key::Right) {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::LineEnd
                } else if alt_held || (cmd_held && !cfg!(target_os = "macos")) {
                    CursorMotion::WordRight
                } else {
                    CursorMotion::Right
                });
            } else if ui.key_pressed_on(resp, Key::Up) && !alt_held {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::DocumentStart
                } else {
                    CursorMotion::Up
                });
            } else if ui.key_pressed_on(resp, Key::Down) && !alt_held {
                motion = Some(if cmd_held && cfg!(target_os = "macos") {
                    CursorMotion::DocumentEnd
                } else {
                    CursorMotion::Down
                });
            } else if ui.key_pressed_on(resp, Key::Home) {
                motion = Some(if cmd_held { CursorMotion::DocumentStart } else { CursorMotion::LineHome });
            } else if ui.key_pressed_on(resp, Key::End) {
                motion = Some(if cmd_held { CursorMotion::DocumentEnd } else { CursorMotion::LineEnd });
            } else if ui.key_pressed_on(resp, Key::PageUp) {
                let lh = self.active_editor_settings().render.line_height;
                motion = Some(CursorMotion::PageUp((rect.h / lh).floor().max(1.0) as u32));
            } else if ui.key_pressed_on(resp, Key::PageDown) {
                let lh = self.active_editor_settings().render.line_height;
                motion = Some(CursorMotion::PageDown((rect.h / lh).floor().max(1.0) as u32));
            }

            if let Some(m) = motion {
                self.cursor_blink.notify_activity();
                let (tab_width, line_h, line_numbers, wrap_mode) = {
                    let eff = self.active_editor_settings();
                    (
                        eff.render.tab_width,
                        eff.render.line_height,
                        eff.render.line_numbers,
                        eff.render.word_wrap,
                    )
                };
                let cell_w = self.last_cell_width.max(4.0);
                let wrap_cols = if matches!(m, CursorMotion::Up | CursorMotion::Down) && !shift_held {
                    self.active_buffer_entry().and_then(|e| {
                        let layout = EditorLayout::compute_with_metrics(
                            e.buffer.line_count(),
                            cell_w,
                            line_h,
                            line_numbers,
                        );
                        let code_w = layout.code_width(rect.w, &self.active_editor_settings().render);
                        editor_canvas::effective_wrap_columns(wrap_mode, code_w, cell_w)
                    })
                } else {
                    None
                };
                if let Some(cols) = wrap_cols {
                    let down = matches!(m, CursorMotion::Down);
                    let folded = self
                        .tab_views
                        .get(&tab_id)
                        .map(|v| v.folded_lines.clone())
                        .unwrap_or_default();
                    if let Some(entry) = self.active_buffer_entry_mut() {
                        let hidden = editor_canvas::hidden_ranges_from_folds(
                            &entry.syntax.folds,
                            &folded,
                        );
                        let next_char = editor_canvas::move_cursor_visual_vertical(
                            &entry.buffer,
                            &hidden,
                            cols,
                            tab_width,
                            down,
                        );
                        entry
                            .buffer
                            .set_selections(SelectionSet::single(Selection::caret(next_char)));
                    }
                } else if let Some(entry) = self.active_buffer_entry_mut() {
                    entry.buffer.move_cursors(m, shift_held, tab_width);
                }
                self.scroll_primary_caret_into_view();
                self.sync_active_metadata();
            }

            if ui.key_pressed_on(resp, Key::Escape) {
                if self.hover_card.open {
                    self.hover_card.close();
                } else if self
                    .active_buffer_entry()
                    .is_some_and(|e| e.buffer.selections().is_multi())
                {
                    if let Some(entry) = self.active_buffer_entry_mut() {
                        let mut sels = entry.buffer.selections().clone();
                        sels.collapse_to_primary();
                        entry.buffer.set_selections(sels);
                    }
                    self.sync_active_metadata();
                } else if self.find_widget.open {
                    self.find_widget.close();
                }
            }
        }

        (preedit, preedit_cursor)
    }
}
