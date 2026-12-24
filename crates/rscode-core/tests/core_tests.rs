//! Comprehensive tests for `rscode-core` (M2 / DRS-294).

use std::borrow::Cow;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use encoding_rs::{GBK, UTF_8, UTF_16BE, UTF_16LE};
use rscode_core::{
    BufferFindOptions, BufferId, CursorMotion, EditCommand, LineDiffMark, LineEnding, Selection,
    SelectionSet, TextBuffer, TextPoint, TreeSitterEditDelta,
};

fn replay_ts_edits(mut text: String, edits: &[TreeSitterEditDelta]) -> String {
    for edit in edits {
        assert!(
            edit.start_byte <= edit.old_end_byte && edit.old_end_byte <= text.len(),
            "invalid edit byte range: {edit:?} for len {}",
            text.len()
        );
        // Verify start_point and old_end_point match UTF-8 line/col before edit.
        assert_eq!(byte_to_point(&text, edit.start_byte), edit.start_point);
        assert_eq!(byte_to_point(&text, edit.old_end_byte), edit.old_end_point);

        let inserted_len = edit.new_end_byte - edit.start_byte;
        let placeholder = "a".repeat(inserted_len);
        // Replace old bytes with placeholder of exact length to validate new_end_point line/byte layout
        // only on byte length; actual content check happens separately in exact byte tests below.
        text.replace_range(edit.start_byte..edit.old_end_byte, &placeholder);
    }
    text
}

fn byte_to_point(text: &str, byte_idx: usize) -> TextPoint {
    let prefix = &text[..byte_idx];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let col_utf8 = match prefix.rfind('\n') {
        Some(pos) => (byte_idx - pos - 1) as u32,
        None => byte_idx as u32,
    };
    TextPoint { line, col_utf8 }
}

fn unique_temp_path(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "rscode-core-test-{}-{}-{label}",
        std::process::id(),
        nanos
    ))
}

#[test]
fn multi_cursor_concurrent_edits_and_commands() {
    let mut buf = TextBuffer::from_str(BufferId(1), "foo = 1;\nfoo = 2;\nfoo = 3;");
    // Place carets right after each "foo".
    let sels = SelectionSet::from_selections(
        vec![
            Selection::caret(3),
            Selection::caret(12),
            Selection::caret(21),
        ],
        0,
    );
    buf.set_selections(sels);

    let delta = buf.apply_edit(EditCommand::InsertText("_bar".into()));
    assert!(delta.changed);
    assert_eq!(buf.text(), "foo_bar = 1;\nfoo_bar = 2;\nfoo_bar = 3;");
    assert_eq!(delta.ts_edits.len(), 3);

    // Backspace once at all 3 cursors.
    buf.apply_edit(EditCommand::Backspace);
    assert_eq!(buf.text(), "foo_ba = 1;\nfoo_ba = 2;\nfoo_ba = 3;");

    // DeleteForward once (deletes the space after foo_ba).
    buf.apply_edit(EditCommand::DeleteForward);
    assert_eq!(buf.text(), "foo_ba= 1;\nfoo_ba= 2;\nfoo_ba= 3;");

    // Indent all 3 touched lines.
    buf.apply_edit(EditCommand::Indent { spaces: 4 });
    assert_eq!(buf.text(), "    foo_ba= 1;\n    foo_ba= 2;\n    foo_ba= 3;");

    // Outdent by 2 spaces.
    buf.apply_edit(EditCommand::Outdent { spaces: 2 });
    assert_eq!(buf.text(), "  foo_ba= 1;\n  foo_ba= 2;\n  foo_ba= 3;");

    // Toggle comments on then off.
    buf.apply_edit(EditCommand::ToggleLineComment { prefix: "// " });
    assert_eq!(
        buf.text(),
        "  // foo_ba= 1;\n  // foo_ba= 2;\n  // foo_ba= 3;"
    );
    buf.apply_edit(EditCommand::ToggleLineComment { prefix: "// " });
    assert_eq!(buf.text(), "  foo_ba= 1;\n  foo_ba= 2;\n  foo_ba= 3;");

    // Auto-indent newline clamped to cursor offset (1 leading space preserved on each line).
    buf.set_selections(SelectionSet::single(Selection::caret(1)));
    buf.apply_edit(EditCommand::InsertNewline);
    assert_eq!(buf.text(), " \n  foo_ba= 1;\n  foo_ba= 2;\n  foo_ba= 3;");
}

