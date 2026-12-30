//! Real workbench menu targets, including the outer action margins and check gutter.
use cpui::CursorIcon;
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    WorkbenchApp,
    vsc_ui::floating_menu::{
        SUBMENU_HOVER_DELAY, active_menu_focus_index, active_menu_paint, active_menu_rect,
        active_submenu_rect,
    },
};
use rscode_workspace::Platform;
use std::time::Duration;

fn desktop() -> Harness<WorkbenchApp> {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

#[test]
fn margins_and_check_gutter_belong_to_the_action() {
    let mut h = desktop();
    let title = h.app.last_layout.title_bar_rect.unwrap();
    h.secondary_click_at((title.x + 120., title.y + title.h / 2.));
    h.settle();
    let menu = active_menu_rect().unwrap();
    let (_, y) = h.find(Role::Label, "Command Center").unwrap().center();
    for x in [menu.x + 2., menu.right() - 2., menu.x + 16.] {
        h.move_to((x, y));
        assert_eq!(h.frame().cursor, CursorIcon::Pointer);
    }
    let was_open = h.app.window_command_center;
    h.click_at((menu.x + 16., y));
    h.settle();
    assert!(active_menu_rect().is_none());
    assert_ne!(was_open, h.app.window_command_center);
}

fn themes_menu() -> Harness<WorkbenchApp> {
    let mut h = desktop();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w / 2., bar.bottom() - 22.));
    h.settle();
    h.move_to(h.find(Role::Label, "Themes").unwrap().center());
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    h
}

#[test]
fn a_separator_is_not_a_disabled_action_row() {
    let mut h = themes_menu();
    assert!(active_submenu_rect().is_some());
    let (_, upper) = h.find(Role::Label, "Layout Density").unwrap().center();
    let (_, lower) = h.find(Role::Label, "Backup and Sync Settings...").unwrap().center();
    h.move_to((active_menu_rect().unwrap().x + 20., (upper + lower) / 2.));
    h.frame();
    assert!(active_submenu_rect().is_none());
    assert!(active_menu_rect().is_some());
}

#[test]
fn sibling_hover_keeps_the_child_for_750ms_from_first_focus_loss() {
    let mut h = themes_menu();
    let child = active_submenu_rect().unwrap();
    for row in ["Settings", "Extensions"] {
        h.move_to(h.find(Role::Label, row).unwrap().center());
        let frame = h.advance(Duration::from_millis(310));
        assert_eq!(frame.cursor, CursorIcon::Pointer);
        let paint = active_menu_paint().unwrap();
        assert_ne!(paint.parent, active_menu_focus_index());
        assert_eq!(paint.highlighted, [active_menu_focus_index(), None]);
        assert_eq!(active_submenu_rect(), Some(child));
    }
    h.advance(Duration::from_millis(129));
    assert_eq!(active_submenu_rect(), Some(child));
    h.advance(Duration::from_millis(1));
    h.frame();
    assert!(active_submenu_rect().is_none());
    assert!(active_menu_rect().is_some());
}

#[test]
fn pending_sibling_can_open_after_the_old_child_expires() {
    let mut h = themes_menu();
    let child = active_submenu_rect().unwrap();
    h.move_to(h.find(Role::Label, "Settings").unwrap().center());
    h.advance(Duration::from_millis(620));
    h.move_to(h.find(Role::Label, "Layout Density").unwrap().center());
    let focus = active_menu_focus_index().unwrap();
    h.advance(Duration::from_millis(129));
    h.frame();
    assert_eq!(active_submenu_rect(), Some(child));
    h.advance(Duration::from_millis(1));
    h.frame();
    assert!(active_submenu_rect().is_none());
    assert_eq!(
        active_menu_paint().unwrap().highlighted,
        [Some(focus), None]
    );
    h.advance(Duration::from_millis(119));
    h.frame();
    assert!(active_submenu_rect().is_none());
    h.advance(Duration::from_millis(1));
    h.frame();
    assert!(active_submenu_rect().is_some());
    assert_eq!(active_menu_paint().unwrap().parent, Some(focus));
}

