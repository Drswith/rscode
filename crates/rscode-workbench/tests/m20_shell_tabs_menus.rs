//! Headless verification suite for `DRS-342` (`M20 [V3.1]` Wave 2):
//! 1. Modern UI Connected Tabs (external rail, bottomless active tab, concave shoulders, Classic `activeBorderTop`).
//! 2. Modern Activity Bar `1px` rounded vertical card border pixels.
//! 3. Title Bar button `MouseDown` pressed fill (`toolbar.activeBackground`).
//! 4. Right-click Title Bar blank & layout controls opening `TitleBarContext` and toggling `Command Center` / `Menu Bar`.
//! 5. `VscFloatingMenu` full-bleed separator (`menu_w - 2px`), `250ms` submenu hover delay, and diagonal Safe-Triangle corridor.

use std::path::PathBuf;
use std::time::Duration;

use cpui::{Key, Rect, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{Rgba8, ThemePackage};
use rscode_workbench::WorkbenchApp;
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::vsc_ui::floating_menu::{
    SUBMENU_HOVER_DELAY, active_menu_rect, active_submenu_rect, point_in_safe_triangle,
    reset_floating_menu_state,
};

fn make_app(settings_json: &str, workspace_paths: Vec<PathBuf>) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::new(workspace_paths);
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(Some(settings_json), None)
        .expect("apply settings");
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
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

fn prepare_workspace(files: &[(&str, &str)]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m20_tabs_test");
    let _ = std::fs::create_dir_all(&root);
    for (rel, content) in files {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&full, content);
    }
    root
}

fn sample_rgb(snap: &Snapshot, x: f32, y: f32) -> Rgba8 {
    let px = (x.round() as isize).clamp(0, snap.width as isize - 1) as u32;
    let py = (y.round() as isize).clamp(0, snap.height as isize - 1) as u32;
    let rgb = snap.pixels[(py * snap.width + px) as usize] & 0x00FF_FFFF;
    Rgba8::rgb(rgb)
}

fn channel_diff(a: Rgba8, b: Rgba8) -> u8 {
    a.r.abs_diff(b.r)
        .max(a.g.abs_diff(b.g))
        .max(a.b.abs_diff(b.b))
}

fn find_label_in_rect(
    h: &Harness<WorkbenchApp>,
    rect: Rect,
    text: &str,
) -> Option<cpui_test::Element> {
    h.all(Role::Label).into_iter().find(|e| {
        e.name() == Some(text) && {
            let (cx, cy) = e.center();
            rect.contains(cx, cy)
        }
    })
}

fn open_tabs(h: &mut Harness<WorkbenchApp>, rel_paths: &[&str]) {
    for rel in rel_paths {
        let _ = h.app.open_file(&PathBuf::from(rel), false);
    }
    if let Some(g) = h.app.editor_groups.active_group_mut() {
        g.active_tab = 0;
    }
    h.settle();
}

const DARK_2026_JSON: &str = r#"{
    "workbench.colorTheme": "Dark 2026",
    "workbench.experimental.modernUI": true,
    "window.density.layout": "default"
}"#;
const LIGHT_2026_JSON: &str = r#"{
    "workbench.colorTheme": "Light 2026",
    "workbench.experimental.modernUI": true,
    "window.density.layout": "default"
}"#;
const CLASSIC_DARK_JSON: &str = r#"{
    "workbench.colorTheme": "Dark Modern",
    "workbench.experimental.modernUI": false
}"#;

#[test]
fn tab_titles_with_spaces_stay_on_one_line_in_preview_and_regular_tabs() {
    let mut h = make_app(DARK_2026_JSON, vec![]);
    for (name, preview) in [("Some regular file.ts", false), ("lib.rs (Working Tree)", true)] {
        h.app.open_memory_buffer(name.into(), "", preview);
        h.settle();
    }
    let editor = h.app.last_layout.editor_rect;
    for name in ["lib.rs (Working Tree)", "Some regular file.ts"] {
        let label = find_label_in_rect(&h, editor, name).expect("full accessible tab name");
        let rect = label.rect();
        assert!(rect.y < editor.y + 33. && rect.h <= 22., "{name}: {rect:?}");
    }
}

