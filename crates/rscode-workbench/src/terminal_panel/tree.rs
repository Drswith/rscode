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

/// Renders the terminal toolbar on an isolated host with no attached profile catalog.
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
    render_terminal_toolbar(ui, true, &[], theme, icons, font_kinds, keymap, when_ctx)
}

/// terminalMenus.ts:426–541. The inline split/kill actions move to each terminal
/// row when the instance list contains multiple groups.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_terminal_toolbar(
    ui: &mut Ui<'_>,
    inline: bool,
    profiles: &[super::profiles::Shell],
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    use crate::vsc_ui::{VscIconButton, action};
    let muted = to_cpui_color(theme.colors.icon_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let mut picked = TerminalPanelAction::None;
    let icon = |ui: &mut Ui<'_>, name, fallback| {
        VscIconButton::show(ui, hover_bg, |ui, _| {
            render_codicon(ui, icons, font_kinds, name, fallback, 16.0, muted);
        })
    };

    ui.row().gap(4).items_center().children(|ui| {
        let toolbar = action::Toolbar::new(ui, "terminal.title", [
            CommandId::TERMINAL_NEW.0, CommandId::TERMINAL_SPLIT.0, CommandId::TERMINAL_KILL.0,
        ]).with_titles(["New Terminal", "Split Terminal", "Kill Terminal"]);
        if !inline || toolbar.visible(0) {
            let (primary, chevron) = ui.row().items_center().children(|ui| {
                // dropdown.css:38–44. The negative margin moves the shared hit edge
                // left without shrinking the primary's symmetric paint surface.
                let overlap = 3;
                let segment = |width| Style::row().size(width, 22).rounded(4).center();
                let active = crate::vsc_ui::VscPalette::current().toolbar_active_bg;
                let new_r = ui.container(segment(22))
                    .hover(|s| s.bg(hover_bg))
                    .active(|s| s.bg(active))
                    .children(|ui| {
                        render_codicon(ui, icons, font_kinds, "add", "+", 16., muted);
                        ui.container(Style::row().absolute().left(0).right(overlap).top(0).bottom(0))
                            .children_with_response(|_| {}).1
                    });
                if new_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                new_terminal_hover(ui, &new_r, keymap, when_ctx);
                if new_r.clicked() || action::keyboard_activated(new_r.id()) {
                    picked = if ui.input().shortcuts.iter().any(|s| s.mods.alt) {
                        TerminalPanelAction::SplitTerminal(None)
                    } else {
                        TerminalPanelAction::NewTerminal
                    };
                }

                let prof_r = ui
                    .container(segment(16 - overlap).pr(overlap))
                    .hover(|s| s.bg(hover_bg))
                    .active(|s| s.bg(active))
                    .children(|ui| {
                        render_codicon(ui, icons, font_kinds, "chevron-down", "▾", 12., crate::vsc_ui::codicon_ink(muted));
                        ui.container(Style::row().absolute().left(-overlap).right(0).top(0).bottom(0))
                            .children_with_response(|_| {})
                            .1
                    });
                if prof_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                action::bind(ui, &prof_r, "", "Launch Profile...");
                let launch = super::profiles::dropdown(ui, &prof_r, profiles, keymap, when_ctx);
                if launch != TerminalPanelAction::None {
                    picked = launch;
                }
                (new_r, prof_r)
            });
            if inline {
                toolbar.attach(ui, &primary, 0);
                toolbar.attach(ui, &chevron, 0);
            } else {
                action::button(ui, &primary, "terminal.title", true);
                action::button(ui, &chevron, "terminal.title", true);
                action::context(ui, &primary, CommandId::TERMINAL_NEW.0);
                action::context(ui, &chevron, CommandId::TERMINAL_NEW.0);
            }
        }

        if inline {
            for (index, (name, fallback, title, cmd, act)) in [
                (
                    "split-horizontal",
                    "◫",
                    "Split Terminal",
                    CommandId::TERMINAL_SPLIT,
                    TerminalPanelAction::SplitTerminal(None),
                ),
                (
                    "trash",
                    "🗑",
                    "Kill Terminal",
                    CommandId::TERMINAL_KILL,
                    TerminalPanelAction::KillActive,
                ),
            ].into_iter().enumerate() {
                if !toolbar.visible(index + 1) { continue; }
                let button = icon(ui, name, fallback);
                workbench_tooltip(ui, &button, title, Some(cmd), Side::Bottom, keymap, when_ctx);
                if toolbar.attach(ui, &button, index + 1) {
                    picked = act;
                }
            }
        }
        let more = VscIconButton::show(ui, hover_bg, |ui, _| {
            render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 16.0, crate::vsc_ui::codicon_ink(muted));
        });
        action::button(ui, &more, "terminal.title", true);
        action::bind(ui, &more, "", "Views and More Actions...");
        let mut clear = None;
        let chosen = crate::vsc_ui::vsc_dropdown_menu(ui, &more, |menu| {
            if let Some(clear_entry) = crate::menus::global_menu_registry()
                .entries_for(crate::menus::MenuId::ViewTitle)
                .find(|e| e.command_id == CommandId::TERMINAL_CLEAR.0)
            {
                clear = Some(crate::menus::vsc_menu_item_for_cmd(
                    menu,
                    &clear_entry.title_key,
                    Some(CommandId::TERMINAL_CLEAR),
                    keymap,
                    when_ctx,
                    true,
                ));
            }
        });
        if chosen.is_some() && chosen == clear {
            picked = TerminalPanelAction::ClearTerminal;
        }
    });

    picked
}

