use super::{
    configure,
    support::{Desktop, Fixture, desktop, fixture, selection, wait_for},
};
use cpui_test::Role;
use rscode_core::{Selection, SelectionSet};
use rscode_workbench::{DIFF_LINE_HEIGHT, DiffSource, DiffTabState, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use serde_json::json;
use std::path::Path;

const A: &str = "one\ntwo\nthree\nfour";
const B: &str = "one\nTWO\nthree\ninserted\nfour";

fn state(h: &Desktop) -> &DiffTabState {
    h.app.active_diff_tab().unwrap()
}
fn buffer(h: &Desktop) -> &rscode_core::TextBuffer {
    &h.app.active_buffer_entry().unwrap().buffer
}
fn prepare(b: &str) -> (Fixture, Desktop) {
    let ws = fixture();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |app| app.workspace_index.is_some());
    h.app.side_bar_visible = false;
    h.app.set_editor_cursor_blinking(false);
    h.resize(1280., 768.);
    configure(
        &mut h,
        json!({"diffEditor.useInlineViewWhenSpaceIsLimited":false,"editor.lineHeight":DIFF_LINE_HEIGHT}),
    );
    h.app.open_memory_buffer("b.txt".into(), b, false);
    h.settle();
    (ws, h)
}
fn open(h: &mut Desktop, a: &str) {
    h.app
        .open_timeline_diff_tab(Path::new("b.txt"), "abc1", "subject", a.as_bytes())
        .unwrap();
    assert_eq!(state(h).left_rope.to_string(), a);
}
// The baseline is supplied as bytes, avoiding a checkout or a live provider.
fn pair(a: &str, b: &str) -> (Fixture, Desktop) {
    let (ws, mut h) = prepare(b);
    open(&mut h, a);
    h.app.active_diff_tab_mut().unwrap().source = DiffSource::WorkingTree;
    h.settle();
    assert_eq!(buffer(&h).text(), b);

    assert!(!state(&h).inline_mode);
    (ws, h)
}
fn viewport(h: &Desktop) -> cpui::Rect {
    state(h).last_rect
}
#[test]
fn an_edit_made_while_a_diff_runs_moves_its_result() {
    let (_ws, mut h) = prepare(B);
    open(&mut h, A);
    h.app.active_diff_tab_mut().unwrap().source = DiffSource::WorkingTree;
    assert_eq!(viewport(&h).h, 0.);
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .apply_edit(rscode_core::EditCommand::InsertText("zero\n".into()));
    h.settle();
    assert_eq!(buffer(&h).text(), format!("zero\n{B}"));
    let ranges: Vec<_> = state(&h)
        .aligned
        .hunks
        .iter()
        .map(|c| {
            (
                c.old_start + 1,
                c.old_start + c.old_count + 1,
                c.new_start + 1,
                c.new_start + c.new_count + 1,
            )
        })
        .collect();
    // Eager recomputation also includes the inserted first line.
    assert_eq!(ranges, [(1, 1, 1, 2), (2, 3, 3, 4), (4, 4, 5, 6)]);
    assert_eq!(selection(&h), (5, 5));
}

#[test]
fn workbench_diff_opens_in_the_given_column() {
    let (_ws, mut h) = prepare(B);
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    h.settle();
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    assert!(h.app.editor_groups.focus_group(ids[1]));
    open(&mut h, A);
    h.app.active_diff_tab_mut().unwrap().source = DiffSource::WorkingTree;
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    assert_eq!(state(&h).aligned.hunks.len(), 2);
    assert!(h.app.editor_groups.focus_group(ids[0]));
    assert!(h.app.active_diff_tab().is_none());
}

#[test]
#[ignore = "explicit difference suite"]
fn a_selection_over_changes_shows_the_selection_toolbar() {
    let (_ws, mut h) = pair(
        "one\nalpha beta gamma delta\nfour\nfive\n",
        "one\nALPHA beta gamma DELTA\nfour\nFIVE\n",
    );
    let revert = |h: &Desktop| {
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("Revert Hunk"))
    };
    assert!(revert(&h));
    assert_eq!(state(&h).aligned.hunks.len(), 2);
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(SelectionSet::single(Selection::range(4, 7)));
    h.settle();
    assert_eq!(selection(&h), (4, 7));
    assert!(
        !revert(&h),
        "[RK-5611] Selecting ALP over a changed run should replace Revert Hunk with the selection toolbar, Revert Hunk stayed visible"
    );
}
