//! Vanilla `Code - OSS 1.151.1` terminal Panel top-right action bar & right/left vertical
//! multi-instance tree list (`DRS-322`, `ADR-0004` Decision G).

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_terminal::TerminalSession;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

use super::TerminalPanelAction;

/// Default width of the vertical terminal instance tree list (logical pixels).
pub const DEFAULT_TERMINAL_TABS_WIDTH: f32 = 156.0;
/// Minimum width of the vertical terminal instance tree list.
pub const MIN_TERMINAL_TABS_WIDTH: f32 = 100.0;
/// Maximum width of the vertical terminal instance tree list.
pub const MAX_TERMINAL_TABS_WIDTH: f32 = 340.0;

/// Renders the standard Panel top-right action bar icons when the active panel view is Terminal:
/// `+` (New Terminal + profile dropdown chevron), `Split Terminal`, `Clear`, `Kill Terminal`,
/// and `Maximize Panel Size`.
#[allow(clippy::too_many_arguments)]
pub fn render_terminal_panel_actions(
    ui: &mut Ui<'_>,
    panel_maximized: bool,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    let muted = to_cpui_color(theme.colors.panel_title_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let mut action = TerminalPanelAction::None;

    ui.row().gap(2).items_center().children(|ui| {
        // `+` New Terminal
        let (_, new_r) = ui
            .container(Style::row().size(20, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "add", "+", 13.0, muted);
            });
        workbench_tooltip(
            ui,
            &new_r,
            "New Terminal",
            Some(CommandId::TERMINAL_NEW),
            Side::Top,
            keymap,
            when_ctx,
        );
        if new_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if new_r.clicked() {
            action = TerminalPanelAction::NewTerminal;
        }

        // Profile dropdown chevron
        let (_, prof_r) = ui
            .container(Style::row().size(14, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "chevron-down", "▾", 10.0, muted);
            });
        workbench_tooltip(
            ui,
            &prof_r,
            "Launch Profile...",
            None,
            Side::Top,
            keymap,
            when_ctx,
        );
        if prof_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if prof_r.clicked() {
            action = TerminalPanelAction::SelectProfile;
        }

        // Split Terminal
        let (_, split_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "split-horizontal", "◫", 13.0, muted);
            });
        workbench_tooltip(
            ui,
            &split_r,
            "Split Terminal",
            None,
            Side::Top,
            keymap,
            when_ctx,
        );
        if split_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if split_r.clicked() {
            action = TerminalPanelAction::SplitTerminal(None);
        }

        // Clear Terminal
        let (_, clear_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "clear-all", "⌫", 13.0, muted);
            });
        workbench_tooltip(
            ui,
            &clear_r,
            "Clear Terminal",
            Some(CommandId::TERMINAL_CLEAR),
            Side::Top,
            keymap,
            when_ctx,
        );
        if clear_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if clear_r.clicked() {
            action = TerminalPanelAction::ClearTerminal;
        }

        // Kill Active Terminal
        let (_, kill_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "trash", "🗑", 13.0, muted);
            });
        workbench_tooltip(
            ui,
            &kill_r,
            "Kill Terminal",
            Some(CommandId::TERMINAL_KILL),
            Side::Top,
            keymap,
            when_ctx,
        );
        if kill_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if kill_r.clicked() {
            action = TerminalPanelAction::KillActive;
        }

        // Maximize Panel Size
        let (max_icon, max_fallback, max_tip) = if panel_maximized {
            ("chevron-down", "⌄", "Restore Panel Size")
        } else {
            ("chevron-up", "⌃", "Maximize Panel Size")
        };
        let (_, max_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, max_icon, max_fallback, 13.0, muted);
            });
        workbench_tooltip(ui, &max_r, max_tip, None, Side::Top, keymap, when_ctx);
        if max_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if max_r.clicked() {
            action = TerminalPanelAction::ToggleMaximize;
        }
    });

    action
}

