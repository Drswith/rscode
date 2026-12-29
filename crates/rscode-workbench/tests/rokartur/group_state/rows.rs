//! The Open Editors pane and its rows are measured separately from the Files tree.
use super::support::{Desktop, Fixture, center, label};
use super::tab_fixture::{files, grid, open, run};
use super::{active, click, configure, labels};
use cpui::{Key, Rect};
use rscode_workbench::{
    explorer::ExplorerPaneId as Pane,
    focus_zone::{FocusZone, current_focus_zone},
    vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries, active_menu_rect},
};
use rscode_workspace::CommandId;

fn visible(count: usize) -> (Fixture, Desktop) {
    let (ws, mut h) = files(count);
    h.app.explorer_panes.set_visible(Pane::OpenEditors, true);
    h.frame();
    h.settle();
    h.frame();
    h.settle();
    assert!(body(&h).h >= 66.);
    (ws, h)
}
fn body(h: &Desktop) -> Rect {
    let panes = &h.app.explorer_panes;
    let index = panes
        .visible_ordinal(Pane::OpenEditors, true, true)
        .unwrap();
    panes.stack.body_rects[index]
}
fn rows(h: &Desktop) -> Vec<String> {
    labels(h, body(h))
        .into_iter()
        .filter(|s| s.ends_with(".txt") || s.to_uppercase().starts_with("GROUP "))
        .collect()
}
fn two() -> (Fixture, Desktop) {
    let (ws, mut h) = visible(0);
    open(&mut h, "b.txt", false);
    open(&mut h, "a.txt", false);
    (ws, h)
}
#[test]
fn open_editors_only_lists_files_in_a_single_group() {
    let (_ws, h) = two();
    assert_eq!(rows(&h), ["b.txt", "a.txt"]);
}
#[test]
#[ignore = "explicit difference suite"]
fn open_editors_shows_both_group_ordinals_after_splitting() {
    let (_ws, mut h) = two();
    run(&mut h, CommandId::SPLIT_EDITOR);
    assert_eq!(grid(&h), (vec![vec!["b.txt", "a.txt"], vec!["a.txt"]], 1));
    let actual = rows(&h);
    assert!(
        actual == ["GROUP 1", "b.txt", "a.txt", "GROUP 2", "a.txt"],
        "[RK-3020] Open Editors grouped rows {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn open_editors_alphabetical_order_is_local_to_each_group() {
    let (_ws, mut h) = two();
    run(&mut h, CommandId::SPLIT_EDITOR);
    configure(
        &mut h,
        r#"{"explorer.openEditors.sortOrder":"alphabetical"}"#,
    );
    let actual = rows(&h);
    assert!(
        actual == ["GROUP 1", "a.txt", "b.txt", "GROUP 2", "a.txt"],
        "[RK-3021] alphabetical Open Editors grouped rows {actual:?}"
    );
}
fn pane_height(h: &Desktop) -> f32 {
    h.app.explorer_panes.stack.header_rects[0].h + body(h).h
}
fn sized() -> (Fixture, Desktop) {
    let (ws, mut h) = visible(3);
    h.resize(1280., 900.);
    h.frame();
    h.settle();
    h.frame();
    h.settle();
    assert_eq!(rows(&h), ["a.txt", "b.txt", "c.txt"]);
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn three_open_editors_occupy_three_rows_and_the_header() {
    let (_ws, h) = sized();
    let height = pane_height(&h);
    assert!(
        height == 28. + 3. * 22.,
        "[RK-3022] three Open Editors total height {height}"
    );
}
#[test]
fn reducing_open_editors_visible_keeps_the_current_three_rows() {
    let (_ws, mut h) = sized();
    let initial = pane_height(&h);
    configure(&mut h, r#"{"explorer.openEditors.visible":2}"#);
    assert_eq!(pane_height(&h), initial);
    assert_eq!(rows(&h), ["a.txt", "b.txt", "c.txt"]);
}
#[test]
#[ignore = "explicit difference suite"]
fn open_editors_collapses_to_the_header_when_the_last_editor_closes() {
    let (_ws, mut h) = sized();
    configure(&mut h, r#"{"explorer.openEditors.visible":2}"#);
    run(&mut h, CommandId::CLOSE_ALL_EDITORS);
    assert!(rows(&h).is_empty());
    let height = pane_height(&h);
    assert!(
        height == 28.,
        "[RK-3023] empty Open Editors total height {height}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn focus_open_editors_reveals_the_default_hidden_pane() {
    let (_ws, mut h) = files(1);
    assert!(!h.app.explorer_panes.is_visible(Pane::OpenEditors));
    run(
        &mut h,
        CommandId("workbench.files.action.focusOpenEditorsView"),
    );
    let actual = (
        h.app.explorer_panes.is_visible(Pane::OpenEditors),
        current_focus_zone(),
    );
    assert!(
        actual == (true, FocusZone::Explorer),
        "[RK-3024] Open Editors focus action left visibility and focus {actual:?}"
    );
    assert_eq!(rows(&h), ["a.txt"]);
}
fn close(h: &mut Desktop, index: usize) {
    let group = h.app.editor_groups.active_group_id;
    h.app.editor_groups.close_tab_in_group(group, index);
}
#[test]
#[ignore = "explicit difference suite"]
fn stale_second_row_double_click_still_targets_the_file_it_drew() {
    let (_ws, mut h) = visible(3);
    let second = center(label(&h, body(&h), "b.txt"));
    close(&mut h, 0);
    h.click_at(second);
    h.click_at(second);
    h.settle();
    let actual = active(&h).title.as_str();
    assert!(
        actual == "b.txt",
        "[RK-3025] stale second row activated {actual}"
    );
}
fn stale_row(button: u8, id: &str) {
    let (_ws, mut h) = visible(3);
    close(&mut h, 0);
    h.settle();
    let b = body(&h);
    click(&mut h, b, "b.txt");
    assert_eq!(active(&h).title, "b.txt");
    let last = center(label(&h, body(&h), "c.txt"));
    close(&mut h, 1);
    match button {
        0 => {
            h.click_at(last);
            h.click_at(last);
        }
        1 => {
            h.middle_click_at(last);
        }
        _ => {
            h.secondary_click_at(last);
        }
    }
    h.settle();
    let actual = (
        rows(&h),
        active(&h).title.as_str(),
        active_menu_rect().is_some(),
    );
    assert!(
        actual == (vec!["b.txt".to_owned()], "b.txt", false),
        "[{id}] stale closed row changed state {actual:?}"
    );
}
#[test]
fn double_click_on_a_closed_editor_row_is_ignored() {
    stale_row(0, "RK-3026");
}
#[test]
fn middle_click_on_a_closed_editor_row_is_ignored() {
    stale_row(1, "RK-3027");
}
#[test]
fn context_click_on_a_closed_editor_row_is_ignored() {
    stale_row(2, "RK-3028");
}
#[test]
#[ignore = "explicit difference suite"]
fn open_editors_up_then_space_opens_the_first_file_as_preview() {
    let (_ws, mut h) = visible(3);
    let r = body(&h);
    click(&mut h, r, "c.txt");
    assert_eq!(active(&h).title, "c.txt");
    h.app.editor_groups.active_group_mut().unwrap().tabs[0].is_preview = true;
    for _ in 0..3 {
        h.key(Key::Up);
        h.settle();
    }
    assert_eq!(active(&h).title, "c.txt");
    h.key(Key::Space);
    h.settle();
    let actual = (
        active(&h).title.as_str(),
        active(&h).is_preview,
        current_focus_zone(),
    );
    assert!(
        actual == ("a.txt", true, FocusZone::Explorer),
        "[RK-3029] Open Editors Up and Space left {actual:?}"
    );
    h.key(Key::End);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(active(&h).title, "c.txt");
    assert_eq!(current_focus_zone(), FocusZone::Editor);
}
#[test]
#[ignore = "explicit difference suite"]
fn open_editors_pin_moves_the_second_row_to_the_top() {
    let (_ws, mut h) = visible(2);
    assert_eq!(rows(&h), ["a.txt", "b.txt"]);
    assert_eq!(active(&h).title, "b.txt");
    run(&mut h, CommandId("workbench.action.pinEditor"));
    let actual = rows(&h);
    assert!(
        actual == ["b.txt", "a.txt"],
        "[RK-3030] pin second Open Editors row left {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn open_editors_file_context_menu_lists_the_reference_actions() {
    let (_ws, mut h) = visible(2);
    let b = body(&h);
    h.secondary_click_at(center(label(&h, b, "a.txt")));
    h.settle();
    let menu: Vec<_> = active_menu_entries()
        .into_iter()
        .map(|entry| match entry {
            VscMenuEntry::Item {
                label,
                disabled: true,
                ..
            } => format!("({label})"),
            VscMenuEntry::Item { label, .. } => label,
            VscMenuEntry::Submenu { label, .. } => format!("{label} >"),
            VscMenuEntry::Separator => "---".to_owned(),
        })
        .collect();
    let expected = [
        "Open to the Side",
        "Reveal in Finder",
        "---",
        "Copy Path",
        "Copy Relative Path",
        "---",
        "Reopen Editor With...",
        "---",
        "(Save)",
        "(Revert File)",
        "---",
        "(Compare with Saved)",
        "Select for Compare",
        "---",
        "Close",
        "Close Others",
        "Close Saved",
        "Close All",
    ];
    assert!(
        menu == expected,
        "[RK-3031] Open Editors row context actions {menu:?}"
    );
}
