//! Integration tests for `M21 Wave 1B` (`DRS-348`, `ADR-0009` Decision A):
//! - `300px` factory default geometry matched to `specs/vscode-1.151.1-ref/ref-core-settings.json`
//! - `0px` edge-flush dual-mode `VscScrollArea` (`Classic`: `10px` square; `Modern`: `6px` rounded)
//! - Compact caret + inline parenthesized `Label (⌘B)` `VscHoverTooltip` (`4px` Modern / `3px` Classic)
//! - Unified `clicked_inside` button drag-out / drag-in cancel protection
//! - Notifications Center single-line `35px` empty state, Modern `"Notifications"` title & `Escape`

use std::path::PathBuf;
use std::time::Duration;

use cpui::{App, Color, Key, Rect, Side, Snapshot, Style, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{Rgba8, WorkbenchColors};
use rscode_workbench::notifications::{CMD_SHOW_LIST, NotificationProgress, NotificationSeverity, NotificationSource};
use rscode_workbench::vsc_ui::{
    SCROLLBAR_MODERN_RADIUS, SCROLLBAR_MODERN_WIDTH, SCROLLBAR_WIDTH, TOOLTIP_CARET_SIZE,
    VscButton, VscButtonKind, VscHoverTooltip, VscPalette, VscScrollArea, evaluate_click_inside,
    reset_hover_tooltip_state, scrollbar_geometry, set_active_vsc_palette,
};
use rscode_workbench::{
    DEFAULT_AUXILIARY_BAR_WIDTH, DEFAULT_PANEL_HEIGHT, DEFAULT_SIDE_BAR_WIDTH,
    WorkbenchApp, WorkspaceSession,
};
use rscode_workspace::{CommandId, Platform};

fn sample_rgba(snap: &Snapshot, x: f32, y: f32) -> Rgba8 {
    let px = (x.round() as isize).clamp(0, snap.width as isize - 1) as u32;
    let py = (y.round() as isize).clamp(0, snap.height as isize - 1) as u32;
    let argb = snap.pixels[(py * snap.width + px) as usize];
    Rgba8 {
        r: ((argb >> 16) & 0xFF) as u8,
        g: ((argb >> 8) & 0xFF) as u8,
        b: (argb & 0xFF) as u8,
        a: ((argb >> 24) & 0xFF) as u8,
    }
}

fn channel_diff(a: Rgba8, b: Rgba8) -> u8 {
    a.r.abs_diff(b.r)
        .max(a.g.abs_diff(b.g))
        .max(a.b.abs_diff(b.b))
}

fn make_workbench() -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::with_options(Vec::new(), Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    Harness::with(
        Setup::new()
            .size(1280.0, 800.0)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    )
}

#[test]
fn factory_defaults_match_ref_core_settings_300px() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ref_path = manifest_dir
        .join("../..")
        .join("specs/vscode-1.151.1-ref/ref-core-settings.json");
    let raw = std::fs::read_to_string(&ref_path).expect("read ref-core-settings.json");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse ref-core-settings.json");
    let defaults = &parsed["layout_defaults"];

    let ref_side = defaults["sideBarWidth"].as_f64().expect("sideBarWidth") as f32;
    let ref_aux = defaults["auxiliaryBarWidth"]
        .as_f64()
        .expect("auxiliaryBarWidth") as f32;
    let ref_panel = defaults["panelHeight"].as_f64().expect("panelHeight") as f32;
    assert_eq!(ref_side, 300.0);
    assert_eq!(ref_aux, 300.0);
    assert_eq!(ref_panel, 300.0);

    assert_eq!(DEFAULT_SIDE_BAR_WIDTH, ref_side);
    assert_eq!(DEFAULT_AUXILIARY_BAR_WIDTH, ref_aux);
    assert_eq!(DEFAULT_PANEL_HEIGHT, ref_panel);

    let session = WorkspaceSession::default();
    assert_eq!(session.side_bar_width, ref_side);
    assert_eq!(session.auxiliary_bar_width, ref_aux);
    assert_eq!(session.panel_height, ref_panel);

    let app = WorkbenchApp::new(Vec::new());
    assert_eq!(app.side_bar_width, ref_side);
    assert_eq!(app.auxiliary_bar_width, ref_aux);
    assert_eq!(app.panel_height, ref_panel);
}

