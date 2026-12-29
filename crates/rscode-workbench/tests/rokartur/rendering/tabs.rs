use super::{
    configure,
    support::{Desktop, Fixture, desktop, fixture, icon},
};
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use serde_json::json;

const LONG: &str = "an-exceptionally-long-filename-with-more-details-with-more-details-with-more-details-with-more-details.ts";
const SHORT: &str = "short.ts";

fn tabs(names: &[&str], pins: usize, modern: bool, extra: serde_json::Value) -> (Fixture, Desktop) {
    let ws = fixture();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    h.app.side_bar_visible = false;
    let mut settings = json!({"workbench.experimental.modernUI":modern,"workbench.experimental.modernUIEditorTabStyle":"connected","workbench.editor.tabSizing":"fit","breadcrumbs.enabled":false});
    for (k, v) in extra.as_object().unwrap() {
        settings[k] = v.clone();
    }
    configure(&mut h, settings);
    for (i, name) in names.iter().enumerate() {
        h.app.open_memory_buffer((*name).into(), "one\n", i < pins);
        if i < pins {
            let group = h.app.editor_groups.active_group_mut().unwrap();
            assert!(group.tabs[i].is_preview);
            group.set_sticky(i, true);
            assert!(group.tabs[i].is_sticky && !group.tabs[i].is_preview);
        }
    }
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().tabs.len(),
        names.len()
    );
    (ws, h)
}
fn bar(h: &Desktop) -> Rect {
    h.app.last_layout.editor_rect
}
fn layout(h: &mut Desktop, width: f32) {
    for _ in 0..3 {
        let w = h.app.last_layout.bounds.w + width - bar(h).w;
        h.resize(w, 768.);
        h.settle();
        if bar(h).w == width {
            return;
        }
    }
    assert_eq!(bar(h).w, width);
}
fn activate(h: &mut Desktop, index: usize) {
    h.app.editor_groups.active_group_mut().unwrap().active_tab = index;
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().active_tab,
        index
    );
}
fn labels(h: &Desktop) -> Vec<(String, Rect)> {
    let r = bar(h);
    h.all(Role::Label)
        .into_iter()
        .filter(|e| {
            let (x, y) = e.center();
            x >= r.x && y >= r.y && y < r.y + 35.
        })
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}
fn title(h: &Desktop, name: &str) -> Rect {
    labels(h)
        .into_iter()
        .find_map(|(s, r)| (s == name).then_some(r))
        .unwrap_or_else(|| panic!("missing {name}"))
}
// A scrolled tab still participates in width, row, and sticky-position measurements.
fn layout_title(h: &Desktop, name: &str) -> Rect {
    let top = bar(h).y;
    let bottom = h.app.active_tab_view().unwrap().last_rect.y - rscode_workbench::vsc_ui::BREADCRUMBS_HEIGHT;
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && (top..bottom).contains(&e.center().1))
        .unwrap_or_else(|| panic!("missing tab {name}"))
        .rect()
}
fn close(h: &Desktop) -> Rect {
    labels(h)
        .into_iter()
        .find_map(|(s, r)| matches!(s.as_str(), "\u{ecee}" | "×").then_some(r))
        .unwrap()
}

