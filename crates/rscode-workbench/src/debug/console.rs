//! Pure-CPU `DEBUG CONSOLE` bottom panel tab with interactive DAP REPL (`M8-AC3`).

use crate::panels_shell::surfaces;
use crate::vsc_ui::action;
use cpui::{CursorIcon, Key, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage};

use crate::debug::DebugOutputKind;
use crate::vsc_ui::{VscTextInput, vsc_dropdown_menu};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Selectable channel filters displayed in the `DEBUG CONSOLE` top dropdown.
pub const DEBUG_CONSOLE_CHANNELS: &[&str] = &["All Output", "Console", "Stdout", "Stderr", "REPL"];

/// View state for the `DEBUG CONSOLE` toolbar (channel selector, filter text, scroll lock).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugConsoleViewState {
    /// Selected channel label from [`DEBUG_CONSOLE_CHANNELS`].
    pub active_channel: String,
    /// Case-insensitive substring filter applied to console output lines.
    pub filter_text: String,
    /// Whether auto-scroll is locked in the `DEBUG CONSOLE`.
    pub scroll_locked: bool,
}

impl Default for DebugConsoleViewState {
    fn default() -> Self {
        Self {
            active_channel: DEBUG_CONSOLE_CHANNELS[0].to_owned(),
            filter_text: String::new(),
            scroll_locked: false,
        }
    }
}

/// Single formatted line stored in the `DEBUG CONSOLE` output ring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugOutputLine {
    /// Output classification driving text color.
    pub kind: DebugOutputKind,
    /// Pre-formatted UTF-8 text (zero per-frame `format!`).
    pub text: String,
}

/// Action emitted by the `DEBUG CONSOLE` panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugConsoleAction {
    /// No user interaction this frame.
    None,
    /// Evaluate `expression` against the active DAP frame via `DapSupervisor::evaluate`.
    Evaluate(String),
    /// Clear the console output buffer.
    Clear,
}

