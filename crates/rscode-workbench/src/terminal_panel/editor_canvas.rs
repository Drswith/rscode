//! Editor terminals have their own canvas slots. The panel may be visible at the same time.
use cpui::{Rect, Response, Sizing, Ui};
use rscode_terminal::TerminalSession;

use super::{
    MAX_SPLIT_TERMINAL_PANES, TERMINAL_CANVAS_TAG_END, TerminalPaintSnapshot, TerminalSelection,
    hash_terminal_revision,
};
use crate::{TabKind, WorkbenchApp, group_view::GroupRenderCtx, menus, to_cpui_color};

pub(crate) struct EditorTerminals<'a> {
    pub(crate) sessions: &'a [TerminalSession],
    pub(crate) state: &'a super::TerminalSplitState,
    pub(crate) active: usize,
    pub(crate) focused: bool,
    pub(crate) blink: bool,
    pub(crate) selection: Option<TerminalSelection>,
}

impl EditorTerminals<'_> {
    pub(crate) fn render(
        &self,
        ui: &mut Ui<'_>,
        group_id: u64,
        session_id: u64,
        ctx: &GroupRenderCtx<'_>,
        responses: &mut Vec<(u64, u64, Response)>,
    ) {
        let Some((index, session)) = self
            .sessions
            .iter()
            .enumerate()
            .find(|(_, s)| s.id == session_id)
        else {
            return;
        };
        let slot = responses.len();
        let rect = self
            .state
            .editor_snapshots
            .get(slot)
            .copied()
            .flatten()
            .filter(|(id, _)| *id == session_id)
            .map_or(Rect::default(), |(_, snap)| snap.last_rect);
        let active = self.active == index;
        let selection = self
            .selection
            .filter(|s| active && s.is_non_empty())
            .map(TerminalSelection::normalized);
        let revision = hash_terminal_revision(
            session,
            active && self.focused,
            !active || self.blink,
            selection,
            &ctx.theme.id,
            ctx.settings_revision,
            rect.w,
            rect.h,
        );
        let response = ui.key(session_id, |ui| {
            ui.custom_area(
                TERMINAL_CANVAS_TAG_END + slot as u32,
                Sizing::FILL,
                Sizing::FILL,
            )
            .opaque()
            .revision(revision)
            .ime()
            .track_pointer()
            .response()
        });
        responses.push((group_id, session_id, response));
    }
}

impl WorkbenchApp {
    pub(crate) fn handle_editor_terminals(
        &mut self,
        ui: &mut Ui<'_>,
        mut responses: Vec<(u64, u64, Response)>,
    ) {
        self.terminal_split.editor_snapshots.clear();
        for (group, id, resp) in responses.drain(..) {
            let snap = self.handle_editor_terminal(ui, group, id, resp);
            self.terminal_split
                .editor_snapshots
                .push(snap.map(|s| (id, s)));
        }
        self.terminal_split.editor_responses = responses;
    }

    fn handle_editor_terminal(
        &mut self,
        ui: &mut Ui<'_>,
        group: u64,
        id: u64,
        resp: Response,
    ) -> Option<TerminalPaintSnapshot> {
        // A tab click or close may have changed the group after rendering the strip.
        let tab = self
            .editor_groups
            .root
            .find_group(group)?
            .active_tab_ref()?;
        if tab.kind != (TabKind::Terminal { session_id: id }) {
            return None;
        }
        let index = self.terminals.iter().position(|s| s.id == id)?;
        let blocked = self.preferences_modal_open() || self.pending_close_group.is_some();
        if !blocked && ((ui.input().pressed && resp.hovered()) || resp.secondary_clicked()) {
            self.editor_groups.focus_group(group);
            self.focus_terminal_editor(id);
        }
        self.handle_terminal_pane_input(ui, &resp, index, MAX_SPLIT_TERMINAL_PANES);
        if !blocked {
            let selected = self.active_terminal_idx == index
                && self.terminal_selection.is_some_and(|s| s.is_non_empty());
            let action = menus::builders::render_terminal_context_menu(
                ui,
                &resp,
                selected,
                false,
                &self.keymap,
                self.when_context(),
                self.nls_catalog.as_ref(),
            );
            if action != menus::TerminalContextAction::None {
                if !matches!(action, menus::TerminalContextAction::FocusPane { .. }) {
                    self.editor_groups.focus_group(group);
                    self.focus_terminal_editor(id);
                }
                if action == menus::TerminalContextAction::SplitTerminal {
                    self.execute_command(crate::CommandId::TERMINAL_SPLIT);
                } else {
                    self.apply_terminal_context_action(ui, action);
                }
            }
        }
        let active = index == self.active_terminal_idx;
        Some(TerminalPaintSnapshot {
            session_index: index,
            palette: self.terminal_palette(id),
            focused: active && self.terminal_focused && resp.focused(),
            blink_visible: !active || self.cursor_blink.terminal_cursor_visible(),
            font_size: self.terminal_settings.font_size,
            line_height: self.terminal_settings.line_height,
            cursor_style: self.terminal_settings.cursor_style,
            selection: self
                .terminal_selection
                .filter(|s| active && s.is_non_empty())
                .map(TerminalSelection::normalized),
            selection_bg: to_cpui_color(self.colors.editor_selection_bg),
            last_rect: resp.rect(),
        })
    }