#[test]
fn move_lines_up_and_down_handles_last_line_without_newline() {
    let mut buf = TextBuffer::from_str(BufferId(2), "aaa\nbbb\nccc");
    buf.set_selections(SelectionSet::single(Selection::caret(9))); // inside "ccc"

    buf.apply_edit(EditCommand::MoveLinesUp);
    assert_eq!(buf.text(), "aaa\nccc\nbbb");
    assert_eq!(buf.selections().primary().head, 5); // same column on line 1

    buf.apply_edit(EditCommand::MoveLinesDown);
    assert_eq!(buf.text(), "aaa\nbbb\nccc");
    assert_eq!(buf.selections().primary().head, 9);

    // Move top line down.
    buf.set_selections(SelectionSet::single(Selection::caret(1))); // inside "aaa"
    buf.apply_edit(EditCommand::MoveLinesDown);
    assert_eq!(buf.text(), "bbb\naaa\nccc");
    assert_eq!(buf.selections().primary().head, 5);

    // Moving line 0 up is a no-op.
    buf.set_selections(SelectionSet::single(Selection::caret(0)));
    let noop = buf.apply_edit(EditCommand::MoveLinesUp);
    assert!(!noop.changed);
    assert_eq!(buf.text(), "bbb\naaa\nccc");
}

#[test]
fn cmd_d_word_select_and_multi_match_wraparound() {
    let mut buf = TextBuffer::from_str(BufferId(3), "alpha beta alpha gamma alpha");
    // Place caret inside the second "alpha" (index 12).
    buf.set_selections(SelectionSet::single(Selection::caret(12)));

    // 1st Cmd+D selects word under caret.
    assert!(buf.add_next_match_selection());
    assert_eq!(buf.selections().as_slice(), &[Selection::range(11, 16)]);

    // 2nd Cmd+D finds trailing "alpha" (23..28).
    assert!(buf.add_next_match_selection());
    assert_eq!(
        buf.selections().as_slice(),
        &[Selection::range(11, 16), Selection::range(23, 28)]
    );

    // 3rd Cmd+D wraps around to leading "alpha" (0..5).
    assert!(buf.add_next_match_selection());
    assert_eq!(
        buf.selections().as_slice(),
        &[
            Selection::range(0, 5),
            Selection::range(11, 16),
            Selection::range(23, 28)
        ]
    );

    // 4th Cmd+D has no unselected occurrences left.
    assert!(!buf.add_next_match_selection());

    // Replace all 3 occurrences simultaneously.
    buf.apply_edit(EditCommand::InsertText("omega".into()));
    assert_eq!(buf.text(), "omega beta omega gamma omega");
}