#[test]
fn modern_connected_tabs_bottomless_shoulders_and_classic_top_border() {
    let ws = prepare_workspace(&[
        ("src/app.ts", "export const x = 1;\n"),
        ("README.md", "# Hello\n"),
    ]);
    let dark_colors = ThemePackage::dark_2026().colors;
    let mut h = make_app(DARK_2026_JSON, vec![ws.clone()]);
    open_tabs(&mut h, &["src/app.ts", "README.md"]);

    let er = h.app.last_layout.editor_rect;
    let snap = h.snapshot();
    // External rail immediately above editor card (`title_bar_bg`: #191A1B Dark 2026).
    let above_card = sample_rgb(snap, er.x + 80.0, er.y - 2.0);
    assert!(
        channel_diff(above_card, dark_colors.title_bar_bg) <= 2,
        "external rail above card should be title_bar_bg {:?}, got {:?}",
        dark_colors.title_bar_bg,
        above_card
    );

    // Find active tab label center & bottom edge inside editor card (31px tab bar).
    let active_lbl = find_label_in_rect(&h, er, "app.ts").expect("active tab app.ts");
    let (ax, _) = active_lbl.center();
    let rail_x = er.x + er.w - 80.0;
    let tab_bottom_y = (28..35)
        .map(|dy| er.y + dy as f32)
        .find(|&y| channel_diff(sample_rgb(snap, rail_x, y), dark_colors.card_border) <= 3)
        .unwrap_or(er.y + 30.0);
    let under_active = sample_rgb(snap, ax, tab_bottom_y);
    assert!(
        channel_diff(under_active, dark_colors.editor_bg) <= 2,
        "active connected tab must have 0px bottom border (editor_bg {:?}), got {:?} at ({ax}, {tab_bottom_y})",
        dark_colors.editor_bg,
        under_active
    );

    // Empty rail to the right of inactive tabs must show connected_tabs_bg and 1px card_border bottom.
    let rail_fill = sample_rgb(snap, rail_x, er.y + 15.0);
    assert!(
        channel_diff(rail_fill, dark_colors.connected_tabs_bg) <= 3,
        "inactive rail interior should match connected_tabs_bg {:?}, got {:?}",
        dark_colors.connected_tabs_bg,
        rail_fill
    );
    let rail_bottom = sample_rgb(snap, rail_x, tab_bottom_y);
    assert!(
        channel_diff(rail_bottom, dark_colors.card_border) <= 3,
        "inactive rail bottom must have 1px card_border {:?}, got {:?} at y={tab_bottom_y} (er.y={})",
        dark_colors.card_border,
        rail_bottom,
        er.y
    );

    // Locate the real vertical 1px `card_border` divider separating the active tab from the
    // inactive rail across a 15px vertical span (immune to anti-aliased glyph pixels near `×`),
    // then assert the concave shoulder arc bridges straight vertical -> straight horizontal border.
    let inactive_lbl = find_label_in_rect(&h, er, "README.md").expect("inactive tab README.md");
    let search_start = (ax + 10.0).round() as usize;
    let search_end = (inactive_lbl.rect().x).round() as usize;
    let div_x = (search_start..search_end).find(|&sx| {
        (8..=22).all(|dy| {
            let y = er.y + dy as f32;
            channel_diff(sample_rgb(snap, sx as f32, y), dark_colors.card_border) <= 3
                && channel_diff(
                    sample_rgb(snap, sx as f32 + 1.0, y),
                    dark_colors.connected_tabs_bg,
                ) <= 3
        })
    });
    let dx = div_x.expect("15px solid vertical card_border divider between active tab and rail") as f32;
    assert!(
        channel_diff(sample_rgb(snap, dx, tab_bottom_y - 6.0), dark_colors.card_border) <= 3,
        "vertical border should reach top of concave shoulder at ({dx}, {})",
        tab_bottom_y - 6.0
    );
    let shoulder_hits = (0..6)
        .flat_map(|ox| (0..6).map(move |oy| (dx + ox as f32, tab_bottom_y - 5.0 + oy as f32)))
        .filter(|&(sx, sy)| {
            let p = sample_rgb(snap, sx, sy);
            channel_diff(p, dark_colors.editor_bg) > 1
                && channel_diff(p, dark_colors.connected_tabs_bg) > 1
        })
        .count();
    assert!(
        shoulder_hits >= 5,
        "expected crisp concave shoulder arc pixels near ({dx}, {tab_bottom_y}), got {shoulder_hits}"
    );
    assert!(
        channel_diff(sample_rgb(snap, dx + 6.0, tab_bottom_y), dark_colors.card_border) <= 3,
        "horizontal bottom border should resume after concave shoulder at ({}, {tab_bottom_y})",
        dx + 6.0
    );

    // Light 2026 sanity check.
    let light_colors = ThemePackage::light_2026().colors;
    let mut hl = make_app(LIGHT_2026_JSON, vec![ws.clone()]);
    open_tabs(&mut hl, &["src/app.ts", "README.md"]);
    let ler = hl.app.last_layout.editor_rect;
    let lsnap = hl.snapshot();
    assert!(
        channel_diff(
            sample_rgb(lsnap, ler.x + 80.0, ler.y - 2.0),
            light_colors.title_bar_bg
        ) <= 2,
        "light 2026 external rail mismatch"
    );
    let l_active = find_label_in_rect(&hl, ler, "app.ts").expect("light active tab");
    let l_rail_x = ler.x + ler.w - 80.0;
    let l_bottom_y = (28..35)
        .map(|dy| ler.y + dy as f32)
        .find(|&y| channel_diff(sample_rgb(lsnap, l_rail_x, y), light_colors.card_border) <= 3)
        .unwrap_or(ler.y + 30.0);
    assert!(
        channel_diff(
            sample_rgb(lsnap, l_active.center().0, l_bottom_y),
            light_colors.editor_bg
        ) <= 2,
        "light 2026 active tab must be bottomless"
    );

    // Classic mode preserves 1px activeBorderTop indicator matching live Electron `02_01`.
    let dm_colors = ThemePackage::dark_modern().colors;
    let mut hc = make_app(CLASSIC_DARK_JSON, vec![ws]);
    open_tabs(&mut hc, &["src/app.ts", "README.md"]);
    let cer = hc.app.last_layout.editor_rect;
    let csnap = hc.snapshot();
    let c_active = find_label_in_rect(&hc, cer, "app.ts").expect("classic active tab");
    let top_accent = sample_rgb(csnap, c_active.center().0, cer.y);
    assert!(
        channel_diff(top_accent, dm_colors.tab_active_border_top) <= 3,
        "classic mode must keep activeBorderTop {:?}, got {:?}",
        dm_colors.tab_active_border_top,
        top_accent
    );
}

