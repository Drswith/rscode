//! Exact UTF-16 / UTF-8 LSP position conversions, shadow-rope incremental
//! `didChange` builder, and atomic `TextEdit` application.

use std::ops::Range;

use ropey::{Rope, RopeSlice};
use rscode_core::{EditCommand, EditDelta, TextBuffer, TextPoint};

/// Negotiated LSP text position encoding unit.
///
/// Defaults to [`PositionEncoding::Utf16`] per LSP 3.17 unless the server
/// explicitly negotiates `"utf-8"` in `InitializeResult.capabilities.position_encoding`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PositionEncoding {
    /// Column offsets counted in UTF-8 bytes.
    Utf8,
    /// Column offsets counted in UTF-16 code units (LSP default).
    #[default]
    Utf16,
}

impl PositionEncoding {
    /// Maps this encoding to the corresponding `lsp_types::PositionEncodingKind`.
    #[must_use]
    pub fn as_lsp_kind(self) -> lsp_types::PositionEncodingKind {
        match self {
            Self::Utf8 => lsp_types::PositionEncodingKind::UTF8,
            Self::Utf16 => lsp_types::PositionEncodingKind::UTF16,
        }
    }

    /// Parses an LSP `PositionEncodingKind`, defaulting to UTF-16 for unknown values.
    #[must_use]
    pub fn from_lsp_kind(kind: &lsp_types::PositionEncodingKind) -> Self {
        if kind == &lsp_types::PositionEncodingKind::UTF8 {
            Self::Utf8
        } else {
            Self::Utf16
        }
    }
}

/// Converts an LSP `(line, character)` position into a clamped Unicode scalar (`char`)
/// index inside `rope` without splitting multi-byte or surrogate-pair characters.
#[must_use]
pub fn lsp_position_to_char_idx(
    rope: &Rope,
    pos: lsp_types::Position,
    encoding: PositionEncoding,
) -> usize {
    let last_line = rope.len_lines().saturating_sub(1);
    let line_idx = (pos.line as usize).min(last_line);
    let line_start_char = rope.line_to_char(line_idx);
    let content = strip_line_ending(rope.line(line_idx));
    let target = pos.character as usize;

    let mut units = 0_usize;
    let mut rel_chars = 0_usize;
    for ch in content.chars() {
        let ch_units = match encoding {
            PositionEncoding::Utf8 => ch.len_utf8(),
            PositionEncoding::Utf16 => ch.len_utf16(),
        };
        if units + ch_units > target {
            break;
        }
        units += ch_units;
        rel_chars += 1;
        if units == target {
            break;
        }
    }
    line_start_char + rel_chars
}

/// Converts a Unicode scalar (`char`) index in `rope` into an LSP `(line, character)` position.
#[must_use]
pub fn char_idx_to_lsp_position(
    rope: &Rope,
    char_idx: usize,
    encoding: PositionEncoding,
) -> lsp_types::Position {
    let clamped = char_idx.min(rope.len_chars());
    let line_idx = rope.char_to_line(clamped);
    let line_start_char = rope.line_to_char(line_idx);
    let content = strip_line_ending(rope.line(line_idx));
    let rel_target = clamped.saturating_sub(line_start_char).min(content.len_chars());

    let mut units = 0_u32;
    for ch in content.chars().take(rel_target) {
        units = units.saturating_add(match encoding {
            PositionEncoding::Utf8 => ch.len_utf8() as u32,
            PositionEncoding::Utf16 => ch.len_utf16() as u32,
        });
    }

    lsp_types::Position {
        line: line_idx as u32,
        character: units,
    }
}

/// Converts an `rscode-core` [`TextPoint`] (UTF-8 byte column) into an LSP `(line, character)` position.
#[must_use]
pub fn text_point_to_lsp_position(
    rope: &Rope,
    point: TextPoint,
    encoding: PositionEncoding,
) -> lsp_types::Position {
    let last_line = rope.len_lines().saturating_sub(1);
    let line_idx = (point.line as usize).min(last_line);
    let content = strip_line_ending(rope.line(line_idx));
    let target_bytes = (point.col_utf8 as usize).min(content.len_bytes());

    let mut seen_bytes = 0_usize;
    let mut units = 0_u32;
    for ch in content.chars() {
        let len_utf8 = ch.len_utf8();
        if seen_bytes + len_utf8 > target_bytes {
            break;
        }
        seen_bytes += len_utf8;
        units = units.saturating_add(match encoding {
            PositionEncoding::Utf8 => len_utf8 as u32,
            PositionEncoding::Utf16 => ch.len_utf16() as u32,
        });
        if seen_bytes == target_bytes {
            break;
        }
    }

    lsp_types::Position {
        line: line_idx as u32,
        character: units,
    }
}

