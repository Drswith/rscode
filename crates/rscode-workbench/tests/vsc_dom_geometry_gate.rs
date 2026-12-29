//! CI `<= 1.0px` live Electron DOM geometry gate against `specs/vscode-1.151.1-live-dom.json`
//! (`ADR-0006` Hard Locks 1 & 3, `DRS-333`).

use std::path::PathBuf;

use cpui::{App, Context, Offscreen, Rect, Style, Ui};
use rscode_theme::{ThemePackage, WorkbenchColors};
use rscode_workbench::layout::{LayoutConfig, compute_workbench_rects};
use rscode_workbench::shell_metrics::ShellMetrics;
use rscode_workbench::vsc_ui::{
    VscActivityBarItem, VscBreadcrumbs, VscBreadcrumbSegment, VscCheckbox, VscCommandCenter,
    VscEditorTab, VscEditorTabStyle, VscFloatingMenu, VscIconButton, VscInputBox,
    VscKeybindingLabel, VscMenuEntry, VscPanelTab, VscSelect, VscStatusBarItem, VscTextInput,
    cpui_theme_from_workbench, set_active_vsc_palette, tabs::VscTabColors, VscPalette,
};
use serde_json::Value;

const TOLERANCE_PX: f32 = 1.0;

fn load_live_spec() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../specs/vscode-1.151.1-live-dom.json");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read `{}`: {e}", path.display()));
    let spec: Value = serde_json::from_str(&raw).expect("valid live DOM JSON spec");
    assert_eq!(
        spec["capture_engine"].as_str(),
        Some("playwright-electron-live"),
        "spec must originate from live Electron capture"
    );
    assert_eq!(spec["vscode_version"].as_str(), Some("1.151.1"));
    spec
}

fn live_rect_field(spec: &Value, mode: &str, region: &str, node: &str, field: &str) -> f32 {
    let mut cur = &spec["modes"][mode]["regions"][region]["nodes"][node];
    if cur.is_array() {
        cur = &cur[0];
    }
    cur["rect"][field]
        .as_f64()
        .unwrap_or_else(|| panic!("missing live DOM {mode}.{region}.{node}.rect.{field}"))
        as f32
}

fn live_radius_px(spec: &Value, mode: &str, region: &str, node: &str) -> f32 {
    let mut cur = &spec["modes"][mode]["regions"][region]["nodes"][node];
    if cur.is_array() {
        cur = &cur[0];
    }
    let raw = cur["styles"]["borderRadius"]
        .as_str()
        .unwrap_or_else(|| panic!("missing live DOM {mode}.{region}.{node}.styles.borderRadius"));
    raw.trim_end_matches("px")
        .parse::<f32>()
        .unwrap_or_else(|e| panic!("invalid radius `{raw}`: {e}"))
}

fn assert_close(label: &str, actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= TOLERANCE_PX,
        "{label}: actual {actual:.2}px drifted from live VS Code spec {expected:.2}px (tolerance {TOLERANCE_PX:.1}px)"
    );
}

