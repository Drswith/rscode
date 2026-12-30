//! Observable editor interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{
    WorkbenchApp,
    diff_editor::DIFF_PAD_TOP,
    vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries, active_menu_rect},
};
use rscode_workspace::{CommandId, Platform};
use std::{fs, path::Path, process::Command, time::Duration};
use support::{Desktop, Fixture, caret, center, desktop, fixture, label, shortcut, wait_for};

const ORIGINAL: &str = "one\ntwo\nthree\nfour";
const CHANGED: &str = "one\nTWO\nthree\ninserted\nfour";
fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    // Ignore the parent checkout and user configuration, including any inherited Git paths.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let r = cmd
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join("no-config"))
        .args([
            "-c",
            "user.name=A",
            "-c",
            "user.email=a@example.invalid",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .unwrap();
    if args[0] == "merge" {
        assert_eq!(r.status.code(), Some(1), "expected a real content conflict");
    } else {
        assert!(
            r.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    String::from_utf8(r.stdout).unwrap().trim().to_owned()
}

fn files(a: &str, b: &str) -> Fixture {
    let f = fixture();
    let r = f.0.join("repo");
    fs::create_dir(&r).unwrap();
    git(&r, &["init", "--template=", "-b", "main"]);
    git(&r, &["config", "--local", "core.autocrlf", "false"]);
    git(&r, &["config", "--local", "core.hooksPath", ".git/hooks"]);
    fs::write(r.join("a.txt"), a).unwrap();
    fs::write(r.join("b.txt"), b).unwrap();
    f
}

fn app(f: &Fixture, settings: &str) -> WorkbenchApp {
    let config = f.0.join("settings.json");
    fs::write(&config, settings).unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![f.0.join("repo")],
        Platform::MacOs,
        Some(config),
        Some(f.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(f.0.join("History"));
    app.set_extensions_dir(f.0.join("extensions"));
    app
}

fn window(f: &Fixture, settings: &str) -> Desktop {
    let mut h = desktop(app(f, settings));
    h.resize(1560, 960);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|w| w.file_count() == 2)
    });
    h
}

fn open(h: &mut Desktop, name: &str) {
    assert!(h.app.open_file(Path::new(name), false));
    h.settle();
}

fn rect(h: &Desktop) -> Rect {
    h.app.last_layout.editor_rect
}

fn strip(h: &Desktop) -> Rect {
    let mut r = rect(h);
    r.h = 35.;
    r
}

fn sidebar(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}

fn labels(h: &Desktop, r: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| r.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

fn has(h: &Desktop, r: Rect, s: &str) -> bool {
    labels(h, r).iter().any(|x| x == s)
}

fn click(h: &mut Desktop, r: Rect) {
    h.click_at(center(r));
    h.settle();
}

fn right(h: &mut Desktop, r: Rect) -> Rect {
    h.secondary_click_at(center(r));
    h.settle();
    active_menu_rect().expect("item menu")
}

fn select(h: &mut Desktop, area: Rect, name: &str) {
    let r = label(h, area, name);
    click(h, r);
}

fn run(h: &mut Desktop, c: CommandId) {
    h.app.execute_command(c);
    h.settle();
}

fn palette(h: &mut Desktop, title: &str) {
    shortcut(h, "cmd-shift-p");
    h.type_text(title);
    h.settle();

    let item = label(h, rect(h), title);
    click(h, item);
    h.leave();
    h.frame();
    h.settle();
    assert!(!has(h, rect(h), title));
}

fn delay(h: &mut Desktop, n: u64) {
    h.advance(Duration::from_millis(n));
    h.frame();
    h.settle();
}

fn group_count(h: &Desktop) -> usize {
    labels(h, strip(h))
        .iter()
        .filter(|s| s.as_str() == "a.txt")
        .count()
}

fn split(h: &mut Desktop) {
    shortcut(h, "cmd-\\");
}

#[test]
#[ignore = "explicit difference suite"]
fn close_only_inactive_groups() {
    let f = files("a", "b");
    let mut h = window(&f, "{}");
    open(&mut h, "a.txt");
    split(&mut h);
    split(&mut h);
    assert_eq!(group_count(&h), 3);
    palette(&mut h, "Close Editors in Other Groups");
    let kept = group_count(&h);
    assert!(
        kept == 1,
        "[RK-9800] Close Editors in Other Groups should retain one a.txt tab after two splits, saw {kept}"
    );
}

#[test]
fn close_all_including_active_group() {
    let f = files("a", "b");
    let mut h = window(&f, "{}");
    open(&mut h, "a.txt");
    split(&mut h);
    assert_eq!(group_count(&h), 2);
    run(&mut h, CommandId::CLOSE_ALL_EDITORS);
    assert_eq!(
        labels(&h, rect(&h))
            .iter()
            .filter(|s| s.as_str() == "Go to File")
            .count(),
        1
    );
    assert_eq!(group_count(&h), 0);
}

fn group_menu(h: &mut Desktop, id: u64) {
    let more = h.app.group_more_button_rect_for_test(id).unwrap();
    click(h, more);
    assert!(active_menu_rect().is_some());
}

#[test]
#[ignore = "explicit difference suite"]
fn auto_lock_only_split_group() {
    let f = files("a", "b");
    let mut h = window(
        &f,
        r#"{"workbench.editor.autoLockGroups":{"default":true}}"#,
    );
    open(&mut h, "a.txt");
    split(&mut h);
    assert_eq!(group_count(&h), 2);
    let groups = h.app.editor_groups.leaf_ids();
    let mut locks = vec![];
    for id in groups {
        group_menu(&mut h, id);
        let state = active_menu_entries()
            .iter()
            .find_map(|e| match e {
                VscMenuEntry::Item { label, checked, .. } if label == "Lock Group" => {
                    Some(*checked)
                }
                VscMenuEntry::Item { label, .. } if label == "Unlock Group" => Some(true),
                _ => None,
            })
            .unwrap();
        locks.push(state);
        h.key(Key::Escape);
        h.settle();
    }
    assert!(
        locks == [false, true],
        "[RK-9801] With autoLockGroups enabled for default editors only the split group should show a lock in its menu, saw {locks:?}"
    );
}

fn publish(h: &mut Desktop, f: &Fixture) {
    use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
    let marker = Diagnostic {
        range: Range::new(Position::new(0, 0), Position::new(0, 1)),
        severity: Some(DiagnosticSeverity::ERROR),
        message: "problem".to_owned(),
        ..Default::default()
    };
    let r = f.0.join("repo");
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(r.join("a.txt"), Some(&r), vec![marker]);
    h.frame();
    h.settle();
}

fn ink(h: &Desktop, r: Rect) -> Vec<u32> {
    let s = h.snapshot();
    let mut out = vec![];
    for y in r.y as usize..r.bottom() as usize {
        let off = y * s.width as usize;
        out.extend_from_slice(&s.pixels[off + r.x as usize..off + r.right() as usize]);
    }
    out
}

#[test]
fn diagnostic_in_inactive_group() {
    let f = files("a\nnext", "b");
    let mut h = window(&f, "{}");
    open(&mut h, "b.txt");
    open(&mut h, "a.txt");
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    assert_eq!(group_count(&h), 1);
    let c = caret(&h);
    let r = Rect::new(
        c.x - 1.,
        c.y,
        13.,
        h.app.active_editor_settings().render.line_height + 2.,
    );
    let left = label(&h, strip(&h), "b.txt");
    click(&mut h, left);
    assert!(caret(&h).x < c.x);
    assert!(
        ink(&h, r)
            .into_iter()
            .all(|p| (p >> 16) & 255 <= (p & 255) + 32)
    );
    publish(&mut h, &f);
    let red = |h: &Desktop| {
        ink(h, r)
            .into_iter()
            .filter(|p| (*p >> 16) & 255 > (*p & 255) + 32)
            .count()
    };
    assert!(red(&h) > 0);
    assert!(caret(&h).x < c.x);
    let root = f.0.join("repo");
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(root.join("a.txt"), Some(&root), vec![]);
    h.frame();
    h.settle();
    assert_eq!(red(&h), 0);
}

fn compare(h: &mut Desktop) {
    for (file, action) in [
        ("a.txt", "Select for Compare"),
        ("b.txt", "Compare with Selected"),
    ] {
        let row = label(h, sidebar(h), file);
        let m = right(h, row);
        select(h, m, action);
        h.leave();
        h.frame();
        h.settle();
    }
    // Explorer publishes comparisons during App::update, outside Harness::frame.
    for _ in 0..1000 {
        std::thread::sleep(Duration::from_millis(5));
        cpui::doctest::update(|ctx| cpui::App::update(&mut h.app, ctx));
        h.frame();
        if h.app.active_diff_tab().is_some() {
            break;
        }
    }
    h.leave();
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn swap_comparison_titles() {
    let f = files(ORIGINAL, CHANGED);
    let mut h = window(&f, "{}");
    compare(&mut h);
    assert!(has(&h, strip(&h), "a.txt ↔ b.txt") && has(&h, rect(&h), "(a.txt ↔ b.txt)"));
    palette(&mut h, "Swap Left and Right Editor Side");
    assert!(
        has(&h, strip(&h), "b.txt ↔ a.txt")
            && has(&h, rect(&h), "(b.txt ↔ a.txt)")
            && has(&h, rect(&h), "a.txt"),
        "[RK-9802] Swap Sides should put b.txt on the left and a.txt on the right, the displayed title and modified filename did not swap"
    );
}

fn tracked(a: &str, b: &str) -> Fixture {
    let f = files(a, a);
    let r = f.0.join("repo");
    git(&r, &["add", "."]);
    git(&r, &["commit", "-m", "base"]);
    fs::write(r.join("b.txt"), b).unwrap();
    f
}

fn dirty_diff(a: &str, b: &str, settings: &str) -> (Fixture, Desktop) {
    let f = tracked(a, b);
    let mut h = window(&f, settings);
    h.app
        .open_diff_tab(Path::new("b.txt"), false, false)
        .unwrap();
    h.frame();
    h.settle();
    h.frame();
    (f, h)
}

fn pixel(h: &Desktop, x: f32, y: f32) -> u32 {
    let s = h.snapshot();
    s.pixels[y as usize * s.width as usize + x as usize] & 0xffffff
}

fn stripes(h: &Desktop, r: Rect, n: usize) -> Vec<(u32, u32)> {
    let line = h.app.active_editor_settings().render.line_height;
    (0..n)
        .map(|i| {
            let y = r.y + DIFF_PAD_TOP + (i as f32 + 0.5) * line;
            (
                pixel(h, r.x + r.w / 4., y),
                pixel(h, r.x + 3. * r.w / 4., y),
            )
        })
        .collect()
}

fn linked_diff() -> (Fixture, Desktop, Rect) {
    let f = tracked(ORIGINAL, CHANGED);
    let mut h = window(&f, "{}");
    wait_for(&mut h, |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| s.working_tree.len() == 1)
    });
    open(&mut h, "b.txt");
    split(&mut h);
    h.app
        .open_diff_tab(Path::new("b.txt"), false, false)
        .unwrap();
    h.frame();
    h.frame();
    h.settle();
    let r = h.app.active_diff_tab().unwrap().last_rect;
    let t = label(&h, strip(&h), "b.txt");
    click(&mut h, t);
    h.frame();
    (f, h, r)
}
// The focused editor edits the same b.txt that the adjacent working-tree diff draws.
// Sample both halves away from text, line numbers, active-hunk accent and center ribbons.
fn colored_rows(h: &Desktop, r: Rect) -> Vec<usize> {
    stripes(h, r, 6)
        .iter()
        .enumerate()
        .filter_map(|(i, (l, r))| (l != r).then_some(i + 1))
        .collect()
}

fn timed_changes() -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let (_f, mut h, r) = linked_diff();
    assert_eq!(colored_rows(&h, r), [2, 4]);
    h.type_text("zero\n");
    h.settle();
    h.frame();
    let first = colored_rows(&h, r);
    delay(&mut h, 150);
    h.key(Key::Up);
    h.key(Key::Home);
    h.type_text("0");
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        format!("0zero\n{CHANGED}")
    );
    delay(&mut h, 150);
    let pending = colored_rows(&h, r);
    delay(&mut h, 50);
    let settled = colored_rows(&h, r);
    (first, pending, settled)
}

