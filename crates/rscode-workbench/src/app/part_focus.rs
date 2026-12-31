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
            if id == OPEN_EDITORS {
                focus_zone::claim_open_editors();
            } else {
                focus_zone::claim_zone(zone);
            }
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

    fn file_row(h: &Harness<WorkbenchApp>, name: &str) -> (f32, f32) {
        let side = h.app.last_layout.side_bar_rect.unwrap();
        h.all(cpui_test::Role::Label)
            .into_iter()
            .find(|r| r.name() == Some(name) && side.contains(r.center().0, r.center().1))
            .expect("file tree row")
            .center()
    }

    #[test]
    fn explorer_rename_keeps_the_extension_and_leaves_the_buffer_untouched() {
        let (dir, mut h) = super::rokartur::window();
        h.click_at(file_row(&h, "a.txt"));
        h.settle();
        h.key(Key::Enter);
        h.settle();
        h.type_text("改名");
        assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), "one\n");
        assert_eq!(h.focused().unwrap().node.value(), Some("改名.txt"));
        h.key(Key::Escape);
        h.settle();
        assert!(dir.0.join("a.txt").is_file());
        assert!(h.app.explorer_inline.is_none());

        h.key(Key::Enter);
        h.settle();
        h.type_text("新名");
        h.key(Key::Enter);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while h.app.multi_root.explorer_job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
            h.frame();
        }
        h.settle();
        assert_eq!(std::fs::read_to_string(dir.0.join("新名.txt")).unwrap(), "one\n");
        assert!(!dir.0.join("a.txt").exists());
        let tab = h.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap();
        assert_eq!(tab.title, "新名.txt");
        assert_eq!(tab.breadcrumbs, ["新名.txt"]);

        let row = file_row(&h, "新名.txt");
        h.click_at(row);
        h.click_at(row);
        h.settle();
        assert!(h.app.editor_focused);
        h.key(Key::Enter);
        assert!(h.app.explorer_inline.is_none());
        assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    }

    #[test]
    fn open_editors_does_not_rename_the_last_focused_file_tree_row() {
        let (_dir, mut h) = super::rokartur::window();
        h.click_at(file_row(&h, "a.txt"));
        h.settle();
        assert_eq!(focus_zone::current_focus_zone(), FocusZone::Explorer);
        h.app.execute_command(OPEN_EDITORS);
        h.settle();
        assert_eq!(focus_zone::current_focus_zone(), FocusZone::Explorer);
        assert!(!focus_zone::file_tree_focused());
        h.key(Key::Enter);
        h.settle();
        assert!(h.app.explorer_inline.is_none());
        assert!(!h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    }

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
