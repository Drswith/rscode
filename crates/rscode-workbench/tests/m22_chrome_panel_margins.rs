//! M22 Wave 1B (`DRS-354`) chrome, tabs, breadcrumbs, status bar, and panel margin assertions.

use std::path::PathBuf;

use cpui::{App, Context, Offscreen, Rect, Snapshot, Style, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{Rgba8, ThemePackage, WorkbenchColors};
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::terminal_panel::{
    TERMINAL_LINE_HEIGHT, TERMINAL_PAD_X, TERMINAL_PAD_Y, compute_terminal_grid_size_with_line_height,
};
use rscode_workbench::vsc_ui::floating_menu::{active_menu_rect, reset_floating_menu_state};
use rscode_workbench::vsc_ui::{
    BREADCRUMBS_HEIGHT, COMMAND_CENTER_HEIGHT, VscBreadcrumbSegment, VscBreadcrumbs,
    VscCommandCenter, VscPalette, cpui_theme_from_workbench, set_active_vsc_palette,
};
use rscode_workbench::{PanelTab, WorkbenchApp};

const DARK_2026_JSON: &str = r#"{
    "workbench.colorTheme": "Dark 2026",
    "workbench.experimental.modernUI": true,
    "window.density.layout": "default"
}"#;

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
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m22_w1b_margins_test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("mkdir test workspace");
    for (rel, content) in files {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("mkdir parent");
        }
        std::fs::write(&full, content).expect("write fixture file");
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

struct CmdCenterHarness {
    capsule: Rect,
    text_origin_x: f32,
}

impl App for CmdCenterHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let _ = &mut self.text_origin_x;
        let t = ui.theme();
        ui.container(Style::row().p(10.0)).children(|ui| {
            self.capsule = VscCommandCenter::show(
                ui,
                "workspace",
                360.0,
                t.surface,
                t.foreground,
                t.border,
                t.muted,
            )
            .rect();
        });
    }
}

#[test]
fn modern_command_center_left_aligns_and_omits_search_icon() {
    let fonts = cpui_test::fonts();
    let theme = cpui_theme_from_workbench(&WorkbenchColors::dark_modern(), true);

    // Modern mode: text starts at capsule.x + 8px, no search icon.
    set_active_vsc_palette(VscPalette::from_workbench_colors(
        &WorkbenchColors::dark_modern(),
        true,
    ));
    let mut r_mod = Offscreen::with_fonts(420.0, 60.0, 1.0, &fonts).unwrap();
    let mut ctx_mod = Context::new(theme);
    let mut app_mod = CmdCenterHarness {
        capsule: Rect::default(),
        text_origin_x: 0.0,
    };
    let _out_mod = ctx_mod.frame(&mut r_mod, &mut app_mod);
    assert!((app_mod.capsule.h - COMMAND_CENTER_HEIGHT).abs() <= 0.5);

    // Verify rendered ink bounds via Harness accessibility + pixel scan.
    let h_mod = make_app(DARK_2026_JSON, Vec::new());
    let cc_title_mod = h_mod.app.command_center_title();
    let cc_rect = h_mod
        .app
        .last_command_center_rect
        .expect("modern command center rect");
    assert!((cc_rect.h - COMMAND_CENTER_HEIGHT).abs() <= 0.5);
    let lbl_mod = h_mod
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some(cc_title_mod) && cc_rect.contains(e.center().0, e.center().1)
        })
        .unwrap_or_else(|| {
            panic!("command center label `{cc_title_mod}` in modern mode {cc_rect:?}")
        });
    let left_offset_mod = lbl_mod.rect().x - cc_rect.x;
    assert!(
        (7.0..=12.0).contains(&left_offset_mod),
        "modern command center label must be left-aligned at ~8px inset, got {left_offset_mod:.2}px (lbl={:?}, cc={:?})",
        lbl_mod.rect(),
        cc_rect
    );
    assert!(
        h_mod
            .all(Role::Label)
            .into_iter()
            .all(|e| !(e.name() == Some("Q") && cc_rect.contains(e.center().0, e.center().1))),
        "modern command center must omit fallback search icon"
    );

    // Classic mode: Code - OSS 1.151.1 (`titlebarpart.css:186-188`) also left-aligns the label.
    let classic_json = r#"{
        "workbench.colorTheme": "Dark Modern",
        "workbench.experimental.modernUI": false
    }"#;
    let h_cls = make_app(classic_json, Vec::new());
    let cc_title_cls = h_cls.app.command_center_title();
    let cc_cls = h_cls
        .app
        .last_command_center_rect
        .expect("classic command center rect");
    let lbl_cls = h_cls
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some(cc_title_cls) && cc_cls.contains(e.center().0, e.center().1)
        })
        .unwrap_or_else(|| {
            panic!("command center label `{cc_title_cls}` in classic mode {cc_cls:?}")
        });
    let left_offset_cls = lbl_cls.rect().x - cc_cls.x;
    assert!(
        (7.0..=12.0).contains(&left_offset_cls),
        "classic command center label must be left-aligned at ~8px inset per titlebarpart.css, got {left_offset_cls:.2}px inside {cc_cls:?}"
    );
}

