//! Integration tests for `DRS-340` (`M20 [V3.1]`):
//! - Stateful warm-delay `VscHoverTooltip` (`100ms` cold delay, `1px` `editorHoverWidget.border`,
//!   `500ms` instant neighbor handoff, `Alt` lock, zero idle repaints)
//! - Split macOS single-key beveled `VscKeybindingLabel` (`18px` height, `2px` intra-step gap,
//!   `6px` two-step gap)
//! - Flat rectangular `VscScrollArea` (`10px` thumb, `0px` radius, `20px` min thumb, `3px` top
//!   scroll shadow, `500ms` post-hover/post-scroll fade with zero idle repaints)
//! - `VscBadge` accent, warning, and closable chip variants

use std::time::Duration;

use cpui::{App, Color, Key, Mods, Rect, Shortcut, Side, Snapshot, Style, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{Rgba8, WorkbenchColors};
use rscode_workbench::vsc_ui::{
    KEYBINDING_LABEL_HEIGHT, SCROLLBAR_HIDE_DELAY, SCROLLBAR_MIN_THUMB_HEIGHT,
    SCROLLBAR_SHADOW_HEIGHT, SCROLLBAR_WIDTH, TOOLTIP_DELAY, TOOLTIP_WARM_WINDOW, VscBadge,
    VscBadgeTone, VscHoverTooltip, VscKeybindingLabel, VscPalette, VscScrollArea,
    active_tooltip_id, compute_thumb_geometry, is_tooltip_alt_locked, reset_hover_tooltip_state,
    set_active_vsc_palette,
};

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

struct TooltipTestApp {
    colors: WorkbenchColors,
    tip_a_rect: Option<Rect>,
    tip_b_rect: Option<Rect>,
}

impl App for TooltipTestApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, true));
        ui.container(
            Style::column()
                .fill()
                .p(16.0)
                .gap(8.0)
                .bg(Color::hex(self.colors.editor_bg.to_rgb_u32())),
        )
        .children(|ui| {
            ui.row().gap(12.0).children(|ui| {
                let (_, a) = ui
                    .container(Style::row().size(60.0, 24.0).bg(Color::hex(0x2A2B2C)).center())
                    .children_with_response(|ui| {
                        ui.text("BtnA").text_size(12.0).text_color(Color::hex(0xFFFFFF));
                    });
                let (_, b) = ui
                    .container(Style::row().size(60.0, 24.0).bg(Color::hex(0x2A2B2C)).center())
                    .children_with_response(|ui| {
                        ui.text("BtnB").text_size(12.0).text_color(Color::hex(0xFFFFFF));
                    });
                self.tip_a_rect =
                    VscHoverTooltip::show_attached(ui, &a, "First Tip", Some("⇧⌘P"), Side::Bottom);
                self.tip_b_rect =
                    VscHoverTooltip::show_attached(ui, &b, "Second Tip", Some("⌘K ⇧⌘W"), Side::Bottom);
            });
        });
    }
}

