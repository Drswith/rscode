//! terminalActions.ts and terminalInstance.ts: an accepted pick changes just the
//! requested property. Shell restarts and array reordering never identify a row.

use super::TerminalSplitState;
use crate::WorkbenchApp;
use crate::quick_input::{QuickInputAction, QuickInputItem, QuickInputMode};

// terminalIcon.ts getStandardColors(theme, false) omits the bright variants.
const ANSI: [&str; 8] = [
    "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White",
];

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Appearance {
    color: Option<usize>,
    icon: Option<&'static str>,
}

impl TerminalSplitState {
    pub(crate) fn terminal_color(&self, id: u64) -> Option<usize> {
        self.appearance.get(&id)?.color
    }

    pub(crate) fn terminal_icon(&self, id: u64) -> Option<&'static str> {
        self.appearance.get(&id)?.icon
    }
}

impl WorkbenchApp {
    pub(crate) fn pick_terminal_icon(&mut self) {
        if let Some(id) = self.active_terminal().map(|s| s.id) {
            self.terminal_split.icon_grid_focused = false;
            self.open_quick_input(QuickInputMode::TerminalIcon(id), String::new());
        }
    }

    pub(crate) fn pick_terminal_color(&mut self) {
        if let Some(id) = self.active_terminal().map(|s| s.id) {
            self.open_quick_input(QuickInputMode::TerminalColor(id), String::new());
        }
    }

    pub(crate) fn terminal_color_items(&self, id: u64) -> Vec<QuickInputItem> {
        let query = self.quick_input_query.trim().to_ascii_lowercase();
        let mut rows = Vec::new();
        for (i, name) in ANSI.into_iter().enumerate() {
            let detail = format!("terminal.ansi{name}");
            if detail.to_ascii_lowercase().contains(&query) {
                rows.push(
                    QuickInputItem::new(
                        name,
                        detail,
                        "",
                        QuickInputAction::TerminalColor(id, Some(i)),
                    )
                    .with_icon("circle-filled"),
                );
            }
        }
        if "reset to default".contains(&query) {
            rows.push(
                QuickInputItem::new(
                    "Reset to default",
                    "",
                    "",
                    QuickInputAction::TerminalColor(id, None),
                )
                .with_inline_group(""),
            );
        }
        rows
    }

