//! Tests for dual-pane aligned diff, inline char highlights, hunk patches, and external disk changes.

use std::time::{Duration, Instant, SystemTime};
use std::path::Path;

use ropey::Rope;
use rscode_core::{
    BufferId, DiffRowKind, EditCommand, ExternalChangeAction, Selection, SelectionSet,
    TextBuffer, build_hunk_patch, compute_aligned_diff,
};

fn line_text(rope: &Rope, line_idx: u32) -> String {
    let slice = rope.line(line_idx as usize);
    slice
        .to_string()
        .trim_end_matches(&['\r', '\n'][..])
        .to_owned()
}

fn assert_valid_highlights(line: &str, ranges: &[std::ops::Range<usize>]) {
    let mut prev_end = 0;
    for r in ranges {
        assert!(r.start < r.end, "empty highlight range {r:?} in {line:?}");
        assert!(r.end <= line.len(), "highlight range {r:?} out of bounds for {line:?}");
        assert!(
            line.is_char_boundary(r.start) && line.is_char_boundary(r.end),
            "highlight range {r:?} splits UTF-8 char in {line:?}"
        );
        assert!(r.start >= prev_end, "overlapping/unsorted highlight ranges in {line:?}");
        prev_end = r.end;
    }
}

#[test]
fn aligned_diff_empty_and_identical_cases() {
    let empty = Rope::from_str("");
    let diff = compute_aligned_diff(&empty, &empty, None);
    assert!(diff.rows.is_empty());
    assert!(diff.hunks.is_empty());

    let added = Rope::from_str("alpha\nbeta\n");
    let diff_ins = compute_aligned_diff(&empty, &added, None);
    assert_eq!(diff_ins.hunks.len(), 1);
    assert_eq!(diff_ins.hunks[0].old_start, 0);
    assert_eq!(diff_ins.hunks[0].old_count, 0);
    assert_eq!(diff_ins.hunks[0].new_start, 0);
    assert_eq!(diff_ins.hunks[0].new_count, 2);
    assert_eq!(diff_ins.rows.len(), 2);
    assert_eq!(diff_ins.rows[0].left_line, None);
    assert_eq!(diff_ins.rows[0].right_line, Some(0));
    assert_eq!(diff_ins.rows[0].kind, DiffRowKind::Inserted);
    assert_eq!(diff_ins.rows[1].left_line, None);
    assert_eq!(diff_ins.rows[1].right_line, Some(1));
    assert_eq!(diff_ins.rows[1].kind, DiffRowKind::Inserted);

    let diff_del = compute_aligned_diff(&added, &empty, None);
    assert_eq!(diff_del.hunks.len(), 1);
    assert_eq!(diff_del.hunks[0].old_count, 2);
    assert_eq!(diff_del.hunks[0].new_count, 0);
    assert_eq!(diff_del.rows.len(), 2);
    assert_eq!(diff_del.rows[0].left_line, Some(0));
    assert_eq!(diff_del.rows[0].right_line, None);
    assert_eq!(diff_del.rows[0].kind, DiffRowKind::Removed);

    let diff_same = compute_aligned_diff(&added, &added, None);
    assert!(diff_same.hunks.is_empty());
    assert_eq!(diff_same.rows.len(), 2);
    assert!(diff_same.rows.iter().all(|r| r.kind == DiffRowKind::Unchanged));
}