struct BreadcrumbsHarness {
    bar: Rect,
    first_x: f32,
}

impl App for BreadcrumbsHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let out = VscBreadcrumbs::show(
            ui,
            &[
                VscBreadcrumbSegment::path("src"),
                VscBreadcrumbSegment::file("app.ts", None, None),
            ],
        );
        self.bar = out.bar_response.rect();
        self.first_x = self.bar.x;
    }
}

#[test]
fn breadcrumbs_have_16px_left_padding_and_show_active_symbol() {
    let fonts = cpui_test::fonts();
    set_active_vsc_palette(VscPalette::from_workbench_colors(
        &WorkbenchColors::dark_modern(),
        true,
    ));
    let theme = cpui_theme_from_workbench(&WorkbenchColors::dark_modern(), true);
    let mut renderer = Offscreen::with_fonts(640.0, 60.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(theme);
    let mut bh = BreadcrumbsHarness {
        bar: Rect::default(),
        first_x: 0.0,
    };
    let _ = ctx.frame(&mut renderer, &mut bh);
    assert!((bh.bar.h - BREADCRUMBS_HEIGHT).abs() <= 0.5);

    // Full WorkbenchApp check on `src/app.ts`.
    let ws = prepare_workspace(&[(
        "src/app.ts",
        "export interface Greeting {\n  name: string;\n  count: number;\n}\n",
    )]);
    let mut h = make_app(DARK_2026_JSON, vec![ws]);
    let _ = h.app.open_file(&PathBuf::from("src/app.ts"), false);
    h.settle();

    let er = h.app.last_layout.editor_rect;
    let src_crumb = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("src")
                && e.rect().x >= er.x
                && e.rect().x <= er.x + 80.0
                && e.rect().y >= er.y + 28.0
                && e.rect().y <= er.y + 56.0
        })
        .expect("src breadcrumb segment");
    let left_pad = src_crumb.rect().x - er.x;
    // `pl(16.0)` on bar + `px(4.0)` on segment = ~20px from bar left edge.
    assert!(
        left_pad >= 15.5,
        "breadcrumbs first segment must have >= 16px left padding (bar + seg), got {left_pad:.2}px"
    );

    // Verify symbol segment `Greeting` is rendered inside the breadcrumb bar at line 1.
    let sym_crumb = h.all(Role::Label).into_iter().find(|e| {
        e.name() == Some("Greeting")
            && e.rect().x >= er.x
            && e.rect().y >= er.y + 28.0
            && e.rect().y <= er.y + 56.0
    });
    assert!(
        sym_crumb.is_some(),
        "expected active cursor symbol `Greeting` in breadcrumbs bar for src/app.ts line 1"
    );
}

#[test]
fn status_bar_modern_28px_uses_px12_pb4_and_6px_right_gap() {
    let h = make_app(DARK_2026_JSON, Vec::new());
    let sb = h.app.last_layout.status_bar_rect.expect("status bar rect");
    assert!((sb.h - 28.0).abs() <= 0.5, "modern status bar must be 28px, got {}", sb.h);

    let ln_lbl = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name().is_some_and(|n| n.starts_with("Ln ")))
        .expect("Ln cursor status item");
    let branch_lbl = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("main") && e.rect().y >= sb.y)
        .expect("branch status item");

    // Items must be centered in the upper 24px band (sb.y .. sb.y + 24.0) because of pb(4).
    let expected_mid_y = sb.y + 12.0;
    let actual_mid_y = ln_lbl.center().1;
    assert!(
        (actual_mid_y - expected_mid_y).abs() <= 2.5,
        "status bar items must sit in upper 24px band (mid ~{expected_mid_y:.1}), got {actual_mid_y:.1}"
    );
    assert!(
        branch_lbl.rect().x >= sb.x + 12.0,
        "left status bar items must start after >= 12px padding (got x={}, sb.x={})",
        branch_lbl.rect().x,
        sb.x
    );

    let spaces_lbl = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name().is_some_and(|n| n.starts_with("Spaces:")))
        .expect("Spaces status item");
    let gap = spaces_lbl.rect().x - (ln_lbl.rect().x + ln_lbl.rect().w);
    // `status_item_box` has `px(5)` right + `px(5)` left + `gap(6)` between items = ~16px label-to-label gap.
    assert!(
        gap >= 14.0,
        "expected roomy spacing between right status bar items (px(5)*2 + gap(6)), got {gap:.2}px"
    );
}

