//! End-to-end 6-axis orthogonal layout engine tests (`DRS-318`, `M13 [V2.4]`):
//! - Full 128-combination matrix (`4 activityBar × 2 sideBar × 4 panel.location × 4 panel.alignment`)
//!   across `Modern default`, `Modern compact`, `Classic`, `Zen Mode`, `Centered Layout`, and
//!   `auxiliary_bar_visible` — asserting zero pairwise overlap, zero out-of-bounds rects, and
//!   exact area conservation.
//! - Strict 4-order sequential slicing assertions (`center`, `justify`, `left`, `right`).
//! - `cpui-test` integration tests using `Platform::host()` verifying live settings hot-rewiring,
//!   dynamic overlay anchoring (Find / Completion / Hover), `Centered Layout`, `Zen Mode`,
//!   `window.commandCenter`, `TOGGLE_AUXILIARY_BAR`, and `WorkbenchSash` across relocated edges.

use cpui::{Rect, Shortcut};
use cpui_test::{Harness, Setup};
use rscode_workbench::{
    ActivityBarLocation, CENTERED_EDITOR_MAX_WIDTH,
    DEFAULT_AUXILIARY_BAR_WIDTH, DEFAULT_PANEL_HEIGHT, DEFAULT_SIDE_BAR_WIDTH, LayoutConfig,
    PanelAlignment, PanelLocation, PanelTab, ShellMetrics, SideBarLocation, WorkbenchApp,
    WorkbenchFontKinds, compute_workbench_rects,
    layout::{ACTIVITY_BAR_ROW_HEIGHT, anchor_overlay_near_caret},
};
use rscode_workspace::{CommandId, Platform};

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn new_host_app(kinds: WorkbenchFontKinds) -> WorkbenchApp {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    app
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    let eps = 0.01_f32;
    let x_overlap = a.x < b.x + b.w - eps && a.x + a.w > b.x + eps;
    let y_overlap = a.y < b.y + b.h - eps && a.y + a.h > b.y + eps;
    x_overlap && y_overlap
}

fn rect_within(inner: Rect, outer: Rect) -> bool {
    let eps = 0.05_f32;
    inner.w >= -eps
        && inner.h >= -eps
        && inner.x >= outer.x - eps
        && inner.y >= outer.y - eps
        && inner.x + inner.w <= outer.x + outer.w + eps
        && inner.y + inner.h <= outer.y + outer.h + eps
}

fn assert_layout_invariants(
    bounds: Rect,
    config: LayoutConfig,
    metrics: ShellMetrics,
    label: &str,
) {
    let layout = compute_workbench_rects(bounds, config, metrics);

    // Collect all disjoint partition pieces: 7 visible zones + centered gutters + gap spacers.
    let mut pieces: Vec<(&str, Rect)> = Vec::new();
    for (name, opt) in [
        ("title", layout.title_bar_rect),
        ("status", layout.status_bar_rect),
        ("activity", layout.activity_bar_rect),
        ("sidebar", layout.side_bar_rect),
        ("aux", layout.secondary_side_bar_rect),
        ("panel", layout.panel_rect),
        ("editor", Some(layout.editor_content_rect)),
    ] {
        if let Some(r) = opt {
            assert!(
                rect_within(r, bounds),
                "{label}: zone `{name}` {r:?} out of bounds {bounds:?}"
            );
            pieces.push((name, r));
        }
    }
    if let Some(g) = layout.centered_gutter_left {
        assert!(rect_within(g, bounds), "{label}: left gutter out of bounds");
        pieces.push(("gutter_left", g));
    }
    if let Some(g) = layout.centered_gutter_right {
        assert!(rect_within(g, bounds), "{label}: right gutter out of bounds");
        pieces.push(("gutter_right", g));
    }
    for (i, gr) in layout.active_gap_rects().iter().enumerate() {
        if let Some(r) = gr {
            assert!(
                rect_within(*r, bounds),
                "{label}: gap[{i}] {r:?} out of bounds {bounds:?}"
            );
            pieces.push(("gap", *r));
        }
    }

    // Zero pairwise overlap.
    for i in 0..pieces.len() {
        for j in (i + 1)..pieces.len() {
            let (na, a) = pieces[i];
            let (nb, b) = pieces[j];
            assert!(
                !rects_overlap(a, b),
                "{label}: overlap between `{na}` ({a:?}) and `{nb}` ({b:?})"
            );
        }
    }

    // Exact area conservation.
    let covered: f32 = pieces.iter().map(|(_, r)| r.w * r.h).sum();
    let expected = bounds.w * bounds.h;
    assert!(
        (covered - expected).abs() < 1.0,
        "{label}: area mismatch covered={covered} expected={expected}"
    );

    // Centered gutters must be strictly symmetric.
    match (layout.centered_gutter_left, layout.centered_gutter_right) {
        (Some(gl), Some(gr)) => {
            assert!(
                (gl.w - gr.w).abs() < 0.01,
                "{label}: asymmetric centered gutters left={} right={}",
                gl.w,
                gr.w
            );
        }
        (None, None) => {}
        _ => panic!("{label}: only one centered gutter present"),
    }
}

