//! Real cpui mouse events, file drops, tab paint geometry and group shortcuts.
use super::support::{Desktop, Fixture, center, label, shortcut};
use super::tab_fixture::{files, grid, names, open, run, tab};
use super::{active, click_tab, configure, labels};
use cpui::{Key, Rect};
use rscode_workbench::{EditorGroupNode, EditorTabStyle, ShellMetrics, SplitAxis};
use rscode_workspace::CommandId;
use std::{fs, path::PathBuf};

fn drop_files(h: &mut Desktop, point: (f32, f32), paths: Vec<PathBuf>) {
    h.ctx.input.file_hover = true;
    h.move_to(point);
    h.ctx.input.file_hover = false;
    h.ctx.input.dropped = paths;
    h.frame();
    h.settle();
}
#[test]
#[ignore = "explicit difference suite"]
fn external_file_dropped_near_right_edge_opens_pinned_in_right_group() {
    let (ws, mut h) = files(1);
    let r = h.app.last_layout.editor_rect;
    drop_files(
        &mut h,
        (r.right() - 15., center(r).1),
        vec![ws.0.join("b.txt")],
    );
    let actual = (grid(&h), active(&h).is_preview);
    assert!(
        actual == ((vec![vec!["a.txt"], vec!["b.txt"]], 1), false),
        "[RK-3060] external file drop on right {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_dropped_on_a_tab_is_inserted_as_a_file() {
    let (ws, mut h) = files(2);
    let workspace = ws.0.join("team.code-workspace");
    fs::write(&workspace, r#"{"folders":[]}"#).unwrap();
    let notes = ws.0.join("notes.txt");
    fs::write(&notes, "dropped").unwrap();
    let target = tab(&h, "b.txt");
    drop_files(&mut h, target, vec![workspace]);
    let mut strip = h.app.last_layout.editor_rect;
    strip.h = 35.;
    let b = label(&h, strip, "b.txt");
    drop_files(&mut h, (b.right() + 60., center(b).1), vec![notes]);
    let actual = (grid(&h), active(&h).is_preview);
    assert!(
        actual
            == (
                (
                    vec![vec!["a.txt", "team.code-workspace", "b.txt", "notes.txt"]],
                    0
                ),
                false
            ),
        "[RK-3061] workspace and text file tab drops {actual:?}"
    );
}
fn drag(h: &mut Desktop, name: &str, to: (f32, f32)) {
    let (x, y) = tab(h, name);
    h.move_to((x, y));
    h.press_at((x, y));
    for p in [(x + 10., y), (x + 20., y), (to.0 - 5., to.1), to] {
        h.move_to(p);
    }
}
fn canvas(h: &Desktop) -> Rect {
    let mut r = h.app.last_layout.editor_rect;
    let top = super::support::caret(h).y;
    r.h = r.bottom() - top;
    r.y = top;
    r
}
fn drop_in_editor(x: f32, y: f32, vertical: bool, axis: SplitAxis, first: bool, id: &str) {
    let (_ws, mut h) = files(2);
    if vertical {
        configure(
            &mut h,
            r#"{"workbench.editor.openSideBySideDirection":"down"}"#,
        );
    }
    let r = canvas(&h);
    let target = (r.x + x * r.w, r.y + y * r.h);
    drag(&mut h, "a.txt", target);
    h.release_at(target);
    h.settle();
    let actual = grid(&h);
    let expected = if first {
        (vec![vec!["a.txt"], vec!["b.txt"]], 0)
    } else {
        (vec![vec!["b.txt"], vec!["a.txt"]], 1)
    };
    let direction = match &h.app.editor_groups.root {
        EditorGroupNode::Split { axis, .. } => Some(*axis),
        _ => None,
    };
    assert!(
        actual == expected && direction == Some(axis),
        "[{id}] drag at ({x},{y}) axis {direction:?} groups {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_to_left_five_percent_splits_left() {
    drop_in_editor(0.05, 0.5, false, SplitAxis::Horizontal, true, "RK-3063");
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_to_right_five_percent_splits_right() {
    drop_in_editor(0.95, 0.5, false, SplitAxis::Horizontal, false, "RK-3064");
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_to_top_five_percent_splits_above() {
    drop_in_editor(0.5, 0.05, false, SplitAxis::Vertical, true, "RK-3065");
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_to_top_with_vertical_preference_splits_above() {
    drop_in_editor(0.5, 0.05, true, SplitAxis::Vertical, true, "RK-3066");
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_to_bottom_with_vertical_preference_splits_below() {
    drop_in_editor(0.2, 0.95, true, SplitAxis::Vertical, false, "RK-3067");
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_over_the_middle_offers_drop_into_editor_but_the_edge_does_not() {
    let (_ws, mut h) = files(2);
    let r = canvas(&h);
    drag(&mut h, "a.txt", center(r));
    let prompt = |h: &Desktop| {
        labels(h, r)
            .iter()
            .any(|s| s.contains("to drop into editor"))
    };
    let middle = prompt(&h);
    let edge = (r.x + 5., center(r).1);
    h.move_to(edge);
    let side = prompt(&h);
    h.release_at(edge);
    assert!(
        (middle, side) == (true, false),
        "[RK-3068] drop-into prompt center={middle} side={side}"
    );
}
fn adjacent() -> (Fixture, Desktop) {
    let (ws, mut h) = files(2);
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    assert_eq!(grid(&h), (vec![vec!["a.txt"], vec!["b.txt"]], 1));
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn focus_group_chord_repeats_until_a_plain_editor_arrow() {
    let (_ws, mut h) = adjacent();
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-left");
    let first = grid(&h).1;
    shortcut(&mut h, "cmd-right");
    let repeated = grid(&h).1;
    h.key(Key::Left);
    h.settle();
    let last = grid(&h).1;
    assert!(
        [first, repeated, last] == [0, 1, 1],
        "[RK-3069] group focus indices after chord, repeat, plain arrow {first} {repeated} {last}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn move_group_chord_keeps_the_moved_group_active() {
    let (_ws, mut h) = adjacent();
    shortcut(&mut h, "cmd-k");
    h.key(Key::Left);
    h.settle();
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["b.txt"], vec!["a.txt"]], 0),
        "[RK-3070] group order after Cmd+K Left {actual:?}"
    );
    h.key(Key::Right);
    h.settle();
    assert_eq!(grid(&h), (vec![vec!["a.txt"], vec!["b.txt"]], 1));
}
#[test]
fn double_click_on_a_previous_frame_tab_targets_its_original_file() {
    let (_ws, mut h) = files(3);
    let second = tab(&h, "b.txt");
    let group = h.app.editor_groups.active_group_mut().unwrap();
    group.active_tab = 0;
    group.close_tab(0);
    h.click_at(second);
    h.click_at(second);
    h.settle();
    let actual = active(&h).title.as_str();
    assert!(
        actual == "b.txt",
        "[RK-3071] stale b.txt tab double click opened {actual}"
    );
}
#[test]
fn double_and_middle_click_on_a_just_closed_tab_ignore_the_old_location() {
    let (_ws, mut h) = files(3);
    let id = h.app.editor_groups.active_group_id;
    h.app.editor_groups.close_tab_in_group(id, 0);
    h.settle();
    click_tab(&mut h, "b.txt");
    let last = tab(&h, "c.txt");
    h.app.editor_groups.close_tab_in_group(id, 1);
    h.click_at(last);
    h.click_at(last);
    h.middle_click_at(last);
    h.settle();
    assert_eq!(names(&h), ["b.txt"]);
    assert_eq!(active(&h).title, "b.txt");
}
fn pill_settings(h: &mut Desktop, separate: bool) {
    configure(
        h,
        &serde_json::json!({
            "workbench.experimental.modernUI":true,
            "workbench.experimental.modernUIEditorTabStyle":"pill",
            "workbench.editor.pinnedTabsOnSeparateRow":separate
        })
        .to_string(),
    );
    assert_eq!(
        ShellMetrics::from_resolved(h.app.resolved_settings()).tab_style,
        EditorTabStyle::Pill
    );
}
fn strip(h: &Desktop) -> Rect {
    let mut r = h.app.last_layout.editor_rect;
    r.h = 35.;
    r
}
#[test]
#[ignore = "explicit difference suite"]
fn active_pill_has_a_four_pixel_inset_and_twenty_four_pixel_height() {
    let (_ws, mut h) = files(3);
    pill_settings(&mut h, false);
    click_tab(&mut h, "a.txt");
    h.move_to((3., 3.));
    h.settle();
    let r = strip(&h);
    let b = label(&h, r, "b.txt");
    let c = h.app.active_theme().colors.modern_editor_tab_active_bg;
    let fill = (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b);
    let frame = h.snapshot();
    let mut left = u32::MAX;
    let mut top = u32::MAX;
    let mut bottom = 0;
    let mut right = 0;
    for y in r.y as u32..r.bottom() as u32 {
        for x in r.x as u32..b.x as u32 {
            if frame.pixels[(y * frame.width + x) as usize] & 0xffffff == fill {
                left = left.min(x);
                top = top.min(y);
                bottom = bottom.max(y + 1);
                right = right.max(x + 1);
            }
        }
    }
    assert!(right > left && bottom > top, "active tab fill missing");
    let actual = (left as f32 - r.x, top as f32 - r.y, bottom - top);
    assert!(
        actual == (4., 4., 24),
        "[RK-3072] active pill inset and height {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn connected_editor_tabs_use_the_modern_panel_border_override() {
    let (_ws, mut h) = files(1);
    configure(
        &mut h,
        r##"{"workbench.experimental.modernUI":true,"workbench.experimental.modernUIEditorTabStyle":"connected","workbench.colorCustomizations":{"modernPanel.border":"#ff0000"}}"##,
    );
    assert_eq!(
        ShellMetrics::from_resolved(h.app.resolved_settings()).tab_style,
        EditorTabStyle::Connected
    );
    let actual = h.app.active_theme().colors.card_border;
    assert!(
        actual == rscode_theme::Rgba8::rgb(0xff0000),
        "[RK-3073] connected tab border {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn separate_pill_rows_put_the_pinned_file_above_the_next_row() {
    let (_ws, mut h) = files(3);
    pill_settings(&mut h, true);
    click_tab(&mut h, "a.txt");
    run(&mut h, CommandId("workbench.action.pinEditor"));
    let mut r = strip(&h);
    r.h = 64.;
    let a = label(&h, r, "a.txt");
    let b = label(&h, r, "b.txt");
    // Two 32px strips. The reference pill tops are at 6px and 32px + 2px.
    let separation = center(b).1 - center(a).1;
    assert!(
        separation == 28.,
        "[RK-3074] pinned and ordinary pill label centers separated by {separation}px"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn drop_past_end_of_pinned_row_keeps_the_new_file_before_regular_tabs() {
    let (_ws, mut h) = files(4);
    h.resize(1280., 768.);
    configure(
        &mut h,
        r#"{"workbench.editor.pinnedTabsOnSeparateRow":true}"#,
    );
    for name in ["a.txt", "b.txt"] {
        click_tab(&mut h, name);
        run(&mut h, CommandId("workbench.action.pinEditor"));
    }
    let area = strip(&h);
    let pinned = label(&h, area, "b.txt");
    let mut both = area;
    both.h = 64.;
    let from = center(label(&h, both, "d.txt"));
    let to = (pinned.right() + 90., center(pinned).1);
    h.move_to(from);
    h.press_at(from);
    for point in [
        (from.0 + 10., from.1),
        (from.0 + 20., from.1),
        (to.0 - 5., to.1),
        to,
    ] {
        h.move_to(point);
    }
    h.release_at(to);
    h.settle();
    let actual = names(&h);
    assert!(
        actual == ["a.txt", "b.txt", "d.txt", "c.txt"],
        "[RK-3075] drop on pinned row order {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_drag_beyond_the_last_active_tab_paints_an_unbroken_two_pixel_line() {
    let (_ws, mut h) = files(3);
    h.resize(1280., 768.);
    h.settle();
    run(&mut h, CommandId::SPLIT_EDITOR);
    open(&mut h, "d.txt", false);
    let left = h
        .app
        .editor_groups
        .root
        .find_group(h.app.editor_groups.leaf_ids()[0])
        .unwrap();
    assert_eq!(left.active_tab_ref().unwrap().title, "c.txt");
    let r = strip(&h);
    let last = label(&h, r, "c.txt");
    assert!(last.right() < r.x + r.w / 2.);
    let to = (last.right() + 90., center(last).1);
    let before = h.snapshot().pixels.clone();
    drag(&mut h, "d.txt", to);
    let frame = h.snapshot();
    let changed = |x: usize| {
        (r.y as usize + 2..r.y as usize + 31).all(|y| {
            let i = y * frame.width as usize + x;
            frame.pixels[i] != before[i]
        })
    };
    let line = (last.right() as usize..to.0 as usize)
        .any(|x| changed(x) && changed(x + 1) && !changed(x + 2) && !changed(x - 1));
    h.release_at(to);
    assert!(
        line,
        "[RK-3076] no uninterrupted 2px insertion line past the active last tab"
    );
}