/// Renders the `DEBUG CONSOLE` output log, top channel dropdown / filter / scroll-lock / clear
/// toolbar, and interactive REPL input bar (`ADR-0009` Decision C).
#[allow(clippy::too_many_arguments)]
pub fn render_debug_console(
    ui: &mut Ui<'_>,
    output: &[DebugOutputLine],
    input: &mut String,
    input_focused: &mut bool,
    focus_input_pending: &mut bool,
    view_state: &mut DebugConsoleViewState,
    theme: &ThemePackage,
    icons: &rscode_theme::VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> DebugConsoleAction {
    let fg = to_cpui_color(theme.colors.editor_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.panel_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let input_bg = to_cpui_color(theme.colors.input_bg);
    let input_border = to_cpui_color(theme.colors.input_border);
    let err_fg = to_cpui_color(theme.colors.editor_error_fg);
    let accent = to_cpui_color(theme.colors.activity_bar_active_border);
    let eval_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x4EC9B0)
    } else {
        Rgba8::rgb(0x0E7466)
    });
    let echo_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x569CD6)
    } else {
        Rgba8::rgb(0x005FB8)
    });

    let selected = if view_state.active_channel.is_empty() {
        DEBUG_CONSOLE_CHANNELS[0]
    } else {
        view_state.active_channel.as_str()
    };
    let mut action = DebugConsoleAction::None;
    let mut next_channel: Option<&'static str> = None;
    let mut filter = None;
    let mut toggle_lock = false;

    ui.container(Style::column().fill().overflow_hidden()).children(|ui| {
        // Toolbar: channel dropdown + filter input + scroll-lock + clear console button.
        ui.container(
            Style::row()
                .w_fill()
                .h(32)
                .px(10)
                .gap(8)
                .items_center()
                .justify_between()
                .overflow_hidden(),
        )
        .children(|ui| {
            let (_, ch_resp) = ui
                .container(
                    Style::row()
                        .h(22)
                        .min_w(108)
                        .px(8)
                        .gap(6)
                        .rounded(4)
                        .bg(input_bg)
                        .border(1.0, input_border)
                        .items_center()
                        .justify_between(),
                )
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    ui.text(selected).text_size(11).truncate().text_color(fg);
                    render_codicon(ui, icons, font_kinds, "chevron-down", "▾", 10.0, muted);
                });
            action::bind(ui, &ch_resp, "workbench.action.debug.selectRepl", selected);
            if ch_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if let Some(id) = vsc_dropdown_menu(ui, &ch_resp, |menu| {
                for &ch in DEBUG_CONSOLE_CHANNELS {
                    menu.item(ch).checked(ch == selected);
                }
            }) {
                next_channel = DEBUG_CONSOLE_CHANNELS.get(id).copied();
            }

            ui.row().gap(4).items_center().children(|ui| {
                ui.container(Style::row().w(180).items_center()).children(|ui| {
                    let input = VscTextInput::show(ui, &mut view_state.filter_text, "Filter", 180.0, false);
                    action::bind(ui, &input.response, "", "Filter");
                    filter = Some(input.response);
                });
                let (lock_icon, lock_fallback, lock_color) = if view_state.scroll_locked {
                    ("lock", "🔒", fg)
                } else {
                    ("unlock", "🔓", muted)
                };
                let (_, lock_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, lock_icon, lock_fallback, 13.0, lock_color);
                    });
                action::bind(
                    ui,
                    &lock_resp,
                    "",
                    if view_state.scroll_locked {
                        "Turn Auto Scrolling On"
                    } else {
                        "Turn Auto Scrolling Off"
                    },
                );
                if lock_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if lock_resp.clicked() {
                    toggle_lock = true;
                }
                let (_, clear_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "clear-all", "⌫", 13.0, muted);
                    });
                action::bind(
                    ui,
                    &clear_resp,
                    "workbench.debug.panel.action.clearReplAction",
                    "Clear Console",
                );
                if clear_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if clear_resp.clicked() {
                    action = DebugConsoleAction::Clear;
                }
            });
        });
        ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});

        let q_trim = view_state.filter_text.trim();

        // Scrollable output buffer.
        let (_, body) = crate::vsc_ui::VscScrollArea::new()
            .fill()
            .children_with_response(ui, |ui| {
                ui.container(Style::column().w_fill().px(10).py(6).gap(2))
                    .children(|ui| {
                        if output.is_empty() {
                            ui.text("Start a debug session (F5) to view output or evaluate expressions.")
                                .text_size(12)
                                .text_color(muted);
                        } else {
                            for (idx, line) in output.iter().enumerate() {
                                let ch_ok = match selected {
                                    "Console" => matches!(line.kind, DebugOutputKind::Console),
                                    "Stdout" => matches!(line.kind, DebugOutputKind::Stdout),
                                    "Stderr" => matches!(line.kind, DebugOutputKind::Stderr | DebugOutputKind::Error),
                                    "REPL" => {
                                        matches!(line.kind, DebugOutputKind::EvalPrompt | DebugOutputKind::EvalResult)
                                    }
                                    _ => true,
                                };
                                if !ch_ok {
                                    continue;
                                }
                                if !surfaces::contains(&line.text, q_trim) {
                                    continue;
                                }
                                let color = match line.kind {
                                    DebugOutputKind::Stdout => fg,
                                    DebugOutputKind::Stderr | DebugOutputKind::Error => err_fg,
                                    DebugOutputKind::Console => muted,
                                    DebugOutputKind::EvalPrompt => echo_fg,
                                    DebugOutputKind::EvalResult => eval_fg,
                                };
                                ui.key(idx as u64, |ui| {
                                    ui.text(line.text.as_str())
                                        .mono()
                                        .text_size(12)
                                        .w_fill()
                                        .text_color(color);
                                });
                            }
                        }
                    });
            });

        if let Some(filter) = filter
            && surfaces::console(ui, &body, output, Some(input), &filter)
        {
            action = DebugConsoleAction::Clear;
        }
        // Interactive REPL input bar.
        ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
        ui.container(
            Style::row()
                .w_fill()
                .h(28)
                .px(10)
                .gap(6)
                .items_center()
                .overflow_hidden(),
        )
        .children(|ui| {
            ui.text(">").mono().text_size(12).font_semibold().text_color(accent);
            let focus_now = *focus_input_pending;
            *focus_input_pending = false;
            let hint = crate::vsc_ui::text_input::InputHint::EditorPlaceholder(
                "Evaluate expression in active frame...",
            );
            let resp = VscTextInput::show(ui, input, hint, 0.0, focus_now).response;
            *input_focused = resp.focused();
            if resp.focused() && ui.take_key(Key::Enter) {
                let expr = input.trim().to_owned();
                if !expr.is_empty() {
                    input.clear();
                    action = DebugConsoleAction::Evaluate(expr);
                }
            }
        });
    });

    if let Some(ch) = next_channel {
        view_state.active_channel = ch.to_owned();
    }
    if toggle_lock {
        view_state.scroll_locked = !view_state.scroll_locked;
    }

    action
}