// menuEntryActionViewItem.ts renders the alternate command on a second line.
fn new_terminal_hover(ui: &mut Ui<'_>, resp: &cpui::Response, keymap: &KeychordMachine, ctx: WhenContext) {
    use crate::tooltip::{DisplayChord, resolve_command_chord};
    use crate::vsc_ui::{TOOLTIP_CARET_SIZE, VscHoverTooltip, VscPalette};
    if !VscHoverTooltip::should_show_attached(ui, resp) {
        return;
    }
    let platform = keymap.platform();
    let new = resolve_command_chord(keymap, CommandId::TERMINAL_NEW, ctx);
    let split = resolve_command_chord(keymap, CommandId::TERMINAL_SPLIT, ctx);
    let labels: std::rc::Rc<[String; 2]> = ui.local(("terminal-actions", new, split), || {
        let title = |name: &str, chord: Option<rscode_workspace::KeyChord>| match chord {
            Some(c) => format!("{name} ({})", DisplayChord::new(c, platform)),
            None => name.to_owned(),
        };
        let split_name = if platform == rscode_workspace::Platform::MacOs {
            "[⌥] Split Terminal"
        } else {
            "[Alt] Split Terminal"
        };
        std::rc::Rc::new([title("New Terminal", new), title(split_name, split)])
    });
    let font = crate::vsc_ui::system_font::system_font_at(12.);
    let width = labels
        .iter()
        .map(|s| ui.font_system().measure(font, s))
        .fold(0., f32::max)
        .ceil()
        + 18.;
    let height = 2. * 19. + 6.;
    let anchor = resp.rect();
    let (w, h) = ui.window_size();
    let x = (anchor.x + (anchor.w - width) / 2.).clamp(2., (w - width - 2.).max(2.));
    let below = anchor.bottom() + TOOLTIP_CARET_SIZE;
    let (y, side) = if below + height < h {
        (below, Side::Bottom)
    } else {
        (anchor.y - height - TOOLTIP_CARET_SIZE, Side::Top)
    };
    VscHoverTooltip::show_at_with_caret(ui, (x, y), (width, height), anchor, side, |ui| {
        ui.column().children(|ui| {
            for label in labels.iter() {
                ui.row().h(19).items_center().children(|ui| {
                    ui.text(label)
                        .font(font.kind)
                        .text_size(font.size)
                        .text_color(VscPalette::current().hover_widget_fg);
                });
            }
        });
    });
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
    render_tabs(ui, sessions, settings, active_idx, split_children, split_groups, width,
        border_on_left, theme, icons, font_kinds, keymap, when_ctx, None)
}

