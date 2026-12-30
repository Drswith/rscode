//! Host renderer for the mirror-side Secondary/Auxiliary Side Bar, drag-and-drop
//! relocation tracking, and slot-agnostic view container body dispatch (`DRS-319`).

pub(crate) mod drag;
mod group;

use cpui::{CursorIcon, Rect, Response, Side, Sizing, Style, Ui};
use rscode_workspace::CommandId;

use crate::debug::{self, DebugConsoleAction, DebugSidebarAction};
use crate::explorer;
use crate::ext_ui;
use crate::extensions::{self, ExtensionsAction};
use crate::menus;
use crate::outline_view;
use crate::problems_panel;
use crate::refactor;
use crate::scm_view::ScmAction;
use crate::search_view::SearchViewAction;
use crate::terminal_panel::{
    self, MAX_SPLIT_TERMINAL_PANES, TERMINAL_CANVAS_TAG_BASE, TERMINAL_SASH_HOVER_DELAY,
    TERMINAL_SPLIT_SASH_HIT_WIDTH, TerminalPaintSnapshot, TerminalPanelAction, TerminalSashDrag,
    TerminalSelection, TerminalSplitGroup, hash_terminal_revision,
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
        // At the bottom, an activity target may be rendered after its source header.
        if drag.active && current_slot == ViewSlot::PrimarySideBar && ui.input().released
            && let Some((x, y)) = ui.pointer()
            && last_layout.activity_bar_rect.is_some_and(|r| r.contains(x, y))
        {
            return None;
        }
        let taken = std::mem::take(drag);
        if taken.active && ui.input().released && !ui.input().cancel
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
    } else if layout.side_bar_rect.is_some_and(hit) || layout.activity_bar_rect.is_some_and(hit) {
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

// theme.ts:248,549,656: both section drop colors inherit editorGroup.dropBackground.
fn drop_fill(is_dark: bool) -> cpui::Color {
    if is_dark {
        cpui::Color::hex(0x53595D).alpha(0.50)
    } else {
        cpui::Color::hex(0x2677CB).alpha(0.18)
    }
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
    let fill = drop_fill(is_dark);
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

        let secondary_ids = &self.view_containers.secondary;
        let active = self.view_containers.active_view(ViewSlot::SecondarySideBar);
        let visible = |id: &ViewContainerId| self.secondary_tab_visible(id);
        let active_idx = secondary_ids.iter().position(|id| Some(id) == active && visible(id))
            .or_else(|| secondary_ids.iter().position(visible));
        let count = secondary_ids.iter().filter(|id| visible(id)).count();
        let preview_visible = visible(&ViewContainerId::Preview);
        let bar = self.view_containers.panel_bar;
        let show_ports = self.view_containers.ports_in_secondary && !bar.ports_hidden;
        let mut dropped = None;
        let mut clicked_tab_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let mut close_clicked = false;
        let border_on_right = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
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
                let compact = count + usize::from(show_ports) > 1;
                // An intrinsic row inside a clipping container can leave its tabs with no hit area.
                ui.row().fill().gap(if compact { 0 } else { 4 }).items_center().overflow_hidden().children(|ui| {
                    for (idx, id) in secondary_ids.iter().enumerate() {
                        if !self.view_containers.is_container(id) || (*id == ViewContainerId::Preview && !preview_visible) {
                            continue;
                        }
                        let is_active = active_idx == Some(idx);
                        let (_, tab_resp) = ui
                            .container(Style::column().h_fill().justify_between().items_center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.container(Style::row().h(1)).children(|_| {});
                                ui.row().px(if compact { 4 } else { 6 }).gap(4).items_center().children(|ui| {
                                    if !compact {
                                        render_codicon(ui, icons, font_kinds, id.codicon(), id.fallback_glyph(), 13.0, if is_active { fg } else { muted });
                                    }
                                    let label = if !self.nls_catalog.is_empty() {
                                        id.localized_title(self.nls_catalog.as_ref())
                                    } else if uppercase {
                                        id.title_upper()
                                    } else {
                                        id.title()
                                    };
                                    ui.text(label).text_size(11).font_medium().text_color(if is_active { fg } else { muted });
                                });
                                ui.container(Style::row().w_fill().h(2).bg(if is_active { accent } else { transparent() })).children(|_| {});
                            });
                        workbench_tooltip(ui, &tab_resp, id.tooltip_label(), id.focus_command(), Side::Bottom, keymap, when_ctx);
                        if tab_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        drag::target(ui, &tab_resp, idx, None, &mut dropped);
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
                    if show_ports {
                        ui.text(if uppercase { "PORTS" } else { "Ports" }).text_size(11).font_medium().text_color(muted);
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

        if let Some(drop) = dropped {
            self.insert_activity(drop, ViewSlot::SecondarySideBar);
        }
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
        let _panel_body = (slot == ViewSlot::Panel).then(|| {
            crate::vsc_ui::tooltip::enter_hover_group(crate::vsc_ui::HoverGroup::PanelBody)
        });
        if self.view_containers.has_children(id) && self.render_group(ui, id, slot) {
            return;
        }
        self.render_single_view(ui, id, slot);
    }

    fn render_single_view(&mut self, ui: &mut Ui<'_>, id: &ViewContainerId, slot: ViewSlot) {
        let when_ctx = self.when_context();
        match id {
            ViewContainerId::Explorer => {
                explorer::render_explorer_pane_stack(self, ui);
            }
            ViewContainerId::Search => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                self.search_view.set_workspace_root(self.workspace_index.as_ref()
                    .map_or_else(|| std::path::Path::new(""), |i| i.root()));
                let act = self.search_view.render_with_keymap(ui, &self.active_theme, icons, &self.icon_bitmaps, self.font_kinds, Some(&self.keymap));
                self.apply_search_view_action(act);
            }
            ViewContainerId::SourceControl => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                self.scm_view.checkout_available = self.scm_checkout_available();
                self.scm_view.always_show_actions = self.resolved_settings
                    .effective_value("scm.alwaysShowActions", None)
                    .and_then(|v| v.as_bool()).unwrap_or_default();
                let act = self.scm_view.render(ui, &self.active_theme, icons, &self.icon_bitmaps, self.font_kinds, &self.keymap, when_ctx, Some(&self.extensions), self.nls_catalog.as_ref());
                if act != ScmAction::None {
                    self.apply_scm_action(act);
                }
            }
            ViewContainerId::RunAndDebug => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let act = debug::panel::render_debug_sidebar(&mut self.debug, ui, &self.active_theme, icons, self.font_kinds, self.nls_catalog.as_ref());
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
                if let Some(line_1) = outline_view::render_outline_pane(self, ui) {
                    self.goto_line_in_active_tab(line_1, Some(1));
                }
            }
            ViewContainerId::Timeline => {
                crate::timeline_view::render_timeline_pane(self, ui);
            }
            ViewContainerId::Preview => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                outline_view::render_preview_sidebar_view(self, ui, &self.active_theme, icons, self.font_kinds);
            }
            ViewContainerId::Problems => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let active = self.editor_groups.active_group().and_then(|g| g.active_tab_ref()).map(|t| t.rel_path.as_path());
                let (pj, pca) = problems_panel::render_in_workspace(active, self.workspace_index.as_ref(), ui, &mut self.diagnostics, &self.active_theme, icons, self.font_kinds, &self.keymap, when_ctx, self.nls_catalog.as_ref());
                if let Some(target) = pj {
                    self.jump_to_location(&target.path, target.line_0, target.col_utf16, true);
                }
                self.apply_problem_context_pair(ui, pca);
            }
            ViewContainerId::Output => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                if refactor::tasks_ui::render_output_with_keymap(ui, &mut self.tasks_ui, &self.active_theme.label, self.active_theme.syntax_table.len(), &self.active_theme, icons, self.font_kinds, Some(&self.keymap)) {
                    self.execute_command(rscode_workspace::CommandId::SHOW_COMMANDS);
                }
            }
            ViewContainerId::DebugConsole => {
                let icons = if self.is_dark_theme { &self.icon_theme_dark } else { &self.icon_theme_light };
                let act = debug::console::render_debug_console(ui, &self.debug.console_output, &mut self.debug.console_input, &mut self.debug.console_input_focused, &mut self.debug.focus_console_pending, &mut self.debug.console_ui, &self.active_theme, icons, self.font_kinds);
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
            SearchViewAction::RevealInExplorer(path) => self.reveal_explorer_resource(&path),
            SearchViewAction::FilterType { include, extension } => {
                self.search_view.filter_type(include, &extension);
                self.start_project_search();
            }
            SearchViewAction::QueryChanged => self.start_project_search(),
            SearchViewAction::ReplaceAll => { let _ = self.execute_project_replace_all(); }
            SearchViewAction::ReplaceFile { rel_path } => {
                let _ = self.execute_project_replace_file(&rel_path);
            }
            SearchViewAction::ToggleFile { rel_path } => self.search_view.results.toggle_file_collapsed(&rel_path),
            SearchViewAction::DismissFile { rel_path } => self.search_view.results.dismiss_file(&rel_path),
            SearchViewAction::DismissMatch { rel_path, match_id } => self.search_view.results.dismiss_match(&rel_path, match_id),
            SearchViewAction::OpenMatch { rel_path, line, byte_col, matched } => {
                if self.open_file(&rel_path, false)
                    && let Some(id) = self.path_to_buffer.get(&rel_path)
                    && self.active_buffer_id() == Some(*id)
                    && let Some(entry) = self.buffers.get(id)
                {
                    // Search reports UTF-8 bytes, not display columns or character offsets.
                    let offset = |byte: usize| entry.buffer.point_to_char(rscode_core::TextPoint {
                        line,
                        col_utf8: u32::try_from(byte).unwrap_or(u32::MAX),
                    });
                    let start = offset(byte_col);
                    let end_byte = byte_col.saturating_add(matched.len());
                    // Navigation is still useful if the user edited the hit after the search.
                    let end = if entry.buffer.line_cow_without_newline(line).get(byte_col..end_byte) == Some(&matched) {
                        offset(end_byte)
                    } else {
                        start
                    };
                    self.jump_to_find_match(start..end);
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
            TerminalPanelAction::MoveToEditor(index) => self.move_terminal_to_editor(index),
            TerminalPanelAction::ChangeIcon(index) | TerminalPanelAction::ChangeColor(index) => {
                if index < self.terminals.len() {
                    self.active_terminal_idx = index;
                    self.terminal_selection = None;
                    if matches!(action, TerminalPanelAction::ChangeIcon(_)) {
                        self.pick_terminal_icon();
                    } else {
                        self.pick_terminal_color();
                    }
                }
            }
            TerminalPanelAction::Rename(index) => self.begin_terminal_rename(index),
            TerminalPanelAction::Unavailable(message) => self.terminal_notice(message),
            TerminalPanelAction::SizeToContentWidth => self.terminal_width_notice(),
            TerminalPanelAction::SelectSession(idx) => {
                if idx < self.terminals.len() {
                    self.active_terminal_idx = idx;
                    self.terminal_selection = None;
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                }
            }
            TerminalPanelAction::NewTerminal => self.new_terminal(),
            TerminalPanelAction::MoveTabs | TerminalPanelAction::HideTabs => {
                use crate::settings::runtime::TerminalTabsLocation;
                let (key, value) = if action == TerminalPanelAction::HideTabs {
                    self.terminal_settings.tabs_enabled = false;
                    ("terminal.integrated.tabs.enabled", false.into())
                } else {
                    let location = &mut self.terminal_settings.tabs_location;
                    let side = if *location == TerminalTabsLocation::Right { "left" } else { "right" };
                    *location = TerminalTabsLocation::parse(side);
                    ("terminal.integrated.tabs.location", side.into())
                };
                self.enqueue_setting_mutation(
                    crate::settings_editor::SettingsScopeTab::User, None, key.into(), Some(value),
                );
            }
            TerminalPanelAction::Unsplit(index) => {
                if let Some(session) = self.terminals.get(index) {
                    self.terminal_split.remove_session(session.id);
                    self.terminal_split.record_new_standalone(session.id);
                    self.terminal_split_pairs.retain(|&(a, b)| a != session.id && b != session.id);
                    self.active_terminal_idx = index;
                    self.focus_terminal_pending = true;
                }
            }
            TerminalPanelAction::LaunchProfile { index, split } => self.launch_terminal_profile(index, split),
            TerminalPanelAction::ProfileSettings | TerminalPanelAction::SelectProfile => {
                self.open_settings_editor();
                self.settings_editor.query = if action == TerminalPanelAction::SelectProfile {
                    "terminal.integrated.shell".into()
                } else { "terminal.integrated".into() };
            }
            TerminalPanelAction::RunTask => self.open_task_picker(),
            TerminalPanelAction::ConfigureTasks => {
                self.open_file(std::path::Path::new(".vscode/tasks.json"), false);
            }
            TerminalPanelAction::SplitTerminal(parent) => self.split_terminal(parent),
            TerminalPanelAction::ClearTerminal => {
                if let Some(index) = self.panel_terminal_idx() {
                    self.terminals[index].clear();
                    if index == self.active_terminal_idx { self.terminal_selection = None; }
                }
            }
            TerminalPanelAction::KillActive => {
                if let Some(index) = self.panel_terminal_idx() {
                    self.kill_terminal_at(index);
                }
            }
            TerminalPanelAction::KillSession(idx) => self.kill_terminal_at(idx),
            TerminalPanelAction::ToggleMaximize => self.toggle_panel_maximized(),
        }
    }

    pub(crate) fn terminal_tabs_visible(&self) -> bool {
        self.terminal_settings.tabs_enabled && self.terminals.len() >= self.terminal_split.editor_ids.len() + 2
    }

    fn render_terminal_view_body(&mut self, ui: &mut Ui<'_>, _slot: ViewSlot) {
        self.render_terminal_rename(ui);
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let panel_bg = to_cpui_color(self.colors.panel_bg);
        let border_color = to_cpui_color(self.colors.panel_border);
        let focus_border = to_cpui_color(self.colors.focus_border);
        let sash_accent = to_cpui_color(self.colors.widget_surface.sash_hover_border);
        let when_ctx = self.when_context();

        // Keep split groups in sync with live terminals (zero-alloc on steady frames).
        self.terminal_split.sync_with_sessions(&self.terminals);

        let show_tabs_tree = self.terminal_tabs_visible();
        let tabs_on_left = self.terminal_settings.tabs_location
            == crate::settings::runtime::TerminalTabsLocation::Left;
        let tabs_width = self
            .terminal_tabs_width
            .clamp(
                terminal_panel::MIN_TERMINAL_TABS_WIDTH,
                terminal_panel::MAX_TERMINAL_TABS_WIDTH,
            );
        let panel_idx = self.panel_terminal_idx().unwrap_or(usize::MAX);
        let active_group_idx = self
            .terminal_split
            .active_group_index(&self.terminals, panel_idx);
        let group_pane_count = active_group_idx
            .and_then(|gi| self.terminal_split.groups.get(gi))
            .map_or(0, TerminalSplitGroup::len)
            .min(MAX_SPLIT_TERMINAL_PANES);
        let is_multi_pane = group_pane_count >= 2;

        // Resolve stack-only pane session indices & widths (zero per-frame heap allocations).
        let mut pane_sess_indices = [0_usize; MAX_SPLIT_TERMINAL_PANES];
        let mut pane_ratios = [1.0_f32; MAX_SPLIT_TERMINAL_PANES];
        if let Some(gi) = active_group_idx
            && let Some(group) = self.terminal_split.groups.get(gi)
        {
            for (slot, &sid) in group.session_ids.iter().take(MAX_SPLIT_TERMINAL_PANES).enumerate() {
                if let Some(sidx) = self.terminals.iter().position(|s| s.id == sid) {
                    pane_sess_indices[slot] = sidx;
                }
                pane_ratios[slot] = group.ratios.get(slot).copied().unwrap_or(1.0 / group_pane_count.max(1) as f32);
            }
        }

        // Compute group container pixel width from cached rect or layout estimate.
        let panel_w = self
            .last_layout
            .panel_rect
            .map_or(self.last_layout.editor_rect.w, |r| r.w);
        let fallback_group_w = (panel_w - if show_tabs_tree { tabs_width } else { 0.0 }).max(80.0);
        let container_w = if self.terminal_split.last_group_width >= 32.0 {
            self.terminal_split.last_group_width
        } else {
            fallback_group_w
        };
        let divider_count = group_pane_count.saturating_sub(1);
        let usable_w = (container_w - divider_count as f32).max(group_pane_count.max(1) as f32);
        let mut pane_widths = [0.0_f32; MAX_SPLIT_TERMINAL_PANES];
        let mut used_w = 0.0_f32;
        for slot in 0..group_pane_count {
            if slot + 1 == group_pane_count {
                pane_widths[slot] = (usable_w - used_w).max(1.0);
            } else {
                let w = (usable_w * pane_ratios[slot]).round().max(1.0);
                pane_widths[slot] = w;
                used_w += w;
            }
        }

        let mut tree_action = TerminalPanelAction::None;
        let mut pane_resps: [Option<(usize, usize, Response)>; MAX_SPLIT_TERMINAL_PANES] =
            [const { None }; MAX_SPLIT_TERMINAL_PANES];
        let mut group_container_resp: Option<Response> = None;
        let mut sash_drag_update: Option<(usize, usize, f32, f32, f32, f32)> = None;
        let mut sash_reset_group: Option<usize> = None;
        let mut sash_release = false;
        let mut sash_hovered_this_frame: Option<(usize, usize)> = None;
        let now = ui.elapsed();
        let drag_snapshot = self.terminal_split.sash_drag;
        let active_sash_hover = self.terminal_split.sash_hover;
        let active_sash_hover_start = self.terminal_split.sash_hover_started_at;

        ui.container(Style::row().fill().overflow_hidden()).children(|ui| {
            if show_tabs_tree && tabs_on_left {
                tree_action = self.panel_terminal_tabs(ui, panel_idx, tabs_width, false, when_ctx);
            }

            if group_pane_count == 0 {
                ui.container(Style::column().fill().center()).children(|ui| {
                    ui.text("No active terminal. Click + to open a shell.")
                        .text_sm()
                        .text_color(inactive_fg);
                });
            } else {
                let gi = active_group_idx.unwrap_or(0);
                let (_, g_resp) = ui
                    .container(Style::stack().fill().overflow_hidden())
                    .children_with_response(|ui| {
                        let mut x_cursor = 0.0_f32;
                        for slot in 0..group_pane_count {
                            let sidx = pane_sess_indices[slot];
                            let Some(sess) = self.terminals.get(sidx) else {
                                continue;
                            };
                            let is_active_pane = sidx == self.active_terminal_idx;
                            let sel_norm = if is_active_pane {
                                self.terminal_selection
                                    .filter(|s| s.is_non_empty())
                                    .map(TerminalSelection::normalized)
                            } else {
                                None
                            };
                            let last_rect = self
                                .terminal_split
                                .pane_snapshots[slot]
                                .map_or(Rect::default(), |s| s.last_rect);
                            let rev = hash_terminal_revision(
                                sess,
                                self.terminal_focused && is_active_pane,
                                if is_active_pane {
                                    self.cursor_blink.terminal_cursor_visible()
                                } else {
                                    true
                                },
                                sel_norm,
                                &self.active_theme_id,
                                self.settings_revision,
                                last_rect.w,
                                last_rect.h,
                            );
                            let pw = pane_widths[slot];
                            let pane_style = if is_multi_pane {
                                Style::row()
                                    .absolute()
                                    .left(x_cursor)
                                    .top(0)
                                    .bottom(0)
                                    .w(pw)
                                    .overflow_hidden()
                            } else {
                                Style::row().fill().overflow_hidden()
                            };
                            let pane_border = if is_multi_pane && is_active_pane && self.terminal_focused {
                                focus_border
                            } else {
                                transparent()
                            };
                            let resp = ui.key(sess.id, |ui| {
                                let (canvas_resp, _) = ui
                                    .container(pane_style.bg(panel_bg).border(
                                        if is_multi_pane { 1.0 } else { 0.0 },
                                        pane_border,
                                    ))
                                    .children_with_response(|ui| {
                                        let tag = TERMINAL_CANVAS_TAG_BASE + slot as u32;
                                        ui.custom_area(tag, Sizing::FILL, Sizing::FILL)
                                            .opaque()
                                            .revision(rev)
                                            .ime()
                                            .track_pointer()
                                            .response()
                                    });
                                canvas_resp
                            });
                            pane_resps[slot] = Some((slot, sidx, resp));
                            x_cursor += pw;

                            // 1px vertical divider + draggable WorkbenchSash overlay between siblings.
                            if is_multi_pane && slot + 1 < group_pane_count {
                                let seam_x = x_cursor;
                                let is_dragging = drag_snapshot
                                    .is_some_and(|d| d.group_idx == gi && d.sash_idx == slot);
                                let is_hover_active = active_sash_hover == Some((gi, slot))
                                    && active_sash_hover_start.is_some_and(|st| {
                                        now.saturating_sub(st) >= TERMINAL_SASH_HOVER_DELAY
                                    });
                                let show_accent = is_dragging || is_hover_active;
                                let hit_w = TERMINAL_SPLIT_SASH_HIT_WIDTH;
                                let hit_left = (seam_x - (hit_w - 1.0) * 0.5).max(0.0);

                                let (_, s_resp) = ui
                                    .container(
                                        Style::column()
                                            .absolute()
                                            .left(hit_left)
                                            .top(0)
                                            .bottom(0)
                                            .w(hit_w)
                                            .center(),
                                    )
                                    .children_with_response(|ui| {
                                        let line_w = if show_accent { 2.0 } else { 1.0 };
                                        let line_color = if show_accent {
                                            sash_accent
                                        } else {
                                            border_color
                                        };
                                        ui.container(
                                            Style::column().w(line_w).h_fill().bg(line_color),
                                        )
                                        .children(|_| {});
                                    });

                                if s_resp.hovered() || is_dragging {
                                    ui.set_cursor(CursorIcon::ResizeColumn);
                                }
                                if s_resp.hovered() {
                                    sash_hovered_this_frame = Some((gi, slot));
                                }
                                if s_resp.double_clicked() {
                                    sash_reset_group = Some(gi);
                                } else if s_resp.pressed() {
                                    if let Some((px, _)) = ui.pointer() {
                                        sash_drag_update = Some((
                                            gi,
                                            slot,
                                            px,
                                            pane_ratios[slot],
                                            pane_ratios[slot + 1],
                                            usable_w,
                                        ));
                                    }
                                } else if is_dragging {
                                    sash_release = true;
                                }
                                x_cursor += 1.0;
                            }
                        }
                    });
                group_container_resp = Some(g_resp);
            }

            if show_tabs_tree && !tabs_on_left {
                let act = self.panel_terminal_tabs(ui, panel_idx, tabs_width, true, when_ctx);
                if act != TerminalPanelAction::None {
                    tree_action = act;
                }
            }
        });

        // Update cached group container size for next frame's exact side-by-side layout.
        if let Some(g_resp) = &group_container_resp {
            let gr = g_resp.rect();
            if gr.w >= 16.0 && gr.h >= 16.0 {
                self.terminal_split.last_group_width = gr.w;
                self.terminal_split.last_group_height = gr.h;
            }
        }

        // Update sash hover timer, double-click reset, or drag ratio delta.
        if let Some(gi) = sash_reset_group {
            self.terminal_split.sash_drag = None;
            self.reset_terminal_split_ratios(gi);
        } else if let Some((gi, slot, px, left_r, right_r, uw)) = sash_drag_update {
            if let Some(existing) = self.terminal_split.sash_drag
                && existing.group_idx == gi
                && existing.sash_idx == slot
            {
                let delta_px = px - existing.start_x;
                if let Some(group) = self.terminal_split.groups.get_mut(gi) {
                    group.drag_sash_from_start(
                        slot,
                        existing.start_left_ratio,
                        existing.start_right_ratio,
                        delta_px,
                        existing.usable_width,
                    );
                }
            } else {
                self.terminal_split.sash_drag = Some(TerminalSashDrag {
                    group_idx: gi,
                    sash_idx: slot,
                    start_x: px,
                    start_left_ratio: left_r,
                    start_right_ratio: right_r,
                    usable_width: uw,
                });
            }
        } else if sash_release {
            self.terminal_split.sash_drag = None;
        }
        if let Some(pair) = sash_hovered_this_frame {
            if self.terminal_split.sash_hover != Some(pair) {
                self.terminal_split.sash_hover = Some(pair);
                self.terminal_split.sash_hover_started_at = Some(now);
                ui.request_repaint_after(TERMINAL_SASH_HOVER_DELAY);
            } else if let Some(st) = self.terminal_split.sash_hover_started_at {
                let elapsed = now.saturating_sub(st);
                if elapsed < TERMINAL_SASH_HOVER_DELAY {
                    ui.request_repaint_after(TERMINAL_SASH_HOVER_DELAY - elapsed);
                }
            }
        } else if self.terminal_split.sash_hover.is_some() {
            self.terminal_split.sash_hover = None;
            self.terminal_split.sash_hover_started_at = None;
        }

        // Capture per-pane snapshots & handle independent input/context menus.
        self.terminal_split.clear_snapshots();
        let mut pending_split_from_ctx: Option<usize> = None;
        for entry in pane_resps.into_iter().flatten() {
            let (slot, sidx, resp) = entry;
            self.handle_terminal_pane_input(ui, &resp, sidx, slot);
            let is_active_pane = sidx == self.active_terminal_idx;
            let has_term_sel = is_active_pane && self.terminal_selection.is_some_and(|s| s.is_non_empty());
            let act = menus::builders::render_terminal_context_menu(
                ui,
                &resp,
                has_term_sel,
                &self.keymap,
                when_ctx,
                self.nls_catalog.as_ref(),
            );
            // Fix ADR-0009 Decision C: canvas right-click `Split Terminal` splits the right-clicked pane.
            if act == menus::TerminalContextAction::SplitTerminal {
                pending_split_from_ctx = Some(sidx);
            } else if act != menus::TerminalContextAction::None {
                self.active_terminal_idx = sidx;
                self.apply_terminal_context_action(ui, act);
            }
            if sidx < self.terminals.len() {
                let sel_norm = if is_active_pane {
                    self.terminal_selection
                        .filter(|s| s.is_non_empty())
                        .map(TerminalSelection::normalized)
                } else {
                    None
                };
                let snap = TerminalPaintSnapshot {
                    session_index: sidx,
                    palette: self.terminal_palette(self.terminals[sidx].id),
                    focused: self.terminal_focused && is_active_pane && resp.focused(),
                    blink_visible: if is_active_pane {
                        self.cursor_blink.terminal_cursor_visible()
                    } else {
                        true
                    },
                    font_size: self.terminal_settings.font_size,
                    line_height: self.terminal_settings.line_height,
                    cursor_style: self.terminal_settings.cursor_style,
                    selection: sel_norm,
                    selection_bg: to_cpui_color(self.colors.editor_selection_bg),
                    last_rect: resp.rect(),
                };
                self.terminal_split.set_snapshot(slot, snap);
                if is_active_pane || slot == 0 {
                    self.terminal_paint_snapshot = Some(snap);
                }
            }
        }
        if group_pane_count == 0 {
            self.terminal_paint_snapshot = None;
        }
        if let Some(parent_idx) = pending_split_from_ctx {
            self.split_terminal(Some(parent_idx));
        }

        self.apply_terminal_panel_action(tree_action);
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
    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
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