    pub(crate) fn apply_terminal_appearance(&mut self, action: QuickInputAction) {
        let id = match action {
            QuickInputAction::TerminalColor(id, _) | QuickInputAction::TerminalIcon(id, _) => id,
            _ => return,
        };
        self.close_quick_input(false);
        if !self.terminals.iter().any(|s| s.id == id) {
            return;
        }
        let overrides = &mut self.terminal_split.appearance;
        let value = overrides.entry(id).or_default();
        match action {
            QuickInputAction::TerminalColor(_, color) => {
                value.color = color.filter(|i| *i < ANSI.len())
            }
            QuickInputAction::TerminalIcon(_, icon) => value.icon = icon,
            _ => unreachable!(),
        }
        if value.icon.is_none() && value.color.is_none() {
            overrides.remove(&id);
        }
        if self.active_terminal().is_some_and(|s| s.id == id) {
            self.focus_editor_pending = false;
            self.focus_terminal_pending = true;
            self.terminal_focused = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::Key;
    use cpui_test::{Harness, Role, Setup};
    use rscode_workspace::CommandId;

    const ICON: CommandId = CommandId("workbench.action.terminal.changeIcon");
    const COLOR: CommandId = CommandId("workbench.action.terminal.changeColor");

    #[test]
    fn icon_picker_glass_composites_over_the_editor_terminal() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.apply_settings_jsonc(
            Some(
                r##"{
            "workbench.experimental.modernUI": true,
            "workbench.colorCustomizations": {
                "quickInput.background": "#202020", "terminal.background": "#848484"
            }
        }"##,
            ),
            None,
        )
        .unwrap();
        let mut h = Harness::with(Setup::new().size(1024, 768).motion(false), app);
        h.app
            .execute_command(CommandId("workbench.action.createTerminalEditor"));
        h.settle();
        h.app.execute_command(ICON);
        h.settle();
        h.type_text("rocket");
        h.settle();
        let rect = h.app.quick_input_rect().unwrap();
        let (x, y) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.75);
        let snapshot = h.snapshot();
        let pixel = snapshot.pixels[y as usize * snapshot.width as usize + x as usize];
        // An empty grid cell below the search result shows 80% tint over 20% terminal.
        assert_eq!(pixel & 0xffffff, 0x343434);
    }

    #[test]
    fn picker_changes_the_selected_shell_and_preserves_it_through_moves_and_escape() {
        let mut app = WorkbenchApp::new(Vec::new());
        let mut fonts = cpui_test::fonts();
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts).motion(false), app);
        h.app
            .execute_command(CommandId("workbench.action.createTerminalEditor"));
        h.settle();
        let id = h.app.active_terminal().unwrap().id;
        h.app.execute_command(COLOR);
        h.settle();
        assert_eq!(h.app.quick_input_items().len(), ANSI.len() + 1);
        h.type_text("Red");
        h.settle();
        let row = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("terminal.ansiRed"))
            .unwrap();
        h.click_at(row.center());
        h.settle();
        assert_eq!(h.app.terminal_split.terminal_color(id), Some(1));
        h.app.execute_command(ICON);
        h.settle();
        assert!(
            h.all(Role::Label)
                .iter()
                .any(|e| e.name() == Some("Change icon"))
        );
        h.type_text("rocket");
        h.settle();
        assert_eq!(h.app.quick_input_items().len(), 1);
        h.key(Key::Enter);
        h.settle();
        assert_eq!(h.app.terminal_split.terminal_icon(id), Some("rocket"));
        assert!(h.app.terminal_focused && !h.app.quick_input_open);
        h.app
            .execute_command(CommandId("workbench.action.terminal.moveToTerminalPanel"));
        h.settle();
        assert_eq!(h.app.active_terminal().unwrap().id, id);
        h.app.execute_command(ICON);
        h.settle();
        h.key(Key::Down);
        h.key(Key::Right);
        h.settle();
        assert_eq!(h.app.quick_input_selected, 1);
        h.key(Key::Escape);
        h.settle();
        assert_eq!(h.app.terminal_split.terminal_icon(id), Some("rocket"));
        h.app.execute_command(COLOR);
        h.settle();
        h.type_text("reset");
        h.settle();
        h.key(Key::Enter);
        h.settle();
        assert_eq!(h.app.terminal_split.terminal_color(id), None);
        assert_eq!(h.app.terminal_split.terminal_icon(id), Some("rocket"));
        h.app.execute_command(ICON);
        h.settle();
        // m33/terminal-appearance clicks the seventh grid row, then types into the shell.
        h.click_at((504., 319.));
        h.settle();
        assert!(!h.app.quick_input_open && h.app.terminal_focused);
        assert!(
            h.app
                .terminal_split
                .terminal_icon(id)
                .is_some_and(|name| name != "rocket")
        );
        h.app.kill_active_terminal();
        assert_eq!(h.app.terminal_split.terminal_icon(id), None);
    }

    #[test]
    fn picker_uses_opening_id_even_when_focus_or_session_indices_change() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.new_terminal();
        let id = app.active_terminal().unwrap().id;
        app.pick_terminal_icon();
        app.quick_input_query = "rocket".into();
        app.new_terminal();
        let other = app.active_terminal().unwrap().id;
        app.kill_terminal_at(0);
        let pick = app.quick_input_items().remove(0).action;
        app.apply_quick_input_action(pick);
        assert_eq!(app.terminal_split.terminal_icon(id), Some("rocket"));
        assert_eq!(app.terminal_split.terminal_icon(other), None);
        assert_eq!(app.active_terminal().unwrap().id, other);
        app.pick_terminal_color();
        let stale = app.quick_input_items().remove(1).action;
        app.kill_active_terminal();
        app.apply_quick_input_action(stale);
        assert_eq!(app.terminal_split.terminal_color(other), None);
        assert_eq!(app.terminal_split.terminal_color(id), None);
    }
}