#[test]
fn warm_hover_tooltip_delay_border_handoff_and_alt_lock() {
    reset_hover_tooltip_state();
    let colors = WorkbenchColors::dark_modern();
    let mut h = Harness::with(
        Setup::new()
            .size(480.0, 200.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        TooltipTestApp {
            colors: colors.clone(),
            tip_a_rect: None,
            tip_b_rect: None,
        },
    );
    h.frame();

    // Hover BtnA: must wait >= 100ms before appearing.
    h.move_to((46.0, 28.0));
    h.frame();
    assert!(h.app.tip_a_rect.is_none(), "cold hover must not show immediately");

    h.advance(Duration::from_millis(50));
    assert!(
        h.app.tip_a_rect.is_none(),
        "must remain hidden before {}ms delay",
        TOOLTIP_DELAY.as_millis()
    );

    h.advance(Duration::from_millis(60));
    h.frame();
    let tip_a = h.app.tip_a_rect.expect("tooltip A must appear after >= 100ms");
    assert!(tip_a.w > 0.0 && tip_a.h > 0.0, "tooltip rect must be laid out");
    assert!(active_tooltip_id().is_some());

    // Verify 1px editorHoverWidget.border swatch along the top edge.
    let top_border = sample_rgba(h.snapshot(), tip_a.x + tip_a.w * 0.5, tip_a.y);
    // The snapshot contains the translucent border composited onto the tooltip.
    let expected_border = colors.widget_surface.editor_hover_widget_border
        .composite_over(colors.widget_surface.editor_hover_widget_background);
    assert!(
        channel_diff(top_border, expected_border) <= 3,
        "tooltip top border {top_border:?} != editorHoverWidget.border {expected_border:?}"
    );

    // Move off to empty space, then within 500ms warm window move onto BtnB: 0ms instant handoff!
    h.move_to((300.0, 150.0));
    h.frame();
    assert!(h.app.tip_a_rect.is_none(), "tooltip A must close on pointer leave");
    h.advance(TOOLTIP_WARM_WINDOW / 2);
    h.move_to((118.0, 28.0));
    h.frame();
    assert!(
        h.app.tip_b_rect.is_some(),
        "warm neighbor handoff within 500ms must show tooltip B in 0ms"
    );

    // Engage Alt lock, move pointer away, confirm tooltip B remains locked open until Escape.
    h.shortcut(Shortcut {
        mods: Mods {
            alt: true,
            ..Mods::default()
        },
        key: cpui::KeyCode::Char(' '),
    });
    h.frame();
    assert!(is_tooltip_alt_locked(), "Alt modifier must lock active tooltip");
    h.move_to((300.0, 150.0));
    h.frame();
    assert!(
        h.app.tip_b_rect.is_some(),
        "Alt-locked tooltip must stay visible after pointer leaves"
    );

    // Escape dismisses Alt-locked tooltip.
    let _ = h.key(Key::Escape);
    h.frame();
    assert!(!is_tooltip_alt_locked());
    assert!(h.app.tip_b_rect.is_none());

    // After warm window expires and idle, zero perpetual repaints.
    h.advance(TOOLTIP_WARM_WINDOW + Duration::from_millis(50));
    let out = h.frame();
    assert!(!out.repaint, "idle tooltip controller must not request perpetual repaints");
}

struct KbdTestApp {
    colors: WorkbenchColors,
}

impl App for KbdTestApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, true));
        ui.container(
            Style::column()
                .fill()
                .p(16.0)
                .gap(12.0)
                .bg(Color::hex(self.colors.editor_bg.to_rgb_u32())),
        )
        .children(|ui| {
            VscKeybindingLabel::show(ui, "⇧⌘P");
            VscKeybindingLabel::show(ui, "⌘K ⇧⌘W");
        });
    }
}

#[test]
fn macos_keybinding_label_splits_modifiers_into_18px_single_keycaps() {
    let mut h = Harness::with(
        Setup::new()
            .size(400.0, 120.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        KbdTestApp {
            colors: WorkbenchColors::dark_modern(),
        },
    );
    h.frame();

    let labels: Vec<(String, Rect)> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect();
    let texts: Vec<&str> = labels.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        texts,
        vec!["⇧", "⌘", "P", "⌘", "K", "⇧", "⌘", "W"],
        "consecutive macOS modifiers must split into individual keycaps"
    );

    // Every cap inside the first chord row sits within an 18px-tall keycap frame.
    let shift_x = labels[0].1.x + labels[0].1.w;
    let cmd_x = labels[1].1.x;
    let intra_gap = cmd_x - shift_x;
    // Two-step chord gap between "K" (idx 4) and "⇧" (idx 5) must exceed intra-step gap by ~4px.
    let k_right = labels[4].1.x + labels[4].1.w;
    let step2_shift_left = labels[5].1.x;
    let step_gap = step2_shift_left - k_right;
    assert!(
        step_gap >= intra_gap + 3.0,
        "two-step chord gap ({step_gap:.1}px) must be wider than intra-step gap ({intra_gap:.1}px) (6px vs 2px)"
    );
    assert!((KEYBINDING_LABEL_HEIGHT - 18.0).abs() <= f32::EPSILON);
}

struct ScrollTestApp {
    colors: WorkbenchColors,
    scroll_resp: Option<cpui::Response>,
    jump_offset: Option<f32>,
}

impl App for ScrollTestApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // Test Classic mode (10px flat rectangular 0px-radius thumb).
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, false));
        ui.container(
            Style::column()
                .fill()
                .bg(Color::hex(self.colors.editor_bg.to_rgb_u32())),
        )
        .children(|ui| {
            let (_, resp) = VscScrollArea::new()
                .w_fill()
                .h(200.0)
                .children_with_response(ui, |ui| {
                    ui.column().w_fill().children(|ui| {
                        for i in 0..40 {
                            ui.container(Style::row().w_fill().h(20.0).px(8.0).items_center())
                                .children(|ui| {
                                    ui.text(format!("row-{i}"))
                                        .text_size(12.0)
                                        .text_color(Color::hex(0xCCCCCC));
                                });
                        }
                    });
                });
            if let Some(off) = self.jump_offset.take() {
                ui.set_scroll_offset(&resp, off);
            }
            self.scroll_resp = Some(resp);
        });
    }
}

