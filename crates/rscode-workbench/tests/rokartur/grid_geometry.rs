use super::{
    Desktop, MAX_PANEL, PanelLocation, Rect, both_sides, resize_side, run, session, shortcut,
};
use rscode_workbench::{
    ActivityBarLocation, LayoutConfig, ShellMetrics, SideBarLocation, WorkbenchRects,
    compute_workbench_rects,
};

fn slices(width: f32, config: LayoutConfig) -> WorkbenchRects {
    compute_workbench_rects(
        Rect::new(0., 0., width, 768.),
        config,
        ShellMetrics::modern_default(),
    )
}
// Grid::part_bounds includes floating card margins. WorkbenchRects stores
// card contents in window coordinates below the 35px title bar.
fn card([x, y, w, h]: [f32; 4], [left, top, right, bottom]: [f32; 4]) -> Rect {
    Rect::new(x + left, y + 35. + top, w - left - right, h - top - bottom)
}
fn reference() -> LayoutConfig {
    LayoutConfig {
        panel_visible: true,
        auxiliary_bar_visible: true,
        side_bar_width: 256.,
        auxiliary_bar_width: 256.,
        // The requested panel content height excludes both vertical margins.
        panel_height: 256. - 4. - 4.,
        ..LayoutConfig::default()
    }
}
#[test]
fn five_reference_cards_have_exact_bounds() {
    let r = slices(1024., reference());
    let actual = [
        r.activity_bar_rect.unwrap(),
        r.side_bar_rect.unwrap(),
        r.editor_rect,
        r.panel_rect.unwrap(),
        r.secondary_side_bar_rect.unwrap(),
    ];
    let expected = [
        card([0., 0., 48., 705.], [4., 0., 0., 4.]),
        card([48., 0., 256., 705.], [0., 0., 0., 4.]),
        card([304., 0., 464., 449.], [4., 0., 0., 0.]),
        card([304., 449., 464., 256.], [4., 4., 0., 4.]),
        card([768., 0., 256., 705.], [4., 0., 4., 4.]),
    ];
    assert!(
        actual == expected,
        "[RK-2000] reference card bounds {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn reference_sash_geometry() {
    let r = slices(1024., reference());
    let left = r.primary_sash.unwrap();
    let right = r.auxiliary_sash.unwrap();
    let bottom = r.panel_sash.unwrap();
    let actual = [
        [left.x, left.y, left.gap, left.length],
        [right.x, right.y, right.gap, right.length],
        [bottom.x, bottom.y, bottom.length, bottom.gap],
    ];
    assert!(
        actual
            == [
                [304., 35., 4., 705.],
                [768., 35., 4., 705.],
                [306., 484., 462., 4.]
            ],
        "[RK-2001] sash rectangles {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn reference_window_selects_quarter_width_sidebars() {
    let r = slices(
        1024.,
        LayoutConfig {
            panel_visible: true,
            auxiliary_bar_visible: true,
            ..LayoutConfig::default()
        },
    );
    let actual = (
        r.side_bar_rect.unwrap().w,
        r.secondary_side_bar_rect.unwrap().w + 8.,
        r.panel_rect.unwrap().h + 8.,
    );
    assert!(
        actual == (256., 256., 256.),
        "[RK-2002] default sidebar, auxiliary and panel allocations {actual:?}"
    );
}
#[test]
fn floating_card_spacing_matches_all_default_edges() {
    let r = slices(1024., reference());
    let a = r.activity_bar_rect.unwrap();
    let s = r.side_bar_rect.unwrap();
    let e = r.editor_rect;
    let p = r.panel_rect.unwrap();
    let b = r.secondary_side_bar_rect.unwrap();
    let bottom = r.status_bar_rect.unwrap().y;
    assert_eq!(
        [
            a.x,
            s.x - a.right(),
            e.x - s.right(),
            p.x - s.right(),
            b.x - e.right(),
            1024. - b.right()
        ],
        [4., 0., 4., 4., 4., 4.]
    );
    assert_eq!(
        [
            bottom - a.bottom(),
            bottom - s.bottom(),
            p.y - e.bottom(),
            bottom - p.bottom(),
            bottom - b.bottom()
        ],
        [4.; 5]
    );
    assert_eq!([a.y, s.y, e.y, b.y], [35.; 4]);
    assert_eq!(e.right(), p.right());
}
#[test]
fn floating_panel_at_the_top_has_one_gap_to_editor() {
    let r = slices(
        1024.,
        LayoutConfig {
            panel_location: PanelLocation::Top,
            ..reference()
        },
    );
    let panel = r.panel_rect.unwrap();
    let editor = r.editor_rect;
    assert_eq!(panel.y, 35.);
    assert_eq!(editor.y - panel.bottom(), 4.);
    assert_eq!(editor.x, panel.x);
    assert_eq!(editor.right(), panel.right());
    assert_eq!(r.status_bar_rect.unwrap().y - editor.bottom(), 4.);
}
#[test]
fn right_rail_gains_the_leading_gap_when_sidebar_hides() {
    let mut cfg = reference();
    cfg.side_bar_location = SideBarLocation::Right;
    let shown = slices(1024., cfg);
    cfg.side_bar_visible = false;
    let hidden = slices(1024., cfg);
    let rail = hidden.activity_bar_rect.unwrap();
    let other = shown.activity_bar_rect.unwrap();
    let actual = (
        rail.x - hidden.editor_rect.right(),
        other.x - shown.side_bar_rect.unwrap().right(),
        rail.right(),
        other.right(),
    );
    assert_eq!(actual, (4., 0., 1020., 1020.));
}
#[test]
#[ignore = "explicit difference suite"]
fn right_panel_uses_one_quarter_of_the_window() {
    let r = slices(
        1400.,
        LayoutConfig {
            panel_visible: true,
            auxiliary_bar_visible: true,
            panel_location: PanelLocation::Right,
            ..LayoutConfig::default()
        },
    );
    let actual = (r.editor_rect, r.panel_rect.unwrap());
    let expected = (
        card([348., 0., 402., 705.], [4., 0., 0., 4.]),
        card([750., 0., 350., 705.], [4., 0., 0., 4.]),
    );
    assert!(
        actual == expected,
        "[RK-2004] wide editor and right panel {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn left_panel_uses_one_quarter_of_the_window() {
    let r = slices(
        1400.,
        LayoutConfig {
            panel_visible: true,
            auxiliary_bar_visible: true,
            panel_location: PanelLocation::Left,
            ..LayoutConfig::default()
        },
    );
    let panel = r.panel_rect.unwrap();
    assert!(
        panel == card([348., 0., 350., 705.], [4., 0., 0., 4.]),
        "[RK-2005] wide left panel {panel:?}"
    );
}
fn margins(width: f32) -> (f32, f32) {
    let r = compute_workbench_rects(
        Rect::new(0., 0., width, 768.),
        LayoutConfig {
            activity_bar_location: ActivityBarLocation::Hidden,
            side_bar_visible: false,
            centered_layout: true,
            ..LayoutConfig::default()
        },
        ShellMetrics::classic(),
    );
    assert_eq!(r.editor_rect.w, width);
    (
        r.editor_content_rect.x - r.editor_rect.x,
        r.editor_rect.right() - r.editor_content_rect.right(),
    )
}
#[test]
#[ignore = "explicit difference suite"]
fn odd_width_fixed_center_margins() {
    let actual = margins(1201.);
    assert!(
        actual == (150., 151.),
        "[RK-2006] fixed margins at 1201 {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn fixed_center_gutters_obey_the_minimum() {
    let actual = margins(1001.);
    assert!(
        actual == (60., 60.),
        "[RK-2007] fixed margins at 1001 {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn narrow_centered_editor_reserves_both_margins() {
    let actual = margins(300.);
    assert!(
        actual == (60., 60.),
        "[RK-2008] narrow editor margins {actual:?}"
    );
}
fn snapping_grid() -> (super::Fixture, Desktop) {
    let (ws, mut h) = session(true);
    both_sides(&mut h);
    shortcut(&mut h, "cmd-j");
    h.app.side_bar_width = 256.;
    h.app.auxiliary_bar_width = 256.;
    h.app.panel_height = 248.;
    h.settle();
    h.frame();
    h.settle();
    assert_eq!(h.app.last_layout.side_bar_rect.unwrap().w, 256.);
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_below_half_minimum_hides_primary() {
    let (_ws, mut h) = snapping_grid();
    resize_side(&mut h, 84. - 256.);
    let actual = (
        h.app.side_bar_visible,
        h.app.last_layout.side_bar_rect.map(|r| r.w),
    );
    assert!(
        actual == (false, None),
        "[RK-2009] primary sidebar after drag to 84px {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn oversized_sidebar_drag_reserves_the_editor_minimum() {
    let (_ws, mut h) = snapping_grid();
    resize_side(&mut h, 2000. - 304.);
    let width = h.app.last_layout.editor_rect.w + 4.;
    assert!(
        width == 300.,
        "[RK-2010] editor minimum column width {width}"
    );
}
#[test]
fn maximized_panel_occupies_the_full_editor_column() {
    let (_ws, mut h) = snapping_grid();
    run(&mut h, MAX_PANEL);
    assert_eq!(h.app.last_layout.editor_rect.h, 0.);
    let panel = h.app.last_layout.panel_rect.unwrap();
    assert!(
        panel == card([304., 0., 464., 705.], [4., 0., 0., 4.]),
        "[RK-2011] maximized reference panel {panel:?}"
    );
}
#[test]
fn compact_activity_bar_has_a_forty_pixel_column() {
    // Upstream sets only layout density. The 768px window leaves 707px for the grid.
    let metrics = ShellMetrics::modern_compact();
    let r = compute_workbench_rects(Rect::new(0., 0., 1024., 768.), reference(), metrics);
    assert_eq!(r.activity_bar_rect.unwrap(), Rect::new(0., 35., 40., 707.));

    // The original adapter also enabled small activity icons in a 770px window.
    let small = ShellMetrics {
        activity_bar_compact: true,
        ..metrics
    };
    let r = compute_workbench_rects(Rect::new(0., 0., 1024., 770.), reference(), small);
    assert_eq!(r.activity_bar_rect.unwrap(), Rect::new(0., 35., 32., 709.));
}