/// Converts a byte offset in `rope` into an LSP position, snapping back to a char boundary if needed.
pub(crate) fn byte_offset_to_lsp_position(
    rope: &Rope,
    byte_offset: usize,
    encoding: PositionEncoding,
) -> lsp_types::Position {
    let mut clamped = byte_offset.min(rope.len_bytes());
    while clamped > 0 && !is_rope_char_boundary(rope, clamped) {
        clamped -= 1;
    }
    let char_idx = rope.byte_to_char(clamped);
    char_idx_to_lsp_position(rope, char_idx, encoding)
}

/// Builds incremental LSP `didChange` events using the pre-edit `shadow_rope`,
/// then updates `shadow_rope` to an `O(1)` clone of `buffer.rope()`.
///
/// Correctly computes UTF-16 (or negotiated UTF-8) ranges for Emoji surrogate pairs,
/// CJK characters, deletions, and sequential multi-cursor edits (including undo/redo).
pub(crate) fn build_content_changes(
    shadow_rope: &mut Rope,
    buffer: &TextBuffer,
    delta: &EditDelta,
    encoding: PositionEncoding,
) -> Vec<lsp_types::TextDocumentContentChangeEvent> {
    let new_rope = buffer.rope();
    if !delta.changed || delta.ts_edits.is_empty() {
        *shadow_rope = new_rope.clone();
        return Vec::new();
    }

    if let Some(changes) = try_build_incremental_changes(shadow_rope, new_rope, delta, encoding) {
        *shadow_rope = new_rope.clone();
        return changes;
    }

    // Safe fallback if edit metadata is non-disjoint or out of sync.
    *shadow_rope = new_rope.clone();
    vec![lsp_types::TextDocumentContentChangeEvent {
        range: None,
        range_length: None,
        text: buffer.text(),
    }]
}

fn try_build_incremental_changes(
    shadow_rope: &Rope,
    new_rope: &Rope,
    delta: &EditDelta,
    encoding: PositionEncoding,
) -> Option<Vec<lsp_types::TextDocumentContentChangeEvent>> {
    let mut working = shadow_rope.clone();
    let edits = &delta.ts_edits;
    let mut events = Vec::with_capacity(edits.len());

    for (i, edit) in edits.iter().enumerate() {
        // Validate pre-edit range inside the current intermediate rope `working`.
        if edit.start_byte > edit.old_end_byte || edit.old_end_byte > working.len_bytes() {
            return None;
        }
        if !is_rope_char_boundary(&working, edit.start_byte)
            || !is_rope_char_boundary(&working, edit.old_end_byte)
        {
            return None;
        }
        if edit.new_end_byte < edit.start_byte {
            return None;
        }

        // Compute the final byte range of this edit's inserted text in `new_rope`
        // by propagating shifts caused by all subsequent disjoint edits.
        let inserted_len = edit.new_end_byte - edit.start_byte;
        let mut final_start = edit.start_byte as isize;
        for later in &edits[i + 1..] {
            let later_delta = (later.new_end_byte as isize) - (later.old_end_byte as isize);
            if (later.old_end_byte as isize) <= final_start {
                final_start += later_delta;
            }
        }
        if final_start < 0 {
            return None;
        }
        let final_start = final_start as usize;
        let final_end = final_start.checked_add(inserted_len)?;
        if final_end > new_rope.len_bytes()
            || !is_rope_char_boundary(new_rope, final_start)
            || !is_rope_char_boundary(new_rope, final_end)
        {
            return None;
        }

        let start = byte_offset_to_lsp_position(&working, edit.start_byte, encoding);
        let end = byte_offset_to_lsp_position(&working, edit.old_end_byte, encoding);
        let replacement = new_rope.byte_slice(final_start..final_end).to_string();

        // Advance `working` so the next sequential edit sees exact intermediate positions.
        let start_char = working.byte_to_char(edit.start_byte);
        let end_char = working.byte_to_char(edit.old_end_byte);
        if start_char < end_char {
            working.remove(start_char..end_char);
        }
        if !replacement.is_empty() {
            working.insert(start_char, &replacement);
        }

        events.push(lsp_types::TextDocumentContentChangeEvent {
            range: Some(lsp_types::Range { start, end }),
            range_length: None,
            text: replacement,
        });
    }

    if working.len_bytes() != new_rope.len_bytes() {
        return None;
    }
    if edits.len() > 1 && working != *new_rope {
        return None;
    }

    Some(events)
}