#[test]
#[ignore = "explicit difference suite"]
fn diff_highlights_follow_last_edit() {
    let (first, pending, _) = timed_changes();
    assert!(
        first == [3, 5] && pending == [3, 5],
        "[RK-9803] After prepending zero and typing again the two existing tinted rows should move to 3 and 5 until the 200ms delay expires, saw {first:?} then {pending:?}"
    );
}

#[test]
fn diff_highlights_include_new_line_at_two_hundred_ms() {
    let (_, _, settled) = timed_changes();
    assert_eq!(settled, [1, 3, 5]);
}

#[test]
#[ignore = "explicit difference suite"]
fn diff_reload_collapsed_gaps() {
    let lines = |changed: &[usize], skip: usize| {
        (1..=100)
            .filter(|n| *n != skip)
            .map(|n| format!("line {n}{}\n", if changed.contains(&n) { " x" } else { "" }))
            .collect::<String>()
    };
    let (f, mut h) = dirty_diff(
        &lines(&[], 0),
        &lines(&[46, 84, 94], 0),
        r#"{"diffEditor.hideUnchangedRegions.enabled":true}"#,
    );
    h.resize(1340, 2410);
    h.frame();
    h.settle();
    let counts = |h: &Desktop| {
        let r = h.app.active_diff_tab().unwrap().last_rect;
        let rows = stripes(h, r, 101);
        let bg = h.app.active_theme().colors.editor_bg.to_rgb_u32();
        let collapsed = rows.iter().filter(|(l, r)| l == r && *l != bg).count();
        let changes = rows
            .iter()
            .enumerate()
            .filter_map(|(i, (l, r))| (l != r).then_some(i + 1))
            .collect::<Vec<_>>();
        (collapsed, changes)
    };
    let before = counts(&h);
    fs::write(f.0.join("repo/b.txt"), lines(&[46, 84, 92, 94], 40)).unwrap();
    h.app.reconcile_external_disk_path(Path::new("b.txt"));
    delay(&mut h, 200);
    let after = counts(&h);
    assert_eq!(before.1.len(), 3);
    assert_eq!(after.1.len(), 5);
    assert!(
        before.0 == 4 && after.0 == 3,
        "[RK-9804] The comparison should show four collapsed unchanged regions before reload and three after reload, saw {} and {}",
        before.0,
        after.0
    );
}