#[test]
fn sidebar_header_20px_padding_and_trailing_editor_more_actions_button() {
    reset_floating_menu_state();
    let ws = prepare_workspace(&[("src/app.ts", "export const x = 1;\n")]);
    let mut h = make_app(DARK_2026_JSON, vec![ws]);
    let _ = h.app.open_file(&PathBuf::from("src/app.ts"), false);
    h.settle();

    let sb_rect = h.app.last_layout.side_bar_rect.expect("side bar rect");
    let exp_hdr = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("Explorer") && sb_rect.contains(e.center().0, e.center().1))
        .expect("Explorer sidebar header label");
    let left_pad = exp_hdr.rect().x - sb_rect.x;
    assert!(
        (12.0..=15.0).contains(&left_pad),
        "Modern sidebar header `Explorer` must align at 13px (1px border + pl 12) matching live Electron, got {left_pad:.2}px"
    );

    // Trailing `More Actions...` (`⋯`) button must exist even with a single editor group.
    let group_id = h.app.editor_groups.active_group_id;
    let more_rect = h
        .app
        .group_more_button_rect_for_test(group_id)
        .expect("trailing More Actions button rect with single editor group");
    let er = h.app.last_layout.editor_rect;
    assert!(
        more_rect.x + more_rect.w <= er.x + er.w - 4.0,
        "More Actions button should respect live Electron pr(5) (x=1249, w=22): more={more_rect:?}, editor={er:?}"
    );

    // Clicking `More Actions...` opens the EditorTitleContext dropdown menu.
    h.click_at((more_rect.x + more_rect.w * 0.5, more_rect.y + more_rect.h * 0.5));
    h.frame();
    let mr = active_menu_rect().expect("EditorTitleContext dropdown should open");
    assert!(mr.w >= 140.0);
}

#[test]
fn terminal_canvas_padding_and_session_row_4px_inset() {
    assert_eq!(TERMINAL_PAD_X, 10.0);
    assert_eq!(TERMINAL_PAD_Y, 8.0);

    // Verify PTY grid sizing deducts 20px horizontally (2 * 10px) and 8px vertically (top only).
    let rect = Rect::new(0.0, 0.0, 420.0, 188.0);
    let cell_w = 8.0;
    let (cols, rows) =
        compute_terminal_grid_size_with_line_height(rect, cell_w, TERMINAL_LINE_HEIGHT);
    assert_eq!(cols, ((420.0 - 20.0) / 8.0_f32).floor() as u16);
    assert_eq!(rows, ((188.0 - 8.0) / TERMINAL_LINE_HEIGHT).floor() as u16);

    // Open two terminals so the right-side session tree renders with `.px(4)` horizontal inset.
    let mut h = make_app(DARK_2026_JSON, Vec::new());
    h.app.panel_visible = true;
    h.app.panel_tab = PanelTab::Terminal;
    h.app.new_terminal();
    h.app.new_terminal();
    h.frame();
    h.frame();
    h.frame();

    let panel_rect = h.app.last_layout.panel_rect.expect("panel rect");
    let snap = h.snapshot();
    let active_bg = ThemePackage::dark_2026().colors.list_active_selection_bg;
    let panel_bg = ThemePackage::dark_2026().colors.panel_bg;

    // Scan the right edge of the terminal panel tree for the active row fill (2nd session).
    let shell_labels: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some("shell") && panel_rect.contains(e.center().0, e.center().1))
        .collect();
    assert!(
        shell_labels.len() >= 2,
        "expected >= 2 terminal session labels in right tree, got {}",
        shell_labels.len()
    );
    let alpha = active_bg.a as f32 / 255.0;
    let blended_active = Rgba8::rgb(
        ((active_bg.r as f32 * alpha + panel_bg.r as f32 * (1.0 - alpha)).round() as u32) << 16
            | ((active_bg.g as f32 * alpha + panel_bg.g as f32 * (1.0 - alpha)).round() as u32) << 8
            | ((active_bg.b as f32 * alpha + panel_bg.b as f32 * (1.0 - alpha)).round() as u32),
    );
    let mut found_inset_row = false;
    for lbl in &shell_labels {
        let y = lbl.center().1;
        let edge_px = sample_rgb(snap, panel_rect.x + panel_rect.w - 2.0, y);
        let inside_px = sample_rgb(snap, panel_rect.x + panel_rect.w - 8.0, y);
        if channel_diff(inside_px, blended_active) <= 4 && channel_diff(edge_px, panel_bg) <= 4 {
            found_inset_row = true;
            break;
        }
    }
    assert!(
        found_inset_row,
        "terminal session row active highlight must have 4px horizontal inset (edge matches panel_bg, blended_active={blended_active:?}, panel_bg={panel_bg:?}, rows={:?})",
        shell_labels.iter().map(|e| (
            e.rect(),
            sample_rgb(snap, panel_rect.x + panel_rect.w - 2.0, e.center().1),
            sample_rgb(snap, panel_rect.x + panel_rect.w - 8.0, e.center().1),
        )).collect::<Vec<_>>()
    );
}