#[test]
fn returning_to_child_or_parent_cancels_hide_and_another_trigger_replaces_it() {
    let mut h = themes_menu();
    let density = h.find(Role::Label, "Layout Density").unwrap().center();
    let settings = h.find(Role::Label, "Settings").unwrap().center();
    let themes = h.find(Role::Label, "Themes").unwrap().center();
    let child = active_submenu_rect().unwrap();
    for point in [themes, (child.x + 20., child.y + 16.)] {
        h.move_to(settings);
        h.advance(Duration::from_millis(310));
        h.move_to(point);
        let paint = active_menu_paint().unwrap();
        assert_eq!(paint.highlighted[0], paint.parent);
        assert_eq!(active_menu_focus_index(), paint.parent);
        h.advance(Duration::from_millis(800));
        assert_eq!(active_submenu_rect(), Some(child));
    }
    h.move_to(density);
    h.advance(Duration::from_millis(249));
    assert_eq!(active_submenu_rect(), Some(child));
    h.advance(Duration::from_millis(1));
    h.frame();
    assert_ne!(active_submenu_rect().unwrap(), child);
    h.move_to(settings);
    h.key(cpui::Key::Down);
    h.frame();
    assert!(active_submenu_rect().is_none());
}

#[test]
fn window_blur_closes_parent_and_child_without_reopening() {
    let mut h = desktop();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w / 2., bar.bottom() - 22.));
    h.settle();
    let (_, y) = h.find(Role::Label, "Themes").unwrap().center();
    let menu = active_menu_rect().unwrap();
    h.move_to((menu.right() - 2., y));
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    assert!(active_submenu_rect().is_some());
    for focused in [false, true] {
        h.ctx.set_window_focused(focused);
        h.frame();
        assert!(active_menu_rect().is_none());
        assert!(active_submenu_rect().is_none());
    }
}

#[test]
fn dismissal_click_does_not_open_a_control_behind_the_menu() {
    let mut h = desktop();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    let gear = (bar.x + bar.w / 2., bar.bottom() - 22.);
    h.secondary_click_at((120., 17.));
    h.settle();
    assert!(active_menu_rect().is_some());
    h.move_to(gear);
    assert_eq!(h.frame().cursor, CursorIcon::Default);
    h.click_at(gear);
    h.settle();
    assert!(active_menu_rect().is_none());
    h.click_at(gear);
    h.settle();
    assert!(active_menu_rect().is_some());
}

#[test]
fn keyboard_uses_the_hovered_parent_and_ignores_the_stationary_pointer() {
    let mut h = desktop();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w / 2., bar.bottom() - 22.));
    h.settle();
    h.move_to(h.find(Role::Label, "Themes").unwrap().center());
    h.key(cpui::Key::Right);
    h.frame();
    assert!(active_submenu_rect().is_some());
    h.key(cpui::Key::Left);
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    assert!(active_submenu_rect().is_none());
    h.key(cpui::Key::Escape);
    h.frame();
    assert!(active_menu_rect().is_none());
}

#[test]
fn plaintext_menus_fit_below_the_pointer_without_language_provider_groups() {
    let mut h = desktop();
    h.app.open_memory_buffer("notes.txt".into(), "notes", false);
    h.settle();
    let editor = h.app.last_layout.editor_content_rect;
    h.secondary_click_at((editor.x + 90., 494.));
    h.settle();
    let menu = active_menu_rect().unwrap();
    assert_eq!((menu.y, menu.h), (496., 176.));
    assert!(h.find(Role::Label, "Change All Occurrences").is_some());
    assert!(h.find(Role::Label, "Go to Definition").is_none());
    h.key(cpui::Key::Escape);
    h.settle();
    let rail = h
        .app
        .group_more_button_rect_for_test(h.app.editor_groups.active_group_id)
        .unwrap();
    let tab = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("notes.txt") && (e.center().1 - support::center(rail).1).abs() < 8.
        })
        .unwrap()
        .center();
    h.secondary_click_at(tab);
    h.settle();
    assert!(h.find(Role::Label, "Close Others").is_some());
    assert!(h.find(Role::Label, "Find File References").is_none());
}

#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

#[test]
fn root_menu_uses_the_clicked_folder_and_blank_space_shares_its_groups() {
    use support::{center, label};
    let (_ws, mut h) = support::workspace();
    let sibling = support::fixture();
    let second = sibling.0.join("second");
    std::fs::create_dir(&second).unwrap();
    h.app.add_root_folder(second.clone(), None);
    support::wait_for(&mut h, |app| {
        app.multi_root().roots()[0]
            .index
            .as_ref()
            .is_some_and(|idx| idx.file_count() == 2)
    });
    h.frame();
    h.settle();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let header = center(label(&h, side, "second"));
    for point in [header, (header.0, header.1 + 54.)] {
        h.secondary_click_at(point);
        h.settle();
        let menu =
            active_menu_rect().unwrap_or_else(|| panic!("no menu at {point:?}, header {header:?}"));
        use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
        let disabled: Vec<_> = active_menu_entries().into_iter().filter_map(|item| match item {
            VscMenuEntry::Item { label, disabled: true, .. } => Some(label),
            _ => None,
        }).collect();
        assert_eq!(disabled, ["Paste"]);
        assert_eq!(menu.h, 377.);
        let copy = center(label(&h, menu, "Copy Path"));
        let frame = h.click_at(copy);
        assert_eq!(frame.clipboard.as_deref(), second.to_str());
        h.settle();
    }
}

