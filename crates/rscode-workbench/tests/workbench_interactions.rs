//! Pointer paths use labels and layout from the full workbench, without setting UI state.
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::{
    WorkbenchApp,
    vsc_ui::{active_tooltip_id, floating_menu::active_menu_rect},
};
use rscode_workspace::Platform;
use std::time::Duration;

fn desktop() -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

fn open_picker_text_menu(h: &mut Harness<WorkbenchApp>, shortcut: &str, query: &str) -> cpui::Rect {
    h.shortcut(Shortcut::parse(shortcut).unwrap());
    h.settle();
    if !query.is_empty() {
        h.type_text(query);
        h.settle();
    }
    let input = h.all(Role::TextInput).into_iter().max_by_key(|e| e.rect().w as i32).unwrap();
    let (rect, point) = (input.rect(), input.center());
    assert!(point.1 < 35.);
    h.secondary_click_at(point);
    h.settle();
    rect
}

#[test]
fn picker_text_menu_owns_secondary_click_and_the_first_escape() {
    for shortcut in ["cmd-p", "cmd-shift-p"] {
        let mut h = desktop();
        open_picker_text_menu(&mut h, shortcut, "");
        let paste = h.get(Role::MenuItem, "Paste");
        let menus = h.all(Role::Menu);
        assert_eq!(menus.len(), 1);
        assert!(menus[0].rect().contains(paste.center().0, paste.center().1));
        assert!(active_menu_rect().is_none(), "title bar also opened behind {shortcut}");

        h.key(Key::Escape);
        h.settle();
        assert!(h.all(Role::MenuItem).is_empty());
        assert!(h.app.quick_input_open);
        h.key(Key::Escape);
        h.settle();
        assert!(!h.app.quick_input_open);
    }
}

#[test]
fn picker_defers_navigation_and_acceptance_to_the_input_menu() {
    let mut h = desktop();
    open_picker_text_menu(&mut h, "cmd-shift-p", "File: ");
    let selection = h.app.quick_input_selected;
    h.key(Key::Enter);
    h.settle();
    assert!(h.app.quick_input_open);
    assert!(h.find(Role::MenuItem, "Select All").is_some());
    h.key(Key::Down);
    h.settle();
    assert_eq!(h.app.quick_input_selected, selection);
    h.key(Key::Up);
    h.settle();
    assert_eq!(h.focused().unwrap().name(), Some("Select All"));
    h.key(Key::Enter);
    h.settle();
    assert!(h.all(Role::MenuItem).is_empty());
    assert!(h.app.quick_input_open);
    h.key(Key::Down);
    h.settle();
    assert_eq!(h.app.quick_input_selected, selection + 1);
    h.type_text(">Save");
    h.settle();
    assert_eq!(h.app.quick_input_query, ">Save");
}

#[test]
fn picker_text_menu_ignores_disabled_clicks_and_releases_keys_on_outside_click() {
    let mut h = desktop();
    let input = open_picker_text_menu(&mut h, "cmd-p", "");
    let cut = h.get(Role::MenuItem, "Cut");
    assert!(cut.node.is_disabled());
    h.click_at(cut.center());
    h.settle();
    h.key(Key::Down);
    h.settle();
    assert_eq!(h.focused().unwrap().name(), Some("Paste"));
    h.click_at((input.x + 8., input.y + input.h / 2.));
    h.settle();
    assert!(h.all(Role::Menu).is_empty());
    assert!(h.app.quick_input_open);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open);
}

#[test]
fn opening_a_picker_keeps_the_clicked_status_hint_dismissed_until_motion() {
    let mut h = desktop();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    h.settle();
    let glyph = VsCodeIconTheme::builtin_for_appearance(true)
        .codicon_char("remote")
        .unwrap()
        .to_string();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let point = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(glyph.as_str()) && bar.contains(e.center().0, e.center().1))
        .unwrap()
        .center();
    let dwell = Duration::from_secs(2);
    h.move_to(point);
    h.advance(dwell);
    assert!(active_tooltip_id().is_some());

    h.click_at(point);
    h.settle();
    let picker = h.app.quick_input_rect().unwrap();
    assert!(!picker.contains(point.0, point.1));
    h.advance(dwell);
    assert!(active_tooltip_id().is_none());

    h.key(Key::Escape);
    h.move_to((point.0, bar.y - 10.0));
    h.move_to(point);
    h.advance(dwell);
    assert!(active_tooltip_id().is_some());
}