/// Applies LSP [`lsp_types::TextEdit`] items to `buffer` in a single atomic undo transaction.
///
/// Ranges are converted using `encoding`, sorted in descending document order, and overlapping
/// duplicates are skipped so earlier offsets remain valid. Returns `None` when no text changed.
pub fn apply_lsp_text_edits(
    buffer: &mut TextBuffer,
    edits: &[lsp_types::TextEdit],
    encoding: PositionEncoding,
) -> Option<EditDelta> {
    if edits.is_empty() {
        return None;
    }

    let rope = buffer.rope();
    let mut char_edits: Vec<(Range<usize>, String)> = Vec::with_capacity(edits.len());
    for edit in edits {
        let mut start = lsp_position_to_char_idx(rope, edit.range.start, encoding);
        let mut end = lsp_position_to_char_idx(rope, edit.range.end, encoding);
        if start > end {
            std::mem::swap(&mut start, &mut end);
        }
        let normalized = edit.new_text.replace("\r\n", "\n");
        char_edits.push((start..end, normalized));
    }

    // Sort descending by (start, end) and skip overlapping ranges.
    char_edits.sort_by_key(|a| std::cmp::Reverse((a.0.start, a.0.end)));
    let mut non_overlapping: Vec<(Range<usize>, String)> = Vec::with_capacity(char_edits.len());
    let mut lowest_start = usize::MAX;
    for (range, text) in char_edits {
        if range.end <= lowest_start {
            lowest_start = range.start;
            non_overlapping.push((range, text));
        }
    }

    if non_overlapping.is_empty() {
        return None;
    }

    let delta = buffer.apply_edit(EditCommand::ReplaceRanges {
        edits: non_overlapping,
    });
    delta.changed.then_some(delta)
}

