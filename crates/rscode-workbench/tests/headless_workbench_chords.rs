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
