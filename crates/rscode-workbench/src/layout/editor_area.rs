//! Editor group area renderer, input wiring, and dynamic frame-rect overlay anchoring (`DRS-318`).

use cpui::Ui;
use rscode_core::{Selection, SelectionSet};
use rscode_workspace::CommandId;

use super::types::WorkbenchRects;
use crate::completion_popup::{self, CompletionPopupAction};
use crate::diff_editor::{DIFF_LINE_HEIGHT, DiffSource};
use crate::editor_groups::EditorGroup;
use crate::find_widget::FindWidgetAction;
use crate::hover_card::{self, ReferencesPopupAction, RenamePopupAction};
use crate::menus;
use crate::settings_editor;
use crate::{
    ConflictBannerAction, DIFF_CANVAS_TAG_BASE, DiffPaintSnapshot, EditorPaintSnapshot,
    WorkbenchApp, WorkspaceIndex, group_view,
};

impl WorkbenchApp {
    /// Renders editor groups, handles tab/canvas/diff inputs, and positions all floating
    /// editor overlays dynamically from captured frame `Rect`s and `layout.overlay_bounds()`.
    pub(crate) fn render_editor_groups_only(
        &mut self,
        ui: &mut Ui<'_>,
        editor_w: f32,
        group_area_h: f32,
        layout: &WorkbenchRects,
    ) {
        self.diff_paint_snapshots.clear();
        let mut events = group_view::GroupEvents::new();
        let mut canvas_responses = std::mem::take(&mut self.canvas_responses);
        canvas_responses.clear();
        let mut diff_canvas_responses = std::mem::take(&mut self.diff_canvas_responses);
        diff_canvas_responses.clear();
        let mut diff_header_actions = std::mem::take(&mut self.diff_header_actions);
        diff_header_actions.clear();
        let mut conflict_banner_actions = std::mem::take(&mut self.conflict_banner_actions);
        conflict_banner_actions.clear();
        let mut group_close_rects = std::mem::take(&mut self.group_close_rects);
        group_close_rects.clear();
        let mut group_more_rects = std::mem::take(&mut self.group_more_rects);
        group_more_rects.clear();
        let active_group_id = self.editor_groups.active_group_id;
        let leaf_count = self.editor_groups.leaf_count();

        if self.find_widget.open
            && let Some(buf_id) = self.active_buffer_id()
            && let Some(entry) = self.buffers.get(&buf_id)
        {
            self.find_widget.refresh_for_buffer(&entry.buffer);
        }
        let find_matches = self
            .find_widget
            .open
            .then(|| self.find_widget.matches_arc());
        let active_find_match = self.find_widget.active_match;

        self.sync_settings_editor_for_render();
        self.sync_keybindings_editor_for_render();
        self.preview.refresh_source_ratios(
            &self.editor_groups.root,
            &self.path_to_buffer,
            &self.buffers,
            &self.tab_views,
        );
        let mut settings_editor = std::mem::take(&mut self.settings_editor);
        let mut keybindings_editor = std::mem::take(&mut self.keybindings_editor);
        let mut preview = std::mem::take(&mut self.preview);
        let mut ext_detail_tabs = std::mem::take(&mut self.extensions.detail_tabs);
        let ext_empty_images = std::mem::take(&mut self.extensions.empty_images);
        let when_ctx = self.when_context();
        let workspace_root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
        // workbench.contribution.ts:794–800 (macOS 1500 ms, Windows/Linux 500 ms).
        let delay = self.resolved_settings().effective_value("workbench.hover.delay", None)
            .and_then(|value| value.as_u64())
            .unwrap_or(if self.keymap.platform() == rscode_workspace::Platform::MacOs { 1500 } else { 500 });
        // viewCursors.ts:233-235 and contextMenuHandler.ts:145-163. The editor
        // can remain the focus return target while the menu or panel owns input.
        let panel_focused = self.panel_visible
            && (self.terminal_focused
                || (!self.editor_focused && !self.focus_editor_pending
                    && crate::focus_zone::current_focus_zone() == crate::focus_zone::FocusZone::Panel));
        let focus_moved = panel_focused || crate::vsc_ui::floating_menu::active_menu_rect().is_some();
        let blink_visible = self.cursor_blink.editor_cursor_visible() && !focus_moved;
        let ctx = group_view::GroupRenderCtx {
            enable_preview: self.workbench_enable_preview,
            show_tips: group_area_h > 478.0 && ui.local(("watermark-tips", self.settings_revision), || {
                self.resolved_settings().effective_value("workbench.tips.enabled", None)
                    .and_then(|v| v.as_bool()).unwrap_or(true)
            }),
            tab_hover_delay: std::time::Duration::from_millis(delay),
            active_group_id,
            leaf_count,
            theme: &self.active_theme,
            nls: self.nls_catalog.as_ref(),
            icons: if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            },
            icon_bitmaps: &self.icon_bitmaps,
            font_kinds: self.font_kinds,
            buffers: &self.buffers,
            path_to_buffer: &self.path_to_buffer,
            tab_views: &self.tab_views,
            diff_tabs: &self.diff_tabs,
            empty_folds: &self.empty_folds,
            diagnostics_revision: self.diagnostics.revision(),
            inlay_hints_revision: self.inlay_hints.revision(),
            debug_gutter_revision: self.debug.gutter_revision,
            settings_revision: self.settings_revision,
            paint_snapshots: &self.paint_snapshots,
            lang_settings: &self.lang_editor_settings,
            default_settings: &self.default_editor_settings,
            glass_opacity: crate::vsc_ui::tooltip::glass::chrome_opacity(self, ui),
            workspace_root,
            workspace_index: self.workspace_index.as_ref(),
            find_matches: find_matches.as_ref(),
            active_find_match,
            focus_editor_pending: self.focus_editor_pending,
            editor_focused: self.editor_focused,
            focus_diff_pending: self.focus_diff_pending,
            diff_focused: self.diff_focused,
            blink_visible,
            group_more_menu_open: self.group_more_menu_open,
            win_size: ui.window_size(),
            keymap: &self.keymap,
            when_ctx,
            extensions: Some(&self.extensions),
            commands: &self.commands,
            shell_metrics: self.shell_metrics,
            hovered_tab: self.hovered_tab,
        };
        group_view::render_group_node(
            ui,
            &mut self.editor_groups.root,
            &ctx,
            &mut preview,
            &mut settings_editor,
            &mut keybindings_editor,
            &mut ext_detail_tabs,
            &ext_empty_images,
            editor_w,
            group_area_h,
            &mut events,
            &mut canvas_responses,
            &mut diff_canvas_responses,
            &mut diff_header_actions,
            &mut conflict_banner_actions,
            &mut group_close_rects,
            &mut group_more_rects,
        );