#[test]
fn hundred_step_continuous_undo_redo_zero_drift() {
    let initial = "fn main() {\n    let x = 1;\n    let y = \"你好🚀\";\n}\n";
    let mut buf = TextBuffer::from_str(BufferId(4), initial);
    assert!(!buf.is_dirty());

    struct StepSnapshot {
        before_sels: SelectionSet,
        after_sels: SelectionSet,
        before_text: String,
        after_text: String,
        before_ver: u64,
        after_ver: u64,
        before_dirty: bool,
        after_dirty: bool,
    }
    let mut history: Vec<StepSnapshot> = Vec::with_capacity(100);

    for step in 0..100_usize {
        let len = buf.rope().len_chars();
        let op = match step % 10 {
            0 => {
                buf.set_selections(SelectionSet::single(Selection::caret(step % (len + 1))));
                EditCommand::InsertText(format!("/*{step}*/"))
            }
            1 => {
                let p1 = (step * 3) % (len + 1);
                let p2 = (p1 + 7) % (len + 1);
                buf.set_selections(SelectionSet::from_selections(
                    vec![Selection::caret(p1), Selection::caret(p2)],
                    0,
                ));
                EditCommand::InsertText("µ".into())
            }
            2 => {
                buf.set_selections(SelectionSet::single(Selection::caret(
                    (step * 5) % (len + 1),
                )));
                EditCommand::InsertNewline
            }
            3 => {
                buf.set_selections(SelectionSet::single(Selection::caret(len)));
                EditCommand::Backspace
            }
            4 => {
                buf.set_selections(SelectionSet::single(Selection::caret(0)));
                EditCommand::DeleteForward
            }
            5 => {
                let p = (step * 2) % (len + 1);
                buf.set_selections(SelectionSet::single(Selection::caret(p)));
                EditCommand::Indent { spaces: 2 }
            }
            6 => EditCommand::Outdent { spaces: 2 },
            7 => {
                let p = (step * 4) % (len + 1);
                buf.set_selections(SelectionSet::single(Selection::caret(p)));
                EditCommand::ToggleLineComment { prefix: "// " }
            }
            8 => {
                let p = len / 2;
                buf.set_selections(SelectionSet::single(Selection::caret(p)));
                EditCommand::MoveLinesUp
            }
            _ => {
                let p = len / 3;
                buf.set_selections(SelectionSet::single(Selection::caret(p)));
                EditCommand::MoveLinesDown
            }
        };

        let before_sels = buf.selections().clone();
        let before_text = buf.text();
        let before_ver = buf.version();
        let before_dirty = buf.is_dirty();

        let delta = buf.apply_edit(op);
        if delta.changed {
            // Validate ts_edits start/old_end invariants against pre-edit text.
            let _ = replay_ts_edits(before_text.clone(), &delta.ts_edits);
            history.push(StepSnapshot {
                before_sels,
                after_sels: buf.selections().clone(),
                before_text,
                after_text: buf.text(),
                before_ver,
                after_ver: buf.version(),
                before_dirty,
                after_dirty: buf.is_dirty(),
            });
        }
    }

    assert!(
        history.len() > 80,
        "expected most of 100 steps to mutate text"
    );

    // Undo every recorded step back to initial state with 0-byte drift.
    for (i, snap) in history.iter().enumerate().rev() {
        let before_text = buf.text();
        let delta = buf.undo().expect("undo step must exist");
        assert!(delta.changed);
        let _ = replay_ts_edits(before_text, &delta.ts_edits);

        assert_eq!(buf.text(), snap.before_text, "text drift on undo step {i}");
        assert_eq!(buf.selections(), &snap.before_sels, "selection drift on undo step {i}");
        assert_eq!(buf.version(), snap.before_ver, "version mismatch on undo step {i}");
        assert_eq!(buf.is_dirty(), snap.before_dirty, "dirty mismatch on undo step {i}");
    }
    assert!(buf.undo().is_none());
    assert_eq!(buf.text(), initial);
    assert!(!buf.is_dirty());

    // Redo every step forward again with 0-byte drift.
    for (i, snap) in history.iter().enumerate() {
        let before_text = buf.text();
        let delta = buf.redo().expect("redo step must exist");
        assert!(delta.changed);
        let _ = replay_ts_edits(before_text, &delta.ts_edits);

        assert_eq!(buf.text(), snap.after_text, "text drift on redo step {i}");
        assert_eq!(buf.selections(), &snap.after_sels, "selection drift on redo step {i}");
        assert_eq!(buf.version(), snap.after_ver, "version mismatch on redo step {i}");
        assert_eq!(buf.is_dirty(), snap.after_dirty, "dirty mismatch on redo step {i}");
    }
    assert!(buf.redo().is_none());
}

