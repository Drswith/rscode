use crate::vsc_ui::{HoverGroup, action, floating_menu, select, tooltip, tooltip::enter_hover_group};
use crate::{
    App, AppControl, AutoSaveMode, DIFF_CANVAS_TAG_BASE, DiffRenderOptions, DirtyGroupCloseAction,
    Frame, Key, Path, PositionEncoding, Rect, Ui, Window, WorkbenchApp, WorkspaceIndex, debug,
    diff_editor, editor_canvas, ext_ui, focus_zone, group_modal, refactor, relativize_path,
    terminal_panel,
};

impl WorkbenchApp {
    // Only the foremost surface owns plain navigation keys. Let chords and
    // the editor/PTY keep their ordinary Tab input when no toolbar is active.
    fn route_workbench_keys(&mut self, ui: &mut Ui<'_>) {
        self.chord_consumed_text_this_frame = false;
        self.outline_state.focus_filter = false;
        if !ui.window_focused() || floating_menu::active_menu_rect().is_some() || select::dropdown_open() {
            return;
        }
        if self.poll_menubar_keys(ui) {
            return;
        }
        if self.pending_close_group.is_some() {
            action::blur();
            if ui.take_key(Key::Escape) {
                self.resolve_pending_group_close(DirtyGroupCloseAction::Cancel);
            }
            return;
        }
        if self.multi_root.pending_untitled_close_prompt
            || self.ext_ui.active_quick_pick.is_some() || self.keybindings_editor.recording.is_some() {
            action::blur();
            self.poll_shortcuts(ui);
            return;
        }
        if self.preferences_modal_open() && !(self.quick_input_open && self.editor_groups.modal.is_some()) {
            if !action::navigate_in(ui, self.editor_groups.modal.is_none(), "preferences.title") && !ui.key_pressed(Key::Escape) {
                self.poll_shortcuts(ui);
            }
            return;
        }
        if self.notifications.center_open && !self.notifications_escape_blocked() {
            if ui.take_key(Key::Escape) {
                self.notifications.close_center();
            } else {
                action::navigate_in(ui, true, "notifications.title");
            }
            return;
        }
        if self.quick_input_open {
            self.poll_shortcuts_while_quick_input_open(ui);
            return;
        }
        let allow_tab = !self.editor_focused && !self.terminal_focused && !self.text_input_owns_focus();
        if action::navigate(ui, allow_tab) {
            return;
        }
        if allow_tab && focus_zone::current_focus_zone() == focus_zone::FocusZone::Outline
            && action::keyboard_focus().is_none() && !self.diff_focused
            && !self.focus_editor_pending && !self.focus_terminal_pending && !self.focus_diff_pending
            && self.view_visible(&crate::ViewContainerId::Outline)
        {
            if crate::explorer::filter::filter_shortcut_pressed(ui) {
                self.outline_state.filter_visible = true;
                self.outline_state.focus_filter = true;
                return;
            }
            if self.outline_state.filter_visible && ui.take_key(Key::Escape) {
                self.outline_state.filter_visible = false;
                self.outline_state.set_filter_query(String::new());
                ui.clear_focus();
                return;
            }
        }
        self.poll_shortcuts(ui);
    }

    /// Host focus observed during the last workbench frame.
    pub fn window_focused(&self) -> bool {
        self.prev_window_focused
    }
}

