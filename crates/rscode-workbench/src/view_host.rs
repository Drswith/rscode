//! Host renderer for the mirror-side Secondary/Auxiliary Side Bar, drag-and-drop
//! relocation tracking, and slot-agnostic view container body dispatch (`DRS-319`).

use cpui::{CursorIcon, Rect, Response, Side, Sizing, Style, Ui};
use rscode_terminal::TerminalPalette;
use rscode_workspace::{CommandId, WorkspaceIndex};

use crate::debug::{self, DebugConsoleAction, DebugSidebarAction};
use crate::editor_groups::EditorGroup;
use crate::explorer::{self, ExplorerAction};
use crate::ext_ui;
use crate::extensions::{self, ExtensionsAction};
use crate::menus;
use crate::outline_view;
use crate::problems_panel;
use crate::refactor;
use crate::scm_view::ScmAction;
use crate::search_view::SearchViewAction;
use crate::terminal_panel::{
    self, TERMINAL_CANVAS_TAG, TerminalPaintSnapshot, TerminalPanelAction, TerminalSelection,
    hash_terminal_revision,
};
use crate::tooltip::workbench_tooltip;
use crate::view_containers::{
    ViewContainerId, ViewDragState, ViewRelocationAction, ViewSlot, render_view_relocation_menu,
};
use crate::{PanelTab, WorkbenchApp, render_codicon, to_cpui_color, transparent};

/// Disjoint-field helper tracking pointer-drag relocation across dock zones.
pub(crate) fn track_view_drag_free(
    drag: &mut ViewDragState,
    last_layout: &crate::layout::WorkbenchRects,
    ui: &Ui<'_>,
    id: &ViewContainerId,
    resp: &Response,
    current_slot: ViewSlot,
) -> Option<ViewSlot> {
    if resp.pressed()
        && let Some(pos) = ui.pointer()
    {
        if drag.dragging.as_ref() != Some(id) {
            *drag = ViewDragState {
                dragging: Some(id.clone()),
                start_pos: pos,
                active: false,
            };
        } else if !drag.active {
            let dx = pos.0 - drag.start_pos.0;
            let dy = pos.1 - drag.start_pos.1;
            if dx * dx + dy * dy >= 64.0 {
                drag.active = true;
            }
        }
    } else if drag.dragging.as_ref() == Some(id) {
        let taken = std::mem::take(drag);
        if taken.active
            && let Some((px, py)) = ui.pointer()
            && let Some(target_slot) = slot_at_layout_point(last_layout, px, py)
            && current_slot != target_slot
        {
            return Some(target_slot);
        }
    }
    None
}

fn slot_at_layout_point(layout: &crate::layout::WorkbenchRects, px: f32, py: f32) -> Option<ViewSlot> {
    let hit = |r: Rect| px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
    if layout.secondary_side_bar_rect.is_some_and(hit) {
        Some(ViewSlot::SecondarySideBar)
    } else if layout.side_bar_rect.is_some_and(hit) {
        Some(ViewSlot::PrimarySideBar)
    } else if layout.panel_rect.is_some_and(hit) {
        Some(ViewSlot::Panel)
    } else {
        None
    }
}

/// Computes the translucent target drop rectangle when `view_drag.active` is `true`,
/// including a `48px` auto-reveal strip along a collapsed opposite edge.
#[must_use]
pub(crate) fn compute_drop_overlay_rect(
    layout: &crate::layout::WorkbenchRects,
    px: f32,
    py: f32,
) -> Option<(ViewSlot, Rect)> {
    let hit = |r: Rect| px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
    if let Some(r) = layout.secondary_side_bar_rect
        && hit(r)
    {
        return Some((ViewSlot::SecondarySideBar, r));
    }
    if let Some(r) = layout.side_bar_rect
        && hit(r)
    {
        return Some((ViewSlot::PrimarySideBar, r));
    }
    if let Some(r) = layout.panel_rect
        && hit(r)
    {
        return Some((ViewSlot::Panel, r));
    }
    let ed = layout.editor_rect;
    let strip = 48.0_f32.min(ed.w * 0.25);
    if layout.secondary_side_bar_rect.is_none() && px >= ed.x + ed.w - strip && px <= ed.x + ed.w && py >= ed.y && py <= ed.y + ed.h {
        return Some((ViewSlot::SecondarySideBar, Rect::new(ed.x + ed.w - strip, ed.y, strip, ed.h)));
    }
    if layout.side_bar_rect.is_none() && px >= ed.x && px <= ed.x + strip && py >= ed.y && py <= ed.y + ed.h {
        return Some((ViewSlot::PrimarySideBar, Rect::new(ed.x, ed.y, strip, ed.h)));
    }
    None
}