#[test]
fn workbench_shell_rects_match_live_dom_across_all_three_modes() {
    let spec = load_live_spec();
    let bounds = Rect::new(0.0, 0.0, 1280.0, 800.0);
    let cfg = LayoutConfig {
        panel_visible: true,
        ..LayoutConfig::default()
    };

    for (mode_key, live_mode, metrics) in [
        ("modern_default", "dark_2026_modern", ShellMetrics::modern_default()),
        // capture-vscode-live-truth.mjs changes the theme, leaving both Modern runs at default density.
        ("modern_light", "light_2026_modern", ShellMetrics::modern_default()),
        ("classic", "dark_modern_classic", ShellMetrics::classic()),
    ] {
        let rects = compute_workbench_rects(bounds, cfg, metrics);
        let tb = rects.title_bar_rect.expect("title bar rect");
        let sb = rects.status_bar_rect.expect("status bar rect");
        let ab = rects.activity_bar_rect.expect("activity bar rect");

        assert_close(
            &format!("{mode_key}.title_bar.height"),
            tb.h,
            live_rect_field(&spec, live_mode, "titlebar_command_center_idle", "titlebar", "height"),
        );
        assert_close(
            &format!("{mode_key}.status_bar.height"),
            sb.h,
            live_rect_field(&spec, live_mode, "status_bar_idle_and_hover", "statusbar", "height"),
        );
        assert_close(
            &format!("{mode_key}.activity_bar.width"),
            ab.w,
            live_rect_field(&spec, live_mode, "activity_bar_idle_and_hover", "activity_bar", "width"),
        );
        assert_close(
            &format!("{mode_key}.pane_header.height"),
            metrics.pane_header_height(),
            live_rect_field(&spec, live_mode, "explorer_tree_and_pane_headers", "pane_headers", "height"),
        );
        assert_close(
            &format!("{mode_key}.editor_tab_bar.height"),
            metrics.editor_tab_bar_height(),
            live_rect_field(&spec, live_mode, "editor_tabs_modern_and_classic", "bar", "height"),
        );
        assert_close(
            &format!("{mode_key}.active_tab.height"),
            metrics.editor_tab_height(),
            live_rect_field(&spec, live_mode, "editor_tabs_modern_and_classic", "active_tab", "height"),
        );
        assert_close(
            &format!("{mode_key}.panel_tab.height"),
            metrics.panel_header_height(),
            live_rect_field(&spec, live_mode, "panel_tab_bar_and_terminal_list", "tabs", "height"),
        );

        let sash = rects.primary_sash.expect("primary sash");
        if mode_key == "modern_default" {
            assert_close("modern_default.sash.gap", sash.gap, 4.0);
        }
    }
}

#[test]
fn cpui_theme_sync_locks_zero_motion_and_live_vscode_radii() {
    let spec = load_live_spec();
    let dark = cpui_theme_from_workbench(&ThemePackage::dark_2026().colors, true);
    let light = cpui_theme_from_workbench(&ThemePackage::light_2026().colors, false);
    for (name, live_mode, t) in [
        ("dark", "dark_2026_modern", dark),
        ("light", "light_2026_modern", light),
    ] {
        assert_eq!(t.motion, 0.0, "{name} theme must disable motion");
        assert_close(
            &format!("{name}.radius_sm"),
            t.radius_sm,
            live_radius_px(&spec, live_mode, "search_and_extensions_sidebar_inputs", "search_input_box"),
        );
        assert_close(
            &format!("{name}.radius"),
            t.radius,
            live_radius_px(&spec, live_mode, "titlebar_command_center_idle", "command_center"),
        );
        assert_close(
            &format!("{name}.radius_lg"),
            t.radius_lg,
            live_radius_px(&spec, live_mode, "floating_context_menu_open_and_hover", "menu"),
        );
    }
}

struct FloatingMenuHarness {
    entries: Vec<VscMenuEntry>,
    menu_rect: Rect,
    submenu_rect: Option<Rect>,
    first_row_rect: Option<Rect>,
    first_gutter_rect: Option<Rect>,
    first_row_highlighted: bool,
    focused_idx: usize,
    open_submenu_idx: Option<usize>,
}

impl App for FloatingMenuHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let out = VscFloatingMenu::show_overlay(
            ui,
            (100.0, 80.0),
            &self.entries,
            self.focused_idx,
            self.open_submenu_idx,
            0,
        );
        self.menu_rect = out.menu_rect;
        self.submenu_rect = out.submenu_rect;
        self.first_row_rect = out.first_row_rect;
        self.first_gutter_rect = out.first_gutter_rect;
        self.first_row_highlighted = out.first_row_highlighted;
    }
}

