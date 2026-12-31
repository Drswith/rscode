//! Workbench part traversal with actual key presses and command contexts.
use super::{CommandId, FocusZone, Platform, WorkbenchApp, action, focus_zone};
use cpui::Shortcut;
use cpui_test::{Harness, Setup};
use std::{fs, path::PathBuf};

type Window = Harness<WorkbenchApp>;
const PANEL: &str = "workbench.action.togglePanel";
const PROBLEMS: &str = "workbench.actions.view.problems";
pub(super) struct Folder(pub(super) PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
pub(super) fn window() -> (Folder, Window) {
    let path = std::env::temp_dir().join(format!(
        "rscode-nav-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&path).unwrap();
    let dir = Folder(path);
    let file = dir.0.join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![dir.0.clone(), file],
        Platform::MacOs,
        Some(dir.0.join("settings.json")),
        Some(dir.0.join("session.jsonc")),
        false,
    );
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts).motion(false), app);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while h.app.active_buffer_entry().is_none() || h.app.workspace_index.is_none() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.frame();
    }
    h.settle();
    editor(&mut h);
    (dir, h)
}

fn editor(h: &mut Window) {
    let r = h.app.last_layout.editor_rect;
    h.click_at((r.x + r.w / 2., r.y + r.h / 2.));
    h.settle();
    assert!(h.app.editor_focused);
}
fn part(h: &Window) -> &'static str {
    if let Some(g) = action::focused_group() {
        return match g.split('.').next().unwrap() {
            "editor" => "editor",
            "panel" | "terminal" => "panel",
            "explorer" => "sidebar",
            "title" => "title",
            _ => g,
        };
    }
    if h.app.editor_focused {
        return "editor";
    }
    if h.app.terminal_focused {
        return "panel";
    }
    match focus_zone::current_focus_zone() {
        FocusZone::Explorer => "sidebar",
        FocusZone::Panel => "panel",
        _ => "other",
    }
}
fn press(h: &mut Window, keys: &str) -> &'static str {
    h.shortcut(Shortcut::parse(keys).unwrap());
    h.settle();
    part(h)
}
fn run(h: &mut Window, command: &'static str) -> (&'static str, bool) {
    h.app.execute_command(CommandId(command));
    h.settle();
    (part(h), h.app.panel_visible)
}

#[test]
fn view_focus_routes_filter_to_outline_and_follows_relocated_panes() {
    use crate::{ViewContainerId as View, ViewSlot as Slot};
    let (_dir, mut h) = window();
    run(&mut h, "workbench.view.search");
    press(&mut h, "cmd-shift-p");
    h.type_text("focus on outline view");
    h.key(cpui::Key::Enter);
    h.settle();
    assert!(!h.app.quick_input_open);
    assert_eq!(h.app.activity_view, crate::ActivityView::Explorer);
    assert_eq!(focus_zone::current_focus_zone(), FocusZone::Outline);
    assert!(!h.app.editor_focused);
    press(&mut h, "cmd-alt-f");
    h.type_text("abc");
    h.settle();
    assert_eq!(h.app.outline_state.filter_query, "abc");
    press(&mut h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open && h.app.outline_state.filter_visible);
    assert_eq!(h.app.outline_state.filter_query, "abc");
    assert!(!h.app.explorer_panes.ux.filter.open && !h.app.find_widget.open);
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), "one\n");
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(!h.app.outline_state.filter_visible);
    assert!(h.app.outline_state.filter_query.is_empty());

    assert_eq!(press(&mut h, "shift-f6"), "activity");
    press(&mut h, "cmd-alt-f");
    assert!(!h.app.outline_state.filter_visible, "toolbar owns the keyboard");
    run(&mut h, "outline.focus");
    h.app.explorer_panes.set_expanded(crate::ExplorerPaneId::Outline, false);
    h.settle();
    assert_ne!(focus_zone::current_focus_zone(), FocusZone::Outline);
    assert!(h.app.when_context().contains(rscode_workspace::WhenContext::EDITOR_FOCUS));

    h.app.move_view_to_slot(View::Timeline, Slot::SecondarySideBar);
    h.app.auxiliary_bar_visible = false;
    run(&mut h, "timeline.focus");
    assert!(h.app.auxiliary_bar_visible);
    assert_eq!(h.app.view_containers.active_view(Slot::SecondarySideBar), Some(&View::Timeline));
    assert_eq!(focus_zone::current_focus_zone(), FocusZone::Timeline);
    h.app.dock_view_in(View::Outline, View::Problems);
    h.app.panel_visible = false;
    h.app.view_containers.collapsed.insert(View::Outline);
    run(&mut h, "outline.focus");
    assert!(h.app.panel_visible);
    assert!(!h.app.view_containers.collapsed.contains(&View::Outline));
    assert_eq!(h.app.view_containers.active_view(Slot::Panel), Some(&View::Problems));
    assert_eq!(focus_zone::current_focus_zone(), FocusZone::Outline);
    assert!(!h.app.editor_focused);
    press(&mut h, "cmd-alt-f");
    h.type_text("moved");
    h.settle();
    assert_eq!(h.app.outline_state.filter_query, "moved");
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), "one
");
}