/// Renders the translucent `sideBar.dropBackground` / `panel.dropBorder` target overlay
/// while dragging a view header or tab (`ADR-0005` Decision B).
pub(crate) fn render_view_drag_drop_overlay(
    ui: &mut Ui<'_>,
    drag: &ViewDragState,
    layout: &crate::layout::WorkbenchRects,
    is_dark: bool,
    border_color: cpui::Color,
) {
    if !drag.active {
        return;
    }
    let Some((px, py)) = ui.pointer() else {
        return;
    };
    let Some((_slot, rect)) = compute_drop_overlay_rect(layout, px, py) else {
        return;
    };
    let fill = if is_dark {
        cpui::Color::hex(0x53595D).alpha(0.50)
    } else {
        cpui::Color::hex(0x2677CB).alpha(0.18)
    };
    ui.container(
        Style::row()
            .absolute()
            .left(rect.x)
            .top(rect.y)
            .w(rect.w)
            .h(rect.h)
            .bg(fill)
            .border(1.0, border_color)
            .rounded(4),
    )
    .children(|_| {});
}

impl WorkbenchApp {
    /// Returns which visible dock slot contains `(px, py)` (if any).
    #[must_use]
    pub fn slot_at_point(&self, px: f32, py: f32) -> Option<ViewSlot> {
        slot_at_layout_point(&self.last_layout, px, py)
    }