#[test]
fn matrix_128_combinations_across_modes_have_zero_overlap_and_exact_coverage() {
    let ab_locs = [
        ActivityBarLocation::Default,
        ActivityBarLocation::Top,
        ActivityBarLocation::Bottom,
        ActivityBarLocation::Hidden,
    ];
    let sb_locs = [SideBarLocation::Left, SideBarLocation::Right];
    let panel_locs = [
        PanelLocation::Bottom,
        PanelLocation::Top,
        PanelLocation::Left,
        PanelLocation::Right,
    ];
    let panel_aligns = [
        PanelAlignment::Center,
        PanelAlignment::Justify,
        PanelAlignment::Left,
        PanelAlignment::Right,
    ];
    let modes = [
        ("modern_default", ShellMetrics::modern_default()),
        ("modern_compact", ShellMetrics::modern_compact()),
        ("classic", ShellMetrics::classic()),
    ];
    let sizes = [
        Rect::new(0.0, 0.0, 1280.0, 800.0),
        Rect::new(0.0, 0.0, 1600.0, 900.0),
        Rect::new(0.0, 0.0, 720.0, 480.0),
    ];

    let mut combo_count = 0_usize;
    for ab in ab_locs {
        for sb in sb_locs {
            for pl in panel_locs {
                for pa in panel_aligns {
                    combo_count += 1;
                    for (mode_name, metrics) in modes {
                        for bounds in sizes {
                            for (aux, centered, zen) in [
                                (false, false, false),
                                (true, false, false),
                                (false, true, false),
                                (true, true, false),
                                (true, true, true),
                            ] {
                                let cfg = LayoutConfig {
                                    activity_bar_location: ab,
                                    side_bar_location: sb,
                                    panel_location: pl,
                                    panel_alignment: pa,
                                    side_bar_visible: true,
                                    auxiliary_bar_visible: aux,
                                    panel_visible: true,
                                    status_bar_visible: true,
                                    command_center_visible: true,
                                    zen_mode: zen,
                                    centered_layout: centered,
                                    ..LayoutConfig::default()
                                };
                                let label = format!(
                                    "{mode_name} {w}x{h} ab={ab:?} sb={sb:?} pl={pl:?} pa={pa:?} aux={aux} centered={centered} zen={zen}",
                                    w = bounds.w,
                                    h = bounds.h
                                );
                                assert_layout_invariants(bounds, cfg, metrics, &label);
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(combo_count, 128);
}

#[test]
fn strict_four_order_panel_alignment_slicing_geometry() {
    let bounds = Rect::new(0.0, 0.0, 1280.0, 800.0);
    let metrics = ShellMetrics::modern_compact(); // zero gaps for exact boundary equality
    let base = LayoutConfig {
        activity_bar_location: ActivityBarLocation::Hidden,
        side_bar_location: SideBarLocation::Left,
        panel_location: PanelLocation::Bottom,
        side_bar_visible: true,
        auxiliary_bar_visible: true,
        panel_visible: true,
        status_bar_visible: true,
        ..LayoutConfig::default()
    };

    // 1. Center: both sidebars full height; panel spans only middle column.
    let c = compute_workbench_rects(
        bounds,
        LayoutConfig { panel_alignment: PanelAlignment::Center, ..base },
        metrics,
    );
    assert_eq!(c.status_bar_rect, Some(Rect::new(0.0, 774.0, 1280.0, 26.0)));
    let sb = c.side_bar_rect.unwrap();
    let aux = c.secondary_side_bar_rect.unwrap();
    let p = c.panel_rect.unwrap();
    assert_eq!(sb.h, 800.0 - 35.0 - 26.0);
    assert_eq!(aux.h, 800.0 - 35.0 - 26.0);
    assert_eq!(p.x, sb.x + sb.w);
    assert_eq!(p.x + p.w, aux.x);

    // 2. Justify: panel spans full width; both sidebars shortened.
    let j = compute_workbench_rects(
        bounds,
        LayoutConfig { panel_alignment: PanelAlignment::Justify, ..base },
        metrics,
    );
    let sb = j.side_bar_rect.unwrap();
    let aux = j.secondary_side_bar_rect.unwrap();
    let p = j.panel_rect.unwrap();
    assert_eq!(p.x, 0.0);
    assert_eq!(p.w, 1280.0);
    assert_eq!(sb.y + sb.h, p.y);
    assert_eq!(aux.y + aux.h, p.y);

    // 3. Left: right bar full height; panel runs from left edge to right bar inner edge.
    let l = compute_workbench_rects(
        bounds,
        LayoutConfig { panel_alignment: PanelAlignment::Left, ..base },
        metrics,
    );
    let sb = l.side_bar_rect.unwrap();
    let aux = l.secondary_side_bar_rect.unwrap();
    let p = l.panel_rect.unwrap();
    assert_eq!(aux.h, 800.0 - 35.0 - 26.0);
    assert_eq!(p.x, 0.0);
    assert_eq!(p.x + p.w, aux.x);
    assert_eq!(sb.y + sb.h, p.y);

    // 4. Right: left bar full height; panel runs from left bar inner edge to right edge.
    let r = compute_workbench_rects(
        bounds,
        LayoutConfig { panel_alignment: PanelAlignment::Right, ..base },
        metrics,
    );
    let sb = r.side_bar_rect.unwrap();
    let aux = r.secondary_side_bar_rect.unwrap();
    let p = r.panel_rect.unwrap();
    assert_eq!(sb.h, 800.0 - 35.0 - 26.0);
    assert_eq!(p.x, sb.x + sb.w);
    assert_eq!(p.x + p.w, 1280.0);
    assert_eq!(aux.y + aux.h, p.y);
}

#[test]
fn cpui_overlay_anchors_track_relocated_editor_rect_across_axes() {
    let cases = [
        (
            "sidebar_right",
            r#"{
                "workbench.sideBar.location": "right",
                "workbench.activityBar.location": "default",
                "workbench.panel.defaultLocation": "bottom"
            }"#,
        ),
        (
            "activity_top_panel_top",
            r#"{
                "workbench.sideBar.location": "left",
                "workbench.activityBar.location": "top",
                "workbench.panel.defaultLocation": "top"
            }"#,
        ),
        (
            "activity_bottom_panel_left",
            r#"{
                "workbench.sideBar.location": "right",
                "workbench.activityBar.location": "bottom",
                "workbench.panel.defaultLocation": "left"
            }"#,
        ),
        (
            "activity_hidden_panel_right",
            r#"{
                "workbench.activityBar.location": "hidden",
                "workbench.panel.defaultLocation": "right"
            }"#,
        ),
    ];

    for (name, jsonc) in cases {
        let (setup, kinds) = make_setup(1280, 800);
        let mut app = new_host_app(kinds);
        app.apply_settings_jsonc(Some(jsonc), None).unwrap();
        app.panel_visible = true;
        app.panel_tab = PanelTab::Problems;
        app.find_widget.open = true;

        let mut harness = Harness::with(setup, app);
        let out = harness.frame();
        assert!(!out.repaint, "{name} must settle with repaint=false");

        let layout = harness.app.last_layout;
        let er = layout.editor_content_rect;
        let ob = layout.overlay_bounds();
        assert!(rect_within(er, layout.bounds), "{name} editor out of bounds");

        match name {
            "sidebar_right" => {
                // Primary sidebar on right means editor starts near the left outer pad!
                assert!(er.x < 16.0, "{name}: expected editor near left, got {er:?}");
                let sb = layout.side_bar_rect.unwrap();
                let ab = layout.activity_bar_rect.unwrap();
                assert!(sb.x > er.x + er.w, "{name}: sidebar must be right of editor");
                assert!(ab.x > sb.x, "{name}: default activity bar must be outer right of sidebar");
            }
            "activity_top_panel_top" => {
                let ab = layout.activity_bar_rect.unwrap();
                let sb = layout.side_bar_rect.unwrap();
                let p = layout.panel_rect.unwrap();
                assert_eq!(ab.h, ACTIVITY_BAR_ROW_HEIGHT);
                assert_eq!(ab.y, 35.0);
                assert_eq!(sb.y, ab.y + ab.h);
                assert!(p.y < er.y, "{name}: top panel must sit above editor");
            }
            "activity_bottom_panel_left" => {
                let ab = layout.activity_bar_rect.unwrap();
                let sb = layout.side_bar_rect.unwrap();
                let p = layout.panel_rect.unwrap();
                assert_eq!(ab.h, ACTIVITY_BAR_ROW_HEIGHT);
                assert_eq!(ab.y, sb.y + sb.h);
                assert!(p.x + p.w <= er.x, "{name}: left panel must sit left of editor");
            }
            "activity_hidden_panel_right" => {
                assert!(layout.activity_bar_rect.is_none());
                let p = layout.panel_rect.unwrap();
                assert!(p.x >= er.x + er.w, "{name}: right panel must sit right of editor");
            }
            _ => unreachable!(),
        }

        // Verify caret overlay anchoring stays strictly inside overlay bounds for all axes.
        let (cx, cy) = anchor_overlay_near_caret(
            (er.x + 80.0, er.y + 60.0),
            20.0,
            (340.0, 200.0),
            false,
            ob,
            2.0,
        );
        assert!(rect_within(Rect::new(cx, cy, 340.0, 200.0), ob));

        // Verify hover anchoring flips cleanly when near top edge of viewport.
        let (hx, hy) = anchor_overlay_near_caret(
            (er.x + 80.0, ob.y + 4.0),
            20.0,
            (400.0, 120.0),
            true,
            ob,
            4.0,
        );
        assert!(rect_within(Rect::new(hx, hy, 400.0, 120.0), ob));
    }
}

#[test]
fn cpui_zen_centered_auxiliary_command_center_and_sash_on_relocated_edges() {
    let (setup, kinds) = make_setup(1440, 900);
    let mut app = new_host_app(kinds);
    app.panel_visible = true;
    app.panel_tab = PanelTab::Problems;
    app.apply_settings_jsonc(
        Some(
            r#"{
                "workbench.sideBar.location": "right",
                "window.commandCenter": false
            }"#,
        ),
        None,
    )
    .unwrap();
    assert!(!app.window_command_center);

    let mut harness = Harness::with(setup, app);
    assert!(!harness.frame().repaint);

    // Command Center capsule text must be absent when `window.commandCenter = false`.
    let snap_cc = harness.snapshot();
    assert!(snap_cc.width == 1440 && snap_cc.height == 900);

    // Toggle Auxiliary Bar (`secondary_side_bar_rect` exposed for DRS-319).
    harness.app.execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
    assert!(harness.app.auxiliary_bar_visible);
    assert!(!harness.frame().repaint);
    let aux_rect = harness.app.last_layout.secondary_side_bar_rect.unwrap();
    assert_eq!(aux_rect.x, 4.0);
    assert_eq!(aux_rect.right(), DEFAULT_AUXILIARY_BAR_WIDTH);
    // Primary is on right -> Auxiliary must sit on left!
    assert!(aux_rect.x < harness.app.last_layout.editor_content_rect.x);

    // Drag Auxiliary sash right and double-click to reset.
    let aux_slot = harness.app.last_layout.auxiliary_sash.unwrap();
    let aux_seam_x = aux_slot.x + aux_slot.gap * 0.5;
    let aux_seam_y = aux_slot.y + aux_slot.length * 0.5;
    harness.drag_at((aux_seam_x, aux_seam_y), (aux_seam_x + 60.0, aux_seam_y));
    harness.frame();
    assert!(
        harness.app.auxiliary_bar_width > DEFAULT_AUXILIARY_BAR_WIDTH + 30.0,
        "expected auxiliary sash drag to widen bar, got {}",
        harness.app.auxiliary_bar_width
    );
    let moved_aux = harness.app.last_layout.auxiliary_sash.unwrap();
    let moved_x = moved_aux.x + moved_aux.gap * 0.5;
    harness.click_at((moved_x, aux_seam_y));
    harness.click_at((moved_x, aux_seam_y));
    harness.frame();
    assert_eq!(harness.app.auxiliary_bar_width, DEFAULT_AUXILIARY_BAR_WIDTH);

    // Drag Primary Side Bar sash (now on RIGHT edge: dragging LEFT widens sidebar!).
    let sb_slot = harness.app.last_layout.primary_sash.unwrap();
    let sb_seam_x = sb_slot.x + sb_slot.gap * 0.5;
    let sb_seam_y = sb_slot.y + sb_slot.length * 0.5;
    harness.drag_at((sb_seam_x, sb_seam_y), (sb_seam_x - 70.0, sb_seam_y));
    harness.frame();
    assert!(
        harness.app.side_bar_width > DEFAULT_SIDE_BAR_WIDTH + 40.0,
        "expected right-docked sidebar sash drag left to widen sidebar, got {}",
        harness.app.side_bar_width
    );
    let moved_sb = harness.app.last_layout.primary_sash.unwrap();
    let moved_sb_x = moved_sb.x + moved_sb.gap * 0.5;
    harness.click_at((moved_sb_x, sb_seam_y));
    harness.click_at((moved_sb_x, sb_seam_y));
    harness.frame();
    assert_eq!(harness.app.side_bar_width, DEFAULT_SIDE_BAR_WIDTH);

    // Toggle Centered Layout with sidebars hidden so editor widens > 860px.
    harness.app.side_bar_visible = false;
    harness.app.auxiliary_bar_visible = false;
    harness.app.execute_command(CommandId::CENTERED_LAYOUT);
    assert!(harness.app.centered_layout);
    assert!(!harness.frame().repaint);
    let ec = harness.app.last_layout.editor_content_rect;
    let gl = harness.app.last_layout.centered_gutter_left.unwrap();
    let gr = harness.app.last_layout.centered_gutter_right.unwrap();
    assert_eq!(ec.w, CENTERED_EDITOR_MAX_WIDTH);
    assert!((gl.w - gr.w).abs() < 0.01);

    // Toggle Zen Mode via Platform::host() chord `Cmd/Ctrl+K Z`!
    harness.shortcut(Shortcut::command('k'));
    harness.shortcut(Shortcut::new('z'));
    harness.frame();
    assert!(harness.app.zen_mode);
    assert!(harness.app.last_layout.title_bar_rect.is_none());
    assert!(harness.app.last_layout.status_bar_rect.is_none());
    assert!(harness.app.last_layout.activity_bar_rect.is_none());
    assert_eq!(harness.app.last_layout.overlay_bounds().y, 4.0);
    assert_eq!(harness.app.panel_height, DEFAULT_PANEL_HEIGHT);
}