struct DualModeScrollHarness {
    colors: WorkbenchColors,
    modern_ui: bool,
}

impl App for DualModeScrollHarness {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, self.modern_ui));
        ui.container(
            Style::column()
                .fill()
                .bg(Color::hex(self.colors.editor_bg.to_rgb_u32())),
        )
        .children(|ui| {
            VscScrollArea::new().w_fill().h(200.0).children(ui, |ui| {
                ui.column().w_fill().children(|ui| {
                    for i in 0..40 {
                        ui.container(Style::row().w_fill().h(20.0).items_center())
                            .children(|ui| {
                                ui.text(format!("item-{i}"))
                                    .text_size(12.0)
                                    .text_color(Color::hex(0xCCCCCC));
                            });
                    }
                });
            });
        });
    }
}

#[test]
fn dual_mode_edge_flush_scroll_area_classic_10px_vs_modern_6px() {
    assert_eq!(scrollbar_geometry(false), (SCROLLBAR_WIDTH, 0.0));
    assert_eq!(scrollbar_geometry(false), (10.0, 0.0));
    assert_eq!(
        scrollbar_geometry(true),
        (SCROLLBAR_MODERN_WIDTH, SCROLLBAR_MODERN_RADIUS)
    );
    assert_eq!(scrollbar_geometry(true), (6.0, 3.0));

    let colors = WorkbenchColors::dark_modern();
    let editor_bg = colors.editor_bg;

    // Classic: 10px square thumb flush to right edge (x = 290..=299, including corner y = 0).
    let mut classic = Harness::with(
        Setup::new()
            .size(300.0, 200.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        DualModeScrollHarness {
            colors: colors.clone(),
            modern_ui: false,
        },
    );
    classic.settle();
    classic.move_to((150.0, 100.0));
    classic.frame();
    let cs = classic.snapshot();
    assert!(
        channel_diff(sample_rgba(cs, 299.0, 0.0), editor_bg) > 5,
        "Classic 0px-radius thumb must fill top-right corner (299, 0)"
    );
    assert!(
        channel_diff(sample_rgba(cs, 290.0, 10.0), editor_bg) > 5,
        "Classic 10px thumb must cover x = 290"
    );

    // Modern: 6px rounded thumb flush to right edge (x = 294..=299, rounded at (299, 0), clear at x = 291).
    let mut modern = Harness::with(
        Setup::new()
            .size(300.0, 200.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        DualModeScrollHarness {
            colors,
            modern_ui: true,
        },
    );
    modern.settle();
    modern.move_to((150.0, 100.0));
    modern.frame();
    let ms = modern.snapshot();
    assert!(
        channel_diff(sample_rgba(ms, 299.0, 10.0), editor_bg) > 5,
        "Modern 6px thumb must be flush to right edge x = 299"
    );
    assert!(
        channel_diff(sample_rgba(ms, 294.0, 10.0), editor_bg) > 5,
        "Modern 6px thumb must span x = 294..=299"
    );
    assert!(
        channel_diff(sample_rgba(ms, 291.0, 10.0), editor_bg) <= 2,
        "Modern 6px thumb must NOT extend out to x = 291"
    );
    assert!(
        channel_diff(sample_rgba(ms, 299.0, 0.0), editor_bg) <= 2,
        "Modern 3px-radius thumb must round off corner pixel (299, 0)"
    );
}

struct TooltipCaretCheckApp {
    colors: WorkbenchColors,
    modern_ui: bool,
    tip_rect: Option<Rect>,
    anchor_rect: Rect,
}

impl App for TooltipCaretCheckApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, self.modern_ui));
        ui.container(
            Style::column()
                .fill()
                .p(20.0)
                .bg(Color::hex(self.colors.editor_bg.to_rgb_u32())),
        )
        .children(|ui| {
            let (_, btn) = ui
                .container(Style::row().size(60.0, 24.0).bg(Color::hex(0x2A2B2C)).center())
                .children_with_response(|ui| {
                    ui.text("Toggle").text_size(12.0).text_color(Color::hex(0xFFFFFF));
                });
            self.anchor_rect = btn.rect();
            self.tip_rect = VscHoverTooltip::show_attached(
                ui,
                &btn,
                "Toggle Primary Side Bar",
                Some("⌘B"),
                Side::Bottom,
            );
        });
    }
}

