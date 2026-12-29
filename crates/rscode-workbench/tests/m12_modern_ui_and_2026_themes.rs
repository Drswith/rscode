//! End-to-end integration tests & 6-cell visual regression matrix for `DRS-317` (`M12 [V2.3]`):
//! - Default `Dark 2026` + `Modern default` startup flip
//! - 6-cell matrix: (`Modern default`, `Modern compact`, `Classic`) × (`Dark 2026`, `Light 2026`)
//! - Exact `Dark 2026` / `Light 2026` surface, trough, shell backdrop, and border pixel checks
//! - `"pill"` vs `"connected"` tabs & `workbench.editor.tabActionReserveSpace`
//! - Compact Activity Bar (`48px -> 36px`)
//! - `WorkbenchSash` drag + double-click reset (at both `spacing = 4` and `spacing = 0`)
//! - Live `workbench.colorCustomizations` & `editor.tokenColorCustomizations` overlay & revert

use std::path::Path;

use cpui_test::{Harness, Setup};
use rscode_syntax::CaptureStyleId;
use rscode_workbench::{
    DEFAULT_PANEL_HEIGHT, DEFAULT_SIDE_BAR_WIDTH, EditorTabStyle, PanelTab, ShellMode,
    WorkbenchApp, WorkbenchFontKinds,
};

fn make_setup() -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn rgb_at(snap: &cpui::Snapshot, x: u32, y: u32) -> u32 {
    snap.pixels[(y * snap.width + x) as usize] & 0x00FF_FFFF
}

fn should_assert_snapshot(name: &str) -> bool {
    cfg!(target_os = "macos")
        || std::env::var_os("CPUI_UPDATE_SNAPSHOTS").is_some()
        || Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(std::env::consts::OS)
            .join(format!("{name}.png"))
            .exists()
}

fn build_app_for_cell(kinds: WorkbenchFontKinds, jsonc: &str) -> WorkbenchApp {
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(Some(jsonc), None).unwrap();
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    app.panel_height = 240.0;
    app
}

#[test]
fn m12_defaults_to_dark_2026_and_modern_default_shell() {
    let app = WorkbenchApp::new(Vec::new());
    assert_eq!(app.active_theme_id, "dark-2026");
    assert_eq!(app.committed_theme_id, "dark-2026");
    assert!(app.is_dark_theme);
    assert_eq!(app.colors.editor_bg.to_rgb_u32(), 0x121314);
    assert_eq!(app.colors.side_bar_bg.to_rgb_u32(), 0x191A1B);
    assert_eq!(app.colors.connected_tabs_bg.to_rgb_u32(), 0x202122);

    let m = app.shell_metrics();
    assert_eq!(m.mode, ShellMode::ModernDefault);
    assert_eq!(m.corner_radius, 8.0);
    assert_eq!(m.spacing, 4.0);
    assert_eq!(m.tab_style, EditorTabStyle::Connected);
    assert!(!m.tab_action_reserve_space);
    assert!(!m.uppercase_view_headers);
    assert!(!m.activity_bar_compact);
    assert_eq!(m.activity_bar_width(), 44.0);
}