#[test]
fn only_input_boxes_offer_the_placeholder_as_a_hover() {
    use rscode_workspace::CommandId;
    for (command, expected) in [
        (CommandId::VIEW_SEARCH, true),
        (CommandId::OPEN_GLOBAL_KEYBINDINGS, true),
        (CommandId::VIEW_EXTENSIONS, false),
        (CommandId::OPEN_SETTINGS, false),
        (CommandId::VIEW_SCM, false),
    ] {
        let mut h = desktop();
        if command == CommandId::VIEW_SCM {
            h.app.scm_view_mut().set_snapshot(rscode_workspace::GitScmSnapshot {
                branch: Some("main".into()),
                ..Default::default()
            });
        }
        h.app.execute_command(command);
        h.settle();
        let at = h.all(Role::TextInput)
            .into_iter()
            .max_by_key(|e| e.rect().w as i32)
            .expect("input")
            .center();
        h.move_to(at);
        h.advance(Duration::from_millis(1600));
        assert_eq!(active_tooltip_id().is_some(), expected, "{}", command.0);
    }
}

#[test]
fn overlaid_action_owns_the_input_hover_even_when_disabled() {
    let mut h = desktop();
    h.app.execute_command(rscode_workspace::CommandId::OPEN_SETTINGS);
    h.settle();
    let input = h.all(Role::TextInput).into_iter().max_by_key(|e| e.rect().w as i32).unwrap();
    let (x, y) = (input.rect().right() - 11., input.center().1);
    h.move_to((x, y));
    h.advance(Duration::from_millis(1550));
    for dx in [0., -6.] {
        h.move_to((x + dx, y));
        h.settle();
        assert!(h.find(Role::Label, "Clear Settings Search Input").is_some());
        assert!(h.find(Role::Label, "Search settings").is_none());
    }
}

#[test]
fn reset_keybinding_tracks_user_edits_even_when_the_default_is_unbound() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    use rscode_workspace::CommandId;
    for (bindings, reset_disabled) in [
        ("[]", true),
        (r#"[{"key":"cmd+s","command":"-workbench.action.files.save"}]"#, false),
    ] {
        let mut h = desktop();
        h.app.apply_user_keybindings_jsonc(Some(bindings.into()));
        h.app.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
        h.settle();
        h.type_text("File: Save");
        h.advance(Duration::from_millis(500));
        h.settle();
        let save = h.app.keybindings_editor.rows.iter().find(|r| r.command == CommandId::SAVE).unwrap();
        assert_eq!(save.chord.is_some(), reset_disabled);
        h.secondary_click_at(h.find(Role::Label, &save.title).unwrap().center());
        h.settle();
        assert!(active_menu_entries().iter().any(|entry| {
            matches!(entry, VscMenuEntry::Item { label, disabled, .. }
                if label == "Reset Keybinding" && *disabled == reset_disabled)
        }));
    }
}

#[test]
fn status_children_bubble_and_keep_the_original_menu_target() {
    let mut h = desktop();
    for (label, entry) in [("UTF-8", "Editor Encoding"), ("LF", "Editor End of Line")] {
        let p = h.find(Role::Label, label).unwrap().center();
        h.move_to(p);
        h.advance(Duration::from_millis(1600));
        assert!(active_tooltip_id().is_some());
        h.secondary_click_at(p);
        h.settle();
        assert!(active_tooltip_id().is_none());
        let hide = format!("Hide '{entry}'");
        let target = h.find(Role::Label, &hide).unwrap().center();
        h.move_to(target);
        h.settle();
        assert!(h.find(Role::Label, &hide).is_some());
        h.key(Key::Escape);
        h.settle();
        assert!(active_menu_rect().is_none());
    }
    let r = h.app.last_layout.status_bar_rect.unwrap();
    h.secondary_click_at((r.x + r.w / 2., r.y + r.h / 2.));
    h.settle();
    assert!(h.find(Role::Label, "Hide Status Bar").is_some());
    assert!(h.find(Role::Label, "Hide 'Editor End of Line'").is_none());
}

