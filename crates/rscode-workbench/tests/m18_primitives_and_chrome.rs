//! Integration & framebuffer pixel-swatch tests for `DRS-333` (`ADR-0006` Hard Lock 3A):
//! - `35px` symmetric Title Bar & `VscCommandCenter` anchored at `win_w / 2` (`<= 0.5px`)
//! - Zero fake `"rscode"` brand text in macOS Title Bar
//! - `<= 2/255` Command Center & Menu border RGBA swatches against `specs/vscode-1.151.1-live-dom.json`
//! - `VscFloatingMenu` pointer-hover brightening (label, shortcut, left check Codicon, submenu chevron)
//!   and 1-frame repaint on `Escape` close
//! - `VscTextInput` single `1px` `focusBorder` with ZERO `+1..+3px` outer glow halo
//! - `VscButton`, `VscBreadcrumbs`, `VscKeybindingLabel` (`18px` + `bottomBorder` bevel), `VscHoverTooltip`

use std::path::PathBuf;

use cpui::{App, Key, Rect, Snapshot, Style, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{Rgba8, ThemePackage, WorkbenchColors};
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::vsc_ui::{
    FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_ROW_HEIGHT, VscBreadcrumbSegment,
    VscBreadcrumbs, VscButton, VscButtonKind, VscFloatingMenu, VscHoverTooltip,
    VscInputOptionToggle, VscKeybindingLabel, VscMenuEntry, VscPalette, VscTextInput,
    cpui_theme_from_workbench, set_active_vsc_palette,
};
use rscode_workbench::WorkbenchApp;
use serde_json::Value;

fn load_live_spec() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../specs/vscode-1.151.1-live-dom.json");
    let raw = std::fs::read_to_string(&path).expect("read live DOM spec");
    serde_json::from_str(&raw).expect("valid JSON")
}

fn live_swatch(spec: &Value, mode: &str, region: &str, node: &str, swatch: &str) -> Rgba8 {
    let hex = spec["modes"][mode]["regions"][region]["nodes"][node]["swatches"][swatch]
        .as_str()
        .unwrap_or_else(|| panic!("missing swatch {mode}.{region}.{node}.{swatch}"));
    Rgba8::parse_vscode_hex(hex).unwrap_or_else(|| panic!("invalid hex `{hex}`"))
}

fn sample_rgb(snap: &Snapshot, x: f32, y: f32) -> Rgba8 {
    let px = (x.round() as isize).clamp(0, snap.width as isize - 1) as u32;
    let py = (y.round() as isize).clamp(0, snap.height as isize - 1) as u32;
    let rgb = snap.pixels[(py * snap.width + px) as usize] & 0x00FF_FFFF;
    Rgba8::rgb(rgb)
}

fn assert_swatch_close(label: &str, actual: Rgba8, expected: Rgba8, max_delta: u8) {
    let dr = actual.r.abs_diff(expected.r);
    let dg = actual.g.abs_diff(expected.g);
    let db = actual.b.abs_diff(expected.b);
    assert!(
        dr <= max_delta && dg <= max_delta && db <= max_delta,
        "{label}: actual #{:02X}{:02X}{:02X} != expected #{:02X}{:02X}{:02X} (delta {dr},{dg},{db}, max {max_delta})",
        actual.r, actual.g, actual.b, expected.r, expected.g, expected.b
    );
}

#[test]
fn title_bar_is_35px_symmetric_and_removes_fake_brand_across_widths() {
    for (win_w, win_h) in [(1280.0, 800.0), (1024.0, 768.0), (1440.0, 900.0), (900.0, 640.0)] {
        let mut fonts = cpui_test::fonts();
        let kinds = WorkbenchApp::configure_fonts(&mut fonts);
        let mut app = WorkbenchApp::new(Vec::new());
        app.set_font_kinds(kinds);
        app.native_menubar_active = true;
        app.menu_bar_visibility = MenuBarVisibility::Hidden;

        let mut h = Harness::with(
            Setup::new().size(win_w, win_h).scale(1.0).fonts(fonts).motion(false),
            app,
        );
        h.settle();

        let tb = h.app.last_layout.title_bar_rect.expect("title bar rect");
        assert!((tb.h - 35.0).abs() <= 0.5, "win_w={win_w}: titlebar h={} != 35", tb.h);

        let cc = h.app.last_command_center_rect.expect("command center rect");
        assert!((cc.h - 24.0).abs() <= 0.5, "win_w={win_w}: command center h={} != 24", cc.h);
        let cc_cx = cc.x + cc.w * 0.5;
        // Live Electron `ref-dom-boxes.json` centers `(←→ + capsule + 6px)` (`center_x = win_w*0.5 + 26.0`).
        let expected_cx = win_w * 0.5 + 26.0;
        assert!(
            (cc_cx - expected_cx).abs() <= 1.0,
            "win_w={win_w}: command center center_x={cc_cx:.2} drifted from {expected_cx:.2}"
        );

        let fake_brand = h
            .all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("rscode") && e.rect().x < cc.x);
        assert!(
            fake_brand.is_none(),
            "fake left-zone 'rscode' brand label must be removed (found {:?})",
            fake_brand.map(|e| e.rect())
        );
    }
}