#[test]
fn m12_six_cell_visual_regression_matrix() {
    let cells = [
        (
            "m12_modern_default_dark_2026",
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default", "editor.fontSize": 13 }"#,
            ShellMode::ModernDefault,
            true,
        ),
        (
            "m12_modern_default_light_2026",
            r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default", "editor.fontSize": 13 }"#,
            ShellMode::ModernDefault,
            false,
        ),
        (
            "m12_modern_compact_dark_2026",
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "window.density.layout": "compact", "editor.fontSize": 13 }"#,
            ShellMode::ModernCompact,
            true,
        ),
        (
            "m12_modern_compact_light_2026",
            r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "compact", "editor.fontSize": 13 }"#,
            ShellMode::ModernCompact,
            false,
        ),
        (
            "m12_classic_dark_2026",
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#,
            ShellMode::Classic,
            true,
        ),
        (
            "m12_classic_light_2026",
            r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#,
            ShellMode::Classic,
            false,
        ),
    ];

    for (snap_name, jsonc, expected_mode, is_dark) in cells {
        let (setup, kinds) = make_setup();
        let app = build_app_for_cell(kinds, jsonc);
        assert_eq!(app.shell_metrics().mode, expected_mode, "{snap_name}");
        let expected_shell_bg = app.colors.shell_bg.to_rgb_u32();
        let expected_editor_bg = if is_dark { 0x121314 } else { 0xFFFFFF };
        let expected_sidebar_bg = if is_dark { 0x191A1B } else { 0xFAFAFD };
        let expected_trough_bg = if is_dark { 0x202122 } else { 0xF0F0F3 };

        let mut harness = Harness::with(setup, app);
        let out = harness.frame();
        assert!(!out.repaint, "{snap_name} must settle with repaint=false");
        // Wait for off-thread editor glyph atlas (`decorations::load`) to settle deterministically.
        std::thread::sleep(std::time::Duration::from_millis(400));
        let _ = harness.frame();
        let snap = harness.snapshot();

        if should_assert_snapshot(snap_name) {
            harness.assert_snapshot(snap_name);
        }

        // Core 2026 editor & sidebar inversion checks across all 6 cells.
        assert_eq!(
            rgb_at(snap, 900, 320),
            expected_editor_bg,
            "{snap_name} editor bg"
        );
        assert_eq!(
            rgb_at(snap, 160, 400),
            expected_sidebar_bg,
            "{snap_name} sidebar bg"
        );

        match expected_mode {
            ShellMode::ModernDefault => {
                // Title bar uses live Electron `titleBar.activeBackground` (exact #191A1B / #FAFAFD).
                let expected_title_bg = harness.app.colors.title_bar_bg.to_rgb_u32();
                assert_eq!(
                    rgb_at(snap, 1110, 12),
                    expected_title_bg,
                    "{snap_name} titleBar bg"
                );
                let expected_status_bg = harness.app.colors.status_bar_bg.to_rgb_u32();
                assert_eq!(
                    rgb_at(snap, 1000, 790),
                    expected_status_bg,
                    "{snap_name} statusBar bg"
                );
                // Side bar (48..348) -> gap (348..352) -> editor (352..).
                assert_eq!(
                    rgb_at(snap, 350, 160),
                    expected_shell_bg,
                    "{snap_name} vertical card gap between sidebar and editor"
                );
                // Connected tab trough sits on the right side of the editor tab bar.
                assert_eq!(
                    rgb_at(snap, 1050, 50),
                    expected_trough_bg,
                    "{snap_name} connected tabs trough bg"
                );
                // No hard 1px border under 35px title bar (y=34 is uniform titleBar bg).
                assert_eq!(
                    rgb_at(snap, 200, 34),
                    expected_title_bg,
                    "{snap_name} no hard border below titleBar"
                );
            }
            ShellMode::ModernCompact => {
                assert_eq!(
                    rgb_at(snap, 1110, 12),
                    expected_sidebar_bg,
                    "{snap_name} compact titleBar bg"
                );
                assert_eq!(
                    rgb_at(snap, 1050, 50),
                    expected_trough_bg,
                    "{snap_name} compact connected tabs trough bg"
                );
            }
            ShellMode::Classic => {
                // Classic retains hard 1px title bar border at y=34 and active 2px activity bar edge.
                let expected_title_border = harness.app.colors.title_bar_border.to_rgb_u32();
                assert_eq!(
                    rgb_at(snap, 200, 34),
                    expected_title_border,
                    "{snap_name} classic 1px titleBar border"
                );
                let expected_ab_border = harness.app.colors.activity_bar_active_border.to_rgb_u32();
                assert_eq!(
                    rgb_at(snap, 1, 56),
                    expected_ab_border,
                    "{snap_name} classic 2px active activityBar border"
                );
            }
        }
    }
}