        self.paint_snapshots.clear();

        if self.hovered_tab != events.hovered_tab {
            self.hovered_tab = events.hovered_tab;
            ui.request_repaint();
        }
        self.preview = preview;
        self.settings_editor = settings_editor;
        self.keybindings_editor = keybindings_editor;
        self.extensions.detail_tabs = ext_detail_tabs;
        self.extensions.empty_images = ext_empty_images;
        if events.extension_detail_action != crate::extensions::ExtensionsAction::None {
            let act = std::mem::replace(
                &mut events.extension_detail_action,
                crate::extensions::ExtensionsAction::None,
            );
            self.apply_extensions_action(act);
        }
        if events.settings_editor_action != settings_editor::SettingsEditorAction::None {
            let act = std::mem::replace(
                &mut events.settings_editor_action,
                settings_editor::SettingsEditorAction::None,
            );
            self.apply_settings_editor_action(act);
        }
        if events.keybindings_editor_action
            != crate::keybindings_editor::KeybindingsEditorAction::None
        {
            let act = std::mem::replace(
                &mut events.keybindings_editor_action,
                crate::keybindings_editor::KeybindingsEditorAction::None,
            );
            self.apply_keybindings_editor_action(act);
        }
        self.group_close_rects = group_close_rects;
        self.group_more_rects = group_more_rects;

        self.apply_group_events(ui, &mut events);