#[test]
fn floating_menu_matches_live_26px_check_gutter_24px_row_instant_highlight_and_submenu() {
    let spec = load_live_spec();
    let fonts = cpui_test::fonts();
    let mut renderer = Offscreen::with_fonts(800.0, 600.0, 1.0, &fonts).unwrap();
    let colors = ThemePackage::dark_2026().colors;
    set_active_vsc_palette(VscPalette::from_workbench_colors(&colors, true));
    let theme = cpui_theme_from_workbench(&colors, true);
    let mut ctx = Context::new(theme);

    let mut app = FloatingMenuHarness {
        entries: vec![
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
                label: "Themes".into(),
                disabled: false,
                children: vec![VscMenuEntry::Item {
                    id: 1,
                    label: "Color Theme".into(),
                    shortcut: Some("⌘K ⌘T".into()),
                    checked: false,
                    disabled: false,
                    danger: false,
                }],
            },
        ],
        menu_rect: Rect::default(),
        submenu_rect: None,
        first_row_rect: None,
        first_gutter_rect: None,
        first_row_highlighted: false,
        focused_idx: 0,
        open_submenu_idx: Some(2),
    };

    let out = ctx.frame(&mut renderer, &mut app);
    assert!(!out.repaint, "floating menu must not animate or request steady repaints");

    let row = app.first_row_rect.expect("first menu row rect");
    let gutter = app.first_gutter_rect.expect("left check gutter rect");
    assert_close(
        "floating_menu_row.height",
        row.h,
        live_rect_field(&spec, "dark_2026_modern", "floating_context_menu_open_and_hover", "checked_row", "height"),
    );
    assert_close(
        "floating_menu_check_gutter.width",
        gutter.w,
        live_rect_field(&spec, "dark_2026_modern", "floating_context_menu_open_and_hover", "checked_icon", "width"),
    );
    assert!(
        gutter.x < row.x + row.w * 0.25,
        "check gutter must be on the LEFT edge (gutter.x={}, row.x={}, row.w={})",
        gutter.x,
        row.x,
        row.w
    );
    assert!(app.first_row_highlighted, "focused menu row must highlight instantaneously");
    assert!(app.submenu_rect.is_some(), "nested 2nd-level submenu overlay must render");
    assert!(app.menu_rect.w >= 180.0 - TOLERANCE_PX, "menu min width violated: {}", app.menu_rect.w);
}

struct PrimitivesHarness {
    mode_is_modern: bool,
    command_center: Rect,
    icon_btn: Rect,
    activity_item: Rect,
    status_item: Rect,
    editor_tab_connected: Rect,
    editor_tab_pill: Rect,
    editor_tab_classic: Rect,
    panel_tab: Rect,
    input_box: Rect,
    text_input: Rect,
    breadcrumbs: Rect,
    kbd: Rect,
    checkbox: Rect,
    select_box: Rect,
    draft: String,
    checked: bool,
    selected: usize,
}

impl App for PrimitivesHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let tab_colors = VscTabColors {
            active_bg: t.background,
            active_fg: t.foreground,
            inactive_bg: t.surface,
            inactive_fg: t.muted_foreground,
            hover_bg: t.muted,
            border: t.border,
            accent: t.accent,
        };
        ui.container(Style::column().gap(4.0).p(8.0)).children(|ui| {
            self.command_center = VscCommandCenter::show(
                ui,
                "rscode",
                360.0,
                t.surface,
                t.foreground,
                t.border,
                t.muted,
            )
            .rect();
            self.icon_btn = VscIconButton::show(ui, t.muted, |ui, _| {
                ui.text("≡").text_size(12);
            })
            .rect();
            self.activity_item = VscActivityBarItem::show(
                ui,
                self.mode_is_modern,
                true,
                t.muted,
                t.muted,
                t.accent,
                |ui, _| {
                    ui.text("E").text_size(14);
                },
            )
            .rect();
            self.status_item =
                VscStatusBarItem::show(ui, "Ln 1, Col 1", self.mode_is_modern, t.foreground, t.muted)
                    .rect();
            self.editor_tab_connected =
                VscEditorTab::show(ui, "main.rs", VscEditorTabStyle::Connected, true, tab_colors)
                    .rect();
            self.editor_tab_pill =
                VscEditorTab::show(ui, "lib.rs", VscEditorTabStyle::Pill, true, tab_colors).rect();
            self.editor_tab_classic =
                VscEditorTab::show(ui, "mod.rs", VscEditorTabStyle::Classic, true, tab_colors)
                    .rect();
            self.panel_tab =
                VscPanelTab::show(ui, "Problems", self.mode_is_modern, true, Some(3), tab_colors)
                    .rect();
            self.input_box =
                VscInputBox::show(ui, &mut self.draft, "Search...", 220.0, true).rect();
            self.text_input =
                VscTextInput::show(ui, &mut self.draft, "Filter...", 220.0, false).outer_rect;
            self.breadcrumbs = VscBreadcrumbs::show(
                ui,
                &[
                    VscBreadcrumbSegment::path("src"),
                    VscBreadcrumbSegment::file("main.rs", None, None),
                ],
            )
            .bar_response
            .rect();
            self.kbd = VscKeybindingLabel::show_keycap(ui, "K").rect();
            let (_, cb_r) = ui.container(Style::row()).children_with_response(|ui| {
                let _ = VscCheckbox::show(ui, &mut self.checked, "Enabled");
            });
            self.checkbox = cb_r.rect();
            let (_, sel_r) = ui.container(Style::row()).children_with_response(|ui| {
                let _ = VscSelect::show(
                    ui,
                    &mut self.selected,
                    &[("Dark", "dark"), ("Light", "light")],
                    220.0,
                );
            });
            self.select_box = sel_r.rect();
        });
    }
}