#[test]
fn m12_pill_tabs_reserve_space_and_compact_activity_bar() {
    let (setup_conn, kinds_conn) = make_setup();
    let app_conn = build_app_for_cell(
        kinds_conn,
        r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUIEditorTabStyle": "connected" }"#,
    );
    let mut h_conn = Harness::with(setup_conn, app_conn);
    assert!(!h_conn.frame().repaint);
    let snap_conn = h_conn.snapshot().pixels.clone();

    let (setup_pill, kinds_pill) = make_setup();
    let app_pill = build_app_for_cell(
        kinds_pill,
        r#"{
            "workbench.colorTheme": "Dark 2026",
            "workbench.experimental.modernUIEditorTabStyle": "pill",
            "workbench.editor.tabActionReserveSpace": true
        }"#,
    );
    assert_eq!(app_pill.shell_metrics().tab_style, EditorTabStyle::Pill);
    assert!(app_pill.shell_metrics().tab_action_reserve_space);
    let mut h_pill = Harness::with(setup_pill, app_pill);
    assert!(!h_pill.frame().repaint);
    let snap_pill = h_pill.snapshot().pixels.clone();
    assert_ne!(snap_conn, snap_pill, "pill tabs must visually differ from connected tabs");

    // Compact Activity Bar narrows width from 48 -> 36 and paints rounded active chip.
    let (setup_cmp, kinds_cmp) = make_setup();
    let app_cmp = build_app_for_cell(
        kinds_cmp,
        r#"{ "workbench.colorTheme": "Dark 2026", "workbench.activityBar.compact": true }"#,
    );
    assert!(app_cmp.shell_metrics().activity_bar_compact);
    assert_eq!(app_cmp.shell_metrics().activity_bar_width(), 36.0);
    let mut h_cmp = Harness::with(setup_cmp, app_cmp);
    assert!(!h_cmp.frame().repaint);
    let cmp_snap = h_cmp.snapshot();
    // Side bar starts at x=36 in compact Activity Bar mode (vs x=48 in default).
    assert_eq!(
        rgb_at(cmp_snap, 44, 400),
        0x191A1B,
        "sideBar must shift left when activityBar.compact = true"
    );
}

#[test]
fn m12_workbench_sash_drag_and_double_click_reset() {
    // 1. Modern default (spacing = 4): drag SideBar sash right, double-click resets to 300.0.
    let (setup, kinds) = make_setup();
    let mut app = build_app_for_cell(
        kinds,
        r#"{ "workbench.colorTheme": "Dark 2026", "window.density.layout": "default" }"#,
    );
    app.panel_height = DEFAULT_PANEL_HEIGHT;
    let mut harness = Harness::with(setup, app);
    harness.frame();
    assert_eq!(harness.app.side_bar_width, DEFAULT_SIDE_BAR_WIDTH);
    assert_eq!(harness.app.panel_height, DEFAULT_PANEL_HEIGHT);

    // SideBar seam sits at x = 4 (outer pad) + 44 (modern activity) + 300 (sidebar) + 2 (gap center) = 350.
    harness.drag_at((350.0, 300.0), (420.0, 300.0));
    harness.frame();
    assert!(
        harness.app.side_bar_width > 340.0,
        "expected SideBar sash drag to widen sidebar, got {}",
        harness.app.side_bar_width
    );

    // Double-click the moved seam resets SideBar width back to 300.0.
    let moved_seam = 4.0 + 44.0 + harness.app.side_bar_width + 2.0;
    harness.click_at((moved_seam, 300.0));
    harness.click_at((moved_seam, 300.0));
    harness.frame();
    assert_eq!(
        harness.app.side_bar_width, DEFAULT_SIDE_BAR_WIDTH,
        "double-click on SideBar sash must reset width to default 300.0"
    );

    // Panel seam sits at y = 35 (title) + (800 - 35 - 28 - 4 - 300 - 4) + 2 = 466.
    harness.drag_at((800.0, 466.0), (800.0, 396.0));
    harness.frame();
    assert!(
        harness.app.panel_height > 340.0,
        "expected Panel sash drag up to increase height, got {}",
        harness.app.panel_height
    );

    let moved_panel_seam = 35.0 + (800.0 - 35.0 - 28.0 - 4.0 - harness.app.panel_height - 4.0) + 2.0;
    harness.click_at((800.0, moved_panel_seam));
    harness.click_at((800.0, moved_panel_seam));
    harness.frame();
    assert_eq!(
        harness.app.panel_height, DEFAULT_PANEL_HEIGHT,
        "double-click on Panel sash must reset height to default 300.0"
    );

    // 2. Modern compact (spacing = 0): sash still provides >= 8px hit target!
    let (setup_c, kinds_c) = make_setup();
    let app_c = build_app_for_cell(
        kinds_c,
        r#"{ "workbench.colorTheme": "Dark 2026", "window.density.layout": "compact" }"#,
    );
    let mut h_c = Harness::with(setup_c, app_c);
    h_c.frame();
    let seam = h_c.app.last_layout.primary_sash.unwrap().x;
    assert_eq!(seam, 340.0);
    h_c.drag_at((seam, 300.0), (seam + 50.0, 300.0));
    h_c.frame();
    assert!(
        h_c.app.side_bar_width > 330.0,
        "compact 0-spacing sash must remain draggable, got {}",
        h_c.app.side_bar_width
    );
}

