//! Cursor navigation, selection and bracket matching.

use std::ops::Range;

use crate::buffer::{is_word_char, strip_trailing_line_break};
use crate::{Selection, SelectionSet, TextBuffer};

const MAX_BRACKET_SCAN_CHARS: usize = 20_000;

/// Discrete cursor navigation commands applied across every active selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorMotion {
    /// Move one character left (or collapse selection to its start).
    Left,
    /// Move one character right (or collapse selection to its end).
    Right,
    /// Move one line up, retaining `preferred_visual_col`.
    Up,
    /// Move one line down, retaining `preferred_visual_col`.
    Down,
    /// Move to the start of the previous word/segment.
    WordLeft,
    /// Move to the end of the next word/segment.
    WordRight,
    /// Smart home toggle between first non-whitespace char and column 0.
    LineHome,
    /// Move to the end of the current line (before any line break).
    LineEnd,
    /// Move to offset 0 of the document.
    DocumentStart,
    /// Move to the end of the document.
    DocumentEnd,
    /// Move up by the given number of viewport lines.
    PageUp(u32),
    /// Move down by the given number of viewport lines.
    PageDown(u32),
}

impl TextBuffer {
    /// Returns the 1-based `(line, visual_col)` coordinate of the primary cursor's head.
    #[must_use]
    pub fn primary_cursor_line_col_1based(&self, tab_width: u32) -> (u32, u32) {
        let (line, col) = self.visual_col_of_char(self.selections.primary().head, tab_width);
        (line + 1, col + 1)
    }

