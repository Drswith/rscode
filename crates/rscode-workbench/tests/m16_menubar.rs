//! M16 Application Menu Bar tests (`ADR-0005` Decision D, `DRS-326`).
//!
//! Covers:
//! - Exact Vanilla `Code - OSS 1.151.1` 8 top-level menus (zero third-party "Chat/对话")
//! - Live `WhenContext` checked/disabled state & `KeychordMachine` shortcut derivation
//! - `.vsix` `contributes.menus` injection hook
//! - `classic` mode click, instant hover-switch, and keyboard navigation (`Left`/`Right`/`Up`/`Down`/`Enter`/`Escape`)
//! - `compact` hamburger submenu mode
//! - `toggle` `Alt`/`F10`/`Alt+<mnemonic>` reveal & `Escape` hide
//! - `hidden` mode suppression
//! - `native_menubar_active` Title Bar suppression (macOS `NSMenu` handoff)
//! - `window.menuBarVisibility` setting cascade hot-rewiring & wire ID round-tripping

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    MenuBarVisibility, MenubarAction, MenubarExtContribution, MenubarItem, TopLevelMenuId,
    WorkbenchApp,
};
use rscode_workspace::CommandId;

fn make_harness(vis: MenuBarVisibility) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.menu_bar_visibility = vis;
    app.native_menubar_active = false;
    let mut h = Harness::with(
        Setup::new()
            .size(1280.0, 800.0)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    );
    h.settle();
    h
}

fn find_item<'a>(items: &'a [MenubarItem], label: &str) -> Option<&'a MenubarItem> {
    for item in items {
        match item {
            MenubarItem::Action { label: l, .. } if l == label => return Some(item),
            MenubarItem::Submenu { label: l, items, .. } => {
                if l == label {
                    return Some(item);
                }
                if let Some(found) = find_item(items, label) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

#[test]
fn mac_application_menu_uses_the_bundle_name_and_primary_palette_shortcut() {
    let app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::MacOs);
    let model = app.build_menubar_model();
    let labels = &model.app_menu_labels;
    assert_eq!(labels.about, "About RSCode");
    assert_eq!(labels.hide, "Hide RSCode");
    assert_eq!(labels.quit, "Quit RSCode");
    // quickAccess.contribution.ts uses three literal dots for the View menu command.
    assert!(matches!(
        &model.menus[3].items[0],
        MenubarItem::Action { label, key_equivalent: Some(key), .. }
            if label == "Command Palette..." && key.cmd && key.shift && !key.alt && !key.ctrl && key.key == "p"
    ));
}

#[test]
fn menubar_model_matches_vanilla_8_menus_and_submenus() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None).unwrap();
    let model = app.build_menubar_model();

    let labels: Vec<&str> = model.menus.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "File",
            "Edit",
            "Selection",
            "View",
            "Go",
            "Run",
            "Terminal",
            "Help"
        ]
    );
    assert!(labels.iter().all(|l| !l.contains("Chat") && !l.contains("对话")));

    // Required submenus & multi-root File entries safely gated.
    let file_items = &model.menus[0].items;
    assert!(matches!(
        find_item(file_items, "Open Recent"),
        Some(MenubarItem::Submenu { .. })
    ));
    assert!(matches!(
        find_item(file_items, "Preferences"),
        Some(MenubarItem::Submenu { .. })
    ));
    for enabled_item in [
        "Open Workspace from File...",
        "Add Folder to Workspace...",
        "Save Workspace As...",
        "Open Workspace Configuration File",
    ] {
        assert!(
            matches!(
                find_item(file_items, enabled_item),
                Some(MenubarItem::Action { disabled: false, .. })
            ),
            "multi-root entry `{enabled_item}` must be enabled in M17"
        );
    }

    let view_items = &model.menus[3].items;
    assert!(matches!(
        find_item(view_items, "Appearance"),
        Some(MenubarItem::Submenu { .. })
    ));
    assert!(matches!(
        find_item(view_items, "Editor Layout"),
        Some(MenubarItem::Submenu { .. })
    ));
}

