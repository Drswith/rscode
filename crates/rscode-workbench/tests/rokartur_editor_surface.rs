//! Editor pointer and keyboard scenarios from the pinned GPUI tests, using the CPU harness.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

#[path = "rokartur/surface_find.rs"]
mod find;

use cpui::Key;
use rscode_core::{Selection, SelectionSet};
use rscode_workspace::CommandId;
use support::{Desktop, caret, editor, selection, shortcut};

fn select(h: &mut Desktop, anchor: usize, head: usize) {
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(SelectionSet::single(Selection::range(anchor, head)));
    h.settle();
    assert_eq!(selection(h), (anchor, head));
}

fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}

fn configure(h: &mut Desktop, settings: &str) {
    h.app.apply_settings_jsonc(Some(settings), None).unwrap();
    h.settle();
}

fn split(h: &mut Desktop) {
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    h.settle();
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
}

fn focus_group(h: &mut Desktop, index: usize) {
    let id = h.app.editor_groups.leaf_ids()[index];
    assert!(h.app.editor_groups.focus_group(id));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, id);
}

// Derive geometry from the current editor caret. No fixed font advance or gutter width.
fn grid(h: &mut Desktop) -> impl Fn(f32, f32) -> (f32, f32) + use<> {
    select(h, 0, 0);
    let first = caret(h);
    h.key(Key::Right);
    h.settle();
    let advance = caret(h).x - first.x;
    let height = h.app.active_editor_settings().render.line_height;
    assert!(advance > 0.);
    select(h, 0, 0);
    move |row, col| (first.x + col * advance, first.y + (row + 0.5) * height)
}
fn drag_selected(h: &mut Desktop) -> (f32, f32) {
    let at = grid(h);
    select(h, 3, 6);
    h.press_at(at(0., 4.));
    h.move_to(at(0., 5.));
    h.move_to(at(1., 3.));
    at(1., 3.)
}
fn move_selection(in_split: bool) -> Desktop {
    let mut h = editor("abcDEFghi\n123456");
    if in_split {
        split(&mut h);
    }
    let target = drag_selected(&mut h);
    h.release_at(target);
    h.settle();
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_text_to_second_line() {
    let h = move_selection(false);
    let actual = text(&h);
    assert!(
        actual == "abcghi\n123DEF456",
        "[RK-501] expected moved text, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_text_selects_the_moved_range() {
    let h = move_selection(false);
    let actual = selection(&h);
    assert!(
        actual == (10, 13),
        "[RK-502] expected moved range 10..13, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_text_in_the_active_split() {
    let h = move_selection(true);
    let actual = text(&h);
    assert!(
        actual == "abcghi\n123DEF456",
        "[RK-503] expected moved text in split, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_text_in_the_split_selects_the_moved_range() {
    let h = move_selection(true);
    let actual = selection(&h);
    assert!(
        actual == (10, 13),
        "[RK-504] expected split moved range 10..13, got {actual:?}"
    );
}
fn switch_during_drag(move_first: bool) {
    let mut h = editor("abcXYZghi\n123456");
    let at = grid(&mut h);
    split(&mut h);
    h.app
        .open_memory_buffer("right.txt".into(), "abcDEFghi\n123456", false);
    h.settle();
    let right = drag_selected(&mut h);
    focus_group(&mut h, 0);
    let left = at(1., 3.);
    assert!(right.0 > left.0);
    if move_first {
        h.move_to(left);
    }
    h.release_at(left);
    h.settle();
    focus_group(&mut h, 0);
    assert_eq!(text(&h), "abcXYZghi\n123456");
    focus_group(&mut h, 1);
    assert_eq!(text(&h), "abcDEFghi\n123456");
}
#[test]
fn drag_change_group_before_mouse_move() {
    switch_during_drag(true);
}
#[test]
fn drag_change_group_before_release() {
    switch_during_drag(false);
}
#[test]
#[ignore = "explicit difference suite"]
fn click_before_zero_width_non_joiner() {
    let mut h = editor("می\u{200c}روم\n");
    let at = grid(&mut h);
    h.click_at(at(0., 1.6));
    h.type_text("x");
    h.settle();
    let actual = text(&h);
    assert!(
        actual == "میx\u{200c}روم\n",
        "[RK-505] expected x before ZWNJ, got {actual:?}"
    );
    for expected in ["می\u{200c}روم\n", "م\u{200c}روم\n"] {
        h.key(Key::Backspace);
        h.settle();
        assert_eq!(text(&h), expected);
    }
}
#[test]
fn click_after_combining_marks() {
    let mut h = editor("a\u{0301}\u{0302}bc\nที่นี่มีน้ำ\n");
    select(&mut h, 4, 4);
    let c = caret(&h);
    select(&mut h, 5, 5);
    let w = caret(&h).x - c.x;
    select(&mut h, 0, 0);
    h.click_at((c.x + 0.05 * w, c.y + c.h / 2.));
    h.settle();
    let actual = selection(&h);
    assert!(
        actual == (4, 4),
        "[RK-506] expected c at offset 4, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn thai_clicks_land_on_cluster_boundaries() {
    let mut h = editor("a\u{0301}\u{0302}bc\nที่นี่มีน้ำ\n");
    select(&mut h, 4, 4);
    let c = caret(&h);
    select(&mut h, 5, 5);
    let w = caret(&h).x - c.x;
    select(&mut h, 6, 6);
    let start = caret(&h);
    select(&mut h, 17, 17);
    let end = caret(&h);
    let mut stops = Vec::new();
    for step in 0..=20 {
        h.advance(std::time::Duration::from_millis(600));
        h.click_at((
            start.x + step as f32 / 20. * (end.x - start.x + w),
            start.y + start.h / 2.,
        ));
        h.settle();
        let col = selection(&h).1 - 6;
        if ![0, 3, 6, 8, 11].contains(&col) {
            stops.push(col);
        }
    }
    stops.sort_unstable();
    stops.dedup();
    assert!(
        stops.is_empty(),
        "[RK-507] Thai click stops inside clusters {stops:?}"
    );
}
#[path = "rokartur/surface_diff.rs"]
mod diff;
#[path = "rokartur/surface_tabs.rs"]
mod tabs;

#[test]
fn fractional_and_absolute_editor_line_heights() {
    use rscode_workbench::resolve_line_height;
    assert_eq!(resolve_line_height(13.5, 1.6), 22.);
    assert_eq!(resolve_line_height(12., 30.), 30.);
}
#[test]
#[ignore = "explicit difference suite"]
fn small_editor_line_height_has_an_eight_pixel_floor() {
    let actual = rscode_workbench::resolve_line_height(6., 1.);
    assert!(actual == 8., "[RK-539] expected 8px minimum, got {actual}");
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_line_height_uses_the_platform_auto_ratio() {
    let expected = if cfg!(target_os = "macos") { 18. } else { 16. };
    let actual = rscode_workbench::resolve_line_height(12., 0.);
    assert!(
        actual == expected,
        "[RK-540] automatic line height differs from the platform default, got {actual}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_font_size_and_language_height_are_applied() {
    let mut h = editor("a\n");
    configure(
        &mut h,
        r#"{"editor.fontSize":13.5,"editor.fontFamily":"'No Such Font', monospace","editor.fontWeight":"bold","[plaintext]":{"editor.lineHeight":24,"editor.fontWeight":"300"}}"#,
    );
    let options = &h.app.active_editor_settings().render;
    let actual = (options.font_size == 13.5, options.line_height == 24.);
    assert!(
        actual == (true, true),
        "[RK-541] expected 13.5px text and 24px height, matching metrics {actual:?}"
    );
    let first = caret(&h);
    h.key(Key::Down);
    h.settle();
    assert_eq!(caret(&h).y - first.y, 24.);
}

#[test]
fn absolute_line_numbers_are_one_based() {
    let mut h = editor(&["text"; 12].join("\n"));
    configure(&mut h, r#"{"editor.lineNumbers":"on"}"#);
    select(&mut h, 10, 10);
    let numbers: Vec<_> = h
        .app
        .collect_visible_canvas_ink_boxes()
        .into_iter()
        .filter_map(|(_, label)| label.parse::<u32>().ok())
        .collect();
    assert_eq!(numbers, (1..=12).collect::<Vec<_>>());
}