#[test]
fn file_references_follow_the_clicked_tab_even_when_rust_is_active() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    let mut h = desktop();
    for name in ["app.ts", "lib.rs"] {
        h.app.open_memory_buffer(name.into(), "", false);
    }
    h.settle();
    let rail = h
        .app
        .group_more_button_rect_for_test(h.app.editor_groups.active_group_id)
        .unwrap();
    for (name, expected) in [("app.ts", true), ("lib.rs", false)] {
        let tab = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some(name) && (e.center().1 - support::center(rail).1).abs() < 8.)
            .unwrap()
            .center();
        h.secondary_click_at(tab);
        h.settle();
        assert_eq!(
            matches!(active_menu_entries().as_slice(),
            [.., VscMenuEntry::Separator, VscMenuEntry::Item {label, disabled: false, ..}]
                if label == "Find File References"),
            expected
        );
        if expected {
            h.click_at(h.find(Role::Label, "Find File References").unwrap().center());
            assert!(h.app.notifications.items.iter().any(|item| {
                item.message.contains("typescript.findAllFileReferences") && item.message.contains("unavailable")
            }));
        } else {
            h.key(cpui::Key::Escape);
        }
        h.settle();
    }
}

#[test]
fn root_menu_create_and_find_target_the_second_folder() {
    use support::{center, label};
    let (ws, mut h) = support::workspace();
    let sibling = support::fixture();
    let second = sibling.0.join("beta");
    std::fs::create_dir(&second).unwrap();
    let rid = h.app.add_root_folder(second.clone(), Some("Second Folder".into()));
    h.frame();
    h.settle();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let click_action = |h: &mut support::Desktop, item| {
        h.secondary_click_at(center(label(h, side, "Second Folder")));
        h.settle();
        h.click_at(center(label(h, active_menu_rect().unwrap(), item)));
        h.settle();
    };
    click_action(&mut h, "New File...");
    assert_eq!(h.app.explorer_inline.as_ref().unwrap().base_dir, second);
    h.type_text("new.txt");
    h.key(cpui::Key::Enter);
    // Harness::frame only paints. Explorer workers and index watchers drain in App::update.
    let wait_for_entry = |h: &mut support::Desktop, name: &str, dir: bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            cpui::doctest::update(|ctx| cpui::App::update(&mut h.app, ctx));
            let index = h.app.multi_root().root(rid).unwrap().index.as_ref().unwrap();
            if index.visible_tree_rows().iter().any(|row| row.is_dir == dir && row.name == name)
                && (dir || h.app.active_buffer_entry().is_some_and(|e| e.buffer.path() == Some(second.join(name).as_path())))
            {
                h.frame();
                h.settle();
                break;
            }
            assert!(std::time::Instant::now() < deadline, "missing {name}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    wait_for_entry(&mut h, "new.txt", false);
    assert!(second.join("new.txt").is_file());
    assert!(!ws.0.join("new.txt").exists());

    click_action(&mut h, "New Folder...");
    h.type_text("child");
    h.key(cpui::Key::Enter);
    wait_for_entry(&mut h, "child", true);
    assert!(second.join("child").is_dir());
    assert!(!ws.0.join("child").exists());

    click_action(&mut h, "Open in Integrated Terminal");
    let terminal = h.app.terminals().last().unwrap();
    assert!(terminal.selection_text((0, 0), (0, terminal.cols - 1)).contains("beta"));

    click_action(&mut h, "Find in Folder...");
    assert_eq!(h.app.search_view.include_globs, "./Second Folder/**");
    let scopes = rscode_workspace::resolve_root_include_scopes(h.app.multi_root(), &h.app.search_view.include_globs);
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0].root_id, rid);

    support::shortcut(&mut h, "cmd-shift-e");
    let first = ws.0.file_name().unwrap().to_str().unwrap();
    h.secondary_click_at(center(label(&h, side, first)));
    h.settle();
    h.click_at(center(label(&h, active_menu_rect().unwrap(), "Remove Folder from Workspace")));
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 1);
    assert_eq!(h.app.workspace_index.as_ref().unwrap().root(), second);
    assert!(ws.0.join("a.txt").is_file());
}