#[test]
fn menubar_syncs_checked_disabled_shortcuts_and_ext_injection() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.side_bar_visible = true;
    app.panel_visible = false;
    app.menubar_state.ext_contributions.push(MenubarExtContribution {
        menu: TopLevelMenuId::Help,
        label: "Acme Extension Help".to_owned(),
        command: "acme.help".to_owned(),
        when: None,
    });
    app.menubar_state.ext_contributions.push(MenubarExtContribution {
        menu: TopLevelMenuId::Edit,
        label: "Selection Only Ext".to_owned(),
        command: "acme.sel".to_owned(),
        when: Some("editorHasSelection".to_owned()),
    });

    let model = app.build_menubar_model();
    let view_items = &model.menus[3].items;
    assert!(matches!(
        find_item(view_items, "Primary Side Bar"),
        Some(MenubarItem::Action { checked: true, shortcut: Some(_), .. })
    ));
    assert!(matches!(
        find_item(view_items, "Panel"),
        Some(MenubarItem::Action { checked: false, shortcut: Some(_), .. })
    ));

    // Injected extension hook obeys WhenExpr.
    assert!(find_item(&model.menus[6].items, "Acme Extension Help").is_some());
    assert!(find_item(&model.menus[1].items, "Selection Only Ext").is_none());

    // Shortcut strings match live keymap dynamically (zero duplication).
    let expected_save = rscode_workbench::tooltip::DisplayChord::new(
        rscode_workbench::tooltip::resolve_command_chord(
            &app.keymap,
            CommandId::SAVE,
            app.when_context(),
        )
        .unwrap(),
        app.keymap.platform(),
    )
    .to_string();
    match find_item(&model.menus[0].items, "Save") {
        Some(MenubarItem::Action { shortcut, .. }) => {
            assert_eq!(shortcut.as_deref(), Some(expected_save.as_str()));
        }
        other => panic!("expected Save action, got {other:?}"),
    }

    // Wire ID round-trip for macOS NSMenu bridge.
    for action in [
        MenubarAction::Command(CommandId::SAVE),
        MenubarAction::ToggleStatusBar,
        MenubarAction::ToggleWordWrap,
        MenubarAction::ToggleAutoSave,
        MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Compact),
        MenubarAction::ShowAbout,
        MenubarAction::ExtensionCommand("acme.help".to_owned()),
    ] {
        let wire = action.to_wire_id();
        assert_eq!(app.decode_menubar_wire_id(&wire), Some(action));
    }
}

#[test]
fn classic_mode_hover_switch_and_keyboard_navigation() {
    let mut h = make_harness(MenuBarVisibility::Classic);
    assert!(h.app.menubar_state.rendered_visible);
    assert_eq!(h.app.menubar_state.rendered_mode, Some(MenuBarVisibility::Classic));
    for label in ["File", "Edit", "Selection", "View", "Go", "Terminal", "Help"] {
        assert!(h.find(Role::Label, label).is_some(), "missing classic menu label {label}");
    }
    assert!(h.find(Role::Label, "Run").is_none());
    h.shortcut(Shortcut::parse("alt-r").unwrap());
    assert_eq!(h.app.menubar_state.open_menu_idx, None);
    h.shortcut(Shortcut::parse("alt-t").unwrap());
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(5));
    assert!(h.find(Role::Label, "New Terminal").is_some());
    h.key(Key::Right);
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(6));
    h.key(Key::Escape);
    h.click_at(h.find(Role::Label, "Help").unwrap().center());
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(6));
    h.key(Key::Escape);
    let file_rect = h.app.menubar_state.last_top_rects[0];
    let edit_rect = h.app.menubar_state.last_top_rects[1];
    assert!(
        (file_rect.h - 22.0).abs() <= 1.0,
        "menu_bar_classic height drifted: {}",
        file_rect.h
    );

    // Click `File` to open dropdown.
    let file_pt = (file_rect.x + file_rect.w * 0.5, file_rect.y + file_rect.h * 0.5);
    h.click_at(file_pt);
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(0));

    // Hover adjacent `Edit` label switches dropdown instantly with zero click.
    let edit_pt = (edit_rect.x + edit_rect.w * 0.5, edit_rect.y + edit_rect.h * 0.5);
    h.move_to(edit_pt);
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(1));

    // Keyboard Right -> Selection (2), Left -> Edit (1), Down moves focus, Escape closes.
    h.key(Key::Right);
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(2));
    h.key(Key::Left);
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(1));
    let before_down = h.app.menubar_state.dropdown_focused_idx;
    h.key(Key::Down);
    assert_ne!(h.app.menubar_state.dropdown_focused_idx, before_down);
    h.key(Key::Up);
    assert_eq!(h.app.menubar_state.dropdown_focused_idx, before_down);
    h.key(Key::Escape);
    assert_eq!(h.app.menubar_state.open_menu_idx, None);

    // Open `View` via Alt+V mnemonic and enter/activate `Command Palette...` (first item).
    h.shortcut(Shortcut::parse("alt-v").unwrap());
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(3));
    h.key(Key::Enter);
    assert!(h.app.quick_input_open, "Enter on View > Command Palette... must open palette");
}

