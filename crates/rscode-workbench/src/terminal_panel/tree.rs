//! Vanilla `Code - OSS 1.151.1` terminal Panel top-right action bar & right/left vertical
//! multi-instance tree list (`DRS-322`, `ADR-0004` Decision G, `ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/contrib/terminal/browser/media/terminal.css`

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_terminal::TerminalSession;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

use super::{TerminalPanelAction, TerminalSplitGroup};

/// Default width of the vertical terminal instance tree list (`119px` per live Electron `07_02`).
pub const DEFAULT_TERMINAL_TABS_WIDTH: f32 = 119.0;
/// Minimum width of the vertical terminal instance tree list.
pub const MIN_TERMINAL_TABS_WIDTH: f32 = 100.0;
/// Maximum width of the vertical terminal instance tree list.
pub const MAX_TERMINAL_TABS_WIDTH: f32 = 340.0;

/// Formats a terminal panel/tab title from a VS Code template (`terminal.integrated.tabs.title`).
///
/// Supports `${process}`, `${sequence}`, and `${separator}` (collapsing empty segments cleanly).
#[must_use]
pub fn format_terminal_tab_title(
    template: &str,
    session: &TerminalSession,
    separator: &str,
) -> String {
    let process = session.process_title();
    let sequence = session.sequence_title();
    if template.is_empty() || template == "${process}" {
        return process.to_owned();
    }
    let sep_sentinel = '\x1f';
    let expanded = template
        .replace("${process}", process)
        .replace("${sequence}", sequence)
        .replace("${separator}", "\x1f");
    let parts: Vec<&str> = expanded
        .split(sep_sentinel)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        process.to_owned()
    } else {
        parts.join(separator)
    }
}

pub(crate) fn cached_tab_title(
    ui: &mut Ui<'_>,
    session: &TerminalSession,
    settings: &crate::EffectiveTerminalSettings,
) -> std::rc::Rc<str> {
    let template = settings.tabs_title.as_str();
    let separator = settings.tabs_separator.as_str();
    ui.local(
        ("terminal-title", template, separator, session.process_title(), session.sequence_title()),
        || format_terminal_tab_title(template, session, separator).into(),
    )
}

/// Renders the standard Panel top-right action bar icons when the active panel view is Terminal:
/// `+` (New Terminal + profile dropdown chevron), `Split Terminal`, `Clear`, `Kill Terminal`,
/// and `Maximize Panel Size`.
#[allow(clippy::too_many_arguments)]
pub fn render_terminal_panel_actions(
    ui: &mut Ui<'_>,
    _panel_maximized: bool,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    let muted = to_cpui_color(theme.colors.icon_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let mut action = TerminalPanelAction::None;

    ui.row().gap(4).items_center().children(|ui| {
        // Symmetric 22x22 primary action hit target matching dropdown.css / actionbar.css.
        ui.row().gap(0).items_center().children(|ui| {
            let (_, new_r) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "add", "+", 16.0, muted);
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

            // Profile dropdown chevron (dropdown.css:38-44 applies the -3px shift to the chevron,
            // leaving the primary `+` button a full symmetric 22x22 rounded(4) hit area).
            let (_, prof_r) = ui
                .container(Style::row().size(13, 22).pr(3).rounded(4).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "chevron-down", "▾", 12.0, crate::vsc_ui::codicon_ink(muted));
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
        });

        // Split Terminal
        let (_, split_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "split-horizontal", "◫", 16.0, muted);
            });
        workbench_tooltip(
            ui,
            &split_r,
            "Split Terminal",
            Some(CommandId::TERMINAL_SPLIT),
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

        // Kill Active Terminal
        let (_, kill_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "trash", "🗑", 16.0, muted);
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

        // terminalMenus.ts:532 keeps Clear Terminal in overflow by default.
        let (_, more_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 16.0, crate::vsc_ui::codicon_ink(muted));
            });
        workbench_tooltip(
            ui,
            &more_r,
            "More Actions...",
            None,
            Side::Top,
            keymap,
            when_ctx,
        );
        if more_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        let mut clear = None;
        let picked = crate::vsc_ui::vsc_dropdown_menu(ui, &more_r, |menu| {
            let registry = crate::menus::global_menu_registry();
            let command = crate::nls::keys::MI_CLEAR_TERMINAL;
            if registry.entries_for(crate::menus::MenuId::TerminalInstanceContext)
                .any(|e| e.command_id == command.key)
            {
                let mut item = menu.item(command.default_en);
                if let Some(keys) = crate::tooltip::format_command_shortcut(
                    keymap, CommandId::TERMINAL_CLEAR, when_ctx,
                ) {
                    item = item.shortcut(keys);
                }
                clear = Some(item.id());
            }
        });
        if picked.is_some() && picked == clear {
            action = TerminalPanelAction::ClearTerminal;
        }
    });

    action
}

