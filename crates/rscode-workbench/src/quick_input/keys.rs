//! Keyboard navigation and acceptance of the same items the picker displays.
use cpui::{Key, KeyCode, Ui};

use super::{QuickInputAction, QuickInputItem, QuickInputMode};
use crate::WorkbenchApp;
use crate::focus_zone::{list_index, take_list_key};
use crate::vsc_ui::select;

#[derive(Clone, Copy, Default)]
pub(super) struct PickerKey {
    pub key: Option<Key>,
    side: bool,
}

impl WorkbenchApp {
    pub(super) fn picker_in_front(&self, ui: &mut Ui<'_>) -> bool {
        !ui.local("picker-edit-menu", || false)
            && !select::dropdown_open()
            && !self.settings_editor.modal_open
            && !self.keybindings_editor.modal_open
            && self.keybindings_editor.recording.is_none()
            && crate::vsc_ui::floating_menu::active_menu_rect().is_none()
            && !self.notifications.center_open
            && self.pending_close_group.is_none()
            && !self.multi_root.pending_untitled_close_prompt
            && self.ext_ui.active_quick_pick.is_none()
    }

    fn close_on_focus_lost(&self) -> bool {
        self.resolved_settings()
            .effective_value("workbench.quickOpen.closeOnFocusLost", None)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    // Resolve outside clicks after their target has had a chance to open a higher overlay.
    pub(super) fn dismiss_outside_picker(&mut self, ui: &mut Ui<'_>) {
        if self.quick_input_open
            && (ui.input().released || ui.input().secondary)
            && self.picker_in_front(ui)
            && ui
                .pointer()
                .zip(self.last_quick_input_rect)
                .is_some_and(|((x, y), r)| !r.contains(x, y))
            && self.close_on_focus_lost()
        {
            self.close_quick_input(true);
            self.focus_editor_pending = false;
            ui.request_repaint();
        }
    }

    pub(crate) fn begin_picker_frame(&mut self, ui: &mut Ui<'_>) {
        select::begin_frame(ui);
        crate::focus_zone::begin_picker_focus();
        if !self.quick_input_open {
            return;
        }
        if self.prev_window_focused && !ui.window_focused() && self.close_on_focus_lost() {
            self.close_quick_input(true);
            crate::focus_zone::return_picker_focus(self, ui);
            ui.request_repaint();
            return;
        }
        let mut event = PickerKey::default();
        if self.picker_in_front(ui) && ui.window_focused() {
            event.side =
                ui.input().command
                    || ui.input().shortcuts.iter().any(|s| {
                        s.key == KeyCode::Named(Key::Enter) && (s.mods.cmd || s.mods.ctrl)
                    });
            event.key = take_list_key(ui, self.quick_input_mode == QuickInputMode::CustomizeLayout);
            if event.key == Some(Key::Escape) {
                self.close_quick_input(true);
                crate::focus_zone::return_picker_focus(self, ui);
                ui.request_repaint();
                return;
            }
            if matches!(
                self.quick_input_mode,
                QuickInputMode::CustomizeLayout | QuickInputMode::SettingsImport
            ) && ui.take_key(Key::Space)
            {
                event.key = Some(Key::Space);
            }
        }
        ui.local_mut("quick-input-key", PickerKey::default, |key| *key = event);
    }

    pub(super) fn poll_quick_input_keys(
        &mut self,
        event: PickerKey,
        items: &[QuickInputItem],
        page: usize,
    ) {
        let Some(key) = event.key else { return };
        let next = list_index(key, self.quick_input_selected, items.len(), page, true);
        if next != self.quick_input_selected {
            self.quick_input_selected = next;
            self.handle_quick_input_selection_preview(items);
        }
        if matches!(key, Key::Enter | Key::Space)
            && let Some(item) = items.get(self.quick_input_selected).cloned()
        {
            let action = if event.side && item.supports_open_to_side {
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