#[test]
fn diff_gutter_menu_and_stage_target_the_clicked_block() {
    let (f, mut h) = dirty_diff("a1\nmid1\nmid2\nb1\n", "A1\nmid1\nmid2\nB1\n", "{}");
    wait_for(&mut h, |a| {
        a.scm_view().snapshot().is_some_and(|s| s.working_tree.len() == 1 && s.staged.is_empty())
    });
    let diff = h.app.active_diff_tab().unwrap();
    assert_eq!(diff.active_hunk_index(), Some(0));
    let r = diff.last_rect;
    // Two 15px overview lanes precede the split. The 34px toolbar ends 1px before it.
    let x = r.x + ((r.w - 30.) / 2.).floor() - 18.;
    let y = r.y + DIFF_PAD_TOP + 3.5 * h.app.active_editor_settings().render.line_height;
    for (offset, hide) in [(-9., "Hide 'Revert Block'"), (9., "Hide 'Stage Block'")] {
        h.move_to((x, y + offset));
        h.settle();
        h.secondary_click_at((x, y + offset));
        h.settle();
        let menu = active_menu_rect().expect("block toolbar context menu");
        for item in ["Configure Keybinding", hide, "Revert Block", "Stage Block"] {
            assert!(has(&h, menu, item), "missing {item}");
        }
        h.key(Key::Escape);
        h.settle();
    }
    h.click_at((x, y + 9.));
    wait_for(&mut h, |a| a.scm_view().snapshot().is_some_and(|s| s.staged.len() == 1));
    assert_eq!(git(&f.0.join("repo"), &["show", ":b.txt"]), "a1\nmid1\nmid2\nB1");
}