#[test]
fn navigation_buttons_include_title_visibility_without_layout_actions() {
    let mut h = desktop();
    let icons = VsCodeIconTheme::builtin_for_appearance(true);
    for (name, command) in [
        ("arrow-left", rscode_workspace::CommandId::NAVIGATE_BACK),
        ("arrow-right", rscode_workspace::CommandId::NAVIGATE_FORWARD),
    ] {
        let glyph = icons.codicon_char(name).unwrap().to_string();
        let bar = h.app.last_layout.title_bar_rect.unwrap();
        let point = h.all(Role::Label).iter().find(|e| {
            let (x, y) = e.center();
            bar.contains(x, y) && e.name() == Some(glyph.as_str())
        }).unwrap().center();
        h.secondary_click_at(point);
        h.settle();
        let menu = active_menu_rect().unwrap();
        assert_eq!(menu.h, 141.);
        for item in ["Command Center", "Navigation Controls", "Layout Controls", "Integrated Browser"] {
            assert!(h.find(Role::Label, item).is_some(), "{item}");
        }
        assert!(h.find(Role::Label, "Customize Layout...").is_none());
        h.click(Role::Label, "Configure Keybinding");
        h.settle();
        assert_eq!(h.app.keybindings_editor.query, command.0);
        h.key(Key::Escape);
        h.settle();
    }
}

#[test]
fn terminal_title_padding_belongs_to_the_tab() {
    let mut h = desktop();
    h.app.execute_command(rscode_workspace::CommandId::TOGGLE_TERMINAL);
    h.settle();
    let glyph = VsCodeIconTheme::builtin_for_appearance(true)
        .codicon_char("terminal")
        .unwrap()
        .to_string();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let (x, y) = h.all(Role::Label).into_iter()
        .find(|e| {
            let (x, y) = e.center();
            e.name() == Some(glyph.as_str()) && panel.contains(x, y) && y < panel.y + 35.
        })
        .unwrap()
        .center();
    // The 25px title includes 3px of padding before the 16px icon.
    for (dx, dy, inside) in [(-12., 0., false), (0., -11., true), (0., 11., true), (0., 14., false)] {
        h.move_to((x + dx, y + dy));
        assert_eq!(h.frame().cursor == cpui::CursorIcon::Pointer, inside, "offset ({dx}, {dy})");
    }
    let point = (x - 10., y);
    h.move_to(point);
    assert_eq!(h.frame().cursor, cpui::CursorIcon::Pointer);
    h.advance(Duration::from_millis(1600));
    assert!(active_tooltip_id().is_some());
    h.secondary_click_at(point);
    h.settle();
    assert!(h.find(Role::Label, "Split Terminal").is_some());
    let menu = active_menu_rect().unwrap();
    assert!(menu.right() > x + 8. && (menu.y - y - 12.5).abs() <= 1.);
    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none());
    h.click_at((x + 6., y));
    h.settle();
    assert_eq!(active_menu_rect(), Some(menu));
    assert!(h.find(Role::Label, "Split Terminal").is_some());
    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none());
}

#[test]
fn terminal_list_menu_follows_the_pointer_within_one_row() {
    let mut h = desktop();
    h.app.execute_command(rscode_workspace::CommandId::TOGGLE_TERMINAL);
    h.settle();
    h.app.execute_command(rscode_workspace::CommandId::TERMINAL_NEW);
    h.settle();
    let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
    let (x, y) = h.all(Role::Label).into_iter()
        .find(|e| e.center().0 > pane.right() && e.center().1 > pane.y && e.center().1 < pane.bottom())
        .unwrap()
        .center();
    for px in [x - 4., x + 4.] {
        h.secondary_click_at((px, y));
        h.settle();
        assert!(h.find(Role::Label, "Split Terminal").is_some());
        assert!((active_menu_rect().unwrap().right() - px - 2.).abs() <= 1.);
        h.key(Key::Escape);
        h.settle();
    }
}

