//! Headless pure-CPU `cpui_test::Harness` verification of M0 command & two-key chord routing.

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::CommandId;

#[test]
fn pure_cpu_harness_routes_single_shortcuts_and_two_key_chords() {
    let mut harness = Harness::new(WorkbenchApp::default());
    assert!(harness.find(Role::Label, "Ready · Pure CPU").is_none());
    assert!(harness.find(Role::Label, "UTF-8").is_some());
    assert!(harness.app.side_bar_visible);

    // 1. Cmd/Ctrl+B toggles Primary Side Bar visibility
    harness.shortcut(Shortcut::command('b'));
    assert!(!harness.app.side_bar_visible);
    assert_eq!(harness.app.last_command, Some(CommandId::TOGGLE_SIDEBAR));

    // 2. Ctrl+` opens and focuses the Integrated Terminal Panel
    harness.shortcut(Shortcut::new('`').ctrl());
    assert!(harness.app.panel_visible);
    assert!(harness.app.terminal_focused);
    assert_eq!(harness.app.last_command, Some(CommandId::TOGGLE_TERMINAL));

    // 3. Cmd/Ctrl+K followed by Escape cancels the pending chord without firing Zen Mode
    harness.shortcut(Shortcut::command('k'));
    assert!(harness.app.pending_chord_banner.is_some());
    harness.key(Key::Escape);
    assert!(harness.app.pending_chord_banner.is_none());
    assert!(!harness.app.zen_mode);

    // 4. Two-step chord: Cmd/Ctrl+K followed by Z toggles Zen Mode
    harness.shortcut(Shortcut::command('k'));
    assert!(harness.app.pending_chord_banner.is_some());
    harness.shortcut(Shortcut::new('z'));
    assert!(harness.app.pending_chord_banner.is_none());
    assert!(harness.app.zen_mode);
    assert_eq!(harness.app.last_command, Some(CommandId::TOGGLE_ZEN_MODE));

    // 5. Two-step chord: Cmd/Ctrl+K followed by Cmd/Ctrl+T switches Dark Modern -> Light Modern
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::command('t'));
    assert!(!harness.app.is_dark_theme);
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0xFFFFFF);
}

#[test]
fn output_shortcut_switches_from_terminal_and_toggles_the_panel() {
    use rscode_workbench::ViewContainerId;
    use rscode_workspace::Platform;
    let mut h = Harness::new(WorkbenchApp::with_platform(Vec::new(), Platform::MacOs));
    let output = |h: &Harness<WorkbenchApp>| {
        h.find(Role::Label, "Output").is_some() || h.find(Role::Label, "OUTPUT").is_some()
    };
    assert_eq!(
        ViewContainerId::Output.focus_command(),
        Some(CommandId::TOGGLE_OUTPUT)
    );
    h.shortcut(Shortcut::new('`').ctrl());
    h.settle();
    assert_eq!(h.app.panel_tab, rscode_workbench::PanelTab::Terminal);
    // At 800px even the active title can overflow beside the Output toolbar.
    // Dispatch at the narrow size and verify the title once there is room.
    assert!(!output(&h));
    h.resize(1280., 800.);
    h.settle();
    assert!(output(&h));
    let mut shortcut = Shortcut::new('u').shift();
    shortcut.mods.cmd = true;
    for visible in [true, false, true] {
        h.resize(800., 600.);
        h.settle();
        h.shortcut(shortcut);
        h.settle();
        assert_eq!(h.app.panel_visible, visible);
        assert_eq!(h.app.last_layout.panel_rect.is_some(), visible);
        assert_eq!(h.app.panel_tab, rscode_workbench::PanelTab::Output);
        h.resize(1280., 800.);
        h.settle();
        assert_eq!(output(&h), visible);
    }
}

#[test]
fn workspace_watermark_dispatches_commands_and_respects_tips_setting() {
    let dir = std::env::temp_dir().join(format!("rscode-watermark-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.apply_settings_jsonc(Some(r#"{"workbench.tips.enabled":false}"#), None)
        .unwrap();
    let mut hidden = Harness::new(app);
    hidden.settle();
    assert!(hidden.find(Role::Label, "Show All Commands").is_none());
    let mut visible = Harness::new(WorkbenchApp::new(vec![dir.clone()]));
    visible.settle();
    let point = visible
        .find(Role::Label, "Show All Commands")
        .unwrap()
        .center();
    visible.click_at(point);
    visible.settle();
    assert!(
        visible
            .find(Role::TextInput, "Type the name of a command to run.")
            .is_some()
    );
    std::fs::remove_dir(&dir).unwrap();
}