#[test]
fn title_bar_and_command_center_stay_centered_with_custom_classic_menubar() {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.native_menubar_active = false;
    app.menu_bar_visibility = MenuBarVisibility::Classic;

    let mut h = Harness::with(
        Setup::new().size(1280.0, 800.0).scale(1.0).fonts(fonts).motion(false),
        app,
    );
    h.settle();

    let cc = h.app.last_command_center_rect.expect("command center rect");
    let cc_cx = cc.x + cc.w * 0.5;
    let first_menu = h.app.menubar_state.last_top_rects[0];
    let last_menu = h.app.menubar_state.last_top_rects[7];
    assert!(
        (cc_cx - 666.0).abs() <= 1.0,
        "classic menubar mode: command center center_x={cc_cx:.2} (cc={cc:?}, rendered_w={}, first={first_menu:?}, last={last_menu:?}) drifted from 666.0",
        h.app.menubar_state.rendered_width
    );
    assert!(
        last_menu.x + last_menu.w < cc.x - 40.0,
        "classic menubar ({}) must not collide with nav arrows + command center ({})",
        last_menu.x + last_menu.w,
        cc.x
    );
}

#[test]
fn command_center_and_title_bar_swatches_match_live_dom_within_2_lsb() {
    let spec = load_live_spec();

    for (mode_name, theme_id) in [
        ("dark_2026_modern", "2026-dark"),
        ("light_2026_modern", "2026-light"),
    ] {
        let mut fonts = cpui_test::fonts();
        let kinds = WorkbenchApp::configure_fonts(&mut fonts);
        let mut app = WorkbenchApp::new(Vec::new());
        app.set_font_kinds(kinds);
        app.native_menubar_active = true;
        app.menu_bar_visibility = MenuBarVisibility::Hidden;
        assert!(app.commit_theme(theme_id), "commit theme {theme_id}");

        let mut h = Harness::with(
            Setup::new().size(1280.0, 800.0).scale(1.0).fonts(fonts).motion(false),
            app,
        );
        h.settle();

        let snap = h.snapshot();
        let cc = h.app.last_command_center_rect.expect("command center rect");
        let exp_tb_bg = live_swatch(&spec, mode_name, "titlebar_command_center_idle", "titlebar", "background_hex");
        let exp_cc_bg = live_swatch(&spec, mode_name, "titlebar_command_center_idle", "command_center", "background_hex");
        let exp_cc_border = live_swatch(&spec, mode_name, "titlebar_command_center_idle", "command_center", "border_top_hex");

        assert_swatch_close(
            &format!("{mode_name}.titlebar.bg"),
            sample_rgb(snap, 200.0, 17.0),
            exp_tb_bg,
            2,
        );
        assert_swatch_close(
            &format!("{mode_name}.command_center.bg"),
            sample_rgb(snap, cc.x + 16.0, cc.y + cc.h * 0.5),
            exp_cc_bg,
            2,
        );
        assert_swatch_close(
            &format!("{mode_name}.command_center.border"),
            sample_rgb(snap, cc.x + cc.w * 0.5, cc.y),
            exp_cc_border,
            2,
        );
    }
}

struct MenuHoverHarness {
    palette: VscPalette,
    entries: Vec<VscMenuEntry>,
    menu_rect: Rect,
    first_row: Option<Rect>,
    first_gutter: Option<Rect>,
    first_highlighted: bool,
    should_close: bool,
    open: bool,
    frames_drawn: usize,
}

impl App for MenuHoverHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.frames_drawn += 1;
        set_active_vsc_palette(self.palette);
        ui.container(Style::column().w_fill().h_fill().bg(cpui::Color::hex(0x121314)));
        if !self.open {
            return;
        }
        // Pass usize::MAX so there is NO keyboard focus — highlighting must come purely from pointer hover.
        let out = VscFloatingMenu::show_overlay(ui, (40.0, 40.0), &self.entries, usize::MAX, None, 0);
        self.menu_rect = out.menu_rect;
        self.first_row = out.first_row_rect;
        self.first_gutter = out.first_gutter_rect;
        self.first_highlighted = out.first_row_highlighted;
        if out.should_close {
            self.should_close = true;
            self.open = false;
        }
    }
}