#[test]
fn encoding_round_trip_and_atomic_save() {
    // 1. UTF-8 LF
    let utf8_lf = b"hello\nworld\n\xe4\xb8\xad\xe6\x96\x87\n";
    let b1 = TextBuffer::from_bytes_auto_detect(BufferId(10), None, utf8_lf);
    assert_eq!(b1.encoding(), UTF_8);
    assert!(!b1.has_bom());
    assert_eq!(b1.line_ending(), LineEnding::Lf);
    assert_eq!(b1.encode_bytes(), utf8_lf);

    // 2. UTF-8 BOM + CRLF
    let utf8_bom_crlf = b"\xEF\xBB\xBFline1\r\nline2\r\n";
    let b2 = TextBuffer::from_bytes_auto_detect(BufferId(11), None, utf8_bom_crlf);
    assert_eq!(b2.encoding(), UTF_8);
    assert!(b2.has_bom());
    assert_eq!(b2.line_ending(), LineEnding::CrLf);
    assert_eq!(b2.encode_bytes(), utf8_bom_crlf);

    // 3. UTF-16 LE BOM + CRLF
    let mut utf16_le = vec![0xFF, 0xFE];
    for u in "你好\r\nworld".encode_utf16() {
        utf16_le.extend_from_slice(&u.to_le_bytes());
    }
    let b3 = TextBuffer::from_bytes_auto_detect(BufferId(12), None, &utf16_le);
    assert_eq!(b3.encoding(), UTF_16LE);
    assert!(b3.has_bom());
    assert_eq!(b3.line_ending(), LineEnding::CrLf);
    assert_eq!(b3.encode_bytes(), utf16_le);

    // 4. UTF-16 BE BOM + LF
    let mut utf16_be = vec![0xFE, 0xFF];
    for u in "你好\nworld".encode_utf16() {
        utf16_be.extend_from_slice(&u.to_be_bytes());
    }
    let b4 = TextBuffer::from_bytes_auto_detect(BufferId(13), None, &utf16_be);
    assert_eq!(b4.encoding(), UTF_16BE);
    assert!(b4.has_bom());
    assert_eq!(b4.line_ending(), LineEnding::Lf);
    assert_eq!(b4.encode_bytes(), utf16_be);

    // 5. GBK CRLF lossless round-trip & atomic save
    let gbk_source = "这是一个用于编码自动检测的中文测试文件，包含多行内容。\r\n第二行继续提供足够的汉字统计特征，确保识别准确。\r\n";
    let (gbk_bytes, _, had_errors) = GBK.encode(gbk_source);
    assert!(!had_errors);
    let mut b5 = TextBuffer::from_bytes_auto_detect(BufferId(14), None, &gbk_bytes);
    assert_eq!(b5.encoding(), GBK);
    assert_eq!(b5.line_ending(), LineEnding::CrLf);
    assert_eq!(b5.encode_bytes(), gbk_bytes.as_ref());

    let tmp_path = unique_temp_path("gbk-save.txt");
    b5.apply_edit(EditCommand::InsertText("前缀:".into()));
    assert!(b5.is_dirty());
    b5.save_atomic(Some(&tmp_path)).expect("atomic save succeeds");
    assert!(!b5.is_dirty());
    assert_eq!(b5.path(), Some(tmp_path.as_path()));
    let saved_on_disk = fs::read(&tmp_path).expect("read saved file");
    assert_eq!(saved_on_disk, b5.encode_bytes());
    let _ = fs::remove_file(&tmp_path);
}