#[test]
fn aligned_diff_pairs_modified_and_emits_filler_rows() {
    let left = Rope::from_str("header\nold_1\nold_2\nold_3\nmid\na\nb\nfooter\n");
    let right = Rope::from_str("header\nnew_1\nmid\na_mod\nb_mod\nextra_1\nextra_2\nfooter\n");
    let diff = compute_aligned_diff(&left, &right, None);

    assert_eq!(diff.hunks.len(), 2);

    // Hunk 0: 3 removed, 1 inserted -> 1 Modified + 2 Removed filler rows.
    let h0 = diff.hunks[0];
    assert_eq!(h0.old_start, 1);
    assert_eq!(h0.old_count, 3);
    assert_eq!(h0.new_start, 1);
    assert_eq!(h0.new_count, 1);
    assert_eq!(diff.rows[h0.first_row].kind, DiffRowKind::Modified);
    assert_eq!(diff.rows[h0.first_row].left_line, Some(1));
    assert_eq!(diff.rows[h0.first_row].right_line, Some(1));
    assert_eq!(diff.rows[h0.first_row].hunk_index, Some(0));
    assert_eq!(diff.rows[h0.first_row + 1].kind, DiffRowKind::Removed);
    assert_eq!(diff.rows[h0.first_row + 1].left_line, Some(2));
    assert_eq!(diff.rows[h0.first_row + 1].right_line, None);
    assert_eq!(diff.rows[h0.first_row + 2].kind, DiffRowKind::Removed);
    assert_eq!(diff.rows[h0.first_row + 2].left_line, Some(3));
    assert_eq!(diff.rows[h0.first_row + 2].right_line, None);

    // Hunk 1: 2 removed, 4 inserted -> 2 Modified + 2 Inserted filler rows.
    let h1 = diff.hunks[1];
    assert_eq!(h1.old_count, 2);
    assert_eq!(h1.new_count, 4);
    assert_eq!(diff.rows[h1.first_row].kind, DiffRowKind::Modified);
    assert_eq!(diff.rows[h1.first_row + 1].kind, DiffRowKind::Modified);
    assert_eq!(diff.rows[h1.first_row + 2].kind, DiffRowKind::Inserted);
    assert_eq!(diff.rows[h1.first_row + 2].left_line, None);
    assert_eq!(diff.rows[h1.first_row + 3].kind, DiffRowKind::Inserted);
    assert_eq!(diff.rows[h1.first_row + 3].left_line, None);
}

#[test]
fn inline_char_highlights_are_utf8_safe_for_ascii_cjk_and_emoji() {
    let left = Rope::from_str("let foo = 1;\n你好世界\n你好\nstatus: 🚀 ready\n");
    let right = Rope::from_str("let bar = 2;\n你坏世间\n你坏\nstatus: 🎉 done!\n");
    let diff = compute_aligned_diff(&left, &right, None);

    assert_eq!(diff.rows.len(), 4);
    for row in &diff.rows {
        assert_eq!(row.kind, DiffRowKind::Modified);
        let l = line_text(&left, row.left_line.unwrap());
        let r = line_text(&right, row.right_line.unwrap());
        assert_valid_highlights(&l, &row.left_char_highlights);
        assert_valid_highlights(&r, &row.right_char_highlights);
    }

    // ASCII multi-span highlight: "foo"/"bar" and "1"/"2"
    let l0 = line_text(&left, 0);
    let r0 = line_text(&right, 0);
    let l0_hl: Vec<&str> = diff.rows[0]
        .left_char_highlights
        .iter()
        .map(|rng| &l0[rng.clone()])
        .collect();
    let r0_hl: Vec<&str> = diff.rows[0]
        .right_char_highlights
        .iter()
        .map(|rng| &r0[rng.clone()])
        .collect();
    assert_eq!(l0_hl, vec!["foo", "1"]);
    assert_eq!(r0_hl, vec!["bar", "2"]);

    // Shared leading UTF-8 byte (0xE5 in "好" vs "坏") must not split a character.
    let l2 = line_text(&left, 2);
    let r2 = line_text(&right, 2);
    let l2_hl: Vec<&str> = diff.rows[2]
        .left_char_highlights
        .iter()
        .map(|rng| &l2[rng.clone()])
        .collect();
    let r2_hl: Vec<&str> = diff.rows[2]
        .right_char_highlights
        .iter()
        .map(|rng| &r2[rng.clone()])
        .collect();
    assert_eq!(l2_hl, vec!["好"]);
    assert_eq!(r2_hl, vec!["坏"]);

    // Emoji highlights
    let l3 = line_text(&left, 3);
    let r3 = line_text(&right, 3);
    let l3_hl: String = diff.rows[3]
        .left_char_highlights
        .iter()
        .map(|rng| &l3[rng.clone()])
        .collect();
    let r3_hl: String = diff.rows[3]
        .right_char_highlights
        .iter()
        .map(|rng| &r3[rng.clone()])
        .collect();
    assert!(l3_hl.contains('🚀'));
    assert!(r3_hl.contains('🎉'));
}