#[test]
fn walk_hidden_and_visible_panel() {
    let (_f, mut h) = window();
    let hidden = [(); 4].map(|_| press(&mut h, "f6"));
    run(&mut h, PANEL);
    editor(&mut h);
    let visible =
        ["f6", "f6", "shift-f6", "shift-f6", "shift-f6", "shift-f6"].map(|k| press(&mut h, k));
    assert!(
        hidden == ["status", "activity", "sidebar", "editor"]
            && visible == ["panel", "status", "panel", "editor", "sidebar", "activity"],
        "[RK-3760] hidden={hidden:?}, visible={visible:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn tab_and_backtab_walk_workbench() {
    let (_f, mut h) = window();
    run(&mut h, PROBLEMS);
    run(&mut h, "editor.action.toggleTabFocusMode");
    let mut walk = |key: &str| {
        editor(&mut h);
        let mut path = Vec::new();
        for _ in 0..60 {
            let next = press(&mut h, key);
            if path.last() != Some(&next) {
                path.push(next);
            }
            if next == "editor" && h.app.editor_focused {
                break;
            }
        }
        path
    };
    let f = walk("tab");
    let b = walk("shift-tab");
    assert!(
        f == ["panel", "status", "title", "activity", "sidebar", "editor"]
            && b == [
                "editor", "sidebar", "activity", "title", "status", "panel", "editor"
            ],
        "[RK-3761] tab starts {:?}, backtab starts {:?}",
        &f[..f.len().min(8)],
        &b[..b.len().min(8)]
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn toggle_panel_moves_focus() {
    let (_f, mut h) = window();
    run(&mut h, PANEL);
    editor(&mut h);
    let path = [(); 3].map(|_| run(&mut h, PANEL));
    assert!(
        path == [("editor", false), ("panel", true), ("editor", false)],
        "[RK-3762] toggle (focus,visible)={path:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn toggle_problems_returns_focus() {
    let (_f, mut h) = window();
    let path = [PROBLEMS, "workbench.actions.view.toggleProblems"].map(|id| run(&mut h, id));
    assert!(
        path == [("panel", true), ("editor", false)],
        "[RK-3763] problems (focus,visible)={path:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn sidebar_keyboard_focus_works_when_hidden() {
    let (_f, mut h) = window();
    let shown = press(&mut h, "cmd-0");
    editor(&mut h);
    run(&mut h, "workbench.action.closeSidebar");
    let closed = !h.app.side_bar_visible;
    if !closed {
        run(&mut h, "workbench.action.toggleSidebarVisibility");
    }
    assert!(!h.app.side_bar_visible);
    let hidden = press(&mut h, "cmd-0");
    let reopened = h.app.side_bar_visible;
    assert!(
        shown == "sidebar" && closed && hidden == "sidebar" && reopened,
        "[RK-3764] shown focus={shown}, closed={closed}, hidden focus={hidden}, reopened={reopened}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn panel_focus_key_tracks_keyboard() {
    let (_f, mut h) = window();
    run(&mut h, PANEL);
    editor(&mut h);
    let path = ["", "f6", "f6"].map(|k| {
        if !k.is_empty() {
            press(&mut h, k);
        }
        (part(&h), h.app.menu_when_env().panel_focus)
    });
    assert!(
        path == [("editor", false), ("panel", true), ("status", false)],
        "[RK-3765] part and panelFocus={path:?}"
    );
}