#[test]
fn diff_reloads_index_after_staging_first_change() {
    let (f, mut h) = dirty_diff("a1\nmid1\nmid2\nb1\n", "A1\nmid1\nmid2\nB1\n", "{}");
    let r = h.app.active_diff_tab().unwrap().last_rect;
    assert_eq!(colored_rows(&h, r), [1, 4]);
    wait_for(&mut h, |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| s.working_tree.len() == 1 && s.staged.is_empty())
    });
    let header = label(&h, rect(&h), "Stage Hunk");
    click(&mut h, header);
    wait_for(&mut h, |a| {
        a.scm_view().snapshot().is_some_and(|s| s.staged.len() == 1)
    });
    let current = git(&f.0.join("repo"), &["show", ":b.txt"]);
    assert_eq!(current, "A1\nmid1\nmid2\nb1");
    delay(&mut h, 200);
    assert_eq!(colored_rows(&h, r), [4]);
    assert!(has(&h, rect(&h), "1/1"));
}

#[test]
#[ignore = "explicit difference suite"]
fn modified_side_selected_ranges_menu() {
    let (_f, mut h) = dirty_diff(
        ORIGINAL,
        CHANGED,
        r#"{"git.enabled":true,"diffEditor.useInlineViewWhenSpaceIsLimited":false}"#,
    );
    wait_for(&mut h, |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| s.working_tree.len() == 1)
    });
    let r = h.app.active_diff_tab().unwrap().last_rect;
    let mut found = vec![];
    for (x, c) in [
        (0.25, "workbench.action.compareEditor.focusSecondarySide"),
        (0.75, "workbench.action.compareEditor.focusPrimarySide"),
    ] {
        h.click_at((r.x + r.w * x, r.y + 30.));
        run(&mut h, CommandId(c));
        let id = h.app.editor_groups.active_group_id;
        group_menu(&mut h, id);
        assert!(has(&h, active_menu_rect().unwrap(), "Diff View"));
        let menus = labels(&h, active_menu_rect().unwrap());
        found.push(
            menus
                .iter()
                .chain(labels(&h, strip(&h)).iter())
                .any(|s| s.contains("Stage Selected Ranges")),
        );
        h.key(Key::Escape);
        h.settle();
    }
    assert!(
        found == [false, true],
        "[RK-9805] Stage Selected Ranges should be absent on the original side and present on the modified side, saw {found:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn history_open_changes_shows_file_list() {
    let f = tracked(ORIGINAL, CHANGED);
    let dir = f.0.join("repo");
    git(&dir, &["commit", "-am", "subject"]);
    let mut h = window(&f, "{}");
    h.app.refresh_git_scm();
    shortcut(&mut h, "ctrl-shift-g");
    wait_for(&mut h, |app| {
        app.scm_view()
            .history()
            .is_some_and(|history| history.head_hash.is_some())
    });
    let row = label(&h, sidebar(&h), "subject");
    let menu = right(&mut h, row);
    select(&mut h, menu, "Open Changes");
    wait_for(&mut h, |a| a.scm_view().selected_commit_details().is_some());
    assert!(has(&h, sidebar(&h), "b.txt") || has(&h, rect(&h), "b.txt"));
    assert!(
        labels(&h, strip(&h))
            .iter()
            .any(|s| s.ends_with(" - subject (1 file)"))
            && has(&h, rect(&h), "b.txt"),
        "[RK-9806] Open Changes on a one-file commit should show the history editor title and b.txt in its file list"
    );
}