#[test]
fn collapse_unchanged_runs_preserves_context_and_hunk_first_row() {
    let mut left_lines: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
    let mut right_lines = left_lines.clone();
    right_lines[20] = "LINE 20 CHANGED".to_owned();
    right_lines[40] = "LINE 40 CHANGED".to_owned();

    let left = Rope::from_str(&format!("{}\n", left_lines.join("\n")));
    let right = Rope::from_str(&format!("{}\n", right_lines.join("\n")));
    let diff = compute_aligned_diff(&left, &right, Some(10));

    assert_eq!(diff.hunks.len(), 2);
    for hunk in &diff.hunks {
        let row = &diff.rows[hunk.first_row];
        assert_eq!(row.kind, DiffRowKind::Modified);
        assert_eq!(row.hunk_index, Some(hunk.index));
    }

    // Verify exact unchanged-line accounting: visible unchanged + hidden == 58.
    let visible_unchanged = diff
        .rows
        .iter()
        .filter(|r| r.kind == DiffRowKind::Unchanged)
        .count() as u32;
    let hidden: u32 = diff
        .rows
        .iter()
        .filter_map(|r| match r.kind {
            DiffRowKind::Collapsed { hidden_count } => Some(hidden_count),
            _ => None,
        })
        .sum();
    assert_eq!(visible_unchanged + hidden, 58);
    assert!(hidden > 30);

    // Entirely unchanged file collapses cleanly when above threshold.
    left_lines[0] = "line 0".to_owned();
    let same = Rope::from_str(&format!("{}\n", left_lines.join("\n")));
    let same_diff = compute_aligned_diff(&same, &same, Some(10));
    assert!(same_diff.hunks.is_empty());
    assert_eq!(same_diff.rows.len(), 1);
    assert_eq!(
        same_diff.rows[0].kind,
        DiffRowKind::Collapsed { hidden_count: 60 }
    );
}

#[test]
fn aligned_diff_10k_lines_fast_prefix_suffix_skip() {
    let mut lines: Vec<String> = (0..10_000)
        .map(|i| format!("pub fn generated_item_{i:05}() -> usize {{ {i} }}"))
        .collect();
    let left = Rope::from_str(&format!("{}\n", lines.join("\n")));
    lines[5_000] = "pub fn generated_item_05000() -> usize { 999999 }".to_owned();
    let right = Rope::from_str(&format!("{}\n", lines.join("\n")));

    let t0 = Instant::now();
    let diff = compute_aligned_diff(&left, &right, Some(10));
    let elapsed = t0.elapsed();

    assert_eq!(diff.hunks.len(), 1);
    assert_eq!(diff.hunks[0].old_start, 5_000);
    assert_eq!(diff.hunks[0].new_start, 5_000);
    assert_eq!(diff.rows.len(), 9); // collapsed + 3 ctx + modified + 3 ctx + collapsed
    eprintln!(
        "BENCHMARK 10k-line aligned diff (collapsed): {:.3} ms",
        elapsed.as_secs_f64() * 1000.0
    );
    let strict_bench = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
    let limit = if strict_bench {
        Duration::from_millis(20)
    } else {
        Duration::from_secs(5)
    };
    assert!(
        elapsed < limit,
        "10k-line diff took {elapsed:?} (limit {limit:?})"
    );
}