    /// Moves every active cursor according to `motion`, optionally extending selections.
    pub fn move_cursors(&mut self, motion: CursorMotion, extend_selection: bool, tab_width: u32) {
        let max_chars = self.rope.len_chars();
        let max_line = self.line_count().saturating_sub(1);
        let primary_idx = self.selections.primary_index();
        let mut next = Vec::with_capacity(self.selections.as_slice().len());

        for &sel in self.selections.as_slice() {
            let (new_head, next_pref) = match motion {
                CursorMotion::Left => {
                    let h = if !extend_selection && !sel.is_caret() {
                        sel.start()
                    } else {
                        sel.head.saturating_sub(1)
                    };
                    (h, None)
                }
                CursorMotion::Right => {
                    let h = if !extend_selection && !sel.is_caret() {
                        sel.end()
                    } else {
                        (sel.head + 1).min(max_chars)
                    };
                    (h, None)
                }
                CursorMotion::Up => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    if line == 0 {
                        (0, Some(pref))
                    } else {
                        let target = self.char_index_at_visual_col(line - 1, pref, tab_width);
                        (target, Some(pref))
                    }
                }
                CursorMotion::Down => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    if line >= max_line {
                        (max_chars, Some(pref))
                    } else {
                        let target = self.char_index_at_visual_col(line + 1, pref, tab_width);
                        (target, Some(pref))
                    }
                }
                CursorMotion::PageUp(lines) => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    let target_line = line.saturating_sub(lines);
                    let target = self.char_index_at_visual_col(target_line, pref, tab_width);
                    (target, Some(pref))
                }
                CursorMotion::PageDown(lines) => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    let target_line = line.saturating_add(lines).min(max_line);
                    let target = self.char_index_at_visual_col(target_line, pref, tab_width);
                    (target, Some(pref))
                }
                CursorMotion::WordLeft => (self.word_boundary_left(sel.head), None),
                CursorMotion::WordRight => (self.word_boundary_right(sel.head), None),
                CursorMotion::LineHome => {
                    let line = self.rope.char_to_line(sel.head.min(max_chars));
                    let line_start = self.rope.line_to_char(line);
                    let content = strip_trailing_line_break(self.rope.line(line));
                    let first_non_ws_rel = content
                        .chars()
                        .position(|c| !matches!(c, ' ' | '\t'))
                        .unwrap_or_else(|| content.len_chars());
                    let first_non_ws = line_start + first_non_ws_rel;
                    let target = if sel.head == first_non_ws && first_non_ws != line_start {
                        line_start
                    } else {
                        first_non_ws
                    };
                    (target, None)
                }
                CursorMotion::LineEnd => {
                    let line = self.rope.char_to_line(sel.head.min(max_chars));
                    let line_start = self.rope.line_to_char(line);
                    let content = strip_trailing_line_break(self.rope.line(line));
                    (line_start + content.len_chars(), None)
                }
                CursorMotion::DocumentStart => (0, None),
                CursorMotion::DocumentEnd => (max_chars, None),
            };

            let updated = if extend_selection {
                Selection {
                    anchor: sel.anchor,
                    head: new_head,
                    preferred_visual_col: next_pref,
                }
            } else {
                Selection {
                    anchor: new_head,
                    head: new_head,
                    preferred_visual_col: next_pref,
                }
            };
            next.push(updated);
        }

        self.selections = SelectionSet::from_selections(next, primary_idx);
    }

    /// Selects the entire document from char `0` to `len_chars`.
    pub fn select_all(&mut self) {
        self.selections = SelectionSet::single(Selection::range(0, self.rope.len_chars()));
    }

    /// Expands the primary caret to its identifier word, or adds the next matching occurrence (wrapping around).
    pub fn add_next_match_selection(&mut self) -> bool {
        let primary = self.selections.primary();
        if primary.is_caret() {
            let range = self.word_range_at(primary.head);
            if range.start == range.end {
                return false;
            }
            let primary_idx = self.selections.primary_index();
            let mut next = self.selections.as_slice().to_vec();
            next[primary_idx] = Selection::range(range.start, range.end);
            self.selections = SelectionSet::from_selections(next, primary_idx);
            return true;
        }

        let needle = self.rope.slice(primary.start()..primary.end()).to_string();
        if needle.is_empty() {
            return false;
        }
        let search_from = self
            .selections
            .as_slice()
            .last()
            .map_or(primary.end(), |s| s.end());
        let search_from_byte = self
            .rope
            .char_to_byte(search_from.min(self.rope.len_chars()));
        let full_text = self.text();

        if let Some(found) = self
            .find_unselected_match(&full_text, &needle, search_from_byte, full_text.len())
            .or_else(|| self.find_unselected_match(&full_text, &needle, 0, search_from_byte))
        {
            self.selections
                .push_and_make_primary(Selection::range(found.start, found.end));
            true
        } else {
            false
        }
    }

    fn find_unselected_match(
        &self,
        haystack: &str,
        needle: &str,
        from_byte: usize,
        to_byte: usize,
    ) -> Option<Range<usize>> {
        let mut cursor = from_byte;
        while cursor <= to_byte && cursor <= haystack.len() {
            let slice = &haystack[cursor..haystack.len()];
            let rel = slice.find(needle)?;
            let abs_start = cursor + rel;
            if abs_start >= to_byte && from_byte == 0 {
                break;
            }
            let abs_end = abs_start + needle.len();
            let start_char = self.rope.byte_to_char(abs_start);
            let end_char = self.rope.byte_to_char(abs_end);
            let overlaps_existing = self
                .selections
                .as_slice()
                .iter()
                .any(|s| start_char < s.end() && s.start() < end_char);
            if !overlaps_existing {
                return Some(start_char..end_char);
            }
            cursor = abs_start + needle.chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    /// Returns the identifier word range (`alphanumeric` or `_`) surrounding `char_idx`.
    #[must_use]
    pub fn word_range_at(&self, char_idx: usize) -> Range<usize> {
        let len = self.rope.len_chars();
        let idx = char_idx.min(len);
        let pivot = if idx < len && is_word_char(self.rope.char(idx)) {
            idx
        } else if idx > 0 && is_word_char(self.rope.char(idx - 1)) {
            idx - 1
        } else {
            return idx..idx;
        };

        let mut start = pivot;
        while start > 0 && is_word_char(self.rope.char(start - 1)) {
            start -= 1;
        }
        let mut end = pivot + 1;
        while end < len && is_word_char(self.rope.char(end)) {
            end += 1;
        }
        start..end
    }

    /// Returns the char range of `line`'s content excluding its trailing line break.
    #[must_use]
    pub fn line_range_at(&self, line: u32) -> Range<usize> {
        let total = self.rope.len_lines();
        let idx = (line as usize).min(total.saturating_sub(1));
        let start = self.rope.line_to_char(idx);
        let content = strip_trailing_line_break(self.rope.line(idx));
        start..(start + content.len_chars())
    }

    /// Maps a zero-based `(line, visual_col)` coordinate to a char index, expanding tabs to `tab_width`.
    #[must_use]
    pub fn char_index_at_visual_col(&self, line: u32, visual_col: u32, tab_width: u32) -> usize {
        let total = self.rope.len_lines();
        let idx = (line as usize).min(total.saturating_sub(1));
        let tw = tab_width.max(1);
        let line_start = self.rope.line_to_char(idx);
        let content = strip_trailing_line_break(self.rope.line(idx));

        let mut col = 0_u32;
        for (char_rel, ch) in content.chars().enumerate() {
            if col >= visual_col {
                return line_start + char_rel;
            }
            let next_col = if ch == '\t' {
                col + (tw - (col % tw))
            } else {
                col + 1
            };
            if visual_col < next_col {
                return line_start + char_rel;
            }
            col = next_col;
        }
        line_start + content.len_chars()
    }

    /// Maps a char index to its zero-based `(line, visual_col)` coordinate, expanding tabs to `tab_width`.
    #[must_use]
    pub fn visual_col_of_char(&self, char_idx: usize, tab_width: u32) -> (u32, u32) {
        let idx = char_idx.min(self.rope.len_chars());
        let tw = tab_width.max(1);
        let line = self.rope.char_to_line(idx);
        let line_start = self.rope.line_to_char(line);
        let mut col = 0_u32;
        for ch in self.rope.slice(line_start..idx).chars() {
            if ch == '\t' {
                col += tw - (col % tw);
            } else {
                col += 1;
            }
        }
        (line as u32, col)
    }

    /// Finds the matching `()`, `[]`, or `{}` bracket pair within a bounded `20_000`-char scan.
    ///
    /// Returns `Some((open_char_idx, close_char_idx))` in ascending document order.
    #[must_use]
    pub fn matching_bracket_char(&self, char_idx: usize) -> Option<(usize, usize)> {
        let len = self.rope.len_chars();
        if len == 0 {
            return None;
        }

        let probe_positions = [
            Some(char_idx).filter(|&i| i < len),
            char_idx.checked_sub(1).filter(|&i| i < len),
        ];

        for pos in probe_positions.into_iter().flatten() {
            let ch = self.rope.char(pos);
            if let Some(close) = opening_bracket_partner(ch) {
                let mut depth = 0_usize;
                let start = pos + 1;
                let end = (start + MAX_BRACKET_SCAN_CHARS).min(len);
                for (offset, c) in self.rope.slice(start..end).chars().enumerate() {
                    if c == ch {
                        depth += 1;
                    } else if c == close {
                        if depth == 0 {
                            return Some((pos, start + offset));
                        }
                        depth -= 1;
                    }
                }
                return None;
            } else if let Some(open) = closing_bracket_partner(ch) {
                let mut depth = 0_usize;
                let start = pos.saturating_sub(MAX_BRACKET_SCAN_CHARS);
                let mut iter = self.rope.slice(start..pos).chars_at(pos - start);
                let mut i = pos;
                while let Some(c) = iter.prev() {
                    i -= 1;
                    if c == ch {
                        depth += 1;
                    } else if c == open {
                        if depth == 0 {
                            return Some((i, pos));
                        }
                        depth -= 1;
                    }
                }
                return None;
            }
        }
        None
    }

    fn word_boundary_left(&self, char_idx: usize) -> usize {
        let len = self.rope.len_chars();
        let mut idx = char_idx.min(len);
        if idx == 0 {
            return 0;
        }
        // Skip whitespace going left.
        while idx > 0 && self.rope.char(idx - 1).is_whitespace() {
            idx -= 1;
        }
        if idx == 0 {
            return 0;
        }
        let target_is_word = is_word_char(self.rope.char(idx - 1));
        while idx > 0 {
            let c = self.rope.char(idx - 1);
            if c.is_whitespace() || is_word_char(c) != target_is_word {
                break;
            }
            idx -= 1;
        }
        idx
    }

    fn word_boundary_right(&self, char_idx: usize) -> usize {
        let len = self.rope.len_chars();
        let mut idx = char_idx.min(len);
        if idx >= len {
            return len;
        }
        // Skip whitespace going right.
        while idx < len && self.rope.char(idx).is_whitespace() {
            idx += 1;
        }
        if idx >= len {
            return len;
        }
        let target_is_word = is_word_char(self.rope.char(idx));
        while idx < len {
            let c = self.rope.char(idx);
            if c.is_whitespace() || is_word_char(c) != target_is_word {
                break;
            }
            idx += 1;
        }
        idx
    }
}

const fn opening_bracket_partner(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

const fn closing_bracket_partner(ch: char) -> Option<char> {
    match ch {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        _ => None,
    }
}