#[test]
fn modern_activity_bar_renders_1px_rounded_card_border() {
    for (settings_json, pkg, name) in [
        (DARK_2026_JSON, ThemePackage::dark_2026(), "dark_2026"),
        (LIGHT_2026_JSON, ThemePackage::light_2026(), "light_2026"),
    ] {
        let colors = pkg.colors;
        let h = make_app(settings_json, Vec::new());
        let ab = h.app.last_layout.activity_bar_rect.expect("activity bar rect");
        let snap = h.snapshot();

        let left = sample_rgb(snap, ab.x, ab.y + ab.h * 0.5);
        let right = sample_rgb(snap, ab.x + ab.w - 1.0, ab.y + ab.h * 0.5);
        let top = sample_rgb(snap, ab.x + ab.w * 0.5, ab.y);
        let bottom = sample_rgb(snap, ab.x + ab.w * 0.5, ab.y + ab.h - 1.0);
        for (edge, px) in [("left", left), ("right", right), ("top", top), ("bottom", bottom)] {
            assert!(
                channel_diff(px, colors.card_border) <= 3,
                "{name} activity bar {edge} edge should be card_border {:?}, got {:?}",
                colors.card_border,
                px
            );
        }
        // Very top-left corner pixel must be shell_bg (rounded card clipping).
        let corner = sample_rgb(snap, ab.x, ab.y);
        assert!(
            channel_diff(corner, colors.shell_bg) <= 2,
            "{name} activity bar rounded corner should show shell_bg {:?}, got {:?}",
            colors.shell_bg,
            corner
        );
    }
}