#[test]
fn build_hunk_patch_formats_valid_unified_headers_and_no_eof_newline() {
    let left = Rope::from_str("a\nb\nc\nd\ne\nf\n");
    let right = Rope::from_str("a\nb_mod\nc\nd\ne\nf_extra\ng_extra\n");

    let p0 = build_hunk_patch(Path::new("src/my file.rs"), &left, &right, 0).unwrap();
    assert_eq!(
        p0,
        "--- a/src/my file.rs\n+++ b/src/my file.rs\n@@ -2,1 +2,1 @@\n-b\n+b_mod\n"
    );

    let p1 = build_hunk_patch(Path::new("src/my file.rs"), &left, &right, 1).unwrap();
    assert_eq!(
        p1,
        "--- a/src/my file.rs\n+++ b/src/my file.rs\n@@ -6,1 +6,2 @@\n-f\n+f_extra\n+g_extra\n"
    );

    assert!(build_hunk_patch(Path::new("src/my file.rs"), &left, &right, 2).is_none());

    // Empty -> inserted
    let empty = Rope::from_str("");
    let two = Rope::from_str("one\ntwo\n");
    assert_eq!(
        build_hunk_patch(Path::new("new.txt"), &empty, &two, 0).unwrap(),
        "--- a/new.txt\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n"
    );

    // No newline at EOF
    let no_nl_l = Rope::from_str("hello");
    let no_nl_r = Rope::from_str("world");
    assert_eq!(
        build_hunk_patch(Path::new("eof.txt"), &no_nl_l, &no_nl_r, 0).unwrap(),
        "--- a/eof.txt\n+++ b/eof.txt\n@@ -1,1 +1,1 @@\n-hello\n\\ No newline at end of file\n+world\n\\ No newline at end of file\n"
    );

    // Trailing-newline-only difference
    let with_nl = Rope::from_str("only\n");
    let without_nl = Rope::from_str("only");
    assert_eq!(
        build_hunk_patch(Path::new("nl.txt"), &with_nl, &without_nl, 0).unwrap(),
        "--- a/nl.txt\n+++ b/nl.txt\n@@ -1,1 +1,1 @@\n-only\n+only\n\\ No newline at end of file\n"
    );
}

#[test]
fn external_disk_change_silent_reload_and_dirty_conflict() {
    let mut buf = TextBuffer::from_str(BufferId(10), "line one\nline two is long\nline three\n");
    // Place cursor on line 1, visual col 12.
    let start_char = buf.char_index_at_visual_col(1, 12, 4);
    buf.set_selections(SelectionSet::single(Selection::caret(start_char)));
    let v0 = buf.version();

    // Identical bytes -> None.
    let same_bytes = buf.encode_bytes();
    assert_eq!(buf.reconcile_external_disk_change(same_bytes, None), None);
    assert_eq!(buf.version(), v0);

    // Clean buffer + changed disk -> SilentReloaded with cursor clamped to shorter line.
    let updated = b"line one\nshort\n".to_vec();
    let action = buf.reconcile_external_disk_change(updated.clone(), None);
    assert_eq!(action, Some(ExternalChangeAction::SilentReloaded));
    assert!(!buf.is_dirty());
    assert!(buf.version() > v0);
    assert_eq!(buf.text(), "line one\nshort\n");
    assert_eq!(buf.primary_cursor_line_col_1based(4), (2, 6)); // clamped to end of "short"
    assert!(buf.undo().is_none()); // stale undo cleared

    // Dirty buffer + diverged disk -> ConflictDetected, buffer untouched.
    buf.apply_edit(EditCommand::InsertText("!".into()));
    assert!(buf.is_dirty());
    let dirty_text = buf.text();
    let dirty_ver = buf.version();
    let disk_mtime = Some(SystemTime::now());
    let remote = b"external conflict text\n".to_vec();

    // Disk matching current dirty bytes -> None.
    assert_eq!(
        buf.reconcile_external_disk_change(buf.encode_bytes(), disk_mtime),
        None
    );

    let conflict = buf.reconcile_external_disk_change(remote.clone(), disk_mtime);
    assert_eq!(
        conflict,
        Some(ExternalChangeAction::ConflictDetected {
            disk_bytes: remote.clone(),
            disk_mtime,
        })
    );
    assert_eq!(buf.text(), dirty_text);
    assert_eq!(buf.version(), dirty_ver);
    assert!(buf.is_dirty());

    // Explicit accept resolves conflict and clears dirty/undo.
    buf.accept_external_disk_bytes(&remote);
    assert_eq!(buf.text(), "external conflict text\n");
    assert!(!buf.is_dirty());
    assert!(buf.version() > dirty_ver);
    assert!(buf.undo().is_none());
    // Cursor line was 1, new doc has 2 lines (0: text, 1: empty) -> valid clamped caret.
    assert_eq!(buf.primary_cursor_line_col_1based(4), (2, 1));
}
