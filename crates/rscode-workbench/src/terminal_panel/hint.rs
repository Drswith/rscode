//! terminal.initialHint.contribution.ts and terminalInitialHint.css, using the available
//! Split Terminal action. Keep the decoration out of the PTY grid and copied text.
use cpui::{CursorIcon, Rect, Style, Ui};

use super::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
use crate::{WorkbenchApp, to_cpui_color};

impl WorkbenchApp {
    pub(super) fn show_initial_hint(&mut self, ui: &mut Ui<'_>, idx: usize, rect: Rect, cell: f32) {
        let session = &self.terminals[idx];
        let cursor = session.cursor_state();
        if session.is_alt_screen() || cursor.row != 0 || session.scrollback_len() != 0 {
            self.terminal_split.initial_hint = None;
            return;
        }
        if idx != self.active_terminal_idx
            || !cursor.visible
            || cursor.col == 0
            || session
                .visible_row(0)
                .iter()
                .skip(usize::from(cursor.col))
                .any(|c| c.ch != ' ')
        {
            return;
        }
        let start = TERMINAL_PAD_X + (f32::from(cursor.col) + 1.0) * cell;
        let width = rect.w - start - TERMINAL_PAD_X;
        if width <= 240.0 {
            return;
        }
        let left = if self.terminals.len() > 1
            && self.terminal_settings.tabs_location == crate::settings::runtime::TerminalTabsLocation::Left
        {
            start + self.terminal_tabs_width
        } else {
            start
        };
        let size = self.terminal_settings.font_size;
        let line = self.terminal_settings.line_height;
        // terminalColorRegistry.ts: terminal.initialHintForeground defaults.
        let (tone, a) = if self.is_dark_theme {
            (1.0, 86.0 / 255.0)
        } else {
            (0.0, 7.0 / 15.0)
        };
        let fg = cpui::Color {
            r: tone,
            g: tone,
            b: tone,
            a,
        };
        let link = to_cpui_color(self.colors.text_link_fg);
        let compact = width <= 500.0;
        let lead = "Use Split Terminal to open a second shell.";
        let prose = " Start typing to dismiss or ";
        let dismiss = "don't show";
        let detail = " this again.";
        let chars = lead.len() + prose.len() + dismiss.len() + detail.len();
        ui.container(
            Style::row()
                .absolute()
                .left(left)
                .top(TERMINAL_PAD_Y)
                .w(width)
                .h(line)
                .items_center()
                .overflow_hidden(),
        )
        .children(|ui| {
            if compact {
                ui.text("Split Terminal · ").mono().text_size(size).text_color(fg);
            } else {
                let intro = if cell * chars as f32 <= width {
                    lead
                } else {
                    "Split Terminal."
                };
                ui.text(intro).mono().text_size(size).text_color(fg);
                ui.text(prose).mono().text_size(size).text_color(fg);
            }
            let (_, resp) = ui
                .container(Style::row().items_center())
                .children_with_response(|ui| {
                    ui.text(if compact { "Don't show" } else { dismiss })
                        .mono()
                        .italic()
                        .text_size(size)
                        .text_color(link);
                });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                self.terminal_split.hints_disabled = true;
                self.terminal_split.initial_hint = None;
            }
            if !compact {
                ui.text(detail).mono().italic().text_size(size).text_color(fg);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::split_group::TerminalSplitState;

    #[test]
    fn prompt_hint_follows_the_new_session_until_input_split_or_close() {
        let mut state = TerminalSplitState::new();
        state.record_new_standalone(1);
        state.record_new_standalone(2);
        state.dismiss_hint(1);
        assert_eq!(state.initial_hint, Some(2));
        state.record_split(2, 3);
        assert_eq!(state.initial_hint, None);
        state.record_new_standalone(4);
        state.remove_session(4);
        assert_eq!(state.initial_hint, None);
        state.hints_disabled = true;
        state.record_new_standalone(5);
        assert_eq!(state.initial_hint, None);
    }
}