        if self.panel_visible != self.prev_panel_visible {
            self.prev_panel_visible = self.panel_visible;
            if !self.terminal_focused && !self.text_input_owns_focus() {
                self.focus_editor_pending = true;
            }
        }
        if self.focus_editor_pending
            && !self.text_input_owns_focus()
            && !self.terminal_focused
            && let Some((_, _, resp)) = canvas_responses
                .iter()
                .find(|(gid, _, _)| *gid == self.editor_groups.active_group_id)
        {
            ui.focus(resp);
            self.focus_editor_pending = false;
        }

        // Default anchor derived dynamically from computed `layout.editor_content_rect`.
        self.editor_focused = false;
        let mut active_anchor_rect = layout.editor_content_rect;
        let mut pending_editor_ctx: Option<(u64, menus::EditorContextAction)> = None;

        for (group_id, tab_id, resp) in canvas_responses.drain(..) {
            let (preedit, preedit_cursor) = self.handle_editor_input(ui, group_id, tab_id, &resp);
            let buf_id_opt = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(EditorGroup::active_tab_ref)
                .and_then(|t| self.path_to_buffer.get(&t.rel_path).copied());
            let has_diagnostics = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(EditorGroup::active_tab_ref)
                .is_some_and(|t| {
                    !self
                        .diagnostics
                        .diagnostics_for_path(
                            &t.rel_path,
                            self.workspace_index.as_ref().map(WorkspaceIndex::root),
                        )
                        .is_empty()
                });
            let ctx_act = menus::builders::render_editor_context_menu(
                ui,
                &resp,
                &self.keymap,
                self.when_context(),
                has_diagnostics,
                Some(&self.extensions),
                self.nls_catalog.as_ref(),
            );
            if ctx_act != menus::EditorContextAction::None {
                pending_editor_ctx = Some((group_id, ctx_act));
            }
            let rect = resp.rect();
            if group_id == self.editor_groups.active_group_id && rect.w > 0.0 && rect.h > 0.0 {
                active_anchor_rect = rect;
            }
            if let Some(buf_id) = buf_id_opt {
                let (scroll_x, scroll_y) = self
                    .tab_views
                    .get(&tab_id)
                    .map_or((0.0, 0.0), |v| (v.scroll_x, v.scroll_y));
                let snap = EditorPaintSnapshot {
                    buffer_id: buf_id,
                    tab_id,
                    group_id,
                    is_group_active: group_id == self.editor_groups.active_group_id,
                    is_editor_focused: resp.focused() && !focus_moved,
                    blink_visible,
                    scroll_x,
                    scroll_y,
                    preedit,
                    preedit_cursor,
                    find_matches: if self.find_widget.open {
                        Some(self.find_widget.matches_arc())
                    } else {
                        None
                    },
                    active_find_match: self.find_widget.active_match,
                    last_rect: rect,
                };
                self.paint_snapshots.insert(group_id as u32, snap);
            }
        }
        self.canvas_responses = canvas_responses;
        if let Some((gid, act)) = pending_editor_ctx {
            self.apply_editor_context_action(ui, gid, act);
        }

        for (diff_id, act) in diff_header_actions.drain(..) {
            self.apply_diff_header_action(diff_id, act);
        }
        self.diff_header_actions = diff_header_actions;

        for (buf_id, act) in conflict_banner_actions.drain(..) {
            match act {
                ConflictBannerAction::CompareDiff => {
                    let _ = self.open_external_conflict_diff(buf_id);
                }
                ConflictBannerAction::OverwriteSave => {
                    let _ = self.resolve_external_conflict_overwrite(buf_id);
                }
                ConflictBannerAction::ReloadFromDisk => {
                    let _ = self.resolve_external_conflict_reload(buf_id);
                }
            }
        }
        self.conflict_banner_actions = conflict_banner_actions;

        if self.focus_diff_pending
            && !self.text_input_owns_focus()
            && !self.terminal_focused
            && let Some((_, _, _, resp)) = diff_canvas_responses
                .iter()
                .find(|(gid, _, _, _)| *gid == self.editor_groups.active_group_id)
        {
            ui.focus(resp);
            self.focus_diff_pending = false;
        }