#[test]
fn m12_color_and_token_customizations_overlay_live_and_revert() {
    let (setup, kinds) = make_setup();
    let app = build_app_for_cell(
        kinds,
        r##"{
            "workbench.colorTheme": "Dark 2026",
            "workbench.colorCustomizations": {
                "editor.background": "#102030",
                "[Dark 2026]": {
                    "sideBar.background": "#223344"
                }
            },
            "editor.tokenColorCustomizations": {
                "comments": "#FF00AA"
            }
        }"##,
    );
    assert_eq!(app.colors.editor_bg.to_rgb_u32(), 0x102030);
    assert_eq!(app.colors.side_bar_bg.to_rgb_u32(), 0x223344);
    let comment_style = app
        .active_theme()
        .style_for(CaptureStyleId(rscode_theme::SyntaxCapture::Comment as u16));
    assert_eq!(
        comment_style.fg.map(|c| c.to_rgb_u32()),
        Some(0xFF00AA),
        "tokenColorCustomizations must overlay comment foreground live"
    );

    let mut harness = Harness::with(setup, app);
    assert!(!harness.frame().repaint);
    let snap = harness.snapshot();
    assert_eq!(rgb_at(snap, 900, 320), 0x102030);
    assert_eq!(rgb_at(snap, 160, 400), 0x223344);

    // Clearing customizations reverts cleanly back to canonical Dark 2026 tokens.
    harness
        .app
        .apply_settings_jsonc(Some(r#"{ "workbench.colorTheme": "Dark 2026" }"#), None)
        .unwrap();
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0x121314);
    assert_eq!(harness.app.colors.side_bar_bg.to_rgb_u32(), 0x191A1B);

    // Removing `"workbench.colorTheme"` override from settings hot-reverts back to default Dark 2026.
    harness
        .app
        .apply_settings_jsonc(Some(r#"{ "workbench.colorTheme": "Light 2026" }"#), None)
        .unwrap();
    assert_eq!(harness.app.active_theme_id, "light-2026");
    harness.app.apply_settings_jsonc(Some("{}"), None).unwrap();
    assert_eq!(harness.app.active_theme_id, "dark-2026");
    assert_eq!(harness.app.committed_theme_id, "dark-2026");
}

#[test]
fn m12_hover_reveals_and_closes_inactive_clean_tab_without_flicker() {
    let (setup, kinds) = make_setup();
    let app = build_app_for_cell(
        kinds,
        r#"{
            "workbench.colorTheme": "Dark 2026",
            "workbench.experimental.modernUI": true,
            "workbench.editor.tabActionReserveSpace": false
        }"#,
    );
    let mut harness = Harness::with(setup, app);
    assert!(!harness.frame().repaint);
    assert_eq!(
        harness.app.editor_groups.active_group().unwrap().tabs.len(),
        3
    );

    // Locate inactive clean tab `workbench.ts` via accessibility rect so coordinates are
    // 100% independent of OS font metrics (macOS / Linux / Windows).
    let tab_label_rect = harness
        .all(cpui_test::Role::Label)
        .into_iter()
        .find(|el| el.name() == Some("workbench.ts") && el.rect().y < 80.0)
        .expect("must find workbench.ts tab label in editor tab bar")
        .rect();
    let tab_cy = tab_label_rect.y + tab_label_rect.h * 0.5;
    let tab_pos = (tab_label_rect.x + tab_label_rect.w * 0.5, tab_cy);
    let close_x0 = (tab_label_rect.x + tab_label_rect.w + 6.0).floor() as u32;
    let close_x1 = (tab_label_rect.x + tab_label_rect.w + 24.0).ceil() as u32;
    let close_center = (tab_label_rect.x + tab_label_rect.w + 15.0, tab_cy);
    let close_y0 = (tab_cy - 9.0).floor() as u32;
    let close_y1 = (tab_cy + 9.0).ceil() as u32;
    let before = harness.snapshot().pixels.clone();

    // Hovering inactive clean tab must request repaint on transition to reveal `×`, then settle.
    let out1 = harness.move_to(tab_pos);
    assert!(
        out1.repaint,
        "hovering inactive clean tab with tabActionReserveSpace=false must request repaint to reveal ×"
    );
    let out2 = harness.frame();
    assert!(!out2.repaint, "hovered tab must settle with repaint=false");
    let revealed = harness.snapshot();
    assert_ne!(
        before, revealed.pixels,
        "hovering inactive clean tab must visually reveal the close button"
    );

    // Verify revealed `×` glyph pixels actually appeared inside the 18x18 `close_r` slot.
    let before_snap = cpui::Snapshot {
        width: revealed.width,
        height: revealed.height,
        pixels: before,
    };
    let mut revealed_glyph_px = 0_usize;
    for y in close_y0..=close_y1 {
        for x in close_x0..=close_x1 {
            let rgb = rgb_at(revealed, x, y);
            let old = rgb_at(&before_snap, x, y);
            if rgb != old && ((rgb >> 16) & 0xFF) >= 0x55 {
                revealed_glyph_px += 1;
            }
        }
    }
    assert!(
        revealed_glyph_px >= 2,
        "must detect revealed close × glyph inside close slot x={close_x0}..={close_x1} (got {revealed_glyph_px}px)"
    );

    // Moving onto the inner `×` must keep it visible (no vanish/flicker) and still settle.
    let _ = harness.move_to(close_center);
    let settled_on_close = harness.frame();
    assert!(!settled_on_close.repaint);
    let on_close_snap = harness.snapshot();
    let mut glyph_still_present = false;
    for y in close_y0..=close_y1 {
        for x in close_x0..=close_x1 {
            let rgb = rgb_at(on_close_snap, x, y);
            if ((rgb >> 16) & 0xFF) >= 0x55 {
                glyph_still_present = true;
            }
        }
    }
    assert!(
        glyph_still_present,
        "close × at {close_center:?} must stay visible when pointer moves directly onto it"
    );

    // Clicking `×` closes `workbench.ts` (3 -> 2 tabs) while keeping `lib.rs` active.
    harness.click_at(close_center);
    harness.frame();
    let group = harness.app.editor_groups.active_group().unwrap();
    assert_eq!(
        group.tabs.len(),
        2,
        "clicking revealed × at {close_center:?} (tab_label={tab_label_rect:?}) must close workbench.ts"
    );
    assert_eq!(group.active_tab_ref().unwrap().title, "lib.rs");
}
