//! Source control ports from rokartur/rscode edb1012d, workbench/scm_*.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_rect,
};
use rscode_workspace::{CommandId, GitFileStatus, GitScmSnapshot, RootId, ScmFileEntry};
use std::time::Duration;
use support::{Desktop, center, icon, label, sample, shortcut};

fn file(name: &str, staged: bool) -> ScmFileEntry {
    ScmFileEntry {
        rel_path: name.into(),
        old_path: None,
        status: GitFileStatus::Modified,
        staged,
    }
}
fn snap(names: &[&str]) -> GitScmSnapshot {
    GitScmSnapshot {
        branch: Some("main".into()),
        working_tree: names.iter().map(|n| file(n, false)).collect(),
        ..Default::default()
    }
}
fn open(h: &mut Desktop) {
    shortcut(h, "ctrl-shift-g");
    assert_eq!(
        h.app.activity_view,
        rscode_workbench::ActivityView::SourceControl
    );
}
fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn single(snapshot: GitScmSnapshot) -> Desktop {
    let mut h = sample();
    h.app.scm_view_mut().set_snapshot(snapshot);
    open(&mut h);
    h
}
fn repos(names: &[&str]) -> Desktop {
    let mut h = sample();
    let repos = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut snapshot = snap(&[]);
            snapshot.working_tree = (0..i + 2)
                .map(|j| file(&format!("repo{i}-item{j}.txt"), false))
                .collect();
            (RootId(i as u64), n.to_string(), Some(snapshot))
        })
        .collect();
    h.app.scm_view_mut().sync_multi_repos(repos);
    open(&mut h);
    h
}
fn field(h: &Desktop) -> Rect {
    h.app.scm_view().commit_input_rect.unwrap()
}
fn focus(h: &mut Desktop) {
    h.click_at(center(field(h)));
    h.settle();
    assert!(h.app.scm_view().commit_input_focused);
}
fn hover(h: &mut Desktop, p: (f32, f32)) {
    h.move_to(p);
    h.frame();
    h.advance(Duration::from_millis(1700));
    h.frame();
}
fn labels(h: &Desktop, area: Rect) -> Vec<(String, Rect)> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}
fn menu() -> Vec<String> {
    active_menu_entries()
        .into_iter()
        .map(|item| match item {
            VscMenuEntry::Separator => "-".into(),
            VscMenuEntry::Item { label, .. } => label.to_string(),
            VscMenuEntry::Submenu { label, .. } => format!("{label} >"),
        })
        .collect()
}