#[test]
fn title_bar_layout_button_mousedown_shows_pressed_active_bg() {
    let colors = ThemePackage::dark_2026().colors;
    let mut h = make_app(DARK_2026_JSON, Vec::new());
    let tb = h.app.last_layout.title_bar_rect.expect("title bar rect");
    // Rightmost layout control button sits at right_pad=12, width=22 -> center at x = tb.x + tb.w - 23.
    let btn_pt = (tb.x + tb.w - 23.0, tb.y + tb.h * 0.5);
    let sample_pt = (btn_pt.0 + 8.0, btn_pt.1 - 8.0);

    let idle_px = sample_rgb(h.snapshot(), sample_pt.0, sample_pt.1);
    h.move_to(btn_pt);
    h.frame();
    let hover_px = sample_rgb(h.snapshot(), sample_pt.0, sample_pt.1);

    h.press_at(btn_pt);
    h.frame();
    let pressed_px = sample_rgb(h.snapshot(), sample_pt.0, sample_pt.1);
    h.release();
    h.frame();

    // Expected alpha blend of toolbar.activeBackground over title_bar_bg.
    let ab = colors.button.toolbar_active_background;
    let a = ab.alpha_f32();
    let exp = Rgba8::rgba(
        ((ab.r as f32 * a + colors.title_bar_bg.r as f32 * (1.0 - a)).round() as u32) << 24
            | ((ab.g as f32 * a + colors.title_bar_bg.g as f32 * (1.0 - a)).round() as u32) << 16
            | ((ab.b as f32 * a + colors.title_bar_bg.b as f32 * (1.0 - a)).round() as u32) << 8
            | 0xFF,
    );
    assert_ne!(idle_px, pressed_px, "pressed button must visibly change from idle");
    assert_ne!(hover_px, pressed_px, "pressed button must visibly differ from hover");
    assert!(
        channel_diff(pressed_px, exp) <= 6,
        "pressed button fill {:?} should match blended toolbar.activeBackground {:?} (idle={idle_px:?}, hover={hover_px:?})",
        pressed_px,
        exp
    );
}

#[test]
fn title_bar_right_click_opens_context_menu_and_toggles_command_center() {
    reset_floating_menu_state();
    let mut h = make_app(DARK_2026_JSON, Vec::new());
    let tb = h.app.last_layout.title_bar_rect.expect("title bar rect");
    assert!(h.app.window_command_center);

    // Right-click blank Title Bar space left of Command Center.
    h.secondary_click_at((tb.x + 120.0, tb.y + tb.h * 0.5));
    h.frame();
    let mr = active_menu_rect().expect("TitleBarContext should open on blank right-click");
    let cc_item = find_label_in_rect(&h, mr, "Command Center").expect("Command Center item");
    assert!(find_label_in_rect(&h, mr, "Layout Controls").is_some());
    assert!(find_label_in_rect(&h, mr, "Menu Bar").is_some());

    // Toggle Command Center off.
    h.click_at(cc_item.center());
    h.frame();
    assert!(!h.app.window_command_center, "Command Center toggle must flip state off");
    assert!(h.app.last_command_center_rect.is_none());

    // Right-click rightmost layout control button to reopen TitleBarContext and toggle back on.
    h.secondary_click_at((tb.x + tb.w - 23.0, tb.y + tb.h * 0.5));
    h.frame();
    let mr2 = active_menu_rect().expect("TitleBarContext should open on layout control right-click");
    let cc_item2 = find_label_in_rect(&h, mr2, "Command Center").expect("Command Center item");
    h.click_at(cc_item2.center());
    h.frame();
    assert!(h.app.window_command_center, "Command Center toggle must flip state back on");

    // Toggle Menu Bar visibility via TitleBarContext.
    h.app.menu_bar_visibility = MenuBarVisibility::Classic;
    h.secondary_click_at((tb.x + 120.0, tb.y + tb.h * 0.5));
    h.frame();
    let mr3 = active_menu_rect().expect("TitleBarContext menu");
    let mb_item = find_label_in_rect(&h, mr3, "Menu Bar").expect("Menu Bar item");
    h.click_at(mb_item.center());
    h.frame();
    assert_eq!(h.app.menu_bar_visibility, MenuBarVisibility::Hidden);
    let _ = h.key(Key::Escape);
}

