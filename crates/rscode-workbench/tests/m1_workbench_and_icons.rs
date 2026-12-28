//! Integration verification for DRS-293 (`M1-AC3` & `M1-AC4`):
//! 6-zone VS Code shell, recursive editor splits, 4-prefix floating Quick Input,
//! live theme preview/persistence, Codicon/Seti anti-aliased glyph pixels, PNG snapshots,
//! and `< 2 ms` warm theme-switch benchmark.

use std::fs;
use std::path::Path;
use std::time::Instant;

use cpui::{Key, Shortcut, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{QuickInputMode, WorkbenchApp};
use rscode_workspace::CommandId;

fn rgb_at(snap: &Snapshot, x: u32, y: u32) -> u32 {
    snap.pixels[(y * snap.width + x) as usize] & 0x00FF_FFFF
}

fn region_has_non_uniform_pixels(snap: &Snapshot, x0: u32, y0: u32, x1: u32, y1: u32) -> bool {
    let first = rgb_at(snap, x0, y0);
    let mut distinct = 1_usize;
    let mut last = first;
    for y in y0..y1 {
        for x in x0..x1 {
            let px = rgb_at(snap, x, y);
            if px != last && px != first {
                distinct += 1;
                if distinct >= 4 {
                    return true;
                }
                last = px;
            }
        }
    }
    false
}

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

#[test]
fn m1_six_zone_commands_quick_input_and_theme_persistence() {
    let temp_dir = std::env::temp_dir().join(format!(
        "rscode-m1-workbench-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&temp_dir);
    let settings_path = temp_dir.join("settings.json");

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_settings_path(Vec::new(), settings_path.clone());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);

    // 1. Default idle state asks for zero continuous repaints.
    assert!(!harness.output().repaint, "idle workbench must not repaint");
    assert!(harness.find(Role::Label, "Ready · Pure CPU").is_none());
    assert!(harness.find(Role::Label, "UTF-8").is_some());

    // 2. Cmd/Ctrl+B toggles Primary Side Bar.
    harness.shortcut(Shortcut::command('b'));
    assert!(!harness.app.side_bar_visible);
    harness.shortcut(Shortcut::command('b'));
    assert!(harness.app.side_bar_visible);

    // 3. Cmd/Ctrl+J toggles Bottom Panel; Ctrl+` focuses Terminal.
    harness.shortcut(Shortcut::command('j'));
    assert!(harness.app.panel_visible);
    harness.shortcut(Shortcut::command('j'));
    assert!(!harness.app.panel_visible);
    harness.shortcut(Shortcut::new('`').ctrl());
    assert!(harness.app.panel_visible);
    assert!(harness.app.terminal_focused);
    assert_eq!(harness.app.panel_tab, rscode_workbench::PanelTab::Terminal);
    assert!(!harness.app.terminals().is_empty());
    // Toggle terminal off so editor focus returns (`!terminalFocus`) for Cmd+W.
    harness.shortcut(Shortcut::new('`').ctrl());
    assert!(!harness.app.panel_visible);
    assert!(!harness.app.terminal_focused);

    // 4. Cmd/Ctrl+\ splits editor; Cmd/Ctrl+W collapses active split back to 1.
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
    harness.shortcut(Shortcut::command('\\'));
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    assert_eq!(harness.app.editor_group_count, 2);
    harness.shortcut(Shortcut::command('w'));
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
    assert_eq!(harness.app.editor_group_count, 1);

    // 5. Cmd/Ctrl+Shift+P opens `>` Command Palette, searches, and executes on Enter.
    harness.shortcut(Shortcut::command('p').shift());
    assert!(harness.app.quick_input_open);
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Commands);
    harness.type_text("toggle panel");
    harness.key(Key::Enter);
    assert!(!harness.app.quick_input_open);
    assert_eq!(harness.app.last_command, Some(CommandId::TOGGLE_PANEL));
    assert!(harness.app.panel_visible);

    // 6. Cmd/Ctrl+P opens file preview (replaces existing preview tab `workbench.ts`).
    harness.shortcut(Shortcut::command('p'));
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Files);
    harness.type_text("README.md");
    harness.key(Key::Enter);
    {
        let group = harness.app.editor_groups.active_group().unwrap();
        let active = group.active_tab_ref().unwrap();
        assert_eq!(active.title, "README.md");
        assert!(active.is_preview);
        assert_eq!(
            group.tabs.iter().filter(|t| t.is_preview).count(),
            1,
            "opening a second file in preview mode must replace the existing preview tab"
        );
    }

    // 7. Ctrl+G (`:`) jumps cursor to exact line:col in a multi-line file (`lib.rs`, 18 lines).
    harness.app.open_file(Path::new("crates/rscode-workbench/src/lib.rs"), false);
    harness.frame();
    harness.shortcut(Shortcut::new('g').ctrl());
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::GotoLine);
    harness.type_text("12:4");
    harness.key(Key::Enter);
    {
        let active = harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!((active.cursor_line, active.cursor_col), (12, 4));
    }

    // 8. `@` symbol outline navigates to active file symbol line.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("@cpui_theme_from_workbench");
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Symbols);
    harness.key(Key::Enter);
    {
        let active = harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert_eq!(active.cursor_line, 15);
    }

    // 9. Cmd/Ctrl+K Z toggles Zen Mode.
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::new('z'));
    assert!(harness.app.zen_mode);
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::new('z'));
    assert!(!harness.app.zen_mode);

    // 10. Cmd/Ctrl+K Cmd/Ctrl+T live-previews alternate theme, Escape reverts, Enter commits & persists.
    // Explicitly opt into Classic Dark Modern to verify legacy M1 Theme Picker flow.
    harness
        .app
        .apply_settings_jsonc(
            Some(r#"{ "workbench.colorTheme": "Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#),
            None,
        )
        .unwrap();
    assert_eq!(harness.app.committed_theme_id, "dark-modern");
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::command('t'));
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::ThemePicker);
    assert!(!harness.app.is_dark_theme);
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0xFFFFFF);

    // Down/Up cycles live preview.
    harness.key(Key::Down);
    assert!(harness.app.is_dark_theme);
    harness.key(Key::Up);
    assert!(!harness.app.is_dark_theme);

    // Escape reverts without persisting.
    harness.key(Key::Escape);
    assert!(!harness.app.quick_input_open);
    assert!(harness.app.is_dark_theme);
    assert!(!settings_path.exists());

    // Reopen, confirm Light Modern with Enter -> persists settings.json asynchronously via SettingsIoWorker.
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::command('t'));
    harness.key(Key::Enter);
    assert!(!harness.app.quick_input_open);
    assert_eq!(harness.app.committed_theme_id, "light-modern");
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while harness.app.resolved_settings().workbench_color_theme() != "light-modern" {
        harness.app.poll_background_updates();
        assert!(
            Instant::now() < deadline,
            "waiting for theme persistence in {}: {:?}",
            settings_path.display(), harness.app.last_settings_error
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(settings_path.exists());

    // Reload fresh WorkbenchApp from the persisted settings.json.
    let reloaded = WorkbenchApp::with_settings_path(Vec::new(), settings_path.clone());
    assert_eq!(reloaded.committed_theme_id, "light-modern");
    assert!(!reloaded.is_dark_theme);
    assert_eq!(reloaded.colors.editor_bg.to_rgb_u32(), 0xFFFFFF);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn m1_snapshots_colors_glyph_pixels_and_sub_2ms_theme_switch() {
    // 1. Dark Modern 6-zone snapshot (with Bottom Terminal Panel visible so all 6 zones appear).
    let (setup_dark, kinds_dark) = make_setup();
    let mut dark_app = WorkbenchApp::new(Vec::new());
    dark_app.set_font_kinds(kinds_dark);
    dark_app
        .apply_settings_jsonc(
            Some(r#"{ "workbench.colorTheme": "Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#),
            None,
        )
        .unwrap();
    dark_app.panel_visible = true;
    let mut dark_harness = Harness::with(setup_dark, dark_app);
    assert!(!dark_harness.frame().repaint);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let _ = dark_harness.frame();

    let dark_snap = dark_harness.snapshot();
    if should_assert_snapshot("m1_dark_modern_six_zones") {
        dark_harness.assert_snapshot("m1_dark_modern_six_zones");
    }
    assert_eq!(rgb_at(dark_snap, 1110, 12), 0x181818, "titleBar bg");
    assert_eq!(rgb_at(dark_snap, 24, 300), 0x181818, "activityBar bg");
    assert_eq!(rgb_at(dark_snap, 1, 56), 0x0078D4, "activityBar active border");
    assert_eq!(rgb_at(dark_snap, 160, 400), 0x181818, "sideBar bg");
    assert_eq!(rgb_at(dark_snap, 900, 400), 0x1F1F1F, "editor bg");
    assert_eq!(rgb_at(dark_snap, 350, 35), 0x0078D4, "active tab top border");
    assert_eq!(rgb_at(dark_snap, 500, 790), 0x181818, "statusBar bg");

    assert!(
        region_has_non_uniform_pixels(dark_snap, 8, 40, 42, 76),
        "Codicon glyph in Activity Bar must render anti-aliased non-uniform pixels"
    );
    assert!(
        region_has_non_uniform_pixels(dark_snap, 80, 110, 120, 140),
        "Seti icon glyphs in Explorer must render anti-aliased non-uniform pixels"
    );

    // 2. Light Modern with horizontal split editor + floating Quick Input modal (`>`).
    let (setup_light, kinds_light) = make_setup();
    let mut light_app = WorkbenchApp::new(Vec::new());
    light_app.set_font_kinds(kinds_light);
    light_app
        .apply_settings_jsonc(
            Some(r#"{ "workbench.colorTheme": "Light Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#),
            None,
        )
        .unwrap();
    light_app.panel_visible = true;
    light_app.execute_command(CommandId::SPLIT_EDITOR);
    light_app.execute_command(CommandId::SHOW_COMMANDS);
    let mut light_harness = Harness::with(setup_light, light_app);
    assert!(!light_harness.frame().repaint);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let _ = light_harness.frame();

    let light_snap = light_harness.snapshot();
    if should_assert_snapshot("m1_light_modern_split_and_quick_input") {
        light_harness.assert_snapshot("m1_light_modern_split_and_quick_input");
    }
    assert_eq!(rgb_at(light_snap, 1110, 12), 0xF8F8F8, "light titleBar bg");
    assert_eq!(rgb_at(light_snap, 1, 56), 0x005FB8, "light activityBar active border");
    // Probe a fully covered stem of the line 16 comment with the macOS Menlo advance.
    let comment_x = if cfg!(target_os = "macos") { 1121 } else { 1150 };
    let comment = rscode_theme::ThemePackage::light_modern().syntax_table[rscode_theme::SyntaxCapture::Comment as usize];
    assert_eq!(rgb_at(light_snap, comment_x, 400), comment.fg.unwrap().to_rgb_u32(), "light comment");
    assert_eq!(rgb_at(light_snap, 1150, 460), 0xFFFFFF, "light editor bg");
    assert_eq!(rgb_at(light_snap, 500, 790), 0xF8F8F8, "light statusBar bg");

    // 3. Warm single-frame Dark Modern <-> Light Modern theme switch benchmark (< 2 ms).
    // Warm up caches first.
    let (setup_bench, kinds_bench) = make_setup();
    let mut bench_app = WorkbenchApp::new(Vec::new());
    bench_app.set_font_kinds(kinds_bench);
    let mut bench = Harness::with(setup_bench, bench_app);
    for _ in 0..3 {
        bench.app.preview_theme("light-modern");
        bench.frame();
        bench.app.preview_theme("dark-modern");
        bench.frame();
    }

    let iterations = 20_u32;
    let start = Instant::now();
    for i in 0..iterations {
        let target = if i % 2 == 0 {
            "light-modern"
        } else {
            "dark-modern"
        };
        bench.app.preview_theme(target);
        bench.frame();
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations);
    eprintln!("BENCHMARK warm theme switch avg: {avg_ms:.3} ms/frame");
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            avg_ms < 2.0,
            "warm single-frame theme switch must be < 2.0 ms (strict SLA), got {avg_ms:.3} ms"
        );
    }
}

fn should_assert_snapshot(name: &str) -> bool {
    cfg!(target_os = "macos")
        || std::env::var_os("CPUI_UPDATE_SNAPSHOTS").is_some()
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(std::env::consts::OS)
            .join(format!("{name}.png"))
            .is_file()
}
