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
        // terminal.initialHint.contribution.ts: cursorX + 1, then 4px inner padding.
        let size = self.terminal_settings.font_size;
        let line_height = self.terminal_settings.line_height;
        let grid = super::paint::grid_rect(rect, self, line_height);
        let start = 4.0 + TERMINAL_PAD_X + (f32::from(cursor.col) + 1.0) * cell;
        let width = grid.w - start - TERMINAL_PAD_X;
        if width <= 240.0 {
            return;
        }
        let left = grid.x - rect.x + if self.terminal_tabs_visible()
            && self.terminal_settings.tabs_location == crate::settings::runtime::TerminalTabsLocation::Left
        {
            let edge = if self.shell_metrics.is_modern() { crate::vsc_ui::STROKE_THICKNESS } else { 0.0 };
            start + self.terminal_tabs_width + crate::vsc_ui::STROKE_THICKNESS + edge
        } else {
            start
        };
        let line = size.max(crate::vsc_ui::KEYBINDING_LABEL_HEIGHT);
        let fg = to_cpui_color(self.colors.terminal_initial_hint_fg);
        let link = to_cpui_color(self.colors.text_link_fg);
        let compact = width <= 500.0;
        let chord = crate::tooltip::resolve_command_chord(
            &self.keymap,
            rscode_workspace::CommandId::TERMINAL_SPLIT,
            self.when_context(),
        );
        let lead = "Use Split Terminal";
        let purpose = " to open a second shell.";
        let prose = " Start typing to dismiss or ";
        let dismiss = "don't show";
        let detail = " this again.";
        let font = cpui::Font::mono(size);
        let text_width: f32 = [lead, purpose, prose, dismiss, detail]
            .iter().map(|s| ui.font_system().measure(font, s).ceil()).sum();
        ui.container(
            Style::row()
                .absolute()
                .left(left)
                .top(grid.y - rect.y + TERMINAL_PAD_Y + (line_height - line) / 2.0)
                .w(width)
                .h(line)
                .items_center()
                .overflow_hidden(),
        )
        .children(|ui| {
            if compact {
                ui.text("Split Terminal · ").mono().text_size(size).text_color(fg);
            } else {
                // Measure the actual caps, including user-defined two-step chords.
                let key = ("terminal-hint-chord", chord);
                let keys = ui.local_mut(key, || 0.0_f32, |w| *w);
                let expanded = text_width + keys <= width;
                ui.text(if expanded { lead } else { "Split this terminal" }).mono().text_size(size).text_color(fg);
                if let Some(chord) = chord {
                    let (_, binding) = ui.row().pl(cell).children_with_response(|ui| {
                        crate::vsc_ui::VscKeybindingLabel::show_formatted(
                            ui, crate::tooltip::DisplayChord::new(chord, self.keymap.platform()),
                        );
                    });
                    if binding.rect().w != keys {
                        ui.local_mut(key, || 0.0_f32, |w| *w = binding.rect().w);
                        ui.request_repaint();
                    }
                    if binding.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if binding.clicked() {
                        self.split_terminal(Some(idx));
                    }
                }
                ui.text(if expanded { purpose } else { "." }).mono().text_size(size).text_color(fg);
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