/// Renders the vertical multi-terminal instance tree list (shown only when `sessions.len() >= 2`).
///
/// Each row displays a shell icon, instance name, optional vertical split connector cue for
/// split-linked pairs, and hover `Split` / `Trash` action icons.
#[allow(clippy::too_many_arguments)]
pub fn render_terminal_tabs_list(
    ui: &mut Ui<'_>,
    sessions: &[TerminalSession],
    active_idx: usize,
    split_children: &[(u64, u64)],
    width: f32,
    border_on_left: bool,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    let fg = to_cpui_color(theme.colors.editor_fg);
    let muted = to_cpui_color(theme.colors.panel_title_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let active_bg = to_cpui_color(theme.colors.list_active_selection_bg);
    let border = to_cpui_color(theme.colors.panel_border);
    let accent = to_cpui_color(theme.colors.focus_border);

    let mut action = TerminalPanelAction::None;

    ui.container(Style::row().w(width).h_fill()).children(|ui| {
        if border_on_left {
            ui.container(Style::row().w(1).h_fill().bg(border))
                .children(|_| {});
        }
        ui.scroll().fill().overflow_hidden().children(|ui| {
            ui.container(Style::column().w_fill().py(4).gap(1))
                .children(|ui| {
                    for (idx, sess) in sessions.iter().enumerate() {
                        let is_active = idx == active_idx;
                        let is_split_child = split_children.iter().any(|&(_, child)| child == sess.id);
                        let is_split_parent = split_children.iter().any(|&(parent, _)| parent == sess.id);
                        let row_act = ui.key(sess.id, |ui| {
                            let mut local = TerminalPanelAction::None;
                            let (_, row_resp) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(22)
                                        .px(6)
                                        .gap(4)
                                        .items_center()
                                        .justify_between()
                                        .bg(if is_active { active_bg } else { transparent() }),
                                )
                                .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                                .children_with_response(|ui| {
                                    ui.container(
                                        Style::row().fill().gap(4).items_center().overflow_hidden(),
                                    )
                                    .children(|ui| {
                                        // Split connector cue (matches VS Code tree branch glyph).
                                        if is_split_child || is_split_parent {
                                            ui.container(
                                                Style::column()
                                                    .w(6)
                                                    .h(18)
                                                    .items_center()
                                                    .justify_center(),
                                            )
                                            .children(|ui| {
                                                let cue = if is_split_child { "└" } else { "┌" };
                                                ui.text(cue)
                                                    .mono()
                                                    .text_size(10)
                                                    .text_color(if is_active { accent } else { muted });
                                            });
                                        }
                                        render_codicon(
                                            ui,
                                            icons,
                                            font_kinds,
                                            "terminal",
                                            "$",
                                            12.0,
                                            if is_active { fg } else { muted },
                                        );
                                        ui.text(sess.title.as_str())
                                            .text_size(11)
                                            .truncate()
                                            .w_fill()
                                            .text_color(if is_active { fg } else { muted });
                                    });

                                    // Hover Split / Trash actions (always clickable when hovered or active).
                                    ui.row().gap(2).items_center().children(|ui| {
                                        let (_, sp_r) = ui
                                            .container(Style::row().size(16, 16).rounded(3).center())
                                            .hover(|s| s.bg(hover_bg))
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui,
                                                    icons,
                                                    font_kinds,
                                                    "split-horizontal",
                                                    "◫",
                                                    10.0,
                                                    muted,
                                                );
                                            });
                                        workbench_tooltip(
                                            ui,
                                            &sp_r,
                                            "Split Terminal",
                                            None,
                                            Side::Top,
                                            keymap,
                                            when_ctx,
                                        );
                                        if sp_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if sp_r.clicked() {
                                            local = TerminalPanelAction::SplitTerminal(Some(idx));
                                        }

                                        let (_, tr_r) = ui
                                            .container(Style::row().size(16, 16).rounded(3).center())
                                            .hover(|s| s.bg(hover_bg))
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui,
                                                    icons,
                                                    font_kinds,
                                                    "trash",
                                                    "×",
                                                    10.0,
                                                    muted,
                                                );
                                            });
                                        workbench_tooltip(
                                            ui,
                                            &tr_r,
                                            "Kill Terminal",
                                            Some(CommandId::TERMINAL_KILL),
                                            Side::Top,
                                            keymap,
                                            when_ctx,
                                        );
                                        if tr_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if tr_r.clicked() {
                                            local = TerminalPanelAction::KillSession(idx);
                                        }
                                    });
                                });
                            if row_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if row_resp.clicked() && local == TerminalPanelAction::None {
                                local = TerminalPanelAction::SelectSession(idx);
                            }
                            local
                        });
                        if row_act != TerminalPanelAction::None {
                            action = row_act;
                        }
                    }
                });
        });
        if !border_on_left {
            ui.container(Style::row().w(1).h_fill().bg(border))
                .children(|_| {});
        }
    });

    action
}