        self.diff_focused = false;
        let mut pending_diff_ctx: Option<(u64, u64, menus::DiffContextAction)> = None;
        for (group_id, _tab_id, diff_id, resp) in diff_canvas_responses.drain(..) {
            if let Some(rel_path) = self.diff_tabs.get(&diff_id).map(|s| s.rel_path.clone()) {
                let d_act = menus::builders::render_diff_context_menu(
                    ui,
                    &resp,
                    &rel_path,
                    &self.keymap,
                    self.when_context(),
                    Some(&self.extensions),
                    self.nls_catalog.as_ref(),
                );
                if d_act != menus::DiffContextAction::None {
                    pending_diff_ctx = Some((group_id, diff_id, d_act));
                }
            }
            let rect = resp.rect();
            let focused = resp.focused();
            if focused {
                self.diff_focused = true;
            }
            if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                state.last_rect = rect;
                state.focused = focused;
                if resp.hovered() && (ui.input().scroll != 0.0 || ui.input().scroll_x != 0.0) {
                    let max_scroll_y = ((state.total_rows() as f32 * DIFF_LINE_HEIGHT)
                        - rect.h * 0.5)
                        .max(0.0);
                    state.scroll_y = (state.scroll_y + ui.input().scroll).clamp(0.0, max_scroll_y);
                    state.scroll_x = (state.scroll_x + ui.input().scroll_x).max(0.0);
                }
            }
            if resp.clicked() {
                self.editor_groups.focus_group(group_id);
                self.terminal_focused = false;
                self.editor_focused = false;
                self.diff_focused = true;
                ui.focus(&resp);
                if let Some((px, py)) = ui.pointer()
                    && let Some(state) = self.diff_tabs.get(&diff_id)
                    && state.source == DiffSource::WorkingTree
                    && let Some(&buf_id) = self.path_to_buffer.get(&state.rel_path)
                    && let Some(entry) = self.buffers.get(&buf_id)
                    && let Some(char_idx) =
                        state.hit_test_right_pane(px - rect.x, py - rect.y, &entry.buffer)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    entry
                        .buffer
                        .set_selections(SelectionSet::single(Selection::caret(char_idx)));
                }
            }
            if focused {
                let target_rel = self
                    .diff_tabs
                    .get(&diff_id)
                    .filter(|s| s.source == DiffSource::WorkingTree)
                    .map(|s| s.rel_path.clone());
                if let Some(rel) = target_rel
                    && let Some(&buf_id) = self.path_to_buffer.get(&rel)
                {
                    self.handle_diff_right_pane_typing(ui, buf_id);
                }
            }
            let tag = DIFF_CANVAS_TAG_BASE + group_id as u32;
            self.diff_paint_snapshots
                .insert(tag, DiffPaintSnapshot { diff_id });
        }
        self.diff_canvas_responses = diff_canvas_responses;
        if let Some((gid, did, act)) = pending_diff_ctx {
            self.apply_diff_context_action(gid, did, act);
        }

        // Dynamic viewport bounds derived from actual frame layout (zero hardcoded 36.0 / 26.0).
        let overlay_bounds = layout.overlay_bounds();
        let find_action = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            self.find_widget.minimap_enabled = self
                .resolved_settings
                .get_typed_value("editor.minimap.enabled", None)
                .is_none_or(|v| !matches!(v, rscode_workspace::TypedSettingValue::Bool(false)));
            let active_lang = self.active_buffer_entry().map(|e| e.language);
            self.find_widget.editor_font_size = match active_lang {
                Some(lang) => self.editor_settings_for_lang(lang).render.font_size,
                None => self.default_editor_settings.render.font_size,
            };
            self.find_widget.render_overlay(
                ui,
                active_anchor_rect,
                overlay_bounds,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        if find_action != FindWidgetAction::None {
            self.apply_find_action(find_action);
        }

        let win_size = ui.window_size();
        self.last_editor_win_size = win_size;
        let comp_action = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            completion_popup::render_completion_popup(
                ui,
                &mut self.completion_popup,
                overlay_bounds,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        match comp_action {
            CompletionPopupAction::None => {}
            CompletionPopupAction::Accept(orig_idx) => {
                let _ = self.accept_completion_item(orig_idx);
            }
            CompletionPopupAction::Close => self.completion_popup.close(),
        }

        hover_card::render_hover_card(ui, &self.hover_card, overlay_bounds, &self.active_theme);

        let refs_action = {
            let icons = if self.is_dark_theme {
                &self.icon_theme_dark
            } else {
                &self.icon_theme_light
            };
            hover_card::render_references_popup(
                ui,
                &mut self.references_popup,
                overlay_bounds,
                &self.active_theme,
                icons,
                self.font_kinds,
            )
        };
        match refs_action {
            ReferencesPopupAction::None => {}
            ReferencesPopupAction::Jump(idx) => {
                if let Some(item) = self.references_popup.items.get(idx).cloned() {
                    self.references_popup.close();
                    self.jump_to_location(&item.path, item.line_0, item.col_utf16, true);
                }
            }
            ReferencesPopupAction::Close => self.references_popup.close(),
        }

        let rename_action = hover_card::render_rename_popup(
            ui,
            &mut self.rename_popup,
            overlay_bounds,
            &self.active_theme,
        );
        match rename_action {
            RenamePopupAction::None => {}
            RenamePopupAction::Submit => self.submit_rename(),
            RenamePopupAction::Cancel => {
                self.rename_popup.close();
                self.focus_editor_pending = true;
            }
        }

        crate::debug::panel::render_floating_debug_toolbar(self, ui, editor_w);
        self.render_m6_overlays(ui, win_size, overlay_bounds);
    }

    fn apply_group_events(&mut self, ui: &mut Ui<'_>, events: &mut group_view::GroupEvents) {
        if let Some(id) = events.focus_group {
            self.editor_groups.focus_group(id);
            self.terminal_focused = false;
            self.focus_editor_pending = true;
            self.sync_active_metadata();
        }
        if let Some(drop) = events.tab_drop.take() {
            events.select_tab = drop.apply(&mut self.editor_groups, self.close_empty_groups);
            ui.request_repaint();
        }
        if let Some((group_id, idx)) = events.select_tab {
            self.editor_groups.focus_group(group_id);
            if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
                && idx < group.tabs.len()
            {
                group.active_tab = idx;
            }
            self.terminal_focused = false;
            self.focus_editor_pending = true;
            self.find_widget.mark_dirty();
            self.sync_active_metadata();
        }
        if let Some((group_id, idx)) = events.pin_tab {
            self.editor_groups.focus_group(group_id);
            if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
                && let Some(tab) = group.tabs.get_mut(idx)
            {
                tab.pin();
            }
        }
        if let Some((group_id, idx)) = events.close_tab {
            let closing_path = self
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(|g| g.tabs.get(idx))
                .map(|t| t.rel_path.clone());
            self.editor_groups
                .close_tab_in_group_with_policy(group_id, idx, self.close_empty_groups);
            self.prune_unreferenced_diff_tabs();
            if let Some(rel) = closing_path {
                self.close_buffer_if_unreferenced(&rel);
            }
            self.sync_active_metadata();
        }
        if let Some(group_id) = events.split_group {
            self.editor_groups.focus_group(group_id);
            self.execute_command(CommandId::SPLIT_EDITOR);
        }
        if let Some(group_id) = events.close_group {
            self.request_close_editor_group(group_id);
        }
        if let Some(group_id) = events.toggle_more_menu {
            self.group_more_menu_open = if self.group_more_menu_open == Some(group_id) {
                None
            } else {
                Some(group_id)
            };
        }
        if let Some((group_id, cmd)) = events.more_menu_command {
            self.group_more_menu_open = None;
            self.editor_groups.focus_group(group_id);
            self.execute_command(cmd);
        }
        if let Some((group_id, tab_idx, act)) = events.tab_context_action.take() {
            self.apply_tab_context_action(ui, group_id, tab_idx, act);
        }
    }
}