    /// Renders the mirror-side Secondary/Auxiliary Side Bar with an independent view tab
    /// switcher, collapse button, relocation context menu, and real view content.
    pub(crate) fn render_auxiliary_bar(&mut self, ui: &mut Ui<'_>) {
        let is_modern = self.shell_metrics.is_modern();
        let fg = to_cpui_color(self.colors.side_bar_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let accent = to_cpui_color(self.colors.panel_title_active_border);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let when_ctx = self.when_context();

        let active_idx = self
            .view_containers
            .active_view(ViewSlot::SecondarySideBar)
            .and_then(|active| {
                self.view_containers
                    .secondary
                    .iter()
                    .position(|id| id == active)
            });
        let mut clicked_tab_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let mut close_clicked = false;
        let border_on_right = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
        let secondary_ids = &self.view_containers.secondary;
        let view_drag = &mut self.view_drag;
        let last_layout = &self.last_layout;
        let keymap = &self.keymap;
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let font_kinds = self.font_kinds;
        let uppercase = self.shell_metrics.uppercase_view_headers;

        ui.container(Style::row().w_fill().h(35)).children(|ui| {
            if !is_modern && !border_on_right {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            ui.container(
                Style::row()
                    .fill()
                    .px(8)
                    .items_center()
                    .justify_between(),
            )
            .children(|ui| {
                ui.row().h_fill().gap(4).items_center().overflow_hidden().children(|ui| {
                    for (idx, id) in secondary_ids.iter().enumerate() {
                        let is_active = active_idx == Some(idx);
                        let (_, tab_resp) = ui
                            .container(Style::column().h_fill().justify_between().items_center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.container(Style::row().h(1)).children(|_| {});
                                ui.row().px(6).gap(4).items_center().children(|ui| {
                                    render_codicon(ui, icons, font_kinds, id.codicon(), id.fallback_glyph(), 13.0, if is_active { fg } else { muted });
                                    let label = if uppercase { id.title_upper() } else { id.title() };
                                    ui.text(label).text_size(11).font_medium().text_color(if is_active { fg } else { muted });
                                });
                                ui.container(Style::row().w_fill().h(2).bg(if is_active { accent } else { transparent() })).children(|_| {});
                            });
                        workbench_tooltip(ui, &tab_resp, id.tooltip_label(), id.focus_command(), Side::Bottom, keymap, when_ctx);
                        if tab_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if tab_resp.clicked() {
                            clicked_tab_idx = Some(idx);
                        }
                        if let Some(target) = track_view_drag_free(view_drag, last_layout, ui, id, &tab_resp, ViewSlot::SecondarySideBar) {
                            pending_reloc = Some((idx, ViewRelocationAction::MoveTo(target)));
                        }
                        let act = render_view_relocation_menu(ui, &tab_resp, ViewSlot::SecondarySideBar);
                        if act != ViewRelocationAction::None {
                            pending_reloc = Some((idx, act));
                        }
                    }
                });
                let (_, close_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "close", "×", 14.0, muted);
                    });
                workbench_tooltip(ui, &close_resp, "Hide Secondary Side Bar", Some(CommandId::TOGGLE_AUXILIARY_BAR), Side::Bottom, keymap, when_ctx);
                if close_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if close_resp.clicked() {
                    close_clicked = true;
                }
            });
            if !is_modern && border_on_right {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });

        ui.container(Style::row().fill()).children(|ui| {
            if !is_modern && !border_on_right {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            ui.container(Style::column().fill().overflow_hidden()).children(|ui| {
                if let Some(active_id) = active_idx.and_then(|i| self.view_containers.secondary.get(i).cloned()) {
                    self.render_view_container_body(ui, &active_id, ViewSlot::SecondarySideBar);
                } else {
                    ui.container(Style::column().fill().p(12)).children(|ui| {
                        ui.text("Right-click a view header or tab to move it here.")
                            .text_sm()
                            .text_color(muted);
                    });
                }
            });
            if !is_modern && border_on_right {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });

        if let Some(idx) = clicked_tab_idx
            && let Some(tab) = self.view_containers.secondary.get(idx).cloned()
        {
            self.view_containers.set_active(&tab);
            if let Some(pt) = tab.to_panel_tab() {
                self.terminal_focused = pt == PanelTab::Terminal;
            }
        }
        if let Some((idx, act)) = pending_reloc
            && let Some(id) = self.view_containers.secondary.get(idx).cloned()
        {
            self.apply_view_relocation_action(&id, act);
        }
        if close_clicked {
            self.auxiliary_bar_visible = false;
        }
    }

    /// Renders the live content body of any [`ViewContainerId`] inside any [`ViewSlot`].
    pub(crate) fn render_view_container_body(
        &mut self,
        ui: &mut Ui<'_>,
        id: &ViewContainerId,
        slot: ViewSlot,
    ) {
        let when_ctx = self.when_context();
        let active_path = self.editor_groups.active_group().and_then(EditorGroup::active_tab_ref).map(|t| t.rel_path.as_path());
        match id {
            ViewContainerId::Explorer => {
                let rows = self.workspace_index.as_ref().map(WorkspaceIndex::visible_tree_rows);
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let diag_map = if self.problems_decorations_enabled { self.diagnostics.explorer_severities() } else { &self.empty_diagnostics_map };
                let act = explorer::render_explorer_tree(ui, rows, &self.explorer_nodes, active_path, diag_map, &mut self.explorer_inline, &self.active_theme, icons, &self.icon_bitmaps, self.font_kinds, &self.keymap, when_ctx, Some(&self.extensions));
                if act != ExplorerAction::None {
                    self.apply_explorer_action(act, ui);
                }
            }
            ViewContainerId::Search => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let act = self.search_view.render(ui, &self.active_theme, icons, &self.icon_bitmaps, self.font_kinds);
                self.apply_search_view_action(act);
            }
            ViewContainerId::SourceControl => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let act = self.scm_view.render(ui, &self.active_theme, icons, &self.icon_bitmaps, self.font_kinds, &self.keymap, when_ctx, Some(&self.extensions));
                if act != ScmAction::None {
                    self.apply_scm_action(act);
                }
            }
            ViewContainerId::RunAndDebug => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let act = debug::panel::render_debug_sidebar(&mut self.debug, ui, &self.active_theme, icons, self.font_kinds);
                if act != DebugSidebarAction::None {
                    self.apply_debug_sidebar_action(act);
                }
            }
            ViewContainerId::Extensions => {
                let act = {
                    let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                    extensions::view::render_extensions_sidebar(&mut self.extensions, ui, &self.active_theme, icons, self.font_kinds)
                };
                if act != ExtensionsAction::None {
                    self.apply_extensions_action(act);
                }
                let ext_cmd = if !self.ext_ui.tree_views.is_empty() {
                    let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                    ext_ui::render::render_extension_tree_views(&mut self.ext_ui, ui, &self.active_theme, icons, self.font_kinds)
                } else {
                    None
                };
                if let Some(cmd) = ext_cmd {
                    self.invoke_extension_command(&cmd);
                }
            }
            ViewContainerId::Outline => {
                if let Some(line_1) = outline_view::render_outline_view(self, ui) {
                    self.goto_line_in_active_tab(line_1, Some(1));
                }
            }
            ViewContainerId::Preview => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                outline_view::render_preview_sidebar_view(self, ui, &self.active_theme, icons, self.font_kinds);
            }
            ViewContainerId::Problems => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let (pj, pca) = problems_panel::render_problems_panel(ui, &self.diagnostics, &self.active_theme, icons, self.font_kinds, &self.keymap, when_ctx);
                if let Some(target) = pj {
                    self.jump_to_location(&target.path, target.line_0, target.col_utf16, true);
                }
                self.apply_problem_context_pair(ui, pca);
            }
            ViewContainerId::Output => {
                refactor::render_output_panel(ui, &mut self.tasks_ui, &self.active_theme.label, self.active_theme.syntax_table.len(), &self.active_theme);
            }
            ViewContainerId::DebugConsole => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let act = debug::console::render_debug_console(ui, &self.debug.console_output, &mut self.debug.console_input, &mut self.debug.console_input_focused, &mut self.debug.focus_console_pending, &self.active_theme, icons, self.font_kinds);
                match act {
                    DebugConsoleAction::None => {}
                    DebugConsoleAction::Evaluate(expr) => self.debug_evaluate_console(expr),
                    DebugConsoleAction::Clear => self.debug.console_output.clear(),
                }
            }
            ViewContainerId::Terminal => self.render_terminal_view_body(ui, slot),
            ViewContainerId::ExtensionTree(tree_id) => {
                let cmd = {
                    let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                    self.ext_ui.tree_views.iter().position(|t| &t.view_id == tree_id)
                        .and_then(|idx| render_single_ext_tree(&self.ext_ui, &self.active_theme, self.font_kinds, ui, idx, icons))
                };
                if let Some(c) = cmd {
                    self.invoke_extension_command(&c);
                }
            }
        }
    }

    fn apply_search_view_action(&mut self, action: SearchViewAction) {
        match action {
            SearchViewAction::None => {}
            SearchViewAction::QueryChanged => self.start_project_search(),
            SearchViewAction::ReplaceAll => { let _ = self.execute_project_replace_all(); }
            SearchViewAction::ReplaceFile { rel_path } => {
                let _ = self.execute_project_replace_file(&rel_path);
            }
            SearchViewAction::ToggleFile { rel_path } => self.search_view.results.toggle_file_collapsed(&rel_path),
            SearchViewAction::DismissFile { rel_path } => self.search_view.results.dismiss_file(&rel_path),
            SearchViewAction::DismissMatch { rel_path, match_id } => self.search_view.results.dismiss_match(&rel_path, match_id),
            SearchViewAction::OpenMatch { rel_path, line, byte_col, .. } => {
                if self.open_file(&rel_path, false) {
                    let col_1 = self.active_buffer_entry().map_or(byte_col as u32 + 1, |e| {
                        let line_str = e.buffer.line_cow_without_newline(line);
                        let safe = byte_col.min(line_str.len());
                        line_str.get(..safe).unwrap_or_else(|| line_str.as_ref()).chars().count() as u32 + 1
                    });
                    self.goto_line_in_active_tab(line + 1, Some(col_1));
                }
            }
        }
    }

    pub(crate) fn apply_problem_context_pair(&mut self, ui: &mut Ui<'_>, pca: Option<(usize, menus::ProblemContextAction)>) {
        if let Some((idx, act)) = pca
            && let Some(row) = self.diagnostics.rows().get(idx).cloned()
        {
            match act {
                menus::ProblemContextAction::None => {}
                menus::ProblemContextAction::Copy => {
                    let text = format!("{} [{}:{}]: {}", row.display_path, row.line_1, row.col_1, row.message);
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text);
                }
                menus::ProblemContextAction::CopyMessage => {
                    ui.copy_text(&row.message);
                    self.clipboard_mirror = Some(row.message);
                }
                menus::ProblemContextAction::QuickFix => {
                    self.jump_to_location(&row.open_path, row.line_0, row.col_utf16, true);
                    self.execute_command(CommandId::QUICK_FIX);
                }
            }
        }
    }

    pub(crate) fn apply_terminal_panel_action(&mut self, action: TerminalPanelAction) {
        match action {
            TerminalPanelAction::None => {}
            TerminalPanelAction::SelectSession(idx) => {
                if idx < self.terminals.len() {
                    self.active_terminal_idx = idx;
                    self.terminal_selection = None;
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                }
            }
            TerminalPanelAction::NewTerminal => self.new_terminal(),
            TerminalPanelAction::SelectProfile => {
                self.open_quick_input(crate::QuickInputMode::Terminals, String::new());
            }
            TerminalPanelAction::SplitTerminal(parent) => self.split_terminal(parent),
            TerminalPanelAction::ClearTerminal => self.clear_active_terminal(),
            TerminalPanelAction::KillActive => self.kill_active_terminal(),
            TerminalPanelAction::KillSession(idx) => self.kill_terminal_at(idx),
            TerminalPanelAction::ToggleMaximize => self.toggle_panel_maximized(),
        }
    }

    fn render_terminal_view_body(&mut self, ui: &mut Ui<'_>, _slot: ViewSlot) {
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let when_ctx = self.when_context();
        let show_tabs_tree = self.terminals.len() >= 2;
        let tabs_on_left = self.terminal_settings.tabs_location
            == crate::settings::runtime::TerminalTabsLocation::Left;
        let tabs_width = self
            .terminal_tabs_width
            .clamp(
                terminal_panel::MIN_TERMINAL_TABS_WIDTH,
                terminal_panel::MAX_TERMINAL_TABS_WIDTH,
            );
        let mut tree_action = TerminalPanelAction::None;
        let mut term_canvas_resp: Option<Response> = None;

        ui.container(Style::row().fill().overflow_hidden()).children(|ui| {
            if show_tabs_tree && tabs_on_left {
                let icons = if self.is_dark_theme {
                    &self.icon_theme_dark
                } else {
                    &self.icon_theme_light
                };
                tree_action = terminal_panel::render_terminal_tabs_list(
                    ui,
                    &self.terminals,
                    self.active_terminal_idx,
                    &self.terminal_split_pairs,
                    tabs_width,
                    false,
                    &self.active_theme,
                    icons,
                    self.font_kinds,
                    &self.keymap,
                    when_ctx,
                );
            }

            if let Some(sess) = self.terminals.get(self.active_terminal_idx) {
                let sel_norm = self
                    .terminal_selection
                    .filter(|s| s.is_non_empty())
                    .map(TerminalSelection::normalized);
                let last_rect = self
                    .terminal_paint_snapshot
                    .map_or(Rect::default(), |s| s.last_rect);
                let rev = hash_terminal_revision(
                    sess,
                    self.terminal_focused,
                    self.cursor_blink.terminal_cursor_visible(),
                    sel_norm,
                    &self.active_theme_id,
                    self.settings_revision,
                    last_rect.w,
                    last_rect.h,
                );
                term_canvas_resp = Some(
                    ui.custom_area(TERMINAL_CANVAS_TAG, Sizing::FILL, Sizing::FILL)
                        .opaque()
                        .revision(rev)
                        .ime()
                        .track_pointer()
                        .response(),
                );
            } else {
                ui.container(Style::column().fill().center()).children(|ui| {
                    ui.text("No active terminal. Click + to open a shell.")
                        .text_sm()
                        .text_color(inactive_fg);
                });
            }

            if show_tabs_tree && !tabs_on_left {
                let icons = if self.is_dark_theme {
                    &self.icon_theme_dark
                } else {
                    &self.icon_theme_light
                };
                let act = terminal_panel::render_terminal_tabs_list(
                    ui,
                    &self.terminals,
                    self.active_terminal_idx,
                    &self.terminal_split_pairs,
                    tabs_width,
                    true,
                    &self.active_theme,
                    icons,
                    self.font_kinds,
                    &self.keymap,
                    when_ctx,
                );
                if act != TerminalPanelAction::None {
                    tree_action = act;
                }
            }
        });

        self.apply_terminal_panel_action(tree_action);

        if let Some(resp) = term_canvas_resp {
            self.handle_terminal_input(ui, &resp);
            let has_term_sel = self.terminal_selection.is_some_and(|s| s.is_non_empty());
            let act = menus::builders::render_terminal_context_menu(
                ui,
                &resp,
                has_term_sel,
                &self.keymap,
                when_ctx,
            );
            self.apply_terminal_context_action(ui, act);
            if !self.terminals.is_empty() {
                let idx = self.active_terminal_idx.min(self.terminals.len() - 1);
                let sel_norm = self
                    .terminal_selection
                    .filter(|s| s.is_non_empty())
                    .map(TerminalSelection::normalized);
                self.terminal_paint_snapshot = Some(TerminalPaintSnapshot {
                    session_index: idx,
                    palette: TerminalPalette::from_workbench_colors(&self.colors),
                    focused: self.terminal_focused && resp.focused(),
                    blink_visible: self.cursor_blink.terminal_cursor_visible(),
                    font_size: self.terminal_settings.font_size,
                    line_height: self.terminal_settings.line_height,
                    cursor_style: self.terminal_settings.cursor_style,
                    selection: sel_norm,
                    selection_bg: to_cpui_color(self.colors.editor_selection_bg),
                    last_rect: resp.rect(),
                });
            } else {
                self.terminal_paint_snapshot = None;
            }
        } else {
            self.terminal_paint_snapshot = None;
        }
    }
}