fn strip_line_ending(line: RopeSlice<'_>) -> RopeSlice<'_> {
    let mut len = line.len_chars();
    if len > 0 && line.char(len - 1) == '\n' {
        len -= 1;
    }
    if len > 0 && line.char(len - 1) == '\r' {
        len -= 1;
    }
    line.slice(..len)
}

fn is_rope_char_boundary(rope: &Rope, byte_idx: usize) -> bool {
    if byte_idx == 0 || byte_idx == rope.len_bytes() {
        return true;
    }
    if byte_idx > rope.len_bytes() {
        return false;
    }
    let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_idx);
    chunk.is_char_boundary(byte_idx - chunk_byte_idx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rscode_core::{BufferId, Selection, SelectionSet};

    #[test]
    fn converts_emoji_and_cjk_positions_accurately() {
        // "a中文😀b"
        // UTF-8 bytes: a(1) 中(3) 文(3) 😀(4) b(1)
        // UTF-16 units: a(1) 中(1) 文(1) 😀(2) b(1)
        // chars:        a(0) 中(1) 文(2) 😀(3) b(4) end(5)
        let rope = Rope::from_str("a中文😀b\nend");

        assert_eq!(
            char_idx_to_lsp_position(&rope, 0, PositionEncoding::Utf16),
            lsp_types::Position::new(0, 0)
        );
        assert_eq!(
            char_idx_to_lsp_position(&rope, 3, PositionEncoding::Utf16),
            lsp_types::Position::new(0, 3)
        );
        assert_eq!(
            char_idx_to_lsp_position(&rope, 4, PositionEncoding::Utf16),
            lsp_types::Position::new(0, 5) // after surrogate pair
        );
        assert_eq!(
            char_idx_to_lsp_position(&rope, 5, PositionEncoding::Utf16),
            lsp_types::Position::new(0, 6)
        );
        assert_eq!(
            char_idx_to_lsp_position(&rope, 4, PositionEncoding::Utf8),
            lsp_types::Position::new(0, 11) // 1+3+3+4
        );

        // Surrogate-pair interior snaps back safely to before 😀 (char 3).
        assert_eq!(
            lsp_position_to_char_idx(&rope, lsp_types::Position::new(0, 4), PositionEncoding::Utf16),
            3
        );
        assert_eq!(
            lsp_position_to_char_idx(&rope, lsp_types::Position::new(0, 5), PositionEncoding::Utf16),
            4
        );
        assert_eq!(
            lsp_position_to_char_idx(&rope, lsp_types::Position::new(0, 11), PositionEncoding::Utf8),
            4
        );

        // TextPoint (UTF-8 byte column) -> LSP UTF-16.
        assert_eq!(
            text_point_to_lsp_position(
                &rope,
                TextPoint {
                    line: 0,
                    col_utf8: 11
                },
                PositionEncoding::Utf16
            ),
            lsp_types::Position::new(0, 5)
        );
    }

    #[test]
    fn shadow_rope_builds_exact_incremental_did_change_for_emoji_cjk_and_multicursor() {
        let mut buf = TextBuffer::from_str(BufferId(1), "let s = \"中文😀\";\nlet t = \"中文😀\";\n");
        let mut shadow = buf.rope().clone();

        // Delete the Emoji on line 0 via range selection.
        let emoji_start = buf.rope().to_string().chars().position(|c| c == '😀').unwrap();
        buf.set_selections(SelectionSet::single(Selection::range(
            emoji_start,
            emoji_start + 1,
        )));
        let delta = buf.apply_edit(EditCommand::Backspace);
        let events = build_content_changes(&mut shadow, &buf, &delta, PositionEncoding::Utf16);
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].range,
            Some(lsp_types::Range {
                start: lsp_types::Position::new(0, 11),
                end: lsp_types::Position::new(0, 13),
            })
        );
        assert_eq!(events[0].text, "");
        assert_eq!(shadow, *buf.rope());

        // Multi-cursor insertion across two lines simultaneously.
        let text = buf.text();
        let line0_end = text.find("\";").unwrap();
        let line1_end = text.rfind("\";").unwrap();
        let c0 = text[..line0_end].chars().count();
        let c1 = text[..line1_end].chars().count();
        buf.set_selections(SelectionSet::from_selections(
            vec![Selection::caret(c0), Selection::caret(c1)],
            0,
        ));
        let delta2 = buf.apply_edit(EditCommand::InsertText("🚀!".into()));
        let mut replay = shadow.clone();
        let events2 = build_content_changes(&mut shadow, &buf, &delta2, PositionEncoding::Utf16);
        assert_eq!(events2.len(), 2);
        // Replaying events2 sequentially on pre-edit rope must equal post-edit buffer!
        for ev in &events2 {
            let r = ev.range.unwrap();
            let s = lsp_position_to_char_idx(&replay, r.start, PositionEncoding::Utf16);
            let e = lsp_position_to_char_idx(&replay, r.end, PositionEncoding::Utf16);
            replay.remove(s..e);
            replay.insert(s, &ev.text);
        }
        assert_eq!(replay, *buf.rope());

        // Undo (ascending ts_edits) must also replay cleanly!
        let undo_delta = buf.undo().expect("undo delta");
        let mut undo_replay = shadow.clone();
        let undo_events =
            build_content_changes(&mut shadow, &buf, &undo_delta, PositionEncoding::Utf16);
        for ev in &undo_events {
            let r = ev.range.unwrap();
            let s = lsp_position_to_char_idx(&undo_replay, r.start, PositionEncoding::Utf16);
            let e = lsp_position_to_char_idx(&undo_replay, r.end, PositionEncoding::Utf16);
            undo_replay.remove(s..e);
            undo_replay.insert(s, &ev.text);
        }
        assert_eq!(undo_replay, *buf.rope());
    }

    #[test]
    fn apply_lsp_text_edits_is_atomic_and_handles_utf16_and_crlf() {
        let mut buf = TextBuffer::from_str(BufferId(2), "中文 😀 old\nline2\n");
        let edits = vec![
            lsp_types::TextEdit {
                range: lsp_types::Range::new(
                    lsp_types::Position::new(0, 6),
                    lsp_types::Position::new(0, 9),
                ),
                new_text: "new\r\nadded".into(),
            },
            lsp_types::TextEdit {
                range: lsp_types::Range::new(
                    lsp_types::Position::new(1, 0),
                    lsp_types::Position::new(1, 5),
                ),
                new_text: "LINE2".into(),
            },
        ];
        let delta = apply_lsp_text_edits(&mut buf, &edits, PositionEncoding::Utf16);
        assert!(delta.is_some());
        assert_eq!(buf.text(), "中文 😀 new\nadded\nLINE2\n");

        // Single undo reverts both edits together.
        assert!(buf.undo().is_some());
        assert_eq!(buf.text(), "中文 😀 old\nline2\n");
    }
}