fn marks(h: &Desktop) -> Vec<usize> {
    let r = h.app.active_tab_view().unwrap().last_rect;
    let colors = &h.app.active_theme().colors;
    let marks = [
        colors.activity_bar_active_border.to_rgb_u32(),
        colors.diff_inserted_char_bg.to_rgb_u32(),
        colors.editor_error_fg.to_rgb_u32(),
    ];
    let line = h.app.active_editor_settings().render.line_height;
    (1..=4)
        .filter(|n| {
            let y = r.y + (*n as f32 - 0.5) * line;
            (0..18).any(|i| marks.contains(&pixel(h, r.x + i as f32, y)))
        })
        .collect()
}

#[test]
#[ignore = "explicit difference suite"]
fn reopened_gutter_uses_new_disk_text() {
    let f = tracked("one\ntwo\nthree", "one\nTWO\nthree");
    let mut h = window(&f, "{}");
    open(&mut h, "b.txt");
    wait_for(&mut h, |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| s.working_tree.len() == 1)
    });
    h.frame();
    assert!(has(&h, strip(&h), "b.txt"));
    let before = marks(&h);
    shortcut(&mut h, "cmd-w");
    assert!(!has(&h, strip(&h), "b.txt"));
    fs::write(f.0.join("repo/b.txt"), "one\ntwo\nthree").unwrap();
    open(&mut h, "b.txt");
    h.frame();
    assert!(has(&h, strip(&h), "b.txt"));
    let after = marks(&h);
    assert!(
        before == [2] && after.is_empty(),
        "[RK-9807] A tracked change should mark line 2, then clear after closing and reopening the restored file, saw {before:?} then {after:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn gutter_waits_for_typing_to_stop() {
    let f = tracked("one\ntwo\nthree", "one\ntwo\nthree");
    let mut h = window(&f, "{}");
    open(&mut h, "b.txt");
    let c = caret(&h);
    shortcut(&mut h, "cmd-a");
    h.type_text("one\nTWO\nthree");
    h.settle();
    delay(&mut h, 200);
    let initial = marks(&h);
    h.click_at((c.x, c.y + 5.));
    h.settle();
    for text in ["ze", "ro\n"] {
        h.type_text(text);
        delay(&mut h, 150);
    }

    assert_eq!(initial, [2]);
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "zero\none\nTWO\nthree"
    );
    let pending = marks(&h);
    delay(&mut h, 50);
    let settled = marks(&h);
    assert!(
        pending == [3] && settled == [1, 3],
        "[RK-9808] The gutter should mark only line 3 until 200ms after the final edit, then mark lines 1 and 3, saw {pending:?} then {settled:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn marker_navigation_reserves_a_row_before_moving() {
    let f = files("a\nsecond", "b");
    let mut h = window(&f, "{}");
    open(&mut h, "b.txt");
    open(&mut h, "a.txt");
    publish(&mut h, &f);
    let c = caret(&h);
    let r = Rect::new(
        c.x,
        c.y + h.app.active_editor_settings().render.line_height,
        44.,
        20.,
    );
    let before = ink(&h, r);
    run(&mut h, CommandId("editor.action.marker.next"));
    h.frame();
    let changed = ink(&h, r) != before;

    assert!(
        changed,
        "[RK-9809] Next Problem should reserve an inline zone below line one for the marker before moving the tab, the second line remained unchanged"
    );
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    let left = label(&h, strip(&h), "b.txt");
    click(&mut h, left);
    run(&mut h, CommandId("closeMarkersNavigation"));
    let tab = label(&h, strip(&h), "a.txt");
    click(&mut h, tab);
    let c = caret(&h);
    let shifted = Rect::new(
        c.x,
        c.y + h.app.active_editor_settings().render.line_height,
        r.w,
        r.h,
    );
    assert!(ink(&h, shifted) == before);
}

