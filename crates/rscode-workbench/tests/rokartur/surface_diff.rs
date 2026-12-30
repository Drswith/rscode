//! The writable fixture uses a private Git index and the real working tree editor.
//! Snapshot-only cases exercise the existing dual-pane viewport without a Git subprocess.
use super::support::{Desktop, Fixture, desktop, fixture, sample, wait_for};
use super::{configure, select, selection, shortcut, text};
use rscode_core::DiffRowKind;
use rscode_workbench::{DIFF_LINE_HEIGHT, DiffTabState, InlineRowKind, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{path::Path, process::Command, time::Duration};

const ORIGINAL: &str = "one\ntwo\nthree\nfour";
const MODIFIED: &str = "one\nTWO\nthree\ninserted\nfour";
const EXPECTED: [[u32; 4]; 2] = [[2, 3, 2, 3], [4, 4, 4, 5]];
fn writable() -> (Fixture, Desktop) {
    working_tree(ORIGINAL, MODIFIED)
}
fn working_tree(before: &str, after: &str) -> (Fixture, Desktop) {
    configured_diff("b.txt", before, after, None)
}
fn configured_diff(
    file: &str,
    before: &str,
    after: &str,
    settings: Option<&str>,
) -> (Fixture, Desktop) {
    let ws = fixture();
    let path = ws.0.join(file);
    std::fs::write(&path, before).unwrap();
    for args in [
        &["init", "--template=", "--quiet"][..],
        &["add", "--", file],
    ] {
        let mut git = Command::new("git");
        git.env_clear();
        for key in [
            "PATH",
            "SystemRoot",
            "LD_LIBRARY_PATH",
            "DYLD_FALLBACK_LIBRARY_PATH",
        ] {
            if let Some(val) = std::env::var_os(key) {
                git.env(key, val);
            }
        }
        let result = git
            .env("HOME", &ws.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", ws.0.join("no-config"))
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .current_dir(&ws.0)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    std::fs::write(&path, after).unwrap();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |app| app.workspace_index.is_some());
    if let Some(settings) = settings {
        configure(&mut h, settings);
    }
    h.app.open_diff_tab(Path::new(file), false, false).unwrap();
    h.settle();
    assert_eq!(state(&h).left_rope.to_string(), before);
    assert_eq!(text(&h), after);
    (ws, h)
}
fn state(h: &Desktop) -> &DiffTabState {
    h.app.active_diff_tab().unwrap()
}
fn snapshot(left: &str, right: &str) -> Desktop {
    let mut h = sample();
    h.app.open_synthetic_diff_tab_for_test("DIFF", left, right);
    h.settle();
    assert!(state(&h).last_rect.w > 0.);
    h
}
fn inline(h: &mut Desktop) {
    h.app.execute_command(CommandId::DIFF_TOGGLE_INLINE);
    h.settle();
    assert!(state(h).inline_mode);
}
// Translate zero-based counts into one-based half-open ranges, preserving empty sides.
fn ranges(h: &Desktop) -> Vec<[u32; 4]> {
    state(h)
        .aligned
        .hunks
        .iter()
        .map(|v| {
            let a = 1 + v.old_start;
            let b = 1 + v.new_start;
            [a, a + v.old_count, b, b + v.new_count]
        })
        .collect()
}
fn at(h: &Desktop, x: f32, y: f32) -> (f32, f32) {
    let r = state(h).last_rect;
    (r.x + r.w * x, r.y + r.h * y)
}
#[test]
fn two_file_diff_shows_the_expected_changes() {
    let h = snapshot(ORIGINAL, MODIFIED);
    assert_eq!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .title,
        "DIFF"
    );
    assert!(h.app.menu_when_env().side_by_side_active);
    assert_eq!(ranges(&h), EXPECTED);
}
#[test]
#[ignore = "explicit difference suite"]
fn typing_on_the_modified_side_recomputes_changes() {
    let (_ws, mut h) = writable();
    h.click_at(at(&h, 0.75, 0.4));
    h.settle();
    select(&mut h, 4, 4);
    h.type_text("x");
    h.advance(Duration::from_millis(200));
    h.settle();
    let actual = text(&h);
    assert!(
        actual.lines().nth(1) == Some("xTWO"),
        "[RK-513] expected xTWO in modified document, got {actual:?}"
    );
    assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    assert_eq!(ranges(&h), EXPECTED);
}
#[test]
fn visible_inline_change_stays_in_place() {
    let original = "1\n\n3\n4\n\n6\n\t7\n    8\n9\n";
    let mut h = snapshot(original, &format!("{original}changed line\n"));
    inline(&mut h);
    assert!(!state(&h).aligned.hunks.is_empty());
    assert_eq!(state(&h).scroll_y, 0.);
}
#[test]
fn inline_find_widget_reserves_space_above_the_document() {
    let (_ws, mut h) = working_tree("one\ntwo\nthree\n", "one\nthree\n");
    inline(&mut h);
    let before = state(&h).last_rect;
    shortcut(&mut h, "cmd-f");
    let after = state(&h).last_rect;
    assert!(before.w > 0.0 && before.h > 0.0, "inline canvas must be mounted before Find");
    let actual = (h.app.find_widget.open, after.y > before.y);
    assert!(
        actual == (true, true),
        "[RK-515] expected inline find widget and top space, got {actual:?}"
    );
    assert_eq!((after.y - before.y, before.h - after.h), (34.0, 34.0));
    h.key(cpui::Key::Escape);
    h.settle();
    assert_eq!(state(&h).last_rect, before);
}
#[test]
#[ignore = "explicit difference suite"]
fn hide_unchanged_settings_collapse_the_regions_around_the_change() {
    let mut lines: Vec<_> = (1..=100).map(|n| format!("line {n}")).collect();
    let before = lines.join("\n");
    lines[49] = "changed".into();
    let (_ws, h) = configured_diff(
        "b.txt",
        &before,
        &lines.join("\n"),
        Some(r#"{"diffEditor.hideUnchangedRegions.enabled":true}"#),
    );
    let actual: Vec<_> = state(&h)
        .aligned
        .rows
        .iter()
        .filter_map(|row| match row.kind {
            DiffRowKind::Collapsed { hidden_count } => Some(hidden_count),
            _ => None,
        })
        .collect();
    assert!(
        actual == [46, 47],
        "[RK-517] expected two collapsed regions of 46 and 47 lines, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn find_uses_original_side_word_after_click() {
    let (_ws, mut h) = writable();
    let r = state(&h).last_rect;
    h.click_at((r.x + r.w / 2. - 54., r.y + DIFF_LINE_HEIGHT * 1.5));
    h.settle();
    h.app
        .execute_command(CommandId("editor.action.addSelectionToNextFindMatch"));
    h.settle();
    shortcut(&mut h, "cmd-f");
    let actual = (h.app.find_widget.open, h.app.find_widget.query.as_str());
    assert!(
        actual == (true, "two"),
        "[RK-518] expected original side word two, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn original_side_typing_preserves_both_documents() {
    let (_ws, mut h) = writable();
    let r = state(&h).last_rect;
    h.click_at((r.x + r.w / 2. - 54., r.y + DIFF_LINE_HEIGHT * 1.5));
    h.settle();
    let focused = state(&h).focused;
    h.type_text("x");
    h.settle();
    let actual = text(&h);
    assert_eq!(state(&h).left_rope.to_string(), ORIGINAL);
    assert!(
        focused && actual == MODIFIED,
        "[RK-519] expected read-only original focus, got focused={focused} and modified={actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn diff_switch_side_translates_the_cursor() {
    let (_ws, mut h) = writable();
    let offset = MODIFIED.find("four").unwrap() + 2;
    select(&mut h, offset, offset);
    h.app.execute_command(CommandId("diffEditor.switchSide"));
    h.settle();
    let actual = (text(&h) == ORIGINAL, selection(&h));
    let original_offset = ORIGINAL.find("four").unwrap() + 2;
    assert!(
        actual == (true, (original_offset, original_offset)),
        "[RK-520] expected original and translated caret, got {actual:?}"
    );
    h.app.execute_command(CommandId("diffEditor.switchSide"));
    h.settle();
    assert_eq!(text(&h), MODIFIED);
    assert_eq!(selection(&h), (offset, offset));
}
fn scrollable() -> Desktop {
    let lines = |word: &str| {
        (0..200)
            .map(|i| {
                if i == 1 {
                    word.to_string()
                } else {
                    format!("line {i}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    snapshot(&lines("two"), &format!("inserted\n{}", lines("TWO")))
}
#[test]
fn original_side_has_a_fill_and_removed_word() {
    let h = scrollable();
    let rows = &state(&h).aligned.rows;
    assert_eq!(rows.iter().filter(|r| r.left_line.is_none()).count(), 1);
    assert!(rows[1].left_char_highlights.is_empty());
    assert!(!rows[2].left_char_highlights.is_empty());
}
#[test]
fn original_wheel_scrolls_the_shared_diff_viewport() {
    let mut h = scrollable();
    let before = state(&h).scroll_y;
    h.scroll_at(at(&h, 0.25, 0.5), 0., 200.);
    h.settle();
    assert!(state(&h).scroll_y > before);
}
fn press_fill(fraction: f32) -> (bool, usize) {
    let (_ws, mut h) = writable();
    let r = state(&h).last_rect;
    assert_eq!(state(&h).aligned.rows[3].left_line, None);
    h.click_at((r.x + 200., r.y + DIFF_LINE_HEIGHT * (3. + fraction)));
    h.settle();
    (text(&h) == ORIGINAL, selection(&h).1)
}
#[test]
#[ignore = "explicit difference suite"]
fn upper_half_of_a_diff_fill_uses_the_previous_line() {
    let actual = press_fill(0.25);
    assert!(
        actual == (true, 13),
        "[RK-523] expected original cursor after three, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn lower_half_of_a_diff_fill_uses_the_following_line() {
    let actual = press_fill(0.75);
    assert!(
        actual == (true, 14),
        "[RK-524] expected original cursor before four, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn compare_commands_navigate_the_modified_cursor() {
    let (_ws, mut h) = writable();
    select(&mut h, 0, 0);
    let actual = [
        CommandId::DIFF_NEXT_CHANGE,
        CommandId::DIFF_NEXT_CHANGE,
        CommandId::DIFF_PREV_CHANGE,
    ]
    .map(|command| {
        h.app.execute_command(command);
        h.settle();
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .char_to_line(selection(&h).1)
    });
    assert!(
        actual == [1, 3, 1],
        "[RK-525] expected modified cursor lines 1,3,1, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn clicking_the_diff_overview_track_scrolls_the_editor() {
    let before: String = (1..=300).map(|n| format!("line {n}\n")).collect();
    let mut h = snapshot(&before, &before.replace("line 2\n", "line 2 changed\n"));
    assert_eq!(state(&h).scroll_y, 0.);
    h.click_at(at(&h, 0.99, 0.75));
    h.settle();
    assert!(
        state(&h).scroll_y > 0.,
        "[RK-526] diff overview press did not move the viewport"
    );
}
#[test]
fn vertical_diff_scroll_retains_the_modified_horizontal_offset() {
    let mut lines: Vec<_> = (1..=60).map(|i| format!("short line {i}")).collect();
    let before = lines.join("\n");
    lines[0] = "x".repeat(300);
    let mut h = snapshot(&before, &lines.join("\n"));
    h.scroll_at(at(&h, 0.75, 0.5), 200., 0.);
    h.settle();
    assert_eq!(state(&h).scroll_x, 200.);
    h.scroll_at(at(&h, 0.25, 0.5), 0., 100.);
    h.settle();
    assert_eq!((state(&h).scroll_y, state(&h).scroll_x), (100., 200.));
    h.scroll_at(at(&h, 0.75, 0.5), -150., 0.);
    h.settle();
    assert_eq!(state(&h).scroll_x, 50.);
}
#[test]
fn inline_deleted_row_survives_horizontal_scroll() {
    let mut h = snapshot(
        &format!("one\n{}\nthree\n", "d".repeat(300)),
        &format!("one\nthree\n{}\n", "x".repeat(300)),
    );
    inline(&mut h);
    assert!(
        state(&h)
            .inline_rows
            .iter()
            .any(|r| r.kind == InlineRowKind::Removed && r.left_line == Some(1))
    );
    h.scroll_at(at(&h, 0.6, 0.5), 200., 0.);
    h.settle();
    assert_eq!(state(&h).scroll_x, 200.);
    assert!(
        state(&h)
            .inline_rows
            .iter()
            .any(|r| r.kind == InlineRowKind::Removed && r.left_line == Some(1))
    );
}

#[test]
fn a_second_stage_keeps_the_previously_staged_change() {
    const FIRST: &str = "A1\nmid1\nmid2\nb1\n";
    const BOTH: &str = "A1\nmid1\nmid2\nB1\n";
    let (ws, mut h) = working_tree("a1\nmid1\nmid2\nb1\n", BOTH);
    h.app.refresh_git_scm();
    h.settle();
    assert_eq!(state(&h).aligned.hunks.len(), 2);
    let id = state(&h).id;
    for (remaining, expected) in [(1, FIRST), (0, BOTH)] {
        h.app
            .apply_diff_header_action(id, rscode_workbench::DiffHeaderAction::StageHunk(0));
        wait_for(&mut h, |app| {
            app.active_diff_tab().unwrap().aligned.hunks.len() == remaining
        });
        assert_eq!(state(&h).left_rope.to_string(), expected);
        assert_eq!(
            rscode_workspace::git::read_index_blob(&ws.0, Path::new("b.txt")).unwrap(),
            expected.as_bytes()
        );
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn diff_starts_inline_when_requested() {
    let (_ws, h) = configured_diff(
        "b.txt",
        ORIGINAL,
        MODIFIED,
        Some(r#"{"diffEditor.renderSideBySide":false}"#),
    );
    assert!(
        state(&h).inline_mode,
        "[RK-544] newly opened comparison is side by side"
    );
}