#[test]
fn floating_menu_full_bleed_separator_250ms_submenu_and_safe_triangle() {
    reset_floating_menu_state();
    // Direct geometry check of Safe-Triangle corridor math.
    let sub = Rect::new(220.0, 100.0, 160.0, 180.0);
    assert!(point_in_safe_triangle((190.0, 160.0), (140.0, 115.0), sub));
    assert!(point_in_safe_triangle((210.0, 220.0), (140.0, 115.0), sub));
    assert!(!point_in_safe_triangle((150.0, 60.0), (140.0, 115.0), sub));
    assert!(!point_in_safe_triangle((150.0, 260.0), (140.0, 115.0), sub));

    let colors = ThemePackage::dark_2026().colors;
    let mut h = make_app(DARK_2026_JSON, Vec::new());
    let ab = h.app.last_layout.activity_bar_rect.expect("activity bar rect");
    // Open Manage Gear menu (bottom-left of Activity Bar) which has separators AND "Themes" submenu.
    h.click_at((ab.x + ab.w * 0.5, ab.y + ab.h - 24.0));
    h.frame();
    let mr = active_menu_rect().expect("Manage Gear floating menu");
    let snap = h.snapshot();

    // Find full-bleed separator row and assert menu.separatorBackground reaches within 1px of both borders.
    let mut found_full_bleed = false;
    let y0 = (mr.y + 4.0).round() as usize;
    let y1 = (mr.y + mr.h - 4.0).round() as usize;
    for sy in y0..y1 {
        let left_inner = sample_rgb(snap, mr.x + 1.0, sy as f32);
        let mid = sample_rgb(snap, mr.x + mr.w * 0.5, sy as f32);
        let right_inner = sample_rgb(snap, mr.x + mr.w - 2.0, sy as f32);
        if channel_diff(left_inner, colors.menu.separator_background) <= 3
            && channel_diff(mid, colors.menu.separator_background) <= 3
            && channel_diff(right_inner, colors.menu.separator_background) <= 3
        {
            found_full_bleed = true;
            break;
        }
    }
    assert!(
        found_full_bleed,
        "VscFloatingMenu separator must span full-bleed (menu_w - 2px inside 1px border)"
    );

    // 250ms submenu hover delay check.
    let themes_lbl = find_label_in_rect(&h, mr, "Themes").expect("Themes submenu item");
    let themes_pt = themes_lbl.center();
    h.move_to(themes_pt);
    h.frame();
    assert!(
        active_submenu_rect().is_none(),
        "submenu must NOT open immediately at 0ms hover"
    );
    h.advance(Duration::from_millis(120));
    h.frame();
    assert!(
        active_submenu_rect().is_none(),
        "submenu must stay closed before 250ms delay ({SUBMENU_HOVER_DELAY:?})"
    );
    h.advance(Duration::from_millis(150));
    h.frame();
    let sub_rect = active_submenu_rect().expect("submenu must open after >= 250ms hover");

    // Move diagonally from Themes trigger toward open submenu (inside Safe-Triangle corridor).
    let diag_pt = (
        themes_pt.0 + (sub_rect.x - themes_pt.0) * 0.65,
        themes_pt.1 + (sub_rect.y + sub_rect.h * 0.5 - themes_pt.1) * 0.5,
    );
    h.move_to(diag_pt);
    h.frame();
    assert!(
        active_submenu_rect().is_some(),
        "Safe-Triangle diagonal pointer move must keep submenu open"
    );

    // Move inside open submenu: remains open.
    h.move_to((sub_rect.x + sub_rect.w * 0.5, sub_rect.y + 18.0));
    h.frame();
    assert!(active_submenu_rect().is_some(), "submenu stays open while hovered");

    let _ = h.key(Key::Escape);
    let _ = h.key(Key::Escape);
}
