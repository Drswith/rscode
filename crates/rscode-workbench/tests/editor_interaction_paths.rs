//! Input-only workbench paths for find controls, settings actions and command menus.
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::IconThemeProvider;
use rscode_workbench::{
    WorkbenchApp,
    vsc_ui::{active_tooltip_id, floating_menu::active_menu_rect},
};
use std::time::Duration;

fn app() -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::MacOs);
    app.set_font_kinds(kinds);
    let mut h = Harness::with(
        Setup::new()
            .size(1280, 800)
            .scale(1.)
            .fonts(fonts)
            .motion(false),
        app,
    );
    h.settle();
    h
}
fn shortcut(h: &mut Harness<WorkbenchApp>, chord: &str) {
    h.shortcut(Shortcut::parse(chord).unwrap());
    h.settle();
}
fn glyph(name: &str) -> String {
    rscode_theme::VsCodeIconTheme::builtin()
        .codicon_char(name)
        .unwrap()
        .to_string()
}

#[test]
fn find_seeds_word_then_replace_toggles_preserve_case() {
    let mut h = app();
    h.type_text("items Items ");
    h.key(Key::Left);
    h.settle();
    shortcut(&mut h, "cmd-f");
    assert!(h.app.find_widget.open);
    assert_eq!(h.app.find_widget.query, "Items");
    assert_eq!(h.app.find_widget.matches().len(), 2);
    h.type_text("ite");
    h.settle();
    assert_eq!(h.app.find_widget.query, "ite");
    assert_eq!(h.app.find_widget.matches().len(), 2);
    let toggle = h
        .all(Role::Label)
        .iter()
        .filter(|e| e.name() == Some(glyph("chevron-right").as_str()))
        .max_by_key(|e| e.center().0 as i32)
        .unwrap()
        .center();
    h.move_to(toggle);
    h.advance(Duration::from_millis(1700));
    assert!(active_tooltip_id().is_some());
    h.click_at(toggle);
    h.settle();
    assert!(h.app.find_widget.replace_expanded);
    h.click(Role::Label, &glyph("preserve-case"));
    assert!(h.app.find_widget.preserve_case);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.find_widget.open);
}

#[test]
fn first_command_context_action_opens_its_keybinding() {
    let mut h = app();
    shortcut(&mut h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    h.type_text("Show Notifications");
    h.settle();
    let p = h
        .all(Role::Label)
        .iter()
        .find(|e| e.name().is_some_and(|s| s.contains("Show Notifications")))
        .expect("command row")
        .center();
    h.secondary_click_at(p);
    h.settle();
    assert!(active_menu_rect().is_some());
    h.click(Role::Label, "Configure Keybinding");
    h.settle();
    assert!(!h.app.quick_input_open);
    assert_eq!(h.app.keybindings_editor.query, "notifications.showList");
}

#[test]
fn center_menu_moves_the_center_and_can_be_dismissed() {
    let mut h = app();
    shortcut(&mut h, "cmd-shift-p");
    h.type_text("Show Notifications");
    h.key(Key::Enter);
    h.settle();
    let before = h.app.notifications.rects.center_rect.unwrap();
    h.click(Role::Label, &glyph("arrow-swap"));
    h.settle();
    assert!(active_menu_rect().is_some());
    h.click(Role::Label, "Bottom Left");
    h.settle();
    let after = h.app.notifications.rects.center_rect.unwrap();
    assert!(after.x < before.x && (after.y - before.y).abs() < 1.);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.notifications.center_open);
}

#[test]
fn settings_filter_uses_the_same_query_model_as_typed_search() {
    let mut h = app();
    shortcut(&mut h, "cmd-,");
    assert!(h.app.preferences_modal_open());
    h.click(Role::Label, &glyph("filter"));
    h.settle();
    assert!(active_menu_rect().is_some());
    h.click(Role::Label, "Modified");
    h.advance(Duration::from_millis(500));
    h.settle();
    assert_eq!(h.app.settings_editor.query, "@modified");
    assert!(h.app.settings_editor.parsed_filter.modified_only);
}

#[test]
fn category_title_and_twistie_have_independent_hover_targets() {
    let mut h = app();
    shortcut(&mut h, "cmd-,");
    h.advance(Duration::from_millis(500));
    h.settle();
    let label = h
        .all(Role::Label)
        .iter()
        .find(|e| e.name() == Some("Text Editor"))
        .unwrap()
        .rect();
    for (x, visible) in [
        (label.x - 10., false),
        (label.x + label.w / 2., true),
        (label.x + label.w + 10., false),
    ] {
        h.move_to((x, label.y + label.h / 2.));
        h.advance(Duration::from_millis(1700));
        h.settle();
        assert_eq!(
            active_tooltip_id().is_some(),
            visible,
            "at {x} with {label:?}"
        );
    }
}

#[test]
fn modal_toolbar_and_clipped_table_action_preserve_dom_edges() {
    let mut h = app();
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-s");
    // 1.151.1 keys, Dark 2026, 1280x800. The action column clips its last two pixels.
    for (x, y, width) in [
        (1038, 111, 22),
        (1069, 111, 22),
        (1095, 111, 22),
        (1121, 111, 22),
        (176, 223, 20),
    ] {
        for px in [x + width / 2, x, x + width - 1, x - 1, x + width] {
            h.move_to((px as f32, y as f32));
            h.settle();
            assert_eq!(
                h.frame().cursor == cpui::CursorIcon::Pointer,
                (x..x + width).contains(&px),
                "pointer at ({px}, {y})"
            );
        }
    }
}

#[test]
fn line_number_context_preserves_intersecting_selections_and_clamps_below_eof() {
    use rscode_core::{Selection, SelectionSet};

    let mut h = app();
    h.app
        .open_memory_buffer("a.txt".into(), "one\r\n菜单\r\nlast", false);
    h.settle();
    let row = h
        .app
        .collect_visible_canvas_ink_boxes()
        .into_iter()
        .find(|(_, s)| s == "2")
        .expect("second line number")
        .0;
    let target = (row.x + row.w * 0.5, row.y + row.h * 0.5);
    let selections =
        SelectionSet::from_selections(vec![Selection::range(1, 6), Selection::caret(10)], 1);
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(selections.clone());
    h.secondary_click_at(target);
    h.settle();
    assert!(active_menu_rect().is_some());
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.selections(),
        &selections
    );
    h.key(Key::Escape);
    h.settle();
    h.secondary_click_at((
        target.0,
        target.1 + 2. * h.app.active_editor_settings().render.line_height,
    ));
    h.settle();
    assert!(h.find(Role::Label, "Add Breakpoint").is_some());
    let buffer = &h.app.active_buffer_entry().unwrap().buffer;
    assert_eq!(buffer.selections().primary(), Selection::range(7, 11));
}