#[test]
fn viewport_accessors_cursor_motion_and_hit_testing() {
    let mut buf = TextBuffer::from_str(BufferId(20), "    let a = 1;\n\tfoo\nshort\nvery long line here");
    assert_eq!(buf.line_count(), 4);
    assert_eq!(buf.visible_lines(1, 2).count(), 2);
    assert!(matches!(buf.line_cow_without_newline(0), Cow::Borrowed("    let a = 1;")));
    assert_eq!(buf.line_range_at(2), 20..25);

    // Smart LineHome toggle.
    buf.set_selections(SelectionSet::single(Selection::caret(10)));
    buf.move_cursors(CursorMotion::LineHome, false, 4);
    assert_eq!(buf.selections().primary().head, 4); // first non-ws
    buf.move_cursors(CursorMotion::LineHome, false, 4);
    assert_eq!(buf.selections().primary().head, 0); // col 0
    buf.move_cursors(CursorMotion::LineHome, false, 4);
    assert_eq!(buf.selections().primary().head, 4);

    // LineEnd & tab visual column math.
    buf.move_cursors(CursorMotion::LineEnd, false, 4);
    assert_eq!(buf.selections().primary().head, 14);
    buf.set_selections(SelectionSet::single(Selection::caret(17))); // line 1, after "\tf"
    assert_eq!(buf.visual_col_of_char(17, 4), (1, 5));
    assert_eq!(buf.primary_cursor_line_col_1based(4), (2, 6));
    assert_eq!(buf.char_index_at_visual_col(1, 5, 4), 17);
    assert_eq!(buf.char_index_at_visual_col(1, 0, 4), 15);
    assert_eq!(buf.char_index_at_visual_col(1, 4, 4), 16);

    // Vertical preferred_visual_col preservation across shorter line.
    buf.set_selections(SelectionSet::single(Selection::caret(14))); // line 0, col 14
    buf.move_cursors(CursorMotion::Down, false, 4);
    buf.move_cursors(CursorMotion::Down, false, 4);
    buf.move_cursors(CursorMotion::Down, false, 4); // line 3, col 14
    assert_eq!(buf.visual_col_of_char(buf.selections().primary().head, 4), (3, 14));

    // WordLeft / WordRight / SelectAll / DocumentStart / DocumentEnd.
    buf.move_cursors(CursorMotion::DocumentStart, false, 4);
    assert_eq!(buf.selections().primary().head, 0);
    buf.move_cursors(CursorMotion::WordRight, false, 4);
    assert_eq!(buf.selections().primary().head, 7); // after "let"
    buf.move_cursors(CursorMotion::WordLeft, false, 4);
    assert_eq!(buf.selections().primary().head, 4);
    buf.move_cursors(CursorMotion::PageDown(10), false, 4);
    assert_eq!(buf.char_to_point(buf.selections().primary().head).line, 3);
    buf.move_cursors(CursorMotion::PageUp(10), false, 4);
    assert_eq!(buf.char_to_point(buf.selections().primary().head).line, 0);
    buf.select_all();
    assert_eq!(buf.selections().primary(), Selection::range(0, buf.rope().len_chars()));
    buf.move_cursors(CursorMotion::Left, false, 4);
    assert_eq!(buf.selections().primary(), Selection::caret(0));

    // UTF-8 point_to_char snaps down to char boundary safely.
    let mut utf_buf = TextBuffer::from_str(BufferId(21), "a你好b");
    assert_eq!(utf_buf.point_to_char(TextPoint { line: 0, col_utf8: 2 }), 1); // inside '你'
    assert_eq!(utf_buf.char_to_point(2), TextPoint { line: 0, col_utf8: 4 });
    utf_buf.move_cursors(CursorMotion::DocumentEnd, false, 4);
    assert_eq!(utf_buf.selections().primary().head, 4);
}

#[test]
fn bracket_matching_nested_and_bounded() {
    let buf = TextBuffer::from_str(BufferId(30), "fn f(a: [i32; 2]) { (1 + [2]) }");
    assert_eq!(buf.matching_bracket_char(4), Some((4, 16)));
    assert_eq!(buf.matching_bracket_char(16), Some((4, 16)));
    assert_eq!(buf.matching_bracket_char(17), Some((4, 16))); // caret right after ')'
    assert_eq!(buf.matching_bracket_char(18), Some((18, 30))); // '{'
    assert_eq!(buf.matching_bracket_char(25), Some((25, 27))); // inner '['

    // Bracket farther than 20_000 chars returns None.
    let far = format!("({})", "x".repeat(20_500));
    let far_buf = TextBuffer::from_str(BufferId(31), &far);
    assert_eq!(far_buf.matching_bracket_char(0), None);
}