    // Removing a session can shift indices between the UI and paint passes.
    pub(crate) fn editor_terminal_snapshot(
        &self,
        entry: Option<(u64, TerminalPaintSnapshot)>,
    ) -> Option<TerminalPaintSnapshot> {
        let (id, mut snap) = entry?;
        if self.terminals.get(snap.session_index).map(|s| s.id) != Some(id) {
            snap.session_index = self.terminals.iter().position(|s| s.id == id)?;
        }
        Some(snap)
    }

    pub(crate) fn editor_terminal_ink(&self) -> impl Iterator<Item = TerminalPaintSnapshot> + '_ {
        // A maximized panel skips the editor render pass, leaving its previous slots cached.
        let area = self.last_layout.editor_rect;
        self.terminal_split
            .editor_snapshots
            .iter()
            .filter(move |_| area.w > 1.0 && area.h > 1.0)
            .filter_map(|&entry| {
                let mut snap = self.editor_terminal_snapshot(entry)?;
                snap.last_rect = super::paint::grid_rect(snap.last_rect, self, snap.line_height);
                Some(snap)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui_test::{Harness, Role, Setup};
    use rscode_workspace::CommandId;

    fn desktop() -> Harness<WorkbenchApp> {
        let mut h = Harness::with(
            Setup::new().size(1280, 800).motion(false),
            WorkbenchApp::new(Vec::new()),
        );
        h.settle();
        h
    }

    fn center(rect: Rect) -> (f32, f32) {
        (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)
    }

    #[test]
    fn editor_output_repaints_only_its_own_terminal_viewport() {
        use cpui::{Context, Offscreen, Theme};

        let mut app = WorkbenchApp::new(Vec::new());
        // The default Dark 2026 theme explicitly sets terminal.background.
        app.colors.terminal_bg = None;
        let mut fonts = cpui_test::fonts();
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        app.set_terminal_cursor_blinking(false);
        let mut target = Offscreen::with_fonts(1280., 800., 1., &fonts).unwrap();
        let mut ctx = Context::new(Theme::dark());
        app.new_terminal();
        app.execute_command(CommandId("workbench.action.createTerminalEditor"));
        for _ in 0..8 {
            ctx.frame(&mut target, &mut app);
        }
        let panel = app.terminal_pane_snapshot(0).unwrap();
        let editor = app.editor_terminal_ink().next().unwrap();
        assert_ne!(editor.session_index, panel.session_index);
        assert!(editor.focused && !panel.focused);
        assert!(editor.last_rect.bottom() <= panel.last_rect.y);
        assert_ne!(app.colors.panel_bg, app.colors.editor_bg);
        let before = target.snapshot().pixels.to_vec();
        for (snap, bg) in [(panel, app.colors.panel_bg), (editor, app.colors.editor_bg)] {
            assert_eq!(snap.palette.background, bg);
            let rect = snap.last_rect;
            let (cx, cy) = center(rect);
            let offset = cy as usize * target.snapshot().width as usize;
            for x in [rect.x + 2., cx, rect.right() - 2.] {
                assert_eq!(before[offset + x as usize] & 0xffffff, bg.to_rgb_u32());
            }
        }
        app.active_terminal_mut()
            .unwrap()
            .feed_output(b"\r\nterminal-editor");
        ctx.frame(&mut target, &mut app);
        let after = target.snapshot();
        let changed = |rect: Rect| {
            (rect.y.ceil() as usize..rect.bottom() as usize).any(|y| {
                let row = y * after.width as usize;
                let range = row + rect.x.ceil() as usize..row + rect.right() as usize;
                before[range.clone()] != after.pixels[range]
            })
        };
        assert!(changed(editor.last_rect));
        assert!(!changed(panel.last_rect));
    }

    #[test]
    fn moving_a_session_recolors_only_the_default_background() {
        use rscode_theme::Rgba8;

        let mut h = desktop();
        h.app.colors.terminal_bg = None;
        h.app.new_terminal();
        h.settle();
        let id = h.app.active_terminal().unwrap().id;
        h.app
            .active_terminal_mut()
            .unwrap()
            .feed_output(b"\r\x1b[48;2;9;8;7mX\x1b[49mY");
        let custom = Rgba8::rgb(0x123456);
        for (command, expected) in [
            (
                "workbench.action.terminal.moveToEditor",
                h.app.colors.editor_bg,
            ),
            (
                "workbench.action.terminal.moveToTerminalPanel",
                h.app.colors.panel_bg,
            ),
            ("workbench.action.terminal.moveToEditor", custom),
        ] {
            if expected == custom {
                h.app.colors.terminal_bg = Some(custom);
                h.app.refresh_terminal_palettes();
            }
            h.app.execute_command(CommandId(command));
            h.settle();
            let session = h.app.active_terminal().unwrap();
            assert_eq!(session.id, id);
            let row = session.visible_row(0);
            assert_eq!((row[0].ch, row[0].bg), ('X', Rgba8::rgb(0x090807)));
            assert_eq!((row[1].ch, row[1].bg), ('Y', expected));
        }
    }

    #[test]
    fn editor_canvas_owns_focus_and_ink_without_a_terminal_panel() {
        let mut h = desktop();
        let file = h
            .app
            .open_memory_buffer("draft.txt".into(), "original", false);
        h.settle();
        h.app
            .execute_command(CommandId("workbench.action.createTerminalEditor"));
        h.settle();
        let id = h.app.terminal_editor_id().unwrap();
        let title = h
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .title
            .clone();
        let snap = h.app.editor_terminal_ink().next().unwrap();
        assert!(snap.focused && !h.app.panel_visible);
        assert!(h.app.active_buffer_id().is_none());
        assert_eq!(h.app.terminals[snap.session_index].id, id);
        h.app
            .active_terminal_mut()
            .unwrap()
            .feed_output(b"\r\neditor-marker");
        h.settle();
        assert!(
            h.app
                .collect_visible_canvas_ink_boxes()
                .iter()
                .any(|(rect, text)| {
                    text == "editor-marker" && snap.last_rect.contains(rect.x, rect.y)
                })
        );
        h.type_text("shell input");
        h.settle();
        assert_eq!(
            h.app.buffer_text_and_dirty(file),
            Some(("original".into(), false))
        );
        h.click(Role::Label, "draft.txt");
        h.settle();
        assert_eq!(h.app.active_buffer_id(), Some(file));
        assert!(!h.app.terminal_focused);
        assert!(h.app.editor_terminal_ink().next().is_none());
        h.click(Role::Label, &title);
        h.settle();
        assert!(h.app.editor_terminal_ink().next().unwrap().focused);
    }

    #[test]
    fn a_context_click_targets_the_visible_terminal_in_its_own_group() {
        let mut h = desktop();
        h.app
            .execute_command(CommandId("workbench.action.createTerminalEditor"));
        h.settle();
        let left = h.app.terminal_editor_id().unwrap();
        h.app
            .execute_command(CommandId("workbench.action.createTerminalEditorSide"));
        h.settle();
        let right = h.app.terminal_editor_id().unwrap();
        assert_ne!(left, right);
        let panes: Vec<_> = h.app.editor_terminal_ink().collect();
        assert_eq!(panes.len(), 2);
        assert!(!panes[0].focused && panes[1].focused);
        assert!(panes[0].last_rect.right() <= panes[1].last_rect.x);
        h.secondary_click_at(center(panes[0].last_rect));
        h.settle();
        assert_eq!(h.app.active_terminal().unwrap().id, left);
        assert_eq!(h.app.terminal_editor_id(), Some(left));
        h.click(Role::Label, "Select All");
        h.settle();
        let selected: Vec<_> = h
            .app
            .editor_terminal_ink()
            .map(|s| s.selection.is_some())
            .collect();
        assert_eq!(selected, [true, false]);
        h.click_at(center(panes[1].last_rect));
        h.settle();
        assert_eq!(h.app.active_terminal().unwrap().id, right);
        assert_eq!(h.app.terminal_editor_id(), Some(right));
        assert!(h.app.editor_terminal_ink().nth(1).unwrap().focused);
    }
}