/// Renders the vertical multi-terminal instance tree list (shown only when `sessions.len() >= 2`).
///
/// Each row displays a shell icon, instance name, optional vertical split connector cue
/// (`┌` / `├` / `└`) derived from `split_groups` / `split_children`, and hover `Split` / `Trash`
/// action icons.
#[allow(clippy::too_many_arguments)]
pub fn render_terminal_tabs_list(
    ui: &mut Ui<'_>,
    sessions: &[TerminalSession],
    settings: &crate::EffectiveTerminalSettings,
    active_idx: usize,
    split_children: &[(u64, u64)],
    split_groups: &[TerminalSplitGroup],
    width: f32,
    border_on_left: bool,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    let fg = to_cpui_color(theme.colors.foreground);
    let inactive = crate::vsc_ui::floating_menu::active_menu_rect().is_some();
    let selected_fg = to_cpui_color(if inactive {
        theme.colors.list_inactive_selection_fg
    } else {
        theme.colors.list_active_selection_fg
    });
    let muted = to_cpui_color(theme.colors.icon_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let selection = if inactive {
        theme.colors.list_inactive_selection_bg
    } else {
        theme.colors.list_active_selection_bg
    };
    let active_bg = to_cpui_color(selection);
    // listWidget.ts:1004–1009 draws the context-menu outline inside the selected row.
    let outline = theme.colors.list_focus_outline;
    let selected_outline = to_cpui_color(outline.composite_over(selection));
    let border = to_cpui_color(theme.colors.panel_border);
    let accent = to_cpui_color(theme.colors.focus_border);

    let mut action = TerminalPanelAction::None;

    // The list owns its separator outside the configured content width.
    let stroke = crate::vsc_ui::STROKE_THICKNESS;
    let edge = if crate::vsc_ui::VscPalette::current().modern_ui { stroke } else { 0.0 };
    let list = Style::row().w(width + stroke + edge).h_fill();
    let list = if border_on_left { list.pr(edge) } else { list.pl(edge) };
    ui.container(list).children(|ui| {
        if border_on_left {
            ui.container(Style::row().w(1).h_fill().bg(border))
                .children(|_| {});
        }
        crate::vsc_ui::VscScrollArea::new().fill().overflow_hidden().children(ui, |ui| {
            ui.container(Style::column().w_fill().py(4).gap(0))
                .children(|ui| {
                    // Emit split-group siblings contiguously so `┌ / ├ / └` connectors line up
                    // visually even when standalone terminals exist between them.
                    for (slot_ord, g) in split_groups.iter().enumerate() {
                        let _ = slot_ord;
                        for (pos, &sid) in g.session_ids.iter().enumerate() {
                            let Some(idx) = sessions.iter().position(|s| s.id == sid) else {
                                continue;
                            };
                            let sess = &sessions[idx];
                            let is_active = idx == active_idx;
                            let connector_cue = TerminalSplitGroup::tree_connector(pos, g.len());
                            let row_act = render_terminal_tab_row(
                                ui, sess, settings, idx, is_active, connector_cue,
                                if is_active { selected_fg } else { fg }, muted, hover_bg, active_bg, accent,
                                if is_active { selected_outline } else { to_cpui_color(outline) },
                                icons, font_kinds, keymap, when_ctx,
                            );
                            if row_act != TerminalPanelAction::None {
                                action = row_act;
                            }
                        }
                    }
                    // Fallback for any session not tracked inside `split_groups`.
                    for (idx, sess) in sessions.iter().enumerate() {
                        if split_groups.iter().any(|g| g.contains(sess.id)) {
                            continue;
                        }
                        let is_active = idx == active_idx;
                        let connector_cue = if split_children.iter().any(|&(_, child)| child == sess.id) {
                            Some("└")
                        } else if split_children.iter().any(|&(parent, _)| parent == sess.id) {
                            Some("┌")
                        } else {
                            None
                        };
                        let row_act = render_terminal_tab_row(
                            ui, sess, settings, idx, is_active, connector_cue,
                            if is_active { selected_fg } else { fg }, muted, hover_bg, active_bg, accent,
                            if is_active { selected_outline } else { to_cpui_color(outline) },
                            icons, font_kinds, keymap, when_ctx,
                        );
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

#[allow(clippy::too_many_arguments)]
fn render_terminal_tab_row(
    ui: &mut Ui<'_>,
    sess: &TerminalSession,
    settings: &crate::EffectiveTerminalSettings,
    idx: usize,
    is_active: bool,
    connector_cue: Option<&'static str>,
    fg: cpui::Color,
    muted: cpui::Color,
    hover_bg: cpui::Color,
    active_bg: cpui::Color,
    accent: cpui::Color,
    outline: cpui::Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    ui.key(sess.id, |ui| {
        let mut local = TerminalPanelAction::None;
        let state_key = sess.id ^ 0x7e4a_11ab_0000_0001_u64;
        let menu_open = crate::vsc_ui::floating_menu::active_menu_rect().is_some();
        let (last_rect, targeted) = ui.local_mut(state_key,
            || (cpui::Rect::new(0.0, 0.0, 0.0, 0.0), false),
            |state| {
                state.1 &= menu_open;
                *state
            },
        );
        let row_hovered = ui
            .input()
            .pointer
            .is_some_and(|(px, py)| last_rect.w > 0.0 && last_rect.contains(px, py));
        let mut next_rect = last_rect;
        let modern = crate::vsc_ui::VscPalette::current().modern_ui;
        let (row_resp, _) = ui
            .container(Style::row().w_fill().px(if modern { 4 } else { 0 }))
            .children_with_response(|ui| {
                let (_, row_resp) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .h(22)
                            // terminal.css:425 and modernUI/tabs.css:1225.
                            .px(if modern { 8 } else { 10 })
                            .gap(4)
                            .rounded(if modern { 4 } else { 0 })
                            .border(1, if targeted { outline } else { transparent() })
                            .items_center()
                            .justify_between()
                            .bg(if is_active { active_bg } else { transparent() }),
                    )
                    .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        // terminal.css .terminal-tabs-entry.is-active::before
                        if is_active {
                            ui.container(Style::row().absolute().left(0).top(0).bottom(0).w(1).bg(accent));
                        }
                        ui.container(Style::row().fill().gap(0).items_center().overflow_hidden())
                            .children(|ui| {
                                if let Some(cue) = connector_cue {
                                    ui.container(
                                        Style::column().w(8).h(18).items_center().justify_center(),
                                    )
                                    .children(|ui| {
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
                                    16.0,
                                    if is_active { fg } else { muted },
                                );
                                // terminalTabsList.ts:387 and style.css:12. Keep the space out of the accessible name.
                                let font = crate::vsc_ui::system_font::system_font();
                                let space = ui.font_system().measure(font, " ") + font.letter_spacing;
                                let title = cached_tab_title(ui, sess, settings);
                                ui.text(title.as_ref()).ml(space)
                                    .font(font.kind)
                                    .text_size(font.size)
                                    .letter_spacing(font.letter_spacing)
                                    .truncate()
                                    .w_fill()
                                    .text_color(fg);
                            });

                        if row_hovered {
                            ui.row().gap(2).items_center().children(|ui| {
                                let (_, sp_r) = ui
                                    .container(Style::row().size(16, 16).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, "split-horizontal", "◫", 10.0, muted,
                                        );
                                    });
                                workbench_tooltip(
                                    ui,
                                    &sp_r,
                                    "Split Terminal",
                                    Some(CommandId::TERMINAL_SPLIT),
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
                                        render_codicon(ui, icons, font_kinds, "trash", "×", 10.0, muted);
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
                        }
                    });
                next_rect = row_resp.rect();
                row_resp
            });
        if next_rect.w > 0.0 && (next_rect != last_rect || row_resp.secondary_clicked()) {
            let state = (next_rect, targeted || row_resp.secondary_clicked());
            ui.local_mut(state_key, || state, |r| *r = state);
        }
        if !sess.sequence_title().is_empty() {
            crate::tooltip::workbench_tooltip_owned(
                ui,
                &row_resp,
                sess.sequence_title(),
                None,
                Side::Top,
                keymap,
                when_ctx,
            );
        }
        if row_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if row_resp.clicked() && local == TerminalPanelAction::None {
            local = TerminalPanelAction::SelectSession(idx);
        }
        if let Some(cmd_id) =
            crate::menus::builders::render_terminal_tab_menu(ui, &row_resp, keymap, when_ctx)
        {
            match cmd_id.as_str() {
                "workbench.action.terminal.splitActiveTab" => {
                    local = TerminalPanelAction::SplitTerminal(Some(idx));
                }
                "workbench.action.terminal.killActiveTab" => {
                    local = TerminalPanelAction::KillSession(idx);
                }
                _ => {}
            }
        }
        local
    })
}
