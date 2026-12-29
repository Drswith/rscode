//! Persisted groups, opening limits, model ownership, and keyboard navigation.
use super::support::{Desktop, Fixture, desktop, shortcut, wait_for};
use super::tab_fixture::{files, grid, names, open, run};
use super::{active, configure, labels};
use rscode_workbench::{PanelTab, TabKind, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{fs, path::Path};

fn restart(ws: &Fixture, h: Desktop) -> Desktop {
    h.app.save_session_now().unwrap();
    drop(h);
    desktop(WorkbenchApp::with_options(
        vec![ws.0.clone()],
        Platform::MacOs,
        None,
        Some(ws.0.join("session.json")),
        false,
    ))
}
fn split_right(h: &mut Desktop) {
    run(h, CommandId::SPLIT_EDITOR);
    assert_eq!(grid(h).1, 1);
}
#[test]
#[ignore = "explicit difference suite"]
fn moving_to_an_editor_window_removes_only_the_target_from_the_main_grid() {
    let (_ws, mut h) = files(2);
    assert_eq!(active(&h).title, "b.txt");
    run(&mut h, CommandId("workbench.action.moveEditorToNewWindow"));
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["a.txt"]], 0),
        "[RK-3040] main group after moving b.txt to a new window {actual:?}"
    );
}
fn extension() -> (Fixture, Desktop) {
    let (ws, mut h) = files(0);
    let id = h.app.open_extension_detail_tab(
        rscode_vsix::ExtensionId {
            publisher: "vscode".into(),
            name: "theme-defaults".into(),
        },
        "Theme Defaults".into(),
        "1.0.0".into(),
        "Color themes".into(),
    );
    h.settle();
    assert_eq!(active(&h).kind, TabKind::ExtensionDetail { detail_id: id });
    assert_eq!(names(&h), ["Extension: Theme Defaults"]);
    split_right(&mut h);
    (ws, h)
}
#[test]
fn splitting_an_extension_keeps_its_details_in_the_original_group() {
    let (ws, mut h) = extension();
    let registry = ws.0.join("extensions");
    fs::create_dir(&registry).unwrap();
    h.app.set_extensions_dir(registry);
    h.app.extensions.installed_header.clear();
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |app| !app.extensions.installed_header.is_empty());
    let first = h
        .app
        .editor_groups
        .root
        .find_group(h.app.editor_groups.leaf_ids()[0])
        .unwrap();
    assert_eq!(first.tabs.len(), 1);
    let TabKind::ExtensionDetail { detail_id } = first.tabs[0].kind else {
        panic!("lost extension details")
    };
    assert!(h.app.extensions.detail_tabs.contains_key(&detail_id));
    assert_eq!(h.app.extensions.detail_tabs.len(), 1);
}
#[test]
#[ignore = "explicit difference suite"]
fn splitting_extension_details_activates_an_empty_group() {
    let (_ws, h) = extension();
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["Extension: Theme Defaults"], vec![]], 1),
        "[RK-3041] split extension groups {actual:?}"
    );
}
fn limit(h: &mut Desktop, n: usize, exclude_dirty: bool) {
    configure(
        h,
        &serde_json::json!({
            "workbench.editor.limit.enabled":true,
            "workbench.editor.limit.value":n,
            "workbench.editor.limit.excludeDirty":exclude_dirty
        })
        .to_string(),
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn twenty_editor_limit_keeps_the_last_twenty_permanent_files() {
    let (ws, mut h) = files(0);
    limit(&mut h, 20, false);
    for n in 1..=22 {
        let path = format!("{n}.txt");
        fs::write(ws.0.join(&path), "text").unwrap();
        open(&mut h, &path, false);
        assert!(!active(&h).is_preview);
    }
    assert_eq!(active(&h).title, "22.txt");
    let expected = (3..=22).map(|n| format!("{n}.txt")).collect::<Vec<_>>();
    let actual = names(&h);
    assert!(
        actual == expected,
        "[RK-3042] last twenty pinned files {actual:?}"
    );
}
fn across() -> (Fixture, Desktop) {
    let (ws, mut h) = files(0);
    limit(&mut h, 2, false);
    open(&mut h, "a.txt", false);
    open(&mut h, "b.txt", false);
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    assert_eq!(grid(&h), (vec![vec!["a.txt"], vec!["b.txt"]], 1));
    // Target the first column without a focus gesture that would promote a.txt.
    let first = h.app.editor_groups.leaf_ids()[0];
    assert!(h.app.editor_groups.focus_group(first));
    open(&mut h, "c.txt", false);
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn cross_group_limit_first_evicts_the_old_file_from_the_active_column() {
    let (_ws, h) = across();
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["c.txt"], vec!["b.txt"]], 0),
        "[RK-3043] limit two after c.txt {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn cross_group_limit_next_closes_the_inactive_column() {
    let (_ws, mut h) = across();
    open(&mut h, "d.txt", false);
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["c.txt", "d.txt"]], 0),
        "[RK-3044] limit two after d.txt {actual:?}"
    );
}
fn dirty_files() -> (Fixture, Desktop) {
    let (ws, mut h) = files(0);
    limit(&mut h, 3, false);
    for file in [
        "sticky.txt",
        "dirty.txt",
        "clean.txt",
        "new.txt",
        "last.txt",
    ] {
        fs::write(ws.0.join(file), "text").unwrap();
    }
    open(&mut h, "sticky.txt", false);
    run(&mut h, CommandId("workbench.action.pinEditor"));
    open(&mut h, "dirty.txt", false);
    h.type_text("unsaved ");
    h.settle();
    assert!(active(&h).is_dirty);
    open(&mut h, "clean.txt", false);
    open(&mut h, "new.txt", false);
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn limit_three_closes_the_clean_file_before_dirty_or_sticky_files() {
    let (_ws, h) = dirty_files();
    let actual = names(&h);
    assert!(
        actual == ["sticky.txt", "dirty.txt", "new.txt"],
        "[RK-3045] limit three with pin and edit {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn excluding_dirty_files_leaves_an_extra_slot_for_the_new_editor() {
    let (_ws, mut h) = dirty_files();
    limit(&mut h, 3, true);
    open(&mut h, "last.txt", false);
    let actual = names(&h);
    assert!(
        actual == ["sticky.txt", "dirty.txt", "new.txt", "last.txt"],
        "[RK-3046] limit three excluding dirty files {actual:?}"
    );
}
#[test]
fn unsaved_text_survives_editor_limit_and_dirty_exclusion_changes() {
    let (_ws, mut h) = dirty_files();
    limit(&mut h, 3, true);
    open(&mut h, "last.txt", false);
    let id = h
        .app
        .buffer_id_for_rel_path(Path::new("dirty.txt"))
        .unwrap();
    assert_eq!(
        h.app.buffer_text_and_dirty(id),
        Some(("unsaved text".to_owned(), true))
    );
    assert_eq!(names(&h)[1], "dirty.txt");
}
#[test]
#[ignore = "explicit difference suite"]
fn restoring_a_pinned_third_file_keeps_it_first_in_tab_order() {
    let (ws, mut h) = files(3);
    run(&mut h, CommandId("workbench.action.pinEditor"));
    let h = restart(&ws, h);
    let actual = names(&h);
    assert!(
        actual == ["c.txt", "a.txt", "b.txt"],
        "[RK-3048] restored pinned tab order {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn new_group_keeps_problems_focused() {
    let (_ws, mut h) = files(1);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    assert_eq!(h.app.panel_tab, PanelTab::Problems);
    assert!(h.app.last_layout.panel_rect.is_some());
    let before = h.app.menu_when_env().panel_focus;
    run(&mut h, CommandId("workbench.action.newGroupRight"));
    let actual = (before, h.app.menu_when_env().panel_focus, grid(&h));
    assert!(
        actual == (true, true, (vec![vec!["a.txt"], vec![]], 1)),
        "[RK-3049] Problems focus and new right group {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn applying_layouts_transfers_focus_only_when_the_editor_had_it() {
    let (_ws, mut h) = files(1);
    run(&mut h, CommandId("workbench.action.editorLayoutTwoColumns"));
    let before = (
        h.app.editor_groups.leaf_count(),
        h.app.menu_when_env().editor_text_focus,
    );
    run(&mut h, CommandId::VIEW_PROBLEMS);
    let panel = h.app.menu_when_env().panel_focus;
    run(
        &mut h,
        CommandId("workbench.action.editorLayoutThreeColumns"),
    );
    let after = (
        h.app.editor_groups.leaf_count(),
        h.app.menu_when_env().panel_focus,
    );
    assert!(
        (before, panel, after) == ((2, true), true, (3, true)),
        "[RK-3050] layout focus transitions {before:?} {panel} {after:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn clearing_editor_history_requests_custom_confirmation() {
    let (_ws, mut h) = files(2);
    configure(&mut h, r#"{"window.dialogStyle":"custom"}"#);
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(names(&h), ["a.txt"]);
    run(&mut h, CommandId("workbench.action.clearEditorHistory"));
    let all = labels(&h, cpui::Rect::new(0., 0., 1024., 768.));
    assert!(
        all.iter()
            .any(|s| s == "Do you want to clear the history of recently opened editors?"),
        "[RK-3051] missing clear editor history confirmation"
    );
}
fn picker(query: &str, id: &str, expected: &[&str]) {
    let (_ws, mut h) = files(2);
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 4)
    });
    split_right(&mut h);
    shortcut(&mut h, "cmd-p");
    h.type_text(query);
    h.settle();
    assert_eq!(h.app.quick_input_query, query);
    let mut items = Vec::new();
    for item in h.app.quick_input_items() {
        if let Some(group) = item.group {
            items.push(format!("-- {group}"));
        }
        items.push(item.label);
    }
    assert!(
        items == expected,
        "[{id}] quick editor picks for {query:?} {items:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn edt_prefix_lists_open_files_in_grid_order() {
    picker(
        "edt ",
        "RK-3053",
        &["-- Group 1", "a.txt", "b.txt", "-- Group 2", "b.txt"],
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn edt_mru_prefix_starts_with_the_newest_group() {
    picker(
        "edt mru ",
        "RK-3054",
        &["-- Group 2", "b.txt", "-- Group 1", "b.txt", "a.txt"],
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn edt_prefix_reports_no_matching_editors() {
    picker("edt zzz", "RK-3055", &["No matching editors"]);
}
// Observe UI requests before settling. No second editor or OS window is synthesized.
fn requested_windows(h: &mut Desktop, command: &'static str) -> usize {
    h.app.execute_command(CommandId(command));
    (0..16)
        .map(|_| {
            h.advance(std::time::Duration::from_millis(25))
                .open_windows
                .len()
        })
        .sum()
}

#[test]
#[ignore = "explicit difference suite"]
fn new_window_without_folder_requests_one_window() {
    let mut h = desktop(WorkbenchApp::with_platform(vec![], Platform::MacOs));
    let count = requested_windows(&mut h, "vscode.newWindow");
    assert!(
        count == 1,
        "[RK-8800] vscode.newWindow emitted {count} UI open requests"
    );
}
