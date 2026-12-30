//! navigationActions.ts cycles visible workbench parts, independently of Tab order.
use crate::focus_zone::{self, FocusZone};
use crate::vsc_ui::action;
use crate::view_containers::{FOCUS_OUTLINE, FOCUS_TIMELINE, ViewContainerId as View, ViewSlot};
use crate::{ActivityView, CommandId, Ui, WorkbenchApp};
use rscode_workspace::{CommandDescriptor, CommandRegistry, Platform};

const NEXT: CommandId = CommandId("workbench.action.focusNextPart");
const PREV: CommandId = CommandId("workbench.action.focusPreviousPart");
const ACTIVITY: CommandId = CommandId("workbench.action.focusActivityBar");
const TITLE: CommandId = CommandId("workbench.action.focusTitleBar");
const STATUS: CommandId = CommandId("workbench.action.focusStatusBar");
const OPEN_EDITORS: CommandId = CommandId("workbench.files.action.focusOpenEditorsView");

pub(super) fn register(commands: &mut CommandRegistry, platform: Platform) {
    // viewsService.ts:559 uses the view descriptor's focusCommand in the palette.
    for (id, title) in [
        (OPEN_EDITORS, "Focus on Open Editors View"),
        (FOCUS_OUTLINE, "Focus on Outline View"),
        (FOCUS_TIMELINE, "Focus on Timeline View"),
    ] {
        commands.register(CommandDescriptor { id, category: "Explorer", title });
    }
    if platform == Platform::MacOs {
        for (id, title) in [
            (NEXT, "Focus Next Part"),
            (PREV, "Focus Previous Part"),
            (ACTIVITY, "Focus Activity Bar"),
            (STATUS, "Focus Status Bar"),
            (TITLE, "Focus Title Bar"),
        ] {
            commands.register(CommandDescriptor {
                id,
                category: "View",
                title,
            });
        }
    }
}

impl WorkbenchApp {
    pub(super) fn request_part_focus(&mut self, id: CommandId) -> bool {
        if !matches!(id, NEXT | PREV | ACTIVITY | TITLE | STATUS | OPEN_EDITORS | FOCUS_OUTLINE | FOCUS_TIMELINE) {
            return false;
        }
        self.pending_part_focus = Some(id);
        true
    }

    pub(super) fn apply_part_focus(&mut self, ui: &mut Ui<'_>) {
        let Some(id) = self.pending_part_focus.take() else {
            return;
        };
        let target = match id {
            OPEN_EDITORS => Some((View::Explorer, FocusZone::Explorer)),
            FOCUS_OUTLINE => Some((View::Outline, FocusZone::Outline)),
            FOCUS_TIMELINE => Some((View::Timeline, FocusZone::Timeline)),
            _ => None,
        };
        if let Some((view, zone)) = target {
            self.reveal_view_slot(&view);
            self.sync_legacy_view_fields_from_registry();
            if id == OPEN_EDITORS {
                use crate::explorer::ExplorerPaneId::OpenEditors;
                self.explorer_panes.set_visible(OpenEditors, true);
                self.explorer_panes.set_expanded(OpenEditors, true);
            }
            // The empty Outline message has no tree to accept keyboard focus.
            if id == FOCUS_OUTLINE && self.editor_groups.active_group()
                .and_then(crate::EditorGroup::active_tab_ref).is_none()
            {
                return;
            }
            action::blur();
            ui.clear_focus();
            self.focus_editor_pending = false;
            self.terminal_focused = false;
            self.editor_focused = false;
            self.focus_diff_pending = false;
            self.diff_focused = false;
            self.focus_terminal_pending = false;
            focus_zone::claim_zone(zone);
            return;
        }
        let sidebar = match self.activity_view {
            ActivityView::Search => "search.title",
            ActivityView::Extensions => "extensions.title",
            ActivityView::Debug => "debug.title",
            ActivityView::SourceControl => "scm.title",
            ActivityView::Explorer => "explorer.title",
        };
        let parts = [
            "editor",
            "panel.tabs",
            "auxiliary.title",
            "status",
            "activity",
            sidebar,
        ];
        let index = match action::focused_group() {
            Some("status") => 3,
            Some("activity") => 4,
            Some("auxiliary.title") => 2,
            Some(name) if name.starts_with("panel.") || name.starts_with("terminal.") => 1,
            Some(name) if name.starts_with("editor.") || name.starts_with("title.") => 0,
            Some(_) => 5,
            None if self.terminal_focused => 1,
            None if self.editor_focused => 0,
            None if let Some(view) = focus_zone::current_focus_zone().pane_view() => {
                match self.view_containers.slot_of(&view) {
                    ViewSlot::Panel => 1,
                    ViewSlot::SecondarySideBar => 2,
                    ViewSlot::PrimarySideBar => 5,
                }
            }
            None => match focus_zone::current_focus_zone() {
                FocusZone::Panel => 1,
                FocusZone::Explorer | FocusZone::Search | FocusZone::Scm => 5,
                _ => 0,
            },
        };
        for step in 1..=parts.len() {
            let group = match id {
                TITLE => "title.navigation",
                STATUS => "status",
                ACTIVITY => "activity",
                NEXT => parts[(index + step) % parts.len()],
                _ => parts[(index + parts.len() - step) % parts.len()],
            };
            if group == "editor" {
                action::blur();
                self.terminal_focused = false;
                self.focus_editor_pending = true;
                focus_zone::claim_zone(FocusZone::Editor);
                break;
            }
            if action::focus_group(group) || (id == TITLE && action::focus_group("title.layout")) {
                ui.clear_focus();
                self.focus_editor_pending = false;
                self.terminal_focused = false;
                self.editor_focused = false;
                break;
            }
            if id != NEXT && id != PREV {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Key, Shortcut};
    use cpui_test::{Harness, Setup};

    #[test]
    fn mac_f6_skips_hidden_parts_and_returns_through_the_sidebar() {
        let mut fonts = cpui_test::fonts();
        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
        h.settle();
        for (key, expected) in [
            ("f6", "status"),
            ("f6", "activity"),
            ("f6", "explorer.title"),
            ("shift-f6", "activity"),
        ] {
            h.shortcut(Shortcut::parse(key).unwrap());
            h.settle();
            assert_eq!(action::focused_group(), Some(expected), "{key}");
        }
        h.key(Key::Home);
        h.key(Key::Down);
        h.key(Key::Enter);
        h.settle();
        assert_eq!(h.app.activity_view, ActivityView::Search);
    }
}

#[cfg(test)]
mod rokartur;