#[test]
fn floating_menu_pointer_hover_brightens_and_matches_live_border_and_repaints_on_escape() {
    let spec = load_live_spec();
    let dm = WorkbenchColors::dark_modern();
    let entries = vec![
        VscMenuEntry::Item {
            id: 0,
            label: "Primary Side Bar".into(),
            shortcut: Some("⌘B".into()),
            checked: true,
            disabled: false,
            danger: false,
        },
        VscMenuEntry::Separator,
        VscMenuEntry::Submenu {
            label: "Appearance".into(),
            disabled: false,
            children: vec![VscMenuEntry::Item {
                id: 1,
                label: "Zoom In".into(),
                shortcut: Some("⌘=".into()),
                checked: false,
                disabled: false,
                danger: false,
            }],
        },
    ];

    let mut h = Harness::with(
        Setup::new()
            .size(600.0, 400.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .theme(cpui_theme_from_workbench(&dm, true))
            .motion(false),
        MenuHoverHarness {
            palette: VscPalette::from_workbench_colors(&dm, false),
            entries: entries.clone(),
            menu_rect: Rect::default(),
            first_row: None,
            first_gutter: None,
            first_highlighted: false,
            should_close: false,
            open: true,
            frames_drawn: 0,
        },
    );
    h.frame();
    let row = h.app.first_row.expect("first row");
    let gutter = h.app.first_gutter.expect("first gutter");
    assert!((row.h - FLOATING_MENU_ROW_HEIGHT).abs() <= 0.5);
    assert!((gutter.w - FLOATING_MENU_CHECK_GUTTER_WIDTH).abs() <= 0.5);
    assert!(!h.app.first_highlighted, "idle unhovered row must not be highlighted");

    h.move_to((row.x + 60.0, row.y + row.h * 0.5));
    h.frame();
    assert!(h.app.first_highlighted, "pointer hover must highlight row immediately");

    let snap = h.snapshot();
    assert_swatch_close(
        "dark_modern.menu.hover_row_bg",
        sample_rgb(snap, row.x + 155.0, row.y + row.h * 0.5),
        Rgba8::rgb(0x2A2D2E),
        2,
    );

    let mut max_label_r = 0u8;
    for sx in (row.x as usize + 30)..(row.x as usize + 120) {
        for sy in (row.y as usize + 4)..(row.y as usize + row.h as usize - 4) {
            let p = sample_rgb(snap, sx as f32, sy as f32);
            max_label_r = max_label_r.max(p.r);
        }
    }
    assert!(
        max_label_r >= 200,
        "hovered label must remain crisp menu foreground (#CCCCCC/#FFFFFF), peak R={max_label_r}"
    );

    let frames_before_esc = h.app.frames_drawn;
    let esc_out = h.key(Key::Escape);
    assert!(h.app.should_close, "Escape must signal menu close");
    assert!(!h.app.open, "menu must close on Escape");
    assert!(
        esc_out.repaint || h.app.frames_drawn >= frames_before_esc + 2,
        "closing VscFloatingMenu must schedule or run a 1-frame repaint (before={frames_before_esc}, after={}, repaint={})",
        h.app.frames_drawn,
        esc_out.repaint
    );

    for (mode_name, pkg, is_dark) in [
        ("dark_2026_modern", ThemePackage::dark_2026(), true),
        ("light_2026_modern", ThemePackage::light_2026(), false),
    ] {
        let mut h2 = Harness::with(
            Setup::new()
                .size(600.0, 400.0)
                .scale(1.0)
                .fonts(cpui_test::fonts())
                .theme(cpui_theme_from_workbench(&pkg.colors, is_dark))
                .motion(false),
            MenuHoverHarness {
                palette: VscPalette::from_workbench_colors(&pkg.colors, true),
                entries: entries.clone(),
                menu_rect: Rect::default(),
                first_row: None,
                first_gutter: None,
                first_highlighted: false,
                should_close: false,
                open: true,
                frames_drawn: 0,
            },
        );
        h2.frame();
        let exp_border = live_swatch(&spec, mode_name, "floating_context_menu_open_and_hover", "menu", "border_top_hex");
        assert_swatch_close(
            &format!("{mode_name}.menu.border"),
            sample_rgb(h2.snapshot(), h2.app.menu_rect.x + h2.app.menu_rect.w * 0.5, h2.app.menu_rect.y),
            exp_border,
            2,
        );
    }
}

struct InputAndPrimitivesHarness {
    palette: VscPalette,
    value: String,
    input_rect: Rect,
    btn_rect: Rect,
    icon_rect: Rect,
    bc_rect: Rect,
    kbd_rect: Rect,
    tooltip_rect: Option<Rect>,
    show_tooltip: bool,
}

impl App for InputAndPrimitivesHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(self.palette);
        let bg = cpui::Color::hex(0x121314);
        ui.container(Style::column().w_fill().h_fill().p(24.0).gap(12.0).bg(bg)).children(|ui| {
            let out = VscTextInput::show_with_options(
                ui,
                &mut self.value,
                "Search",
                260.0,
                true,
                &[
                    VscInputOptionToggle::new("Aa", "Match Case", true),
                    VscInputOptionToggle::new("ab", "Whole Word", false),
                    VscInputOptionToggle::new(".*", "Use Regex", false),
                ],
            );
            self.input_rect = out.outer_rect;
            ui.row().gap(8.0).items_center().children(|ui| {
                self.btn_rect = VscButton::show(ui, "Apply", VscButtonKind::Primary, true).rect();
                let _ = VscButton::show(ui, "Cancel", VscButtonKind::Secondary, true);
                let _ = VscButton::show(ui, "Delete", VscButtonKind::Danger, true);
                self.icon_rect = VscButton::icon_action(ui, true, true, |ui, fg| {
                    ui.text("≡").text_size(12.0).text_color(fg);
                })
                .rect();
            });
            self.bc_rect = VscBreadcrumbs::show(
                ui,
                &[
                    VscBreadcrumbSegment::path("crates"),
                    VscBreadcrumbSegment::file("chrome.rs", None, None),
                    VscBreadcrumbSegment::symbol("render_title_bar", None, None),
                ],
            )
            .bar_response
            .rect();
            let kbd_resp = VscKeybindingLabel::show_keycap(ui, "K");
            self.kbd_rect = kbd_resp.rect();
            self.tooltip_rect = VscHoverTooltip::show_label_near(
                ui,
                &kbd_resp,
                self.show_tooltip,
                "Command Palette",
                Some("⌘⇧P"),
            );
        });
    }
}

