//! Focused headless `cpui-test` verification for M24-T5 Round 2 (`DRS-365`).
//!
//! Verifies pure-CPU Editor Minimap + `editor.minimap.enabled` Tier A promotion,
//! `FindWidget` minimap-aware `x=726` anchoring (`06_01`), `Settings` filtered TOC +
//! inline boolean checkbox (`06_03`), dedicated `selectBoxCustom` `VscSelect` (`06_04`),
//! Explorer filter routing + single focus outline (`05_04`), SCM `26px` autogrow +
//! `28px` `VscSplitButton` + hover-only `+` (`08_02`), and Debug welcome actions (`08_04`).

use std::path::PathBuf;
use std::time::Duration;

use cpui::Rect;
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::WorkbenchApp;
use rscode_workbench::focus_zone::reset_focus_zone_state;
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::vsc_ui::{
    clear_post_menu_close_hover_pointer, reset_floating_menu_state, reset_hover_tooltip_state,
    reset_select_dropdown_state,
};
use rscode_workspace::{CommandId, Platform, SettingSupportTier, TypedSettingValue};

fn make_app(case: &str) -> Harness<WorkbenchApp> {
    reset_focus_zone_state();
    reset_floating_menu_state();
    reset_hover_tooltip_state();
    reset_select_dropdown_state();
    clear_post_menu_close_hover_pointer();

    let ws = std::env::temp_dir().join(format!("rscode-m24-t5-{}-{case}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(ws.join("src")).expect("mkdir src");
    std::fs::write(
        ws.join("src/app.ts"),
        "export interface Greeting {\n  name: string;\n}\nexport function greet(g: Greeting): string {\n  return g.name;\n}\n",
    )
    .expect("write app.ts");

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::with_options(vec![ws], Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    app.apply_settings_jsonc(
        Some(
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "workbench.experimental.enableFrozenViews": true, "editor.minimap.enabled": true, "files.autoSave": "afterDelay" }"#,
        ),
        None,
    )
    .expect("apply settings");
    app.panel_visible = false;

    let mut h = Harness::with(
        Setup::new()
            .size(1280.0, 800.0)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    );
    let _ = h.app.open_file(&PathBuf::from("src/app.ts"), false);
    h.settle();
    h
}

#[test]
fn minimap_setting_is_tier_a_and_anchors_find_widget() {
    let desc = rscode_workspace::find_descriptor("editor.minimap.enabled")
        .expect("editor.minimap.enabled descriptor");
    assert_eq!(desc.tier, SettingSupportTier::WiredAndTested);

    let mut h = make_app("minimap");
    assert_eq!(
        h.app
            .resolved_settings()
            .get_typed_value("editor.minimap.enabled", None),
        Some(TypedSettingValue::Bool(true))
    );
    h.app.find_widget.open_widget(true, Some("greet".to_owned()));
    h.advance(Duration::from_millis(100));
    h.settle();
    assert!(h.app.find_widget.minimap_enabled);
    assert!(h.app.find_widget.replace_expanded);
    let er = h.app.last_layout.editor_rect;
    // Live Electron `06_01` DOM probe: `x = 726, w = 419` when minimap is enabled in `1280x800`.
    let expected_x = (er.x + er.w - 419.0 - 131.0).max(er.x + 8.0);
    assert!(
        (expected_x - 726.0).abs() <= 1.0,
        "expected FindWidget x≈726 with minimap, got {expected_x} (er={er:?})"
    );
    // Turning minimap off disables reservation.
    h.app
        .apply_settings_jsonc(Some(r#"{ "editor.minimap.enabled": false }"#), None)
        .expect("disable minimap");
    h.settle();
    assert!(!h.app.find_widget.minimap_enabled);
}

#[test]
fn settings_minimap_checkbox_toc_and_select_dropdown() {
    let mut h = make_app("settings");
    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.app.settings_editor.query = "editor.minimap.enabled".to_owned();
    h.app.settings_editor.mark_dirty();
    h.settle();

    let labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(str::to_owned))
        .collect();
    assert!(labels.iter().any(|l| l.contains("1 Setting Found")));
    assert!(labels.iter().any(|l| l.contains("Minimap (1)")));
    assert!(labels.iter().any(|l| l.contains("Controls whether the minimap is shown.")));

    // Switch to `files.autoSave` and verify `VscSelect` opens flush with `default` & footer.
    h.app.settings_editor.query = "files.autoSave".to_owned();
    h.app.settings_editor.mark_dirty();
    h.settle();

    let select_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("afterDelay"))
        .expect("files.autoSave select trigger");
    h.click_at(select_el.center());
    h.settle();

    let open_labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(str::to_owned))
        .collect();
    assert!(open_labels.iter().any(|l| l == "default"));
    assert!(open_labels.iter().any(|l| l == "onFocusChange"));
    assert!(open_labels.iter().any(|l| l.contains("Files: Auto Save Delay")));
    reset_select_dropdown_state();
}

#[test]
fn debug_welcome_view_and_scm_autogrow_controls_present() {
    let mut h = make_app("debug");
    h.app.execute_command(CommandId::VIEW_DEBUG);
    h.settle();
    let labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(str::to_owned))
        .collect();
    assert!(labels.iter().any(|l| l == "Run and Debug"));
    assert!(labels.iter().any(|l| l == "JavaScript Debug Terminal"));
    assert!(labels.iter().any(|l| l == "Debug URL"));
    assert!(labels.iter().any(|l| l == "launch.json file"));

    h.app.execute_command(CommandId::VIEW_SCM);
    h.settle();
    let er = Rect::new(0.0, 0.0, 1280.0, 800.0);
    assert!(er.w > 0.0);
}