#[test]
#[ignore = "explicit difference suite"]
fn merge_conflict_opens_named_result() {
    let f = files("a", "b");
    let root = f.0.join("repo");
    let result = root.join("result.txt");
    fs::remove_file(root.join("b.txt")).unwrap();
    fs::write(&result, "one\ntwo\nthree").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "base"]);
    git(&root, &["checkout", "-b", "theirs"]);
    fs::write(&result, "one\nTWO incoming\nthree").unwrap();
    git(&root, &["commit", "-am", "incoming"]);
    git(&root, &["checkout", "main"]);
    fs::write(&result, "one\nTWO current\nthree").unwrap();
    git(&root, &["commit", "-am", "current"]);
    git(&root, &["merge", "--no-commit", "theirs"]);
    assert_eq!(git(&root, &["ls-files", "-u"]).lines().count(), 3);
    assert_eq!(
        fs::read_to_string(&result).unwrap(),
        "one\n<<<<<<< HEAD\nTWO current\n=======\nTWO incoming\n>>>>>>> theirs\nthree"
    );
    let mut h = window(&f, r#"{"git.enabled":true,"git.mergeEditor":true}"#);
    wait_for(&mut h, |app| {
        app.scm_view().snapshot().is_some_and(|s| {
            s.working_tree
                .iter()
                .any(|entry| entry.status == rscode_workspace::GitFileStatus::Conflicted)
        })
    });
    open(&mut h, "result.txt");
    assert!(has(&h, strip(&h), "result.txt"));
    palette(&mut h, "Resolve in Merge Editor");

    assert!(
        has(&h, strip(&h), "Merging: result.txt"),
        "[RK-9810] Choosing Resolve in Merge Editor on the conflicted file did not open a Merging: result.txt tab"
    );
}
// Keep clipboard access within an offscreen cpui frame.
struct MergeJson(WorkbenchApp);
const DATA: &str = r#"{"base":"a\n","input1":"b\n","input2":"c\n","result":"a\n","initialResult":"initial\n","languageId":"typescript"}"#;
impl cpui::App for MergeJson {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        ui.copy_text(DATA);
        self.0.ui(ui);
    }
    fn paint(&mut self, tag: u32, frame: &mut cpui::Frame<'_>, r: Rect) {
        self.0.paint(tag, frame, r);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn merge_json_prompts_with_clipboard() {
    let f = files("a", "b");
    let mut app = app(&f, "{}");
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = cpui_test::Harness::with(
        cpui_test::Setup::new()
            .size(1560, 960)
            .fonts(fonts)
            .motion(false),
        MergeJson(app),
    );
    h.settle();
    h.shortcut(cpui::Shortcut::parse("cmd-shift-p").unwrap());
    h.type_text("Open Merge Editor State from JSON");
    h.settle();

    let row = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("Open Merge Editor State from JSON"))
        .unwrap();
    let p = row.center();
    let copy = h.click_at(p);
    assert_eq!(copy.clipboard.as_deref(), Some(DATA));
    h.settle();
    let labels = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(str::to_owned))
        .collect::<Vec<_>>();
    assert!(
        labels.iter().any(|s| s == "Enter JSON") && h.app.0.quick_input_query == DATA,
        "[RK-9811] Open Merge Editor State from JSON did not display Enter JSON prefilled with the clipboard payload"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn condition_editor_reserves_a_row_before_moving() {
    let f = files("a\nsecond", "b");
    let mut h = window(&f, "{}");
    open(&mut h, "b.txt");
    open(&mut h, "a.txt");
    let c = caret(&h);
    let r = Rect::new(
        c.x,
        c.y + h.app.active_editor_settings().render.line_height,
        44.,
        20.,
    );
    let before = ink(&h, r);
    palette(&mut h, "Add Conditional Breakpoint");
    h.leave();
    h.frame();
    h.settle();
    assert!(
        ink(&h, r) != before,
        "[RK-9812] Add Conditional Breakpoint should open an inline editor at line one before moving the tab, line two was not displaced"
    );
}