fn configure(h: &mut Desktop, json: &str) {
    h.app.apply_settings_jsonc(Some(json), None).unwrap();
    h.settle();
}
fn names(h: &Desktop) -> Vec<String> {
    labels(h, side(h))
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}
fn by_name(h: &Desktop, name: &str) -> (f32, f32) {
    center(label(h, side(h), name))
}
fn choose(h: &mut Desktop, name: &str) {
    h.click_at(by_name(h, name));
    h.settle();
}
fn numbered_lines() -> String {
    (1..=12)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn scm_repositories_focus_the_first_and_edit_the_focused_input() {
    let mut h = repos(&["zeta", "alpha"]);
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(0)));
    choose(&mut h, "alpha");
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(1)));
    let (x, y) = labels(&h, side(&h))
        .into_iter()
        .filter(|(n, _)| n == "Commit")
        .map(|(_, r)| center(r))
        .next_back()
        .unwrap();
    h.click_at((x, y - 28.));
    h.type_text("message");
    h.settle();
    let items = &h.app.scm_view().repo_entries;
    assert_eq!(items[1].commit_message, "message");
    assert_eq!(items[0].commit_message, "");
    h.app
        .scm_view_mut()
        .sync_multi_repos(vec![(RootId(0), "zeta".into(), Some(snap(&[])))]);
    h.settle();
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(0)));
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_repositories_sort_by_name() {
    let mut h = repos(&["zeta", "alpha"]);
    configure(&mut h, r#"{"scm.repositories.sortOrder":"name"}"#);
    let (z, a) = (by_name(&h, "zeta").1, by_name(&h, "alpha").1);
    assert!(
        a < z,
        "[RK-601] scm.repositories.sortOrder=name still places zeta above alpha"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_root_scm_input_has_symmetric_insets() {
    let h = single(snap(&[]));
    let margins = (
        field(&h).x - side(&h).x,
        side(&h).right() - field(&h).right(),
    );
    assert!(
        margins == (12., 12.),
        "[RK-602] expected 12px SCM input margins on both sides of the pane, measured {margins:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_scm_input_takes_line_breaks_and_grows_with_its_lines() {
    let mut h = single(snap(&[]));
    focus(&mut h);
    assert_eq!(field(&h).h, 26.);
    h.type_text("subject");
    h.key(Key::Enter);
    shortcut(&mut h, "shift-enter");
    h.type_text("body");
    h.settle();
    let msg = &h.app.scm_view().commit_message;
    assert!(
        msg == "subject\n\nbody",
        "[RK-603] Enter and Shift+Enter should insert two SCM line breaks, got {msg:?}"
    );
    assert_eq!(field(&h).h, 66.);
}
#[test]
#[ignore = "explicit difference suite"]
fn the_scm_input_keeps_its_first_line_at_the_top_in_its_font_size() {
    let mut h = single(snap(&[]));
    configure(
        &mut h,
        r#"{"scm.inputMinLineCount":3,"scm.inputFontSize":13}"#,
    );
    focus(&mut h);
    h.type_text("fix");
    h.settle();
    let height = field(&h).h;
    assert!(
        height == 66.,
        "[RK-604] scm.inputMinLineCount=3 at font size 13 should span 66px, measured {height}px"
    );
}
const LONG_LINE: &str = "Wrap the long lines of the commit message input as VS Code does, so that all of a long subject shows while it is typed";
fn wrapped() -> Desktop {
    let mut h = single(snap(&[]));
    focus(&mut h);
    h.type_text(LONG_LINE);
    h.settle();
    assert_eq!(h.app.scm_view().commit_message, LONG_LINE);
    assert!(field(&h).h > 46.);
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn the_scm_input_wraps_long_lines_and_grows_with_their_rows() {
    let mut h = wrapped();
    h.app.scm_view_mut().commit_message = "x".repeat(200);
    h.settle();
    let height = field(&h).h;
    assert!(height > 46.);
    configure(&mut h, r#"{"editor.wordWrap":"off"}"#);
    assert_eq!(field(&h).h, height);
    configure(&mut h, r#"{"[scminput]":{"editor.wordWrap":"off"}}"#);
    assert!(
        field(&h).h == 26.,
        "[RK-605] [scminput] editor.wordWrap=off leaves a 200-character subject wrapped"
    );
}
#[test]
fn the_scm_inputs_caret_moves_by_wrapped_rows() {
    let mut h = wrapped();
    h.key(Key::Home);
    h.type_text("!");
    h.settle();
    let offset = h.app.scm_view().commit_message.find('!').unwrap();
    assert!(offset > 0 && offset < LONG_LINE.len());
}
#[test]
#[ignore = "explicit difference suite"]
fn the_scm_input_scrolls_with_the_wheel() {
    let mut h = single(snap(&["a.txt"]));
    h.app.scm_view_mut().commit_message = numbered_lines();
    h.settle();
    let height = field(&h).h;
    let y = by_name(&h, "a.txt").1;
    h.scroll_at(center(field(&h)), 0., -40.);
    h.settle();
    assert_eq!(by_name(&h, "a.txt").1, y);
    assert!(
        height == 206.,
        "[RK-607] 12 SCM lines should scroll within a ten-line 206px field, measured {height}px"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_repositories_selection_is_what_changes_shows() {
    let mut h = repos(&["zeta", "alpha", "beta"]);
    choose(&mut h, "alpha");
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(1)));
    let visible = names(&h);
    assert!(visible.iter().any(|n| n == "repo1-item0.txt"));
    assert!(
        !visible.iter().any(|n| n == "repo0-item0.txt"),
        "[RK-608] selecting alpha in Providers leaves zeta files visible in Changes"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_repositories_tree_takes_shift_clicks_and_keys() {
    let mut h = repos(&["zeta", "alpha", "beta", "gamma"]);
    choose(&mut h, "zeta");
    h.hold_command(true);
    choose(&mut h, "gamma");
    h.hold_command(false);
    h.hold_shift(true);
    choose(&mut h, "alpha");
    h.hold_shift(false);
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(1)));
    choose(&mut h, "alpha");
    h.key(Key::Down);
    h.key(Key::Enter);
    h.settle();
    assert!(
        h.app.scm_view().selected_repo == Some(RootId(2)),
        "[RK-609] Down then Enter in Providers does not move the selected repository from alpha to beta"
    );
}
#[test]
fn the_count_badge_all_sums_every_repository() {
    let mut h = repos(&["a", "b"]);
    choose(&mut h, "a");
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(0)));
    assert_eq!(h.app.scm_view().uncommitted_badge_str(), Some("5"));
}
#[test]
fn the_active_editor_reveals_its_scm_resource() {
    let mut snap = snap(&["b.txt", "a.txt"]);
    snap.staged.push(file("a.txt", true));
    let mut h = single(snap);
    h.app.scm_view_mut().changes_expanded = false;
    h.app.open_memory_buffer("a.txt".into(), "a", false);
    h.settle();
    assert!(h.app.scm_view().changes_expanded);
    assert_eq!(h.app.scm_view().focused_row_key, Some(20_000));
    h.app.scm_view_mut().staged_expanded = false;
    h.app.scm_view_mut().focused_row_key = None;
    shortcut(&mut h, "cmd-shift-e");
    open(&mut h);
    assert!(!h.app.scm_view().staged_expanded);
    assert!(h.app.scm_view().focused_row_key.is_none());
}
fn many(count: usize) -> GitScmSnapshot {
    let mut snapshot = snap(&[]);
    snapshot.working_tree = (1..=count)
        .map(|i| file(&format!("file{i:03}.txt"), false))
        .collect();
    snapshot
}
#[test]
fn the_changes_draw_only_the_rows_in_view() {
    let mut h = single(many(600));
    assert!(!names(&h).iter().any(|n| n == "file600.txt"));
    h.scroll_at(by_name(&h, "file001.txt"), 0., 30000.);
    h.settle();
    let visible = names(&h);
    assert!(visible.iter().any(|n| n == "file600.txt"));
    assert!(!visible.iter().any(|n| n == "file001.txt"));
}
#[test]
#[ignore = "explicit difference suite"]
fn the_horizontal_activity_bar_shows_scm_count_and_progress() {
    let mut h = sample();
    h.app.scm_view_mut().set_snapshot(many(24));
    configure(&mut h, r#"{"workbench.activityBar.location":"top"}"#);
    assert_eq!(h.app.scm_view().uncommitted_badge_str(), Some("24"));
    assert!(
        names(&h).iter().any(|n| n == "24"),
        "[RK-610] horizontal Activity Bar omits the count of 24 while Explorer is active"
    );
}
#[test]
fn scm_resource_row_keeps_status_badge_aligned_for_long_file_names() {
    let mut snapshot = snap(&[
        "short.rs",
        "src/nested/very_long_file_name_that_exceeds_the_narrow_source_control_pane_width_by_far.rs",
    ]);
    for entry in &mut snapshot.working_tree {
        entry.status = GitFileStatus::Untracked;
    }
    let h = single(snapshot);
    let badges = labels(&h, side(&h))
        .into_iter()
        .filter(|(n, _)| n == "U")
        .map(|(_, r)| r)
        .collect::<Vec<_>>();
    assert_eq!(badges.len(), 2);
    assert_eq!(badges[0].x, badges[1].x);
    assert!(badges[0].right() <= side(&h).right());
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_repositories_pane_virtualizes_offscreen_rows() {
    let names = (0..60).map(|n| format!("repo{n}")).collect::<Vec<_>>();
    let h = repos(&names.iter().map(String::as_str).collect::<Vec<_>>());
    by_name(&h, "repo0");
    assert!(
        !h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("repo59")),
        "[RK-606] the offscreen 60th repository still has a rendered label"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn focus_next_input_and_resource_group_cycle() {
    let mut h = repos(&["alpha", "beta"]);
    let mut selected = Vec::new();
    for _ in 0..3 {
        h.app
            .execute_command(CommandId("workbench.scm.action.focusNextInput"));
        h.settle();
        selected.push(h.app.scm_view().selected_repo);
    }
    assert!(
        selected == [Some(RootId(0)), Some(RootId(1)), Some(RootId(0))],
        "[RK-611] focusNextInput should cycle alpha, beta, alpha, observed {selected:?}"
    );
}

#[path = "rokartur/source_control_graph.rs"]
mod graph;

#[path = "rokartur/source_control_rows.rs"]
mod rows;
#[test]
#[ignore = "explicit difference suite"]
fn another_repositorys_scm_input_scrolls_with_the_wheel() {
    let mut h = repos(&["alpha", "beta"]);
    configure(&mut h, r#"{"scm.inputMaxLineCount":3}"#);
    let repo = &mut h.app.scm_view_mut().repo_entries[1];
    repo.commit_message = "one\ntwo\nthree\nfour\nfive\nsix".into();
    repo.set_snapshot(many(40));
    h.settle();
    let y = by_name(&h, "file001.txt").1;
    let (x, button_y) = labels(&h, side(&h))
        .into_iter()
        .filter(|(n, _)| n == "Commit")
        .map(|(_, r)| center(r))
        .next_back()
        .unwrap();
    h.scroll_at((x, button_y - 28.), 0., 60.);
    h.settle();
    assert_eq!(h.app.scm_view().selected_repo, Some(RootId(0)));
    assert!(
        by_name(&h, "file001.txt").1 == y,
        "[RK-623] wheel over the second repository six-line input moves the outer list before the last three lines"
    );
}
fn many_repos(files: usize) -> Desktop {
    let mut h = sample();
    h.app.scm_view_mut().sync_multi_repos(
        (0..24u64)
            .map(|i| {
                let mut snapshot = many(files);
                for entry in &mut snapshot.working_tree {
                    entry.rel_path = format!("repo{i}-{}", entry.rel_path.display()).into();
                }
                (RootId(i), format!("repo-{i:02}"), Some(snapshot))
            })
            .collect(),
    );
    open(&mut h);
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn revealing_an_scm_resource_in_many_repositories_keeps_virtualization() {
    let mut h = many_repos(50);
    h.app.scm_view_mut().providers_expanded = false;
    h.settle();
    by_name(&h, "repo0-file001.txt");
    assert!(
        h.find(Role::Label, "repo23-file050.txt").is_none(),
        "[RK-624] the final resource of 24 repositories with 50 files each already has an offscreen label before reveal"
    );
}
#[test]
fn offscreen_repository_inputs_and_action_buttons_preserve_scroll_height() {
    let mut h = many_repos(10);
    h.app.scm_view_mut().providers_expanded = false;
    h.settle();
    h.scroll_at(by_name(&h, "repo0-file001.txt"), 0., 30000.);
    h.settle();
    let visible = names(&h);
    assert!(visible.iter().any(|s| s == "repo23-file010.txt"));
    assert!(visible.iter().any(|s| s == "Commit"));
    assert!(!visible.iter().any(|s| s == "repo0-file001.txt"));
}

#[test]
fn part_grid_scm_badge_tracks_three_changes_and_clears() {
    let mut h = sample();
    let badge = |h: &Desktop| {
        labels(h, h.app.last_layout.activity_bar_rect.unwrap())
            .iter()
            .any(|(name, _)| name == "3")
    };
    assert!(!badge(&h));
    h.app.scm_view_mut().set_snapshot(many(3));
    h.settle();
    assert_eq!(h.app.scm_view().uncommitted_badge_str(), Some("3"));
    let shown = badge(&h);
    h.app.scm_view_mut().set_snapshot(snap(&[]));
    h.settle();
    assert!(
        shown && !badge(&h),
        "[RK-7726] Source Control activity count did not follow empty, three, empty changes"
    );
}
