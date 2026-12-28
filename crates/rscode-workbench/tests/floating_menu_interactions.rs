//! Real workbench menu targets, including the outer action margins and check gutter.
use cpui::CursorIcon;
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    WorkbenchApp,
    vsc_ui::floating_menu::{SUBMENU_HOVER_DELAY, active_menu_rect, active_submenu_rect},
};
use rscode_workspace::Platform;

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