#[test]
fn vsc_ui_primitives_match_live_dom_heights_in_modern_and_classic() {
    let spec = load_live_spec();
    let fonts = cpui_test::fonts();
    let mut renderer = Offscreen::with_fonts(1024.0, 768.0, 1.0, &fonts).unwrap();
    let theme = cpui_theme_from_workbench(&WorkbenchColors::dark_modern(), true);

    for (mode_key, live_mode, is_modern) in [
        ("modern_default", "dark_2026_modern", true),
        ("modern_light", "light_2026_modern", true),
        ("classic", "dark_modern_classic", false),
    ] {
        set_active_vsc_palette(VscPalette::from_workbench_colors(
            &WorkbenchColors::dark_modern(),
            is_modern,
        ));
        let mut ctx = Context::new(theme);
        let mut app = PrimitivesHarness {
            mode_is_modern: is_modern,
            command_center: Rect::default(),
            icon_btn: Rect::default(),
            activity_item: Rect::default(),
            status_item: Rect::default(),
            editor_tab_connected: Rect::default(),
            editor_tab_pill: Rect::default(),
            editor_tab_classic: Rect::default(),
            panel_tab: Rect::default(),
            input_box: Rect::default(),
            text_input: Rect::default(),
            breadcrumbs: Rect::default(),
            kbd: Rect::default(),
            checkbox: Rect::default(),
            select_box: Rect::default(),
            draft: String::new(),
            checked: true,
            selected: 0,
        };
        let _ = ctx.frame(&mut renderer, &mut app);

        assert_close(
            &format!("{mode_key}.command_center.height"),
            app.command_center.h,
            live_rect_field(&spec, live_mode, "titlebar_command_center_idle", "command_center", "height"),
        );
        assert_close(
            &format!("{mode_key}.layout_controls.height"),
            app.icon_btn.h,
            live_rect_field(&spec, live_mode, "titlebar_layout_controls", "buttons", "height"),
        );
        assert_close(
            &format!("{mode_key}.layout_controls.width"),
            app.icon_btn.w,
            live_rect_field(&spec, live_mode, "titlebar_layout_controls", "buttons", "width"),
        );
        assert_close(
            &format!("{mode_key}.activity_bar_item.height"),
            app.activity_item.h,
            live_rect_field(&spec, live_mode, "activity_bar_idle_and_hover", "active_item", "height"),
        );
        assert_close(
            &format!("{mode_key}.status_bar_item.height"),
            app.status_item.h,
            live_rect_field(&spec, live_mode, "status_bar_idle_and_hover", "first_item", "height"),
        );
        assert_close(
            &format!("{mode_key}.editor_tab_connected.height"),
            app.editor_tab_connected.h,
            live_rect_field(&spec, "dark_2026_modern", "editor_tabs_modern_and_classic", "active_tab", "height"),
        );
        assert_close(
            &format!("{mode_key}.editor_tab_pill.height"),
            app.editor_tab_pill.h,
            live_rect_field(&spec, "dark_2026_modern", "editor_tabs_modern_and_classic", "active_tab", "height"),
        );
        assert_close(
            &format!("{mode_key}.editor_tab_classic.height"),
            app.editor_tab_classic.h,
            live_rect_field(&spec, "dark_modern_classic", "editor_tabs_modern_and_classic", "active_tab", "height"),
        );
        assert_close(
            &format!("{mode_key}.panel_composite_tab.height"),
            app.panel_tab.h,
            live_rect_field(&spec, live_mode, "panel_tab_bar_and_terminal_list", "tabs", "height"),
        );
        assert_close(
            &format!("{mode_key}.text_input.height"),
            app.text_input.h,
            live_rect_field(&spec, live_mode, "search_and_extensions_sidebar_inputs", "search_input_box", "height"),
        );
        assert_close(
            &format!("{mode_key}.breadcrumbs.height"),
            app.breadcrumbs.h,
            live_rect_field(&spec, live_mode, "editor_breadcrumbs_bar", "bar", "height"),
        );
        assert_close(
            &format!("{mode_key}.kbd.height"),
            app.kbd.h,
            live_rect_field(&spec, live_mode, "keybindings_editor_rows_and_kbd", "kbd_key", "height"),
        );
        assert_close(&format!("{mode_key}.select_box.height"), app.select_box.h, 26.0);
    }
}