fn render_single_ext_tree(
    ext_ui: &crate::ext_ui::ExtensionUiState,
    theme: &rscode_theme::ThemePackage,
    font_kinds: crate::WorkbenchFontKinds,
    ui: &mut Ui<'_>,
    idx: usize,
    icons: &rscode_theme::VsCodeIconTheme,
) -> Option<String> {
    let fg = to_cpui_color(theme.colors.side_bar_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let view = ext_ui.tree_views.get(idx)?;
    let mut clicked = None;
    ui.scroll().fill().children(|ui| {
        for row in &view.rows {
            let indent = (row.depth as f32) * 12.0 + 8.0;
            let (_, r) = ui.container(Style::row().w_fill().h(22).pl(indent).pr(6).gap(6).items_center()).hover(|s| s.bg(hover_bg)).children_with_response(|ui| {
                if row.expandable {
                    render_codicon(ui, icons, font_kinds, if row.expanded { "chevron-down" } else { "chevron-right" }, "▸", 11.0, muted);
                }
                ui.text(row.label.as_str()).text_size(12).truncate().text_color(fg);
            });
            if r.hovered() && row.command.is_some() { ui.set_cursor(CursorIcon::Pointer); }
            if r.clicked() && let Some(cmd) = &row.command { clicked = Some(cmd.clone()); }
        }
    });
    clicked
}
