//! Headless ports of the pinned workbench's editor group and tab bar scenarios.
use super::support::{self, Desktop, Fixture, selection};
use super::tab_fixture::{files, grid, names, open, run, tab};
use rscode_workspace::CommandId;
use std::path::Path;

#[test]
fn closing_an_already_closed_tab_in_an_empty_group_is_a_no_op() {
    let (_ws, mut h) = files(1);
    let id = h.app.editor_groups.active_group_id;
    for _ in 0..2 {
        h.app.editor_groups.close_tab_in_group(id, 0);
        h.settle();
        assert!(names(&h).is_empty());
    }
}
#[test]
fn closing_tabs_skips_missing_paths_and_closes_each_editor_once() {
    let (_ws, mut h) = files(3);
    for file in ["c.txt", "a.txt", "c.txt", "a.txt"] {
        h.app.close_tabs_for_path(Path::new(file));
    }
    h.settle();
    assert_eq!(names(&h), ["b.txt"]);
}
#[test]
fn an_edit_in_one_group_updates_the_other_document() {
    let (_ws, mut h) = files(1);
    h.app.goto_line_in_active_tab(1, Some(7));
    h.settle();
    assert_eq!(selection(&h), (6, 6));
    run(&mut h, CommandId::SPLIT_EDITOR);
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    h.type_text(">> ");
    h.settle();
    h.click_at(tab(&h, "a.txt"));
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group_id,
        h.app.editor_groups.leaf_ids()[0]
    );
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .text()
            .lines()
            .next(),
        Some(">> hello world")
    );
}
#[test]
fn disabled_preview_keeps_opened_tabs() {
    let (_ws, mut h) = files(0);
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.editor.enablePreview":false}"#), None)
        .unwrap();
    open(&mut h, "b.txt", true);
    open(&mut h, "c.txt", true);
    h.app.apply_settings_jsonc(None, None).unwrap();
    open(&mut h, "d.txt", true);
    assert_eq!(names(&h), ["b.txt", "c.txt", "d.txt"]);
    assert_eq!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .tabs
            .iter()
            .map(|t| t.is_preview)
            .collect::<Vec<_>>(),
        [false, false, true]
    );
}
#[test]
fn disabled_or_zero_editor_limit_keeps_both_tabs() {
    let (_ws, mut h) = files(0);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"workbench.editor.limit.enabled":true,"workbench.editor.limit.value":0}"#),
            None,
        )
        .unwrap();
    open(&mut h, "a.txt", false);
    open(&mut h, "b.txt", false);
    assert_eq!(names(&h), ["a.txt", "b.txt"]);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"workbench.editor.limit.enabled":false,"workbench.editor.limit.value":1}"#),
            None,
        )
        .unwrap();
    h.settle();
    assert_eq!(names(&h), ["a.txt", "b.txt"]);
}
#[test]
fn the_wheel_over_an_empty_inactive_group_does_nothing() {
    let (_ws, mut h) = files(1);
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.editor.closeEmptyGroups":false}"#), None)
        .unwrap();
    run(&mut h, CommandId::SPLIT_EDITOR);
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    h.click_at(tab(&h, "a.txt"));
    h.settle();
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    let r = h.app.last_layout.editor_rect;
    assert_eq!(h.app.editor_groups.active_group_id, ids[0]);
    assert!(
        h.app
            .editor_groups
            .root
            .find_group(ids[1])
            .unwrap()
            .tabs
            .is_empty()
    );
    let before = selection(&h);
    h.scroll_at((r.right() - 90., r.y + 150.), 0., -120.);
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_ids(), ids);
    assert_eq!(h.app.editor_groups.active_group_id, ids[0]);
    assert!(
        h.app
            .editor_groups
            .root
            .find_group(ids[1])
            .unwrap()
            .tabs
            .is_empty()
    );
    assert_eq!(selection(&h), before);
}
fn drag_to_left_group(source: &str, dx: f32) -> (Fixture, Desktop) {
    let (ws, mut h) = files(3);
    h.resize(1280., 768.);
    h.settle();
    run(&mut h, CommandId::SPLIT_EDITOR);
    open(&mut h, "d.txt", false);
    assert_eq!(
        grid(&h),
        (
            vec![vec!["a.txt", "b.txt", "c.txt"], vec!["c.txt", "d.txt"]],
            1
        )
    );
    let (x, y) = tab(&h, source);
    let (last, row) = tab(&h, "c.txt");
    assert!(last < h.app.last_layout.editor_rect.x + h.app.last_layout.editor_rect.w / 2.);
    let to = (last + dx, row);
    h.move_to((x, y));
    h.press_at((x, y));
    for p in [(x + 10., y), (x + 20., y), (to.0 - 5., row), to] {
        h.move_to(p);
    }
    h.release_at(to);
    h.settle();
    (ws, h)
}
#[test]
fn drop_past_the_last_tab_appends_to_the_left_group() {
    let (_ws, h) = drag_to_left_group("d.txt", 100.);
    let actual = grid(&h);
    assert_eq!(
        actual,
        (
            vec![vec!["a.txt", "b.txt", "c.txt", "d.txt"], vec!["c.txt"]],
            0
        )
    );
}
#[test]
fn drop_on_the_right_half_appends_to_the_left_group() {
    let (_ws, h) = drag_to_left_group("d.txt", 15.);
    let actual = grid(&h);
    assert_eq!(
        actual,
        (
            vec![vec!["a.txt", "b.txt", "c.txt", "d.txt"], vec!["c.txt"]],
            0
        )
    );
}
#[test]
fn drop_on_the_left_half_precedes_the_later_tab() {
    let (_ws, h) = drag_to_left_group("a.txt", -15.);
    let actual = grid(&h).0;
    assert_eq!(
        actual,
        [vec!["b.txt", "a.txt", "c.txt"], vec!["c.txt", "d.txt"]]
    );
}
#[test]
fn split_context_marks_the_last_of_multiple_groups() {
    let (_ws, mut h) = files(1);
    h.app.goto_line_in_active_tab(2, Some(4));
    h.settle();
    support::shortcut(&mut h, "cmd-\\");
    assert_eq!(grid(&h), (vec![vec!["a.txt"], vec!["a.txt"]], 1));
    assert_eq!(selection(&h), (15, 15));
    let context = h.app.menu_when_env();
    assert!(context.lookup_bool("editorPartMultipleEditorGroups"));
    assert!(context.lookup_bool("activeEditorGroupLast"));
}