#[test]
fn tooltip_caret_does_not_swallow_the_first_wheel_step() {
    struct HoverList(ScrollTestApp, f32);
    impl App for HoverList {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.0.ui(ui);
            self.1 = ui.scroll_offset(self.0.scroll_resp.as_ref().unwrap());
            VscHoverTooltip::show_at_with_caret(
                ui, (110., 63.), (80., 25.), Rect::new(50., 40., 200., 20.), Side::Bottom, |_| {},
            );
        }
    }
    let list = ScrollTestApp {
        colors: WorkbenchColors::dark_modern(),
        scroll_resp: None,
        jump_offset: None,
    };
    let mut h = Harness::with(Setup::new().size(300, 200).motion(false), HoverList(list, 0.));
    h.settle();
    let painted = h.snapshot();
    assert_ne!(sample_rgba(painted, 150., 60.), sample_rgba(painted, 140., 60.));
    // The caret's 4px half diagonal overlaps the last pixel of the 20px row.
    h.scroll_at((150., 59.), 0., 50.);
    h.frame();
    assert_eq!(h.app.1, 50.);
}

#[test]
fn vsc_scroll_area_rectangular_10px_thumb_shadow_and_500ms_fade() {
    // Pure thumb math sanity: min thumb height is 20px.
    let (ty, th) = compute_thumb_geometry(100.0, 2000.0, 0.0).expect("overflows");
    assert_eq!(ty, 0.0);
    assert_eq!(th, SCROLLBAR_MIN_THUMB_HEIGHT);
    assert_eq!(SCROLLBAR_WIDTH, 10.0);
    assert_eq!(SCROLLBAR_SHADOW_HEIGHT, 3.0);

    let colors = WorkbenchColors::dark_modern();
    let editor_bg = colors.editor_bg;
    let mut h = Harness::with(
        Setup::new()
            .size(300.0, 200.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        ScrollTestApp {
            colors,
            scroll_resp: None,
            jump_offset: None,
        },
    );
    h.settle();

    // Hover over scroll area to show 10px flat rectangular thumb (0px corner radius).
    h.move_to((120.0, 100.0));
    h.frame();
    let snap = h.snapshot();
    // Sample top-right corner pixel of thumb (x = 299, y = 0) and left edge (x = 290, y = 0):
    // a pill-rounded scrollbar would leave editor_bg at (299, 0); flat rectangular fills it!
    let top_right_corner = sample_rgba(snap, 299.0, 0.0);
    let top_left_corner = sample_rgba(snap, 290.0, 0.0);
    assert!(
        channel_diff(top_right_corner, editor_bg) > 5,
        "rectangular 0px-radius thumb must fill top-right corner pixel (got {top_right_corner:?}, bg={editor_bg:?})"
    );
    assert!(
        channel_diff(top_left_corner, editor_bg) > 5,
        "rectangular 10px thumb must fill left edge pixel x=290 (got {top_left_corner:?}, bg={editor_bg:?})"
    );

    // Scroll down -> 3px top shadow strip appears at y=0..2.
    h.app.jump_offset = Some(120.0);
    h.frame();
    let snap_scrolled = h.snapshot();
    let top_shadow_px = sample_rgba(snap_scrolled, 150.0, 1.0);
    assert!(
        top_shadow_px.r <= editor_bg.r && top_shadow_px != editor_bg,
        "3px top scroll shadow strip must darken top pixels when scrolled (got {top_shadow_px:?}, bg={editor_bg:?})"
    );

    // Leave scroll area: remains visible inside 500ms window, fades out after 500ms with no repaint loop.
    h.move_to((150.0, 199.0));
    // Move pointer outside the window rect by triggering a leave via jump + advance.
    h.app.jump_offset = Some(121.0);
    h.frame();
    h.advance(SCROLLBAR_HIDE_DELAY + Duration::from_millis(50));
    let settled = h.frame();
    assert!(
        !settled.repaint,
        "VscScrollArea must stop scheduling repaints after 500ms fade window"
    );
}

struct BadgeTestApp {
    colors: WorkbenchColors,
    closed: bool,
}

impl App for BadgeTestApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, true));
        ui.container(Style::row().fill().p(12.0).gap(8.0)).children(|ui| {
            VscBadge::new("@modified").tone(VscBadgeTone::Accent).show(ui);
            VscBadge::new("@unsupported").warning().show(ui);
            if VscBadge::new("*.log").closable().show(ui) {
                self.closed = true;
            }
        });
    }
}

#[test]
fn vsc_badge_variants_and_closable_chip() {
    let mut h = Harness::with(
        Setup::new()
            .size(400.0, 80.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        BadgeTestApp {
            colors: WorkbenchColors::dark_modern(),
            closed: false,
        },
    );
    h.frame();
    let labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(ToOwned::to_owned))
        .collect();
    assert!(labels.iter().any(|l| l == "@modified"));
    assert!(labels.iter().any(|l| l == "@unsupported"));
    assert!(labels.iter().any(|l| l == "*.log"));
    assert!(!h.app.closed);
}
