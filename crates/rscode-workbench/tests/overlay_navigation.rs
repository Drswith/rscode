//! macOS workbench keyboard ownership, including transitions between overlays.
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    WorkbenchApp,
    focus_zone::{FocusZone, current_focus_zone},
    vsc_ui::floating_menu::{SUBMENU_HOVER_DELAY, active_menu_rect, active_submenu_rect},
};
use rscode_workspace::{CommandId, Platform};

fn desktop() -> Harness<WorkbenchApp> {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

#[test]
fn escape_unwinds_a_pointer_opened_submenu_before_its_parent() {
    let mut h = desktop();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w / 2., bar.bottom() - 22.));
    h.settle();
    h.move_to(h.find(Role::Label, "Themes").unwrap().center());
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    assert!(active_submenu_rect().is_some());
    h.key(Key::Escape);
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    assert!(active_submenu_rect().is_none());
    assert!(active_menu_rect().is_some());
    h.key(Key::Right);
    h.frame();
    assert!(active_submenu_rect().is_some());
    h.key(Key::Escape);
    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none());
}

#[test]
fn quick_input_returns_typing_to_the_original_search_field() {
    let mut h = desktop();
    h.shortcut(Shortcut::parse("cmd-shift-f").unwrap());
    h.settle();
    h.type_text("first");
    h.settle();
    assert_eq!(h.app.search_view.query, "first");
    let zone = current_focus_zone();
    h.shortcut(Shortcut::parse("cmd-shift-p").unwrap());
    h.settle();
    assert_eq!(current_focus_zone(), FocusZone::QuickInput);
    h.key(Key::PageDown);
    h.settle();
    assert!(h.app.quick_input_selected > 1);
    h.key(Key::Escape);
    h.settle();
    assert_eq!(current_focus_zone(), zone);
    h.type_text("second");
    assert_eq!(h.app.search_view.query, "firstsecond");
}

fn settings() -> Harness<WorkbenchApp> {
    let mut h = desktop();
    h.app
        .apply_settings_jsonc(Some(r#"{"files.autoSave":"afterDelay"}"#), None)
        .unwrap();
    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.app.settings_editor.query = "files.autoSave".into();
    h.app.settings_editor.mark_dirty();
    h.settle();
    h
}

#[test]
fn select_handles_escape_and_blur_without_closing_settings() {
    let mut h = settings();
    for blur in [false, true] {
        if blur {
            h.key(Key::Space);
        } else {
            h.click_at(h.find(Role::Label, "afterDelay").unwrap().center());
        }
        h.settle();
        assert!(h.find(Role::Label, "onFocusChange").is_some());
        h.key(Key::End);
        if blur {
            h.ctx.set_window_focused(false);
            h.frame();
            h.ctx.set_window_focused(true);
        } else {
            h.key(Key::Escape);
        }
        h.settle();
        assert!(h.app.preferences_modal_open());
        assert!(h.find(Role::Label, "onFocusChange").is_none());
        assert!(h.find(Role::Label, "afterDelay").is_some());
    }
}

#[test]
fn pointer_move_after_keyboard_navigation_changes_the_accepted_option() {
    let mut h = settings();
    h.click_at(h.find(Role::Label, "afterDelay").unwrap().center());
    h.settle();
    h.key(Key::Home);
    h.move_to(h.find(Role::Label, "onFocusChange").unwrap().center());
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert!(h.find(Role::Label, "afterDelay").is_none());
    assert!(h.find(Role::Label, "onFocusChange").is_some());
}

#[test]
fn close_on_focus_lost_controls_outside_click_and_window_blur() {
    let mut h = desktop();
    for close in [true, false] {
        let settings = format!(r#"{{"workbench.quickOpen.closeOnFocusLost":{close}}}"#);
        h.app.apply_settings_jsonc(Some(&settings), None).unwrap();
        h.shortcut(Shortcut::parse("cmd-p").unwrap());
        h.settle();
        assert!(h.app.quick_input_open);
        h.click_at((790., 650.));
        h.settle();
        assert_eq!(h.app.quick_input_open, !close);
        if close {
            h.shortcut(Shortcut::parse("cmd-p").unwrap());
            h.settle();
        }
        h.ctx.set_window_focused(false);
        h.frame();
        assert_eq!(h.app.quick_input_open, !close);
        h.ctx.set_window_focused(true);
        h.settle();
    }
}