impl crate::WorkbenchApp {
    pub(crate) fn panel_terminal_tabs(
        &self, ui: &mut Ui<'_>, index: usize, width: f32, border_on_left: bool, ctx: WhenContext,
    ) -> TerminalPanelAction {
        render_tabs(ui, &self.terminals, &self.terminal_settings, index, &self.terminal_split_pairs,
            &self.terminal_split.groups, width, border_on_left, &self.active_theme,
            self.icon_theme(), self.font_kinds, &self.keymap, ctx, Some(&self.terminal_split))
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tabs(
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
    state: Option<&super::TerminalSplitState>,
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
    // The divider owns its hit area on either side, outside the empty-list menu.
    let divider = |ui: &mut Ui<'_>| {
        ui.container(Style::row().w(stroke).h_fill().bg(border))
            .children_with_response(|_| {});
    };
    let (_, list_response) = ui.container(list).children_with_response(|ui| {
        if border_on_left {
            divider(ui);
        }
        crate::vsc_ui::VscScrollArea::new().fill().overflow_hidden().children(ui, |ui| {
            ui.container(Style::column().w_fill().py(4).gap(0))
                .children(|ui| {
                    // Group order is authoritative. Only standalone callers may pass ungrouped rows.
                    let grouped = split_groups.iter().flat_map(|group| {
                        group.session_ids.iter().enumerate().filter_map(|(pos, &sid)| {
                            let idx = sessions.iter().position(|s| s.id == sid)?;
                            Some((idx, TerminalSplitGroup::tree_connector(pos, group.len())))
                        })
                    });
                    let standalone = sessions.iter().enumerate().filter_map(|(idx, sess)| {
                        if state.is_some() || split_groups.iter().any(|g| g.contains(sess.id)) {
                            return None;
                        }
                        let cue = if split_children.iter().any(|&(_, id)| id == sess.id) {
                            Some("└")
                        } else if split_children.iter().any(|&(id, _)| id == sess.id) {
                            Some("┌")
                        } else {
                            None
                        };
                        Some((idx, cue))
                    });
                    for (idx, cue) in grouped.chain(standalone) {
                        let sess = &sessions[idx];
                        let active = idx == active_idx;
                        let text = if active { selected_fg } else { fg };
                        let icon = state.and_then(|s| s.terminal_icon(sess.id)).unwrap_or("terminal");
                        let tint = state.and_then(|s| s.terminal_color(sess.id))
                            .and_then(|i| theme.colors.terminal_ansi.get(i))
                            .map_or(if active { text } else { muted }, |&c| to_cpui_color(c));
                        let row = render_terminal_tab_row(
                            ui, sess, settings, idx, active, cue, text, muted, hover_bg, active_bg, accent,
                            if active { selected_outline } else { to_cpui_color(outline) },
                            icon, tint, icons, font_kinds, keymap, when_ctx,
                        );
                        if row != TerminalPanelAction::None { action = row; }
                    }
                });
        });
        if !border_on_left {
            divider(ui);
        }
    });

    // The scroll response covers content. The parent owns the remaining viewport
    // after a row has had first claim on its own context menu.
    super::profiles::empty_tabs_menu(ui, &list_response, keymap, when_ctx, border_on_left)
        .unwrap_or(action)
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
    icon: &str,
    tint: cpui::Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    ui.key(sess.id, |ui| {
        let mut local = TerminalPanelAction::None;
        let state_key = sess.id ^ 0x7e4a_11ab_0000_0001_u64;
        let menu_open = crate::vsc_ui::floating_menu::active_menu_rect().is_some();
        let targeted = ui.local_mut(state_key, || false, |targeted| {
            *targeted &= menu_open;
            *targeted
        });
        let row_hovered = crate::vsc_ui::hit::ink_hover(ui, sess.id, None);
        let mut over_action = false;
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
                                    icon,
                                    "$",
                                    16.0,
                                    tint,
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

                        if row_hovered && !menu_open {
                            ui.row().gap(0).items_center().children(|ui| {
                                let (_, sp_r) = ui
                                    .container(Style::row().size(20, 20).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, "split-horizontal", "◫", 16.0, muted,
                                        );
                                    });
                                workbench_tooltip(
                                    ui,
                                    &sp_r,
                                    "Split",
                                    Some(CommandId("workbench.action.terminal.splitActiveTab")),
                                    Side::Top,
                                    keymap,
                                    when_ctx,
                                );
                                if sp_r.hovered() {
                                    over_action = true;
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if sp_r.clicked() {
                                    local = TerminalPanelAction::SplitTerminal(Some(idx));
                                }

                                let (_, tr_r) = ui
                                    .container(Style::row().size(20, 20).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(ui, icons, font_kinds, "trash", "×", 16.0, muted);
                                    });
                                workbench_tooltip(
                                    ui,
                                    &tr_r,
                                    "Kill",
                                    Some(CommandId("workbench.action.terminal.killActiveTab")),
                                    Side::Top,
                                    keymap,
                                    when_ctx,
                                );
                                if tr_r.hovered() {
                                    over_action = true;
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if tr_r.clicked() {
                                    local = TerminalPanelAction::KillSession(idx);
                                }
                            });
                        }
                    });
                row_resp
            });
        crate::vsc_ui::hit::record_ink(ui, sess.id, &row_resp);
        if row_resp.secondary_clicked() {
            ui.local_mut(state_key, || true, |targeted| *targeted = true);
        }
        if !over_action && !menu_open {
            crate::tooltip::workbench_tooltip_owned(
                ui,
                &row_resp,
                if sess.sequence_title().is_empty() { sess.process_title() } else { sess.sequence_title() },
                None,
                Side::Left,
                keymap,
                when_ctx,
            );
        }
        if row_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if row_resp.middle_clicked() {
            local = TerminalPanelAction::KillSession(idx);
        }
        if row_resp.clicked() && local == TerminalPanelAction::None {
            local = TerminalPanelAction::SelectSession(idx);
        }
        if let Some(cmd_id) =
            crate::menus::builders::render_terminal_tab_menu_for_split(ui, &row_resp, keymap, when_ctx, connector_cue.is_some())
        {
            local = TerminalPanelAction::for_tab(&cmd_id, idx);
        }
        local
    })
}

impl TerminalPanelAction {
    pub(crate) fn for_tab(command: &str, index: usize) -> Self {
        match command {
            "workbench.action.terminal.splitActiveTab" => Self::SplitTerminal(Some(index)),
            "workbench.action.terminal.renameActiveTab" => Self::Rename(index),
            "workbench.action.terminal.sizeToContentWidth" => Self::SizeToContentWidth,
            "workbench.action.terminal.moveToEditor" => Self::MoveToEditor(index),
            "workbench.action.terminal.moveIntoNewWindow" => Self::Unavailable("Moving a running shell into another window is unavailable. Open a new terminal in that window."),
            "workbench.action.terminal.changeColorActiveTab" => Self::ChangeColor(index),
            "workbench.action.terminal.changeIconActiveTab" => Self::ChangeIcon(index),
            "workbench.action.terminal.killActiveTab" => Self::KillSession(index),
            "workbench.action.terminal.unsplit" => Self::Unsplit(index),
            _ => Self::None,
        }
    }
}