impl App for WorkbenchApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if app.windows().is_empty() {
            app.quit();
            return;
        }
        self.ensure_workers(app.waker());
        if let Some(instance) = &self.single_instance {
            instance.wake_with(app.waker());
        }
        for token in self.poll_single_instance() {
            app.focus_window_with_token(Window::MAIN, token.as_deref());
        }
        self.drain_pending_workspace_ops();
        self.poll_background_updates();
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if self.editor_groups.modal.is_some() {
            self.close_modal_json();
        }
        if self.pending_close_group.is_some() {
            return false;
        }
        if self.should_prompt_untitled_workspace_close() {
            self.multi_root.pending_untitled_close_prompt = true;
            return false;
        }
        let _ = self.save_session_now();
        true
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.ensure_workers(ui.waker());
        self.poll_background_updates();
        let win_focused = ui.window_focused();
        if self.prev_window_focused && !win_focused {
            if self.auto_save.mode() == AutoSaveMode::OnWindowChange {
                self.enqueue_blur_auto_save();
            }
            crate::vsc_ui::tooltip::reset_hover_tooltip_state();
        }
        self.cursor_blink.set_window_active(win_focused);

        let (win_w, win_h) = ui.window_size();
        if win_w >= 100.0 && win_h >= 100.0 {
            self.window_size = (win_w.round() as u32, win_h.round() as u32);
        }

        self.sync_theme_and_palette(ui);
        floating_menu::begin_frame(ui);
        tooltip::begin_frame(ui);
        self.begin_picker_frame(ui);
        self.prev_window_focused = win_focused;
        action::begin_frame(ui);

        self.in_ui_frame = true;
        self.snapshot_menu_context(ui);
        self.route_workbench_keys(ui);
        self.apply_part_focus(ui);

        // Keyboard actions can change the active group or panel before this frame is painted.
        let _menu_context = crate::menus::when_eval::enter_menu_context(self.menu_when_env());
        let hover_delay = crate::vsc_ui::VscHoverTooltip::managed_delay(self);
        crate::vsc_ui::tooltip::with_hover_delay(hover_delay, || {
            self.render_six_zones(ui, win_w, win_h);

            // Quick Open belongs above a text editor, including a floating one.
            let text_modal = self.editor_groups.modal.is_some();
            let render_modal = |app: &mut Self, ui: &mut Ui<'_>| {
                let _scope = enter_hover_group(HoverGroup::Preferences);
                app.render_preferences_modal(ui, win_w, win_h);
            };
            if text_modal {
                render_modal(self, ui);
            }
            crate::vsc_ui::tooltip::with_hover_group(HoverGroup::QuickInput, || {
                self.render_quick_input(ui);
            });
            if !text_modal {
                render_modal(self, ui);
            }
            crate::vsc_ui::tooltip::with_hover_group(HoverGroup::Notifications, || {
                self.render_notifications_overlay(ui, win_w, win_h);
            });
            crate::vsc_ui::tooltip::with_hover_group(HoverGroup::WorkspaceClose, || {
                group_modal::render_untitled_workspace_close_modal(self, ui, Rect::new(0.0, 0.0, win_w, win_h));
            });

            // Pure-CPU extension overlays (no-op when empty so local snapshots & steady frames are untouched).
            if self.ext_ui.active_quick_pick.is_some() {
                let _scope = enter_hover_group(HoverGroup::ExtensionPick);
                ext_ui::render::render_extension_quick_pick(
                    &mut self.ext_ui,
                    ui,
                    (win_w, win_h),
                    &self.active_theme,
                );
            }
            if !self.ext_ui.markdown_cards.is_empty() {
                let _scope = enter_hover_group(HoverGroup::ExtensionMarkdown);
                ext_ui::render::render_extension_markdown_cards(
                    &mut self.ext_ui,
                    ui,
                    (win_w, win_h),
                    &self.active_theme,
                );
            }

            // Dirty-group close confirmation modal (`Save All & Close` / `Don't Save` / `Cancel`).
            if let Some(pending) = &self.pending_close_group {
                let icons = if self.is_dark_theme {
                    &self.icon_theme_dark
                } else {
                    &self.icon_theme_light
                };
                let _scope = enter_hover_group(HoverGroup::GroupClose);
                let act = group_modal::render_dirty_group_close_modal(
                    ui,
                    pending,
                    self.last_layout.overlay_bounds(),
                    &self.active_theme,
                    icons,
                    self.font_kinds,
                    self.keymap.platform(),
                );
                if act != DirtyGroupCloseAction::None {
                    self.resolve_pending_group_close(act);
                }
            }
        });

        tooltip::end_frame(ui);
        action::finish(ui, self);
        crate::vsc_ui::floating_menu::finish_frame(ui);
        crate::vsc_ui::floating_menu::track_focus_modality(ui);
        focus_zone::sync_post_frame(self, ui);
        self.in_ui_frame = false;
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if terminal_panel::paint_terminal_tag(self, tag, frame, rect) {
            return;
        }
        if tag >= DIFF_CANVAS_TAG_BASE {
            let Some(snap) = self.diff_paint_snapshots.get(&tag) else {
                return;
            };
            let Some(diff_state) = self.diff_tabs.get_mut(&snap.diff_id) else {
                return;
            };
            let live_entry = self
                .path_to_buffer
                .get(&diff_state.rel_path)
                .and_then(|id| self.buffers.get(id));
            let live_right = live_entry.map(|e| &e.buffer);
            let eff = live_entry
                .and_then(|e| self.lang_editor_settings.get(&e.language))
                .unwrap_or(&self.default_editor_settings);
            let diff_opts = DiffRenderOptions {
                font_size: eff.render.font_size,
                line_height: eff.render.line_height,
                tab_width: eff.render.tab_width,
                cursor_style: eff.render.cursor_style,
                blink_visible: self.cursor_blink.editor_cursor_visible(),
            };
            let cell_w = diff_editor::paint_diff_viewport_with_options(
                frame,
                rect,
                diff_state,
                live_right,
                &self.active_theme,
                &diff_opts,
                &mut self.diff_bezier_path,
            );
            diff_state.last_cell_width = cell_w;
            return;
        }
        let Some(snap) = self.paint_snapshots.get(&tag) else {
            return;
        };
        let Some(entry) = self.buffers.get(&snap.buffer_id) else {
            return;
        };
        let folded = self
            .tab_views
            .get(&snap.tab_id)
            .map_or(&self.empty_folds, |v| &v.folded_lines);

        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        let diagnostics = if self.problems_decorations_enabled {
            entry
                .buffer
                .path()
                .map_or(&[][..], |p| self.diagnostics.diagnostics_for_path(p, root))
        } else {
            &[]
        };
        let diag_encoding = self
            .lsp_supervisor
            .as_ref()
            .map_or(PositionEncoding::Utf16, |s| s.position_encoding(entry.language));
        let eff = self
            .lang_editor_settings
            .get(&entry.language)
            .unwrap_or(&self.default_editor_settings);

        let cell_w = editor_canvas::paint_editor_viewport_with_options(
            frame,
            rect,
            &entry.buffer,
            &entry.syntax,
            &entry.gutter_diff,
            diagnostics,
            diag_encoding,
            folded,
            &self.active_theme,
            snap,
            &eff.render,
            &mut self.editor_visible_lines_buf,
            &mut self.editor_hidden_ranges_buf,
            &mut self.editor_squiggle_path,
        );
        self.last_cell_width = cell_w;
        let bp_rel: Option<std::borrow::Cow<'_, Path>> = entry
            .buffer
            .path()
            .map(|p| {
                if let Some(r) = root {
                    if let Ok(rel) = p.strip_prefix(r) {
                        std::borrow::Cow::Borrowed(rel)
                    } else {
                        std::borrow::Cow::Owned(relativize_path(p, root))
                    }
                } else {
                    std::borrow::Cow::Borrowed(p)
                }
            })
            .or_else(|| {
                self.editor_groups
                    .find_group(snap.group_id)
                    .and_then(|g| g.tabs.iter().find(|t| t.id == snap.tab_id))
                    .map(|t| std::borrow::Cow::Borrowed(t.rel_path.as_path()))
            });
        if let Some(rel_path) = bp_rel.as_deref() {
            debug::paint_debug_markers_with_layout(
                frame,
                rect,
                &editor_canvas::EditorLayout::compute_with_metrics(
                    entry.buffer.line_count(), cell_w, eff.render.line_height, eff.render.line_numbers,
                ),
                &self.editor_visible_lines_buf,
                snap.scroll_y,
                self.debug.breakpoints_for_path(rel_path),
                self.debug.stopped_line_for_path(rel_path),
                &self.colors,
            );
        }
        let hints = self.inlay_hints.hints_for_buffer(snap.buffer_id);
        if !hints.is_empty() && self.editor_settings_for_lang(entry.language).inlay_hints_enabled {
            refactor::paint_inlay_hints_viewport(
                frame,
                rect,
                &entry.buffer,
                hints,
                &self.editor_visible_lines_buf,
                snap.scroll_x,
                snap.scroll_y,
                cell_w,
                &self.active_theme,
            );
        }
        let ext_annos = self.ext_ui.annotations_for_buffer(snap.buffer_id);
        if !ext_annos.is_empty() {
            ext_ui::render::paint_inline_annotations_viewport(
                frame,
                rect,
                &entry.buffer,
                ext_annos,
                &self.editor_visible_lines_buf,
                snap.scroll_x,
                snap.scroll_y,
                cell_w,
                &self.active_theme,
            );
        }
        if snap.is_group_active && !diagnostics.is_empty() {
            let active_line = entry
                .buffer
                .char_to_point(entry.buffer.selections().primary().head)
                .line;
            if diagnostics
                .iter()
                .any(|d| d.range.start.line <= active_line && d.range.end.line >= active_line)
            {
                refactor::paint_gutter_lightbulb(
                    frame,
                    rect,
                    entry.buffer.line_count(),
                    active_line,
                    &self.editor_visible_lines_buf,
                    snap.scroll_y,
                    cell_w,
                    &self.active_theme,
                );
            }
        }
    }
}