#[test]
#[ignore = "explicit difference suite"]
fn fit_tabs_preserve_compact_and_shrink_pinned_widths() {
    for (style, expected) in [("legacy", 38.), ("connected", 28.), ("pill", 28.)] {
        for mode in ["compact", "shrink"] {
            let (_ws, mut h) = tabs(
                &[LONG, SHORT],
                1,
                style != "legacy",
                json!({"workbench.experimental.modernUIEditorTabStyle":style,"workbench.editor.pinnedTabSizing":mode}),
            );
            layout(&mut h, 1200.);
            let want = if mode == "shrink" { 80. } else { expected };
            let second = title(&h, SHORT);
            // In legacy mode both text starts share identical leading padding.
            let pitch = second.x - title(&h, LONG).x;
            assert!(
                pitch == want,
                "[RK-5613] In {style} {mode} mode the next title should follow a {want}px pinned slot, the long pinned tab still takes its label width"
            );
        }
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn fit_tabs_keep_revealed_shoulders_and_close_between_sticky_tabs_and_add_tab() {
    let (_ws, mut h) = tabs(
        &[
            SHORT,
            LONG,
            &format!("second-{LONG}"),
            &format!("third-{LONG}"),
        ],
        1,
        true,
        json!({"workbench.editor.pinnedTabSizing":"compact","workbench.editor.newTabButton":true}),
    );
    layout(&mut h, 360.);
    activate(&mut h, 3);
    layout(&mut h, 200.);
    let c = close(&h);
    let sticky = layout_title(&h, SHORT);
    assert!(
        sticky.x >= bar(&h).x && c.x > sticky.right() && c.right() <= bar(&h).right(),
        "[RK-5614] After activating the last long tab and resizing to 200px, Close should remain between the pinned tab and Add Tab, it overflows the strip"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn wrapped_legacy_fit_tabs_preserve_pinned_row_end_widths() {
    let names = ["pinned-a.ts", "pinned-b.ts", "pinned-c.ts", SHORT];
    for (mode, width, slot) in [("compact", 110., 38.), ("shrink", 230., 80.)] {
        let (_ws, mut h) = tabs(
            &names,
            3,
            false,
            json!({"workbench.editor.pinnedTabSizing":mode,"workbench.editor.pinnedTabsOnSeparateRow":true,"workbench.editor.wrapTabs":true}),
        );
        layout(&mut h, width);
        let pitch = layout_title(&h, names[1]).x - layout_title(&h, names[0]).x;
        assert!(
            pitch == slot,
            "[RK-5615] Legacy wrapped {mode} tabs should begin {slot}px apart at {width}px width, the slot stayed wider"
        );
    }
}

#[test]
fn tab_labels_drop_identical_descriptions() {
    let (_ws, mut h) = tabs(&["~/p/src/a.ts"], 0, true, json!({}));
    // Opening an already open text path deduplicates it. Supply two
    // distinct tab identities on the same backing buffer to the renderer.
    let id = h.app.editor_groups.alloc_tab_id();
    let group = h.app.editor_groups.active_group_mut().unwrap();
    let mut duplicate = group.tabs[0].clone();
    duplicate.id = id;
    group.tabs.push(duplicate);
    h.settle();
    let all = labels(&h);
    assert_eq!(all.iter().filter(|(s, _)| s == "a.ts").count(), 2);
    assert!(
        all.iter()
            .all(|(s, _)| !s.contains("src") && !s.contains("~/p"))
    );
}

#[test]
fn sticky_shrink_tabs_stay_in_place_while_the_others_scroll() {
    let names: Vec<_> = (0..30).map(|i| format!("{i}.txt")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let (_ws, mut h) = tabs(
        &names,
        2,
        true,
        json!({"workbench.editor.pinnedTabSizing":"shrink"}),
    );
    activate(&mut h, 2);
    activate(&mut h, 0);
    let sticky = title(&h, names[0]);
    let first = title(&h, names[2]);
    activate(&mut h, 29);
    let moved = layout_title(&h, names[2]);
    assert!(
        title(&h, names[0]).x == sticky.x
            && moved.x < first.x
            && close(&h).right() <= bar(&h).right(),
        "[RK-5679] Activating tab 30 should scroll the 28 ordinary tabs and keep the first two fixed, the active tab remains outside the strip"
    );
    activate(&mut h, 2);
    let left = title(&h, names[2]);
    let fixed = title(&h, names[0]);
    let point = super::support::center(left);
    h.move_to(point);
    h.settle();
    h.scroll_at(point, 0., 50.);
    h.settle();
    assert!(!h.frame().repaint);
    assert_eq!(title(&h, names[0]).x, fixed.x);
    assert_eq!(title(&h, names[2]).x, left.x - 50.);
    h.move_to(super::support::center(bar(&h)));
    h.settle();
    assert_eq!(title(&h, names[2]).x, left.x - 50.);
}

#[test]
#[ignore = "explicit difference suite"]
fn fit_tabs_release_the_sticky_reserve_only_below_120_pixels() {
    let (_ws, mut h) = tabs(
        &["a.ts", "b.ts", LONG],
        2,
        true,
        json!({"workbench.editor.pinnedTabSizing":"compact","workbench.editor.newTabButton":false}),
    );
    let pos = [176., 175.].map(|width| {
        layout(&mut h, width);
        activate(&mut h, 2);
        layout_title(&h, "a.ts").x - bar(&h).x
    });
    assert!(
        pos[0] >= 0. && pos[1] < 0.,
        "[RK-5680] With 56px of pinned tabs the 120px reserve threshold should release the pins at 175px, both titles remained fixed"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn tabs_wrap_into_rows_that_keep_room_for_the_actions_after_the_last_tab() {
    let names = ["a.ts", "b.ts", "c.ts"];
    let (_ws, mut h) = tabs(
        &names,
        0,
        false,
        json!({"workbench.editor.wrapTabs":true,"workbench.editor.tabSizing":"fixed","workbench.editor.tabSizingFixedMinWidth":100,"workbench.editor.tabSizingFixedMaxWidth":100,"workbench.editor.newTabButton":false}),
    );
    for width in [400., 290., 320., 360.] {
        layout(&mut h, width);
        let head = layout_title(&h, names[0]);
        let third_on_first_row = labels(&h)
            .iter()
            .any(|(s, r)| s == names[2] && r.y == head.y);
        assert!(
            third_on_first_row == (width >= 350.),
            "[RK-5682] Three 100px tabs with action space should move the last tab to a new row at {width}px, all titles stayed on row one"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn the_add_tab_button_wraps_alone_when_it_does_not_fit_beside_the_last_tab() {
    let (_ws, mut h) = tabs(
        &["a.ts", LONG],
        0,
        false,
        json!({"workbench.editor.wrapTabs":true,"workbench.editor.newTabButton":true}),
    );
    layout(&mut h, 150.);
    let a = layout_title(&h, "a.ts");
    let add = icon("add");
    let plus = h.all(Role::Label).into_iter().find(|e| {
        e.name() == Some(add.as_str()) && e.center().0 >= bar(&h).x && e.center().1 >= a.bottom()
    });
    assert!(
        plus.is_some_and(|e| e.rect().y >= a.bottom() + a.h),
        "[RK-5683] At 150px the add-tab button should wrap below the long second tab, no separate button row appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_clipped_connected_tab_keeps_its_cap_and_shoulder_in_the_bar() {
    let (_ws, mut h) = tabs(&["file_a.ts", "file_b.ts"], 0, true, json!({}));
    layout(&mut h, 600.);
    let split = icon("split-horizontal");
    let edge = |h: &Desktop| title(h, &split).x + title(h, &split).w / 2. - 11.;
    let first = title(&h, "file_a.ts");
    let second = title(&h, "file_b.ts");
    let ink = h
        .app
        .active_theme()
        .colors
        .connected_tab_active_bg
        .to_rgb_u32();
    let y = (bar(&h).y + 15.) as usize;
    let scan = |h: &Desktop, x: usize, w: usize| {
        super::pixels(h, x, y, w, 1)
            .into_iter()
            .map(|p| p & 0xffffff == ink)
            .collect::<Vec<_>>()
    };
    let x = first.right() as usize;
    let left = x + scan(&h, x, second.x as usize - x)
        .iter()
        .position(|&p| p)
        .unwrap();
    let reduced = 600. - (edge(&h) - left as f32 - 5.);
    layout(&mut h, reduced.round());
    let end = edge(&h).round() as usize;
    assert!((4..=6).contains(&(end - left)));
    let visible = scan(&h, left, end - left);
    assert!(
        !visible.iter().any(|&p| p),
        "[RK-5681] A connected tab clipped to five pixels should be hidden, its active fill still paints before the toolbar"
    );
}
