use super::{
    configure,
    support::{Desktop, Fixture, center, desktop, fixture},
};
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
const SHORT: &str = "short.ts";
const NORMAL: &str = "a-normal-filename-with-details.ts";
const MEDIUM: &str = "a-somewhat-longer-medium-length-filename.ts";
const LONG: &str = "an-exceptionally-long-filename-with-more-details-with-more-details-with-more-details-with-more-details.ts";

fn tabs(names: &[&str], modern: bool, settings: serde_json::Value) -> (Fixture, Desktop) {
    let ws = fixture();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    h.app.side_bar_visible = false;
    let mut cfg = serde_json::json!({
    "workbench.experimental.modernUI":modern,
    "workbench.experimental.modernUIEditorTabStyle":"connected",
    "workbench.editor.editorActionsLocation":"hidden",
    "workbench.editor.tabSizing":"fit",
    "breadcrumbs.enabled":false,
    });
    for (k, v) in settings.as_object().unwrap() {
        cfg[k] = v.clone();
    }
    configure(&mut h, &cfg.to_string());
    for name in names {
        h.app.open_memory_buffer((*name).into(), "text", false);
    }
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().tabs.len(),
        names.len()
    );
    (ws, h)
}

fn layout(h: &mut Desktop, width: f32) {
    for _ in 0..3 {
        let size = h.app.last_layout.bounds.w + width - h.app.last_layout.editor_rect.w;
        h.resize(size, 768.);
        h.settle();
        if h.app.last_layout.editor_rect.w == width {
            return;
        }
    }
    assert_eq!(h.app.last_layout.editor_rect.w, width);
}

fn labels(h: &Desktop) -> Vec<(String, Rect)> {
    let r = h.app.last_layout.editor_rect;
    let top = h.app.active_tab_view().unwrap().last_rect.y;
    h.all(Role::Label)
        .into_iter()
        .filter_map(|e| {
            let (x, y) = e.center();
            (x >= r.x && y >= r.y && y < top)
                .then(|| (e.name().unwrap_or_default().to_string(), e.rect()))
        })
        .collect()
}
fn title(h: &Desktop, name: &str) -> Option<Rect> {
    labels(h)
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, r)| r)
}
fn close(h: &Desktop) -> Rect {
    title(h, "\u{ecee}")
        .or_else(|| title(h, "×"))
        .expect("the active tab exposes its Close glyph")
}
fn activate(h: &mut Desktop, index: usize) {
    h.app.editor_groups.active_group_mut().unwrap().active_tab = index;
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().active_tab,
        index
    );
}

// Tab layout extends past the horizontal clip. Keep hit and visibility checks on title().
fn layout_title(h: &Desktop, name: &str) -> Rect {
    let top = h.app.last_layout.editor_rect.y;
    let bottom = h.app.active_tab_view().unwrap().last_rect.y - rscode_workbench::vsc_ui::BREADCRUMBS_HEIGHT;
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && (top..bottom).contains(&e.center().1))
        .unwrap_or_else(|| panic!("missing tab {name}"))
        .rect()
}

// Classic tabs use the same icon and padding on both names. The distance
// between title starts gives the full first-tab width including Close.
fn first_width(h: &Desktop, a: &str, b: &str) -> f32 {
    let first = layout_title(h, a);
    let second = layout_title(h, b);
    assert_eq!(first.y, second.y);
    second.x - first.x
}

#[test]
fn legacy_first_tab_keeps_the_120px_minimum() {
    let (_ws, mut h) = tabs(&[SHORT, LONG], false, serde_json::json!({}));
    layout(&mut h, 300.);
    assert_eq!(first_width(&h, SHORT, LONG), 120.);
}

