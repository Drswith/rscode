//! Pure-CPU `DEBUG CONSOLE` bottom panel tab with interactive DAP REPL (`M8-AC3`).

use cpui::{CursorIcon, Key, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage};

use crate::debug::DebugOutputKind;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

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

/// Renders the `DEBUG CONSOLE` output log and interactive REPL input bar.
#[allow(clippy::too_many_arguments)]
pub fn render_debug_console(
    ui: &mut Ui<'_>,
    output: &[DebugOutputLine],
    input: &mut String,
    input_focused: &mut bool,
    focus_input_pending: &mut bool,
    theme: &ThemePackage,
    icons: &rscode_theme::VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> DebugConsoleAction {
    let fg = to_cpui_color(theme.colors.editor_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.panel_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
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

    let mut action = DebugConsoleAction::None;

    ui.container(Style::column().fill().overflow_hidden())
        .children(|ui| {
            // Subtle header strip with Clear Console button.
            ui.container(
                Style::row()
                    .w_fill()
                    .h(24)
                    .px(10)
                    .items_center()
                    .justify_between()
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.text("DAP Debug Console").text_size(11).text_color(muted);
                let (_, clear_resp) = ui
                    .container(Style::row().size(20, 20).rounded(3).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "clear-all", "⌫", 13.0, muted);
                    });
                if clear_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if clear_resp.clicked() {
                    action = DebugConsoleAction::Clear;
                }
            });
            ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});

            // Scrollable output buffer.
            ui.scroll().fill().children(|ui| {
                ui.container(Style::column().w_fill().px(10).py(6).gap(2))
                    .children(|ui| {
                        if output.is_empty() {
                            ui.text("Start a debug session (F5) to view output or evaluate expressions.")
                                .text_size(12)
                                .text_color(muted);
                        } else {
                            for (idx, line) in output.iter().enumerate() {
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
                let mut field = ui
                    .text_input(input)
                    .placeholder("Evaluate expression in active frame...")
                    .w_fill()
                    .small();
                if *focus_input_pending {
                    field = field.autofocus();
                    *focus_input_pending = false;
                }
                let resp = field.response();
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

    action
}