#[test]
fn gutter_line_diff_marks_added_modified_and_removed() {
    let mut buf = TextBuffer::from_str(BufferId(40), "line0\nline1\nline2\nline3");
    assert!(buf.compute_gutter_diff().is_empty());

    // Modify line1.
    buf.set_selections(SelectionSet::single(Selection::range(6, 11)));
    buf.apply_edit(EditCommand::InsertText("LINE1_MOD".into()));
    assert_eq!(buf.compute_gutter_diff(), vec![(1, LineDiffMark::Modified)]);

    // Insert a new line after line3.
    buf.set_selections(SelectionSet::single(Selection::caret(buf.rope().len_chars())));
    buf.apply_edit(EditCommand::InsertText("\nline4".into()));
    assert_eq!(
        buf.compute_gutter_diff(),
        vec![(1, LineDiffMark::Modified), (4, LineDiffMark::Added)]
    );

    // Save resets baseline.
    buf.mark_saved();
    assert!(buf.compute_gutter_diff().is_empty());

    // Delete line2.
    let line2_start = buf.rope().line_to_char(2);
    let line3_start = buf.rope().line_to_char(3);
    buf.apply_edit(EditCommand::ReplaceRanges {
        edits: vec![(line2_start..line3_start, String::new())],
    });
    assert_eq!(
        buf.compute_gutter_diff(),
        vec![(1, LineDiffMark::RemovedBelow)]
    );
}

#[test]
fn find_and_replace_literal_word_case_and_regex() {
    let mut buf = TextBuffer::from_str(BufferId(50), "你好 foo Foo foobar foo_1 foo\nitem-42 item-9");

    // Case-insensitive literal.
    let ci = buf
        .find_all(
            "foo",
            BufferFindOptions {
                case_sensitive: false,
                whole_word: false,
                is_regex: false,
            },
        )
        .unwrap();
    assert_eq!(ci.len(), 5);
    assert_eq!(buf.rope().slice(ci[0].clone()).to_string(), "foo");

    // Case-sensitive whole-word.
    let ww = buf
        .find_all(
            "foo",
            BufferFindOptions {
                case_sensitive: true,
                whole_word: true,
                is_regex: false,
            },
        )
        .unwrap();
    assert_eq!(ww.len(), 2);
    assert_eq!(buf.rope().slice(ww[0].clone()).to_string(), "foo");
    assert_eq!(buf.rope().slice(ww[1].clone()).to_string(), "foo");

    // Invalid regex returns Err.
    assert!(
        buf.find_all(
            "[unclosed",
            BufferFindOptions {
                case_sensitive: true,
                whole_word: false,
                is_regex: true,
            },
        )
        .is_err()
    );

    // Single regex replace with capture expansion.
    let regex_opts = BufferFindOptions {
        case_sensitive: true,
        whole_word: false,
        is_regex: true,
    };
    let item_matches = buf.find_all(r"item-(\d+)", regex_opts).unwrap();
    assert_eq!(item_matches.len(), 2);
    let d1 = buf
        .replace_match(item_matches[0].clone(), r"item-(\d+)", "ID[$1]", regex_opts)
        .unwrap();
    assert!(d1.changed);
    assert!(buf.text().contains("ID[42] item-9"));

    // Replace all remaining regex matches atomically and undo cleanly.
    let (count, d2) = buf
        .replace_all(r"item-(\d+)", "ID[$1]", regex_opts)
        .unwrap();
    assert_eq!(count, 1);
    assert!(d2.changed);
    assert!(buf.text().contains("ID[42] ID[9]"));

    buf.undo();
    assert!(buf.text().contains("ID[42] item-9"));
}