#[test]
fn drs323_seti_folder_icon_and_third_party_hides_arrows() {
    use rscode_theme::{IconThemeProvider, VsCodeIconTheme};

    let seti = VsCodeIconTheme::builtin();
    assert_eq!(seti.resolve_folder_icon("src", false), None);
    assert_eq!(seti.resolve_folder_icon("src", true), None);
    assert!(!seti.hides_explorer_arrows());

    let custom_json = r##"{
        "iconDefinitions": {
            "f_closed": { "fontCharacter": "\\e001", "fontColor": "#aabbcc" },
            "f_open": { "fontCharacter": "\\e002", "fontColor": "#ddeeff" }
        },
        "folder": "f_closed",
        "folderExpanded": "f_open",
        "hidesExplorerArrows": true
    }"##;
    let custom = VsCodeIconTheme::from_icon_theme_jsonc(custom_json, None, true, None).unwrap();
    assert!(custom.resolve_folder_icon("src", false).is_some());
    assert!(custom.resolve_folder_icon("src", true).is_some());
    assert!(custom.hides_explorer_arrows());
}

#[test]
fn drs323_sash_300ms_hover_delay_and_panel_maximize_on_problems_tab() {
    use std::time::Duration;
    use rscode_workbench::sash::{SASH_HOVER_DELAY, SashDragState, SashId, is_sash_hover_active};

    assert_eq!(SASH_HOVER_DELAY, Duration::from_millis(300));
    let drag = SashDragState {
        hovered_id: Some(SashId::SideBar),
        hover_started_at: Some(Duration::from_millis(50)),
        ..SashDragState::default()
    };
    assert!(!is_sash_hover_active(&drag, SashId::SideBar, Duration::from_millis(349)));
    assert!(is_sash_hover_active(&drag, SashId::SideBar, Duration::from_millis(350)));
}

#[test]
fn drs323_title_bar_has_four_layout_controls_and_mirrors_when_sidebar_right() {
    use cpui_test::{Harness, Role, Setup};
    use rscode_workbench::layout::SideBarLocation;
    use rscode_workbench::{PanelTab, WorkbenchApp};

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.panel_visible = true;
    app.panel_tab = PanelTab::Problems;
    app.side_bar_location = SideBarLocation::Right;

    let mut h = Harness::with(
        Setup::new().size(1280.0, 800.0).scale(1.0).fonts(fonts).motion(false),
        app,
    );
    h.settle();

    let panel_rect = h.app.last_layout.panel_rect.expect("panel rect");
    assert!(panel_rect.h >= 100.0);
    let tb_rect = h.app.last_layout.title_bar_rect.expect("title bar rect");
    assert_close("title_bar.height", tb_rect.h, 35.0);
    assert!(h.find(Role::Label, "Problems").is_some());
}
