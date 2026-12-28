//! FilterViewPane title controls and the read-only REPL before a session starts.

use cpui::{Response, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::debug::{DebugSessionStatus, DebugState};
use crate::panels_shell::surfaces;
use crate::refactor::{TasksUiState, tasks_ui::DEFAULT_OUTPUT_CHANNELS};
use crate::vsc_ui::action;
use crate::vsc_ui::{VscIconButton, VscSelect, VscTextInput};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

pub(super) fn idle_tasks(tasks: &TasksUiState) -> bool {
    tasks.selected_channel() == DEFAULT_OUTPUT_CHANNELS[0]
        && !tasks.running
        && tasks.active_label.is_none()
        && tasks.exit_summary.is_none()
        && tasks.output_lines.is_empty()
}

pub(super) fn idle_console(debug: &DebugState) -> bool {
    matches!(
        debug.status,
        DebugSessionStatus::Idle | DebugSessionStatus::Exited
    ) && debug.console_output.is_empty()
        && debug.console_input.is_empty()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_actions(
    ui: &mut Ui<'_>,
    mut tasks: Option<&mut TasksUiState>,
    debug: &mut DebugState,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    fonts: WorkbenchFontKinds,
) -> Response {
    let _scope = crate::vsc_ui::tooltip::enter_hover_group(crate::vsc_ui::HoverGroup::PanelActions);
    let colors = &theme.colors;
    let icon = |ui: &mut Ui<'_>, name, command, tip| {
        let resp = VscIconButton::show(ui, to_cpui_color(colors.list_hover_bg), |ui, _| {
            render_codicon(
                ui,
                icons,
                fonts,
                name,
                "",
                16.0,
                to_cpui_color(colors.icon_fg),
            );
        });
        action::bind(ui, &resp, command, tip);
        crate::vsc_ui::action::button(ui, &resp, "panel.actions", true)
    };
    // views.css .viewpane-filter-container and panelpart.css .monaco-inputbox.
    let height = if theme.is_dark { 24.0 } else { 25.0 };
    let filter = ui
        .container(Style::row().w(200).items_center())
        .text_size(12)
        .children(|ui| {
            // outputView.ts:96, repl.ts:153 and views.css:318-321.
            let (text, placeholder) = match tasks.as_deref_mut() {
                Some(state) => (
                    &mut state.filter_text,
                    "Filter (e.g. text, !excludeText, text1,text2)",
                ),
                None => (
                    &mut debug.console_ui.filter_text,
                    "Filter (e.g. text, !exclude, \\escape)",
                ),
            };
            VscTextInput::show_panel_filter(
                ui,
                text,
                placeholder,
                height,
                to_cpui_color(colors.panel_input_border),
            )
        });
    action::bind(
        ui,
        &filter.response,
        "",
        if tasks.is_some() {
            "Filter (e.g. text, !excludeText, text1,text2)"
        } else {
            "Filter (e.g. text, !exclude, \\escape)"
        },
    );
    if let Some(state) = tasks {
        // actionbar.css limits the channel selector to 170px.
        let options = std::array::from_fn::<_, { DEFAULT_OUTPUT_CHANNELS.len() }, _>(|i| {
            (i, DEFAULT_OUTPUT_CHANNELS[i])
        });
        let mut selected = 0;
        let (changed, picker) = ui
            .row()
            .children_with_response(|ui| VscSelect::show(ui, &mut selected, &options, 170.0));
        action::bind(
            ui,
            &picker,
            "workbench.action.output.showOutputChannels",
            state.selected_channel(),
        );
        if changed {
            state.active_channel = DEFAULT_OUTPUT_CHANNELS[selected].to_owned();
        }
        if icon(
            ui,
            "clear-all",
            "workbench.output.action.clearOutput",
            "Clear Output",
        ) {
            state.clear_output();
        }
        // output.contribution.ts:350-366 describes the action available on click.
        let (lock, tooltip) = if state.scroll_locked {
            ("unlock", "Turn Auto Scrolling On")
        } else {
            ("lock", "Turn Auto Scrolling Off")
        };
        if icon(
            ui,
            lock,
            "workbench.output.action.toggleAutoScroll",
            tooltip,
        ) {
            state.scroll_locked = !state.scroll_locked;
        }
    } else {
        if icon(ui, "search", "debug.replFind", "Debug Console: Focus Find") {
            ui.focus(&filter.response);
        }
        if icon(
            ui,
            "clear-all",
            "workbench.debug.panel.action.clearReplAction",
            "Clear Console",
        ) {
            debug.console_output.clear();
        }
    }
    filter.response
}

pub(super) fn render_prompt(
    ui: &mut Ui<'_>,
    debug: &mut DebugState,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    fonts: WorkbenchFontKinds,
    filter: &Response,
) {
    let fg = to_cpui_color(theme.colors.editor_fg);
    // debug.contribution.ts:573-576, repl.ts:545-557,886,924 and fontInfo.ts:43.
    let font_size: f32 = if cfg!(target_os = "macos") {
        12.0
    } else {
        14.0
    };
    let line_height = (1.4 * font_size).round();
    let (_, body) = ui
        .container(Style::column().fill())
        .children_with_response(|_| {});
    if surfaces::console(ui, &body, &debug.console_output, None, filter) {
        debug.console_output.clear();
    }
    // debugColors.ts:252,260-262 places input.border at the top of the input.
    ui.container(
        Style::row()
            .w_fill()
            .h(crate::vsc_ui::STROKE_THICKNESS)
            .bg(to_cpui_color(theme.colors.input_border)),
    );
    // repl.css reserves 8 + 16 + 6px for the prompt. repl.ts decorates only the focused input.
    let (_, prompt) = ui
        .container(
            Style::row()
                .w_fill()
                .h(line_height - crate::vsc_ui::STROKE_THICKNESS)
                .pl(8)
                .gap(6)
                .items_center(),
        )
        .children_with_response(|ui| {
            render_codicon(
                ui,
                icons,
                fonts,
                "chevron-right",
                ">",
                16.0,
                to_cpui_color(theme.colors.icon_fg),
            );
            if debug.console_input_focused || debug.focus_console_pending {
                ui.text("Please start a debug session to evaluate expressions")
                    .mono()
                    .text_size(font_size)
                    .truncate()
                    .text_color(fg.alpha(fg.a * 0.4));
            }
        });
    if prompt.hovered() {
        ui.set_cursor(cpui::CursorIcon::Text);
    }
    if surfaces::console(ui, &prompt, &debug.console_output, None, filter) {
        debug.console_output.clear();
    }
    if std::mem::take(&mut debug.focus_console_pending) || prompt.clicked() {
        ui.focus(&prompt);
    }
    debug.console_input_focused = prompt.focused();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_hands_off_to_live_session_or_pending_input() {
        let mut debug = DebugState::new();
        assert!(idle_console(&debug));
        debug.status = DebugSessionStatus::Starting;
        assert!(!idle_console(&debug));
        debug.status = DebugSessionStatus::Exited;
        debug.console_input.push('x');
        assert!(!idle_console(&debug));
    }

    #[test]
    fn output_hands_off_to_channel_or_task_content() {
        let mut state = TasksUiState::new();
        assert!(idle_tasks(&state));
        state.active_channel = "Workbench".into();
        assert!(!idle_tasks(&state));
        state.active_channel.clear();
        state.running = true;
        assert!(!idle_tasks(&state));
    }
}