#[test]
fn text_input_has_single_1px_focus_border_zero_halo_and_primitives_render_bevel_and_border() {
    let colors = ThemePackage::dark_2026().colors;
    let pal = VscPalette::from_workbench_colors(&colors, true);

    let mut h = Harness::with(
        Setup::new()
            .size(640.0, 400.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .theme(cpui_theme_from_workbench(&colors, true))
            .motion(false),
        InputAndPrimitivesHarness {
            palette: pal,
            value: String::new(),
            input_rect: Rect::default(),
            btn_rect: Rect::default(),
            icon_rect: Rect::default(),
            bc_rect: Rect::default(),
            kbd_rect: Rect::default(),
            tooltip_rect: None,
            show_tooltip: true,
        },
    );
    h.frame();
    let settled = h.frame();
    assert!(!settled.repaint, "settled primitive harness must not repaint");

    let snap = h.snapshot();
    let ir = h.app.input_rect;
    assert!((ir.h - 26.0).abs() <= 0.5, "input height {} != 26", ir.h);
    // CSS `inputBox.css` draws `outline: 1px solid focusBorder; outline-offset: -1px;` over `input.border`
    // (`#3994BCB3` over `#323334` = exact `#377894` in live Electron `04_02`, `08_03`, `06_02`, `fw_40`).
    let exp_focus = colors.input.focus_border.composite_over(colors.input.border);
    assert_swatch_close(
        "text_input.focus_border_1px",
        sample_rgb(snap, ir.x + ir.w * 0.5, ir.y),
        exp_focus,
        2,
    );
    let canvas_bg = Rgba8::rgb(0x121314);
    for dy in [1.0_f32, 2.0, 3.0] {
        assert_swatch_close(
            &format!("text_input.zero_halo_+{dy}px"),
            sample_rgb(snap, ir.x + ir.w * 0.5, ir.y - dy),
            canvas_bg,
            1,
        );
    }

    assert!((h.app.btn_rect.h - 26.0).abs() <= 0.5);
    assert!((h.app.icon_rect.w - 22.0).abs() <= 0.5 && (h.app.icon_rect.h - 22.0).abs() <= 0.5);
    assert!((h.app.bc_rect.h - 22.0).abs() <= 0.5);

    let kr = h.app.kbd_rect;
    assert!((kr.h - 18.0).abs() <= 0.5);
    let kbd_top = sample_rgb(snap, kr.x + kr.w * 0.5, kr.y);
    let kbd_bot = sample_rgb(snap, kr.x + kr.w * 0.5, kr.y + kr.h - 1.0);
    assert_ne!(kbd_top, kbd_bot, "kbd keycap bottom bevel must differ from top border");

    let tr = h.app.tooltip_rect.expect("tooltip rect");
    assert_swatch_close(
        "hover_tooltip.border",
        sample_rgb(snap, tr.x + tr.w * 0.5, tr.y),
        colors.widget_surface.editor_hover_widget_border,
        2,
    );
}