#[test]
fn legacy_fit_tabs_use_the_smaller_of_120_and_available_width() {
    let (_ws, mut h) = tabs(&[SHORT, LONG], false, serde_json::json!({}));
    for width in [300., 95., 300.] {
        layout(&mut h, width);
        let first = first_width(&h, SHORT, LONG);
        assert_eq!(first, width.min(120.));
        // A glyph more than a full viewport away from its own title
        // cannot fit in the long tab's expected width.
        let content = close(&h).right() - title(&h, LONG).unwrap().x;
        assert!(
            content <= width,
            "[RK-3450] A legacy long tab must fit in 300px, the title and Close alone overflow its width"
        );
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn wrapped_legacy_fit_tabs_grow_to_fill_their_row_beyond_the_unwrapped_cap() {
    for names in [[SHORT, MEDIUM, LONG], [SHORT, LONG, MEDIUM]] {
        let (_ws, mut h) = tabs(
            &names,
            false,
            serde_json::json!({"workbench.editor.wrapTabs":true}),
        );
        for _ in 0..2 {
            layout(&mut h, 700.);
            let [a, b, c] = names.map(|s| layout_title(&h, s));
            assert_eq!(a.y, b.y);
            assert!(
                c.y >= b.bottom(),
                "[RK-3451] The final legacy tab should wrap under a row filled by the first two, all three stayed on one row"
            );
        }
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn connected_tab_shoulders_keep_the_neighbor_hover_fill() {
    let (_ws, mut h) = tabs(
        &[SHORT, NORMAL],
        true,
        serde_json::json!({
        "workbench.editor.tabSizing":"fixed",
        "workbench.editor.tabSizingFixedMinWidth":120,
        "workbench.editor.tabSizingFixedMaxWidth":120,
        "workbench.colorCustomizations":{"tab.hoverBackground":"#85574B","tab.border":"#EFCD85"}
        }),
    );
    layout(&mut h, 600.);
    let row = h.app.last_layout.editor_rect;
    let first = title(&h, SHORT).unwrap();
    let second = title(&h, NORMAL).unwrap();
    // Measure the actual join independently of whether fixed sizing is honored.
    let join = row.x + second.x - first.x;
    let sample = |h: &Desktop, d: f32| {
        let s = h.snapshot();
        let x = (join - d).round() as usize;
        let y = (row.y + 28.).round() as usize;
        s.pixels[y * s.width as usize + x] & 0xffffff
    };
    h.move_to((row.x, row.y + 50.));
    h.settle();
    let rest = sample(&h, 12.);
    h.move_to(center(first));
    h.settle();
    let hover = sample(&h, 12.);
    assert!(
        hover != rest && hover == 0x85574b,
        "[RK-3452] The connected neighbor should paint its customized hover #85574B at 12px from the join, got #{hover:06X}"
    );
    assert_eq!(sample(&h, 4.), hover);
}

#[test]
fn connected_fit_tabs_reveal_clickable_close_without_add_tab() {
    let (_ws, mut h) = tabs(
        &[
            SHORT,
            LONG,
            &format!("second-{LONG}"),
            &format!("third-{LONG}"),
        ],
        true,
        serde_json::json!({"workbench.editor.newTabButton":false}),
    );
    for width in [285., 200., 600.] {
        layout(&mut h, width);
        for i in [1, 2, 3, 2, 1] {
            activate(&mut h, i);
            let c = close(&h);
            let bar = h.app.last_layout.editor_rect;
            assert!(
                c.x >= bar.x && c.right() <= bar.right(),
                "[RK-3453] Activating connected tab {i} must reveal Close within the {width}px strip, the glyph is clipped"
            );
        }
    }
    h.click_at(center(close(&h)));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 3);
}

#[test]
fn shrink_tabs_continue_to_use_available_space_for_exceptionally_long_labels() {
    let (_ws, mut h) = tabs(
        &[SHORT, LONG],
        false,
        serde_json::json!({"workbench.editor.tabSizing":"shrink"}),
    );
    layout(&mut h, 1600.);
    assert!(close(&h).right() - title(&h, LONG).unwrap().x > 400.);
    layout(&mut h, 240.);
    assert!(
        close(&h).right() <= h.app.last_layout.editor_rect.right(),
        "[RK-3454] Shrink sizing must keep the second tab inside 240px after resize, Close overflows"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn wrapped_legacy_fit_tabs_reserve_editor_actions_across_repeated_layouts() {
    let (_ws, mut h) = tabs(
        &[SHORT, LONG],
        false,
        serde_json::json!({"workbench.editor.wrapTabs":true,"workbench.editor.editorActionsLocation":"default"}),
    );
    for width in [300., 160., 480., 160., 300.] {
        layout(&mut h, width);
        let more = h
            .app
            .group_more_button_rect_for_test(h.app.editor_groups.active_group_id)
            .unwrap();
        let a = title(&h, SHORT).unwrap();
        let b = title(&h, LONG).unwrap();
        assert!(
            b.y >= a.bottom() && close(&h).right() <= more.x,
            "[RK-3455] The last wrapped tab must sit below the first and end before editor actions, it shares the first row and overflows"
        );
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn wrapped_legacy_fit_tabs_reflow_on_resize_and_release_row_end_bases() {
    let fourth = format!("second-{LONG}");
    let names = [SHORT, MEDIUM, LONG, &fourth];
    let (_ws, mut h) = tabs(
        &names,
        false,
        serde_json::json!({"workbench.editor.wrapTabs":true}),
    );
    for (width, expected) in [
        (700., [0, 0, 1, 2]),
        (1000., [0, 0, 0, 1]),
        (700., [0, 0, 1, 2]),
    ] {
        layout(&mut h, width);
        let ys = names.map(|s| layout_title(&h, s).y);
        let rows = ys.map(|y| ((y - ys[0]) / 28.).round() as i32);
        assert!(
            rows == expected,
            "[RK-3456] Legacy tab reflow at {width}px should produce {expected:?}, got {rows:?}"
        );
    }
}
#[test]
fn fit_tabs_cap_exceptionally_long_labels_while_preserving_normal_widths_and_scrolling() {
    let (_ws, mut h) = tabs(&[SHORT, NORMAL, LONG], false, serde_json::json!({}));
    h.app.editor_groups.active_group_mut().unwrap().tabs[1].is_preview = true;
    layout(&mut h, 1200.);
    let first = first_width(&h, SHORT, NORMAL);
    let second = first_width(&h, NORMAL, LONG);
    let last = close(&h).right() - title(&h, LONG).unwrap().x;
    assert!(first < second && second < last);
    assert!(
        last <= 400.,
        "[RK-3457] Fit must cap the third tab at 400px while preserving ordinary and preview widths, its title and Close exceed the cap"
    );
    layout(&mut h, 240.);
    assert!(close(&h).right() <= h.app.last_layout.editor_rect.right());
}
#[test]
#[ignore = "explicit difference suite"]
fn fit_tabs_reapply_the_viewport_limit_when_the_rows_are_too_tall() {
    let (_ws, mut h) = tabs(
        &[LONG, SHORT],
        true,
        serde_json::json!({"workbench.editor.wrapTabs":true}),
    );
    layout(&mut h, 240.);
    let first = layout_title(&h, LONG);
    let second = layout_title(&h, SHORT);
    assert!(
        second.y >= first.bottom(),
        "[RK-3458] At 240px with sufficient height the short tab should wrap below the long tab, both stayed on the first row"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn tab_labels_use_long_descriptions_when_medium_ones_clash() {
    let (_ws, h) = tabs(
        &["~/one/src/a.ts", "~/two/src/a.ts"],
        true,
        serde_json::json!({}),
    );
    let mut strip = labels(&h);
    let y = h.app.last_layout.editor_rect.y;
    strip.retain(|(_, r)| center(*r).1 < y + 33.);
    assert_eq!(strip.iter().filter(|(s, _)| s == "a.ts").count(), 2);
    let dirs: Vec<_> = strip
        .iter()
        .filter_map(|(s, _)| s.starts_with('~').then_some(s.as_str()))
        .collect();
    assert!(
        dirs == ["~/one/…", "~/two/…"],
        "[RK-3459] Equal src labels should fall back to the two distinct long descriptions, got {dirs:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_tab_is_revealed_by_the_smallest_scroll() {
    let (_ws, mut h) = tabs(
        &["aa.ts", "bb.ts", "cc.ts", "dd.ts", "ee.ts"],
        false,
        serde_json::json!({}),
    );
    layout(&mut h, 300.);
    activate(&mut h, 0);
    let left = title(&h, "aa.ts").unwrap().x;
    let pitch = first_width(&h, "aa.ts", "bb.ts");
    let target = title(&h, "dd.ts").unwrap().x;
    assert!(target - left >= 300.);
    activate(&mut h, 3);
    let shifted = title(&h, "dd.ts").unwrap().x;
    assert!(
        shifted - left + pitch == 300.,
        "[RK-3461] Revealing an offscreen tab should scroll just until its right edge meets the 300px strip end, no scroll occurred"
    );
}