#[test]
fn extensions_title_keeps_refresh_available_in_more_after_hiding_it() {
    let mut h = desktop();
    h.app.execute_command(rscode_workspace::CommandId::VIEW_EXTENSIONS);
    h.settle();
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let button = |h: &Harness<WorkbenchApp>, name| {
        let glyph = VsCodeIconTheme::builtin().codicon_char(name).unwrap().to_string();
        h.all(Role::Label).into_iter().find(|e| {
            let (x, y) = e.center();
            e.name() == Some(glyph.as_str()) && area.contains(x, y) && y < area.y + 35.
        }).map(|e| e.center())
    };
    h.secondary_click_at(button(&h, "refresh").unwrap());
    h.settle();
    let hide = h.find(Role::Label, "Hide 'Refresh'").unwrap().center();
    h.click_at(hide);
    h.settle();
    assert!(button(&h, "refresh").is_none());
    let more = button(&h, "ellipsis").unwrap();
    h.click_at(more);
    h.settle();
    assert!(h.find(Role::Label, "Refresh").is_some());
    h.key(Key::Escape);
    h.settle();
    h.secondary_click_at(more);
    h.settle();
    let restore = h.find(Role::Label, "Refresh").unwrap().center();
    h.click_at(restore);
    h.settle();
    assert!(button(&h, "refresh").is_some());
}

#[test]
fn toolbar_owns_right_click_and_routes_to_its_command() {
    let mut h = desktop();
    h.shortcut(Shortcut::parse("cmd-shift-f").unwrap());
    h.settle();
    let glyph = VsCodeIconTheme::builtin_for_appearance(true)
        .codicon_char("refresh")
        .unwrap()
        .to_string();
    let r = h.app.last_layout.side_bar_rect.unwrap();
    let p = h
        .all(Role::Label)
        .iter()
        .find(|e| {
            let (x, y) = e.center();
            e.name() == Some(glyph.as_str()) && r.contains(x, y)
        })
        .unwrap()
        .center();
    h.secondary_click_at(p);
    h.settle();
    assert!(h.find(Role::Label, "Hide 'Refresh'").is_some());
    assert!(h.find(Role::Label, "Hide Primary Side Bar").is_none());
    let q = h
        .find(Role::Label, "Configure Keybinding")
        .unwrap()
        .center();
    h.click_at(q);
    h.settle();
    assert!(h.app.preferences_modal_open());
    assert_eq!(
        h.app.keybindings_editor.query,
        "search.action.refreshSearchResults"
    );
}

#[test]
fn drag_keeps_tab_identity_and_cancel_outside_keeps_the_order() {
    let mut h = desktop();
    let tab = |h: &Harness<WorkbenchApp>, name: &str| {
        let bar = h.app.last_layout.editor_rect;
        h.all(Role::Label)
            .into_iter()
            .find(|e| {
                e.name() == Some(name)
                    && bar.contains(e.center().0, e.center().1)
                    && e.center().1 < bar.y + 35.
            })
            .expect("visible editor tab")
            .center()
    };
    let ids = |h: &Harness<WorkbenchApp>| {
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .tabs
            .iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    let mut expected = ids(&h);
    let from = tab(&h, "editor_groups.rs");
    let to = tab(&h, "lib.rs");
    let drop = (to.0 - 12., to.1);
    h.press_at(from);
    h.move_to(drop);
    h.release_at((drop.0, drop.1 + 150.));
    h.settle();
    assert_eq!(ids(&h), expected);
    h.press_at(from);
    h.move_to(((from.0 + to.0) * 0.5, to.1));
    h.move_to(drop);
    h.release_at(drop);
    h.settle();
    expected.swap(0, 1);
    assert_eq!(ids(&h), expected);
    let active = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(active.id, expected[0]);
    assert!(!active.is_preview);
}

#[test]
fn blur_closes_quick_input_without_reopening_on_focus() {
    let mut h = desktop();
    h.shortcut(Shortcut::parse("cmd-p").unwrap());
    h.settle();
    assert!(h.app.quick_input_open);
    h.ctx.set_window_focused(false);
    h.frame();
    assert!(!h.app.quick_input_open);
    h.ctx.set_window_focused(true);
    h.settle();
    assert!(!h.app.quick_input_open);
}
