//! Text editors in the modal part share the main editor’s buffers and input path.
use cpui::{Sizing, Ui};
use crate::{EditorTab, TabKind, WorkbenchApp, group_view::{breadcrumb_picker, render_breadcrumbs}};

impl WorkbenchApp {
    pub(crate) fn prepare_preferences_list(&mut self, kind: TabKind) -> bool {
        self.cancel_preferences_json_request();
        if self.editor_groups.modal.is_some() {
            // A direct JSON command has no origin until its matching list is requested.
            let origin = self.settings_editor.json_origin.replace(kind);
            self.close_modal_json();
            if self.editor_groups.modal.is_some() {
                self.settings_editor.json_origin = origin;
                return false;
            }
            return origin != Some(kind);
        }
        if (self.settings_editor.modal_open && kind != TabKind::SettingsEditor)
            || (self.keybindings_editor.modal_open && kind != TabKind::KeybindingsEditor)
        {
            self.release_list_json();
        }
        true
    }

    pub(crate) fn retain_preferences_json(&mut self, tab: &EditorTab) -> bool {
        let path = match self.settings_editor.json_origin {
            Some(TabKind::SettingsEditor) => &self.settings_path,
            Some(TabKind::KeybindingsEditor) => &self.keybindings_path,
            _ => return false,
        };
        if path.as_ref() != Some(&tab.rel_path) || tab.is_dirty
            || self.tab_buffer_entry(tab).is_none_or(|entry| entry.buffer.is_dirty())
        {
            return false;
        }
        self.settings_editor.list_json = Some(tab.rel_path.clone());
        true
    }

    pub(crate) fn release_list_json(&mut self) {
        if let Some(path) = self.settings_editor.list_json.take() {
            self.close_buffer_if_unreferenced(&path);
        }
    }

    pub(crate) fn show_modal_text(&mut self, tab: EditorTab) -> bool {
        let id = tab.id;
        if !self.editor_groups.open_modal(tab) {
            return false;
        }
        breadcrumb_picker::dismiss();
        self.release_list_json();
        self.tab_views.entry(id).or_default();
        let (origin, maximized) = if self.settings_editor.modal_open {
            (Some(TabKind::SettingsEditor), self.settings_editor.modal_maximized)
        } else if self.keybindings_editor.modal_open {
            (Some(TabKind::KeybindingsEditor), self.keybindings_editor.modal_maximized)
        } else {
            (None, false)
        };
        self.settings_editor.json_origin = origin;
        self.settings_editor.json_maximized = maximized;
        self.settings_editor.modal_open = false;
        self.keybindings_editor.modal_open = false;
        self.terminal_focused = false;
        self.focus_editor_pending = true;
        self.sync_active_metadata();
        true
    }

    pub(crate) fn finish_modal_json(&mut self, docked: bool) {
        breadcrumb_picker::dismiss();
        self.cancel_preferences_json_request();
        let origin = self.settings_editor.json_origin.take();
        let maximized = std::mem::take(&mut self.settings_editor.json_maximized);
        self.focus_editor_pending = docked || origin.is_none();
        if !docked {
            match origin {
                Some(TabKind::SettingsEditor) => {
                    self.settings_editor.modal_open = true;
                    self.settings_editor.modal_maximized = maximized;
                    self.settings_editor.focus_search_pending = true;
                }
                Some(TabKind::KeybindingsEditor) => {
                    self.keybindings_editor.modal_open = true;
                    self.keybindings_editor.modal_maximized = maximized;
                    self.keybindings_editor.focus_search_pending = true;
                }
                _ => {}
            }
        }
    }

    pub(super) fn render_modal_json(&mut self, ui: &mut Ui<'_>) {
        let covered = self.pending_close_group.is_some() || self.quick_input_open
            || crate::vsc_ui::floating_menu::active_menu_rect().is_some();
        let (groups, ctx) = self.group_render_context(ui, 0., covered);
        let Some(group) = &groups.modal else { return };
        let Some(tab) = group.active_tab_ref() else { return };
        let (gid, tid, index) = (group.id, tab.id, group.active_tab);
        render_breadcrumbs(ui, group, &ctx);
        let resp = ui.custom_area(gid as u32, Sizing::FILL, Sizing::FILL)
            .opaque().ime().track_pointer().response();
        let picked = breadcrumb_picker::render_if_open(ui, gid, tid, &ctx);
        let covered = covered || breadcrumb_picker::is_breadcrumb_picker_open();
        if self.focus_editor_pending && !covered {
            ui.focus(&resp);
            self.focus_editor_pending = false;
        }
        let action = self.handle_canvas(ui, gid, tid, resp, covered);
        self.apply_editor_context_action(ui, gid, action);
        if let Some(action) = picked {
            self.apply_tab_context_action(ui, gid, index, action);
            self.focus_editor_pending = true;
            ui.request_repaint();
        }
    }
}