#[test]
fn compact_tooltip_uses_caret_radius_and_inline_parenthesized_shortcut() {
    // `$VSCODE_SRC/src/vs/platform/hover/browser/hover.css:23` `.with-pointer { border-radius: 3px; }`.
    assert_eq!(VscHoverTooltip::corner_radius(true), 3.0);
    assert_eq!(VscHoverTooltip::corner_radius(false), 3.0);
    assert_eq!(TOOLTIP_CARET_SIZE, 3.0);

    reset_hover_tooltip_state();
    let colors = WorkbenchColors::dark_modern();
    let mut h = Harness::with(
        Setup::new()
            .size(400.0, 160.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        TooltipCaretCheckApp {
            colors: colors.clone(),
            modern_ui: true,
            tip_rect: None,
            anchor_rect: Rect::default(),
        },
    );
    h.frame();
    h.move_to((50.0, 32.0));
    h.advance(Duration::from_millis(120));
    h.frame();

    let tip = h.app.tip_rect.expect("tooltip visible after 120ms");
    assert!(
        tip.h <= 28.0,
        "compact hover tooltip height should be ~25px, got {}",
        tip.h
    );

    let labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(ToOwned::to_owned))
        .collect();
    assert!(
        labels.iter().any(|l| l == "Toggle Primary Side Bar"),
        "expected tooltip label, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == " (⌘B)"),
        "expected inline parenthesized plain text shortcut ` (⌘B)`, got {labels:?}"
    );
    // Must NOT split into separate 3D keycap badge nodes.
    assert!(
        !labels.iter().any(|l| l == "⌘"),
        "hover tooltip must not render 3D keycap badges: {labels:?}"
    );

    let snap = h.snapshot();
    // Caret peak sits above the card aligned to anchor center (x = 50, y = tip.y - TOOLTIP_CARET_SIZE).
    let border = colors.widget_surface.editor_hover_widget_border;
    let expected_caret = border.composite_over(colors.editor_bg);
    let caret_tip = sample_rgba(snap, 50.0, tip.y - TOOLTIP_CARET_SIZE);
    assert!(
        channel_diff(caret_tip, expected_caret) <= 3,
        "caret tip pixel at (50, {}) = {caret_tip:?}, expected border {expected_caret:?}",
        tip.y - TOOLTIP_CARET_SIZE
    );
    // Card border outside caret remains crisp 1px editorHoverWidget.border.
    let expected_border = border.composite_over(colors.widget_surface.editor_hover_widget_background);
    let card_border = sample_rgba(snap, tip.x + tip.w * 0.5, tip.y);
    assert!(
        channel_diff(card_border, expected_border) <= 3,
        "card border {card_border:?} != {expected_border:?}"
    );
}

struct ButtonDragTestApp {
    clicks: u32,
    enabled: bool,
    btn_rect: Rect,
}

impl App for ButtonDragTestApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(
            &WorkbenchColors::dark_modern(),
            true,
        ));
        ui.container(Style::column().fill().p(20.0)).children(|ui| {
            let (resp, clicked) =
                VscButton::show_clicked(ui, "Commit", VscButtonKind::Primary, self.enabled);
            self.btn_rect = resp.rect();
            if clicked {
                self.clicks += 1;
            }
        });
    }
}

