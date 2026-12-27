//! Keyboard navigation and acceptance of the same items the picker displays.
use cpui::{Key, KeyCode, Ui};

use super::{QuickInputAction, QuickInputItem, QuickInputMode};
use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(crate) fn poll_quick_input_keys(&mut self, ui: &mut Ui<'_>, items: &[QuickInputItem]) {
        if !self.quick_input_open {
            return;
        }
        if ui.take_key(Key::Escape) {
            self.close_quick_input(true);
            return;
        }
        if ui.take_key(Key::Down) && !items.is_empty() {
            self.quick_input_selected = (self.quick_input_selected + 1) % items.len();
            self.handle_quick_input_selection_preview(items);
        }
        if ui.take_key(Key::Up) && !items.is_empty() {
            self.quick_input_selected = if self.quick_input_selected == 0 {
                items.len() - 1
            } else {
                self.quick_input_selected - 1
            };
            self.handle_quick_input_selection_preview(items);
        }
        let mod_enter = ui.input().command
            || ui
                .input()
                .shortcuts
                .iter()
                .any(|s| s.key == KeyCode::Named(Key::Enter) && (s.mods.cmd || s.mods.ctrl));
        if matches!(
            self.quick_input_mode,
            QuickInputMode::CustomizeLayout | QuickInputMode::SettingsImport
        ) && ui.take_key(Key::Space)
            && let Some(item) = items.get(self.quick_input_selected).cloned()
        {
            self.apply_quick_input_action(item.action);
            return;
        }
        if ui.take_key(Key::Enter)
            && let Some(item) = items.get(self.quick_input_selected).cloned()
        {
            let action = if mod_enter && item.supports_open_to_side {
                item.action.into_open_to_side()
            } else {
                item.action
            };
            self.apply_quick_input_action(action);
        }
    }

    fn handle_quick_input_selection_preview(&mut self, items: &[QuickInputItem]) {
        let Some(item) = items.get(self.quick_input_selected) else {
            return;
        };
        if self.quick_input_mode == QuickInputMode::ThemePicker
            && let QuickInputAction::SelectTheme(ref id) = item.action
        {
            let target = id.clone();
            self.preview_theme(&target);
        } else if self.quick_input_mode == QuickInputMode::CategorizedSymbols
            && let QuickInputAction::GotoLine { line, .. } = item.action
        {
            self.peek_scroll_to_line(line);
        }
    }
}