#[test]
fn compact_mode_renders_hamburger_and_opens_submenus() {
    let mut h = make_harness(MenuBarVisibility::Compact);
    assert!(h.app.menubar_state.rendered_visible);
    assert_eq!(h.app.menubar_state.rendered_mode, Some(MenuBarVisibility::Compact));
    let btn = h.app.menubar_state.last_compact_rect.expect("compact hamburger rect");
    assert!((btn.w - 22.0).abs() <= 1.0 && (btn.h - 22.0).abs() <= 1.0);
    assert!(h.find(Role::Label, "Selection").is_none(), "compact must hide horizontal labels");

    h.click_at((btn.x + btn.w * 0.5, btn.y + btn.h * 0.5));
    assert!(h.app.menubar_state.compact_menu_open);
    assert!(h.app.menubar_state.last_dropdown_rect.is_some());

    // Enter File submenu via Right arrow, verify Escape exits submenu then closes menu.
    h.key(Key::Right);
    assert!(h.app.menubar_state.compact_in_submenu);
    h.key(Key::Escape);
    assert!(!h.app.menubar_state.compact_in_submenu);
    assert!(h.app.menubar_state.compact_menu_open);
    h.key(Key::Escape);
    assert!(!h.app.menubar_state.compact_menu_open);
}

#[test]
fn toggle_mode_reveals_on_alt_or_f10_and_hides_on_escape() {
    let mut h = make_harness(MenuBarVisibility::Toggle);
    assert!(!h.app.menubar_state.rendered_visible);
    assert_eq!(h.app.menubar_state.rendered_mode, None);

    // Alt-tap hook reveals bar and focuses item 0 (`File`).
    h.app.menubar_state.trigger_alt_reveal();
    h.frame();
    assert!(h.app.menubar_state.rendered_visible);
    assert_eq!(h.app.menubar_state.focused_top_idx, Some(0));

    // Escape closes and hides the toggle bar again.
    h.key(Key::Escape);
    h.frame();
    assert!(!h.app.menubar_state.rendered_visible);

    // F10 also reveals & focuses item 0.
    h.key(Key::F10);
    assert!(h.app.menubar_state.toggle_revealed);
    assert_eq!(h.app.menubar_state.focused_top_idx, Some(0));
    h.key(Key::Enter);
    assert_eq!(h.app.menubar_state.open_menu_idx, Some(0));
    h.key(Key::Escape);
    assert!(!h.app.menubar_state.toggle_revealed);
}

#[test]
fn hidden_mode_and_native_menubar_active_suppress_title_bar_menus() {
    let mut h_hidden = make_harness(MenuBarVisibility::Hidden);
    assert!(!h_hidden.app.menubar_state.rendered_visible);
    assert!(h_hidden.find(Role::Label, "Selection").is_none());
    h_hidden.key(Key::F10);
    assert!(!h_hidden.app.menubar_state.toggle_revealed);

    let mut h_native = make_harness(MenuBarVisibility::Classic);
    assert!(h_native.app.menubar_state.rendered_visible);
    h_native.app.native_menubar_active = true;
    h_native.frame();
    assert!(!h_native.app.menubar_state.rendered_visible);
    assert_eq!(h_native.app.menubar_state.rendered_mode, None);
    assert!(h_native.find(Role::Label, "Selection").is_none());
    let tb = h_native.app.last_layout.title_bar_rect.expect("title bar rect");
    assert!((tb.h - 35.0).abs() <= 1.0);
}

#[test]
fn window_menu_bar_visibility_setting_hot_rewires_workbench() {
    let mut app = WorkbenchApp::new(Vec::new());
    assert_eq!(app.menu_bar_visibility, MenuBarVisibility::Classic);
    app.apply_settings_jsonc(Some(r#"{ "window.menuBarVisibility": "compact" }"#), None)
        .unwrap();
    assert_eq!(app.menu_bar_visibility, MenuBarVisibility::Compact);
    app.apply_settings_jsonc(
        Some(r#"{ "window.menuBarVisibility": "compact" }"#),
        Some(r#"{ "window.menuBarVisibility": "toggle" }"#),
    )
    .unwrap();
    assert_eq!(app.menu_bar_visibility, MenuBarVisibility::Toggle);
    app.apply_settings_jsonc(Some(r#"{ "window.menuBarVisibility": "hidden" }"#), None)
        .unwrap();
    assert_eq!(app.menu_bar_visibility, MenuBarVisibility::Hidden);
}