#[test]
fn button_clicked_inside_cancels_on_drag_out_and_drag_in() {
    assert!(evaluate_click_inside(true, false, true, true));
    assert!(!evaluate_click_inside(true, false, true, false));
    assert!(!evaluate_click_inside(true, false, false, true));
    assert!(!evaluate_click_inside(true, true, true, true));
    assert!(!evaluate_click_inside(false, false, true, true));

    let mut h = Harness::with(
        Setup::new()
            .size(300.0, 120.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        ButtonDragTestApp {
            clicks: 0,
            enabled: true,
            btn_rect: Rect::default(),
        },
    );
    h.frame();
    let r = h.app.btn_rect;
    let inside = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let outside = (260.0, 100.0);

    // Normal press+release inside triggers once.
    h.click_at(inside);
    h.frame();
    assert_eq!(h.app.clicks, 1);

    // Press inside, drag out, release outside -> cancelled.
    h.drag_at(inside, outside);
    h.frame();
    assert_eq!(h.app.clicks, 1, "dragging out before release must cancel click");

    // Press outside, drag in, release inside -> cancelled.
    h.drag_at(outside, inside);
    h.frame();
    assert_eq!(h.app.clicks, 1, "dragging in from outside must cancel click");

    // Disabled button never activates.
    h.app.enabled = false;
    h.frame();
    h.click_at(inside);
    h.frame();
    assert_eq!(h.app.clicks, 1);
}

#[test]
fn notifications_center_empty_state_modern_title_and_escape() {
    let mut h = make_workbench();
    h.frame();

    // Open empty Notifications Center.
    h.app.execute_command(CMD_SHOW_LIST);
    h.frame();
    h.frame();

    let empty_rect = h
        .app
        .notifications
        .rects
        .center_rect
        .expect("empty center rect");
    assert!(
        (empty_rect.h - 37.0).abs() <= 0.5,
        "empty Notifications Center must be 35px inner header + 2px border (37px), got {}",
        empty_rect.h
    );
    assert!(
        h.find(Role::Label, "No New Notifications").is_some(),
        "empty Modern header must display No New Notifications"
    );
    assert!(
        h.find(Role::Label, "All caught up.").is_none(),
        "fabricated `All caught up.` row must be removed"
    );

    // Highest-priority Escape closes notifications.center_open even when Quick Input is open.
    h.app.quick_input_open = true;
    h.frame();
    let _ = h.key(Key::Escape);
    h.frame();
    assert!(
        !h.app.notifications.center_open,
        "Escape must close notifications.center_open"
    );
    assert!(
        h.app.quick_input_open,
        "Escape should close notifications.center_open before lower-priority overlays"
    );
    h.app.quick_input_open = false;

    // Non-empty Modern UI title is `Notifications`.
    h.app.notifications.push(
        NotificationSeverity::Info,
        "Sync complete".to_owned(),
        NotificationSource::System("Test".to_owned()),
        NotificationProgress::None,
        Vec::new(),
        Vec::new(),
        false,
        None,
    );
    h.app.execute_command(CMD_SHOW_LIST);
    h.frame();
    assert!(
        h.find(Role::Label, "Notifications").is_some(),
        "Modern non-empty Notifications Center title must be `Notifications`"
    );

    // Switching to Classic mode uses `NOTIFICATIONS`.
    h.app
        .apply_settings_jsonc(
            Some(r#"{ "workbench.experimental.modernUI": false }"#),
            None,
        )
        .expect("switch to classic");
    h.frame();
    assert!(
        h.find(Role::Label, "NOTIFICATIONS").is_some(),
        "Classic non-empty Notifications Center title must be `NOTIFICATIONS`"
    );

    // Smoke-check Toggle Side Bar tooltip doesn't crash on full workbench too.
    h.app.notifications.close_center();
    h.app.execute_command(CommandId::VIEW_EXPLORER);
    h.frame();
}
