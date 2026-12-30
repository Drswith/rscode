//! Soft word wrap (`editor.wordWrap`: `"off"` | `"on"` | `"wordWrapColumn"`) with
//! bidirectional physical <-> visual row/column mapping for rendering, vertical cursor
//! motion, and pointer hit-testing.

use rscode_core::TextBuffer;

use super::char_cell_width;

/// Effective soft word wrap policy derived from `editor.wordWrap` and `editor.wordWrapColumn`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WordWrapMode {
    /// No wrapping; lines scroll horizontally (`"off"`).
    #[default]
    Off,
    /// Wrap to the viewport code width (`"on"`).
    Viewport,
    /// Wrap at a fixed visual cell column (`"wordWrapColumn"`).
    Column(u32),
}

impl WordWrapMode {
    /// Parses `editor.wordWrap` and `editor.wordWrapColumn` setting values.
    #[must_use]
    pub fn from_settings(mode: &str, column: u32) -> Self {
        match mode.trim() {
            "on" => Self::Viewport,
            "wordWrapColumn" | "bounded" => Self::Column(column.max(10)),
            _ => Self::Off,
        }
    }
}

/// One wrapped visual row slice within a single physical buffer line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrapSegment {
    /// UTF-8 start byte offset within the physical line string.
    pub byte_start: usize,
    /// UTF-8 end byte offset within the physical line string.
    pub byte_end: usize,
    /// Character start offset relative to the start of the physical line.
    pub char_start: usize,
    /// Character end offset relative to the start of the physical line.
    pub char_end: usize,
    /// Visual column offset where this segment starts inside the unwrapped line.
    pub start_col: u32,
    /// Total visual cell width occupied by this segment.
    pub cell_len: u32,
}

/// Returns the active wrap column limit for the given viewport `code_width` and `cell_w`,
/// or `None` when wrapping is disabled.
#[must_use]
pub fn effective_wrap_columns(mode: WordWrapMode, code_width: f32, cell_w: f32) -> Option<u32> {
    match mode {
        WordWrapMode::Off => None,
        WordWrapMode::Viewport => {
            let cw = cell_w.max(4.0);
            Some((code_width / cw).floor().max(8.0) as u32)
        }
        WordWrapMode::Column(col) => Some(col.max(8)),
    }
}

/// Splits `line_str` into visual [`WrapSegment`]s fitting within `wrap_cols` monospace cells.
/// Reuses `out` to avoid steady-frame heap allocations.
pub fn compute_wrap_segments_into(
    line_str: &str,
    wrap_cols: u32,
    tab_width: u32,
    out: &mut Vec<WrapSegment>,
) {
    out.clear();
    let max_cols = wrap_cols.max(1);
    if line_str.is_empty() {
        out.push(WrapSegment {
            byte_start: 0,
            byte_end: 0,
            char_start: 0,
            char_end: 0,
            start_col: 0,
            cell_len: 0,
        });
        return;
    }

    let mut seg_byte_start = 0_usize;
    let mut seg_char_start = 0_usize;
    let mut seg_start_col = 0_u32;
    let mut col_in_seg = 0_u32;
    let mut abs_col = 0_u32;
    // Last candidate break point *after* a breakable delimiter within the current segment.
    let mut last_break: Option<(usize, usize, u32, u32)> = None; // (byte_end, char_end, abs_col, col_in_seg)

    for (char_idx, (byte_idx, ch)) in line_str.char_indices().enumerate() {
        let w = char_cell_width(ch, abs_col, tab_width);
        let ch_byte_end = byte_idx + ch.len_utf8();

        if col_in_seg > 0 && col_in_seg + w > max_cols {
            if let Some((brk_b, brk_c, brk_abs_col, brk_seg_col)) = last_break.take()
                && brk_b > seg_byte_start
            {
                out.push(WrapSegment {
                    byte_start: seg_byte_start,
                    byte_end: brk_b,
                    char_start: seg_char_start,
                    char_end: brk_c,
                    start_col: seg_start_col,
                    cell_len: brk_seg_col,
                });
                seg_byte_start = brk_b;
                seg_char_start = brk_c;
                seg_start_col = brk_abs_col;
                col_in_seg = abs_col.saturating_sub(brk_abs_col);
            } else {
                out.push(WrapSegment {
                    byte_start: seg_byte_start,
                    byte_end: byte_idx,
                    char_start: seg_char_start,
                    char_end: char_idx,
                    start_col: seg_start_col,
                    cell_len: col_in_seg,
                });
                seg_byte_start = byte_idx;
                seg_char_start = char_idx;
                seg_start_col = abs_col;
                col_in_seg = 0;
            }
        }

        abs_col += w;
        col_in_seg += w;
        if is_wrap_break_char(ch) {
            last_break = Some((ch_byte_end, char_idx + 1, abs_col, col_in_seg));
        }
    }

    let total_chars = line_str.chars().count();
    out.push(WrapSegment {
        byte_start: seg_byte_start,
        byte_end: line_str.len(),
        char_start: seg_char_start,
        char_end: total_chars,
        start_col: seg_start_col,
        cell_len: col_in_seg,
    });
}

#[inline]
const fn is_wrap_break_char(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | '-' | '/' | ',' | ';')
}

/// Maps a char offset inside `line_str` to `(sub_row, col_in_sub_row)`.
pub fn physical_to_visual_in_line(
    line_str: &str,
    char_offset: usize,
    wrap_cols: u32,
    tab_width: u32,
    scratch: &mut Vec<WrapSegment>,
) -> (u32, u32) {
    compute_wrap_segments_into(line_str, wrap_cols, tab_width, scratch);
    let clamped = char_offset.min(line_str.chars().count());
    let seg_idx = scratch
        .iter()
        .position(|s| clamped < s.char_end)
        .unwrap_or_else(|| scratch.len().saturating_sub(1));
    let seg = scratch[seg_idx];
    let slice = &line_str[seg.byte_start..seg.byte_end];
    let rel = clamped.saturating_sub(seg.char_start);
    let mut col = seg.start_col;
    let mut visual_col = 0_u32;
    for (i, ch) in slice.chars().enumerate() {
        if i >= rel {
            break;
        }
        let w = char_cell_width(ch, col, tab_width);
        col += w;
        visual_col += w;
    }
    (seg_idx as u32, visual_col)
}

/// Maps `(sub_row, target_col)` within `line_str` to a char offset relative to line start.
pub fn visual_to_physical_in_line(
    line_str: &str,
    sub_row: u32,
    target_col: u32,
    wrap_cols: u32,
    tab_width: u32,
    scratch: &mut Vec<WrapSegment>,
) -> usize {
    compute_wrap_segments_into(line_str, wrap_cols, tab_width, scratch);
    let seg_idx = (sub_row as usize).min(scratch.len().saturating_sub(1));
    let seg = scratch[seg_idx];
    let slice = &line_str[seg.byte_start..seg.byte_end];
    let mut abs_col = seg.start_col;
    let mut seg_col = 0_u32;
    let mut offset = 0_usize;
    for ch in slice.chars() {
        let w = char_cell_width(ch, abs_col, tab_width);
        if seg_col + w > target_col {
            break;
        }
        abs_col += w;
        seg_col += w;
        offset += 1;
    }
    seg.char_start + offset
}

/// Returns total visual rows occupied by `buf` with `hidden_ranges` collapsed and soft wrapping active.
#[must_use]
pub fn total_visual_rows_for_buffer(
    buf: &TextBuffer,
    hidden_ranges: &[(u32, u32)],
    wrap_cols: u32,
    tab_width: u32,
) -> u32 {
    let line_count = buf.line_count().max(1);
    let mut scratch = Vec::new();
    let mut total = 0_u32;
    for line in 0..line_count {
        if is_line_hidden(line, hidden_ranges) {
            continue;
        }
        let line_cow = buf.line_cow_without_newline(line);
        compute_wrap_segments_into(line_cow.as_ref(), wrap_cols, tab_width, &mut scratch);
        total = total.saturating_add(scratch.len() as u32);
    }
    total.max(1)
}

/// Maps a wrapped 0-based `visual_row` and `target_col` to `(physical_line, char_idx)`.
#[must_use]
pub fn visual_row_to_buffer_pos(
    buf: &TextBuffer,
    hidden_ranges: &[(u32, u32)],
    visual_row: u32,
    target_col: u32,
    wrap_cols: u32,
    tab_width: u32,
) -> (u32, usize) {
    wrapped_hit(buf, hidden_ranges, visual_row, target_col, wrap_cols, tab_width).0
}

// Only the first segment paints a gutter glyph. Past EOF the caret still clamps.
pub(super) fn wrapped_hit(
    buf: &TextBuffer,
    hidden_ranges: &[(u32, u32)],
    visual_row: u32,
    target_col: u32,
    wrap_cols: u32,
    tab_width: u32,
) -> ((u32, usize), bool) {
    let line_count = buf.line_count().max(1);
    let mut scratch = Vec::new();
    let mut cur_row = 0_u32;
    let mut last_visible_line = 0_u32;
    for line in 0..line_count {
        if is_line_hidden(line, hidden_ranges) {
            continue;
        }
        last_visible_line = line;
        let line_cow = buf.line_cow_without_newline(line);
        compute_wrap_segments_into(line_cow.as_ref(), wrap_cols, tab_width, &mut scratch);
        let seg_count = scratch.len() as u32;
        if visual_row < cur_row + seg_count {
            let sub_row = visual_row - cur_row;
            let char_off = visual_to_physical_in_line(
                line_cow.as_ref(),
                sub_row,
                target_col,
                wrap_cols,
                tab_width,
                &mut scratch,
            );
            let line_start = buf.rope().line_to_char(line as usize);
            return ((line, line_start + char_off), sub_row == 0);
        }
        cur_row = cur_row.saturating_add(seg_count);
    }
    let line_cow = buf.line_cow_without_newline(last_visible_line);
    let line_start = buf.rope().line_to_char(last_visible_line as usize);
    ((last_visible_line, line_start + line_cow.chars().count()), false)
}

impl super::EditorLayout {
    /// Resolve a buffer position to its visible row and cell, falling back to the fold header.
    pub(crate) fn navigation_position(
        &self,
        buf: &TextBuffer,
        index: usize,
        hidden: &[(u32, u32)],
        width: f32,
        opts: &super::EditorRenderOptions,
    ) -> (u32, u32, u32) {
        let target = buf.rope().char_to_line(index) as u32;
        let line = hidden.iter().find(|&&(a, b)| (a..=b).contains(&target))
            .map_or(target, |&(a, _)| a.saturating_sub(1));
        let start = buf.rope().line_to_char(line as usize);
        let index = if line == target { index } else { start };
        let (row, col) = if let Some(cols) = effective_wrap_columns(
            opts.word_wrap, self.code_width(width, opts), self.cell_w,
        ) {
            buffer_pos_to_visual_row(buf, hidden, line, index - start, cols, opts.tab_width)
        } else {
            let row = super::buffer_line_to_display_row(line, hidden).unwrap_or(line);
            let col = buf.rope().slice(start..index).chars()
                .fold(0, |x, ch| x + char_cell_width(ch, x, opts.tab_width));
            (row, col)
        };
        (line, row, col)
    }
}

/// Maps `(physical_line, char_offset_in_line)` to `(visual_row, col_in_sub_row)`.
#[must_use]
pub fn buffer_pos_to_visual_row(
    buf: &TextBuffer,
    hidden_ranges: &[(u32, u32)],
    target_line: u32,
    char_offset_in_line: usize,
    wrap_cols: u32,
    tab_width: u32,
) -> (u32, u32) {
    let mut scratch = Vec::new();
    let mut cur_row = 0_u32;
    for line in 0..target_line {
        if is_line_hidden(line, hidden_ranges) {
            continue;
        }
        let line_cow = buf.line_cow_without_newline(line);
        compute_wrap_segments_into(line_cow.as_ref(), wrap_cols, tab_width, &mut scratch);
        cur_row = cur_row.saturating_add(scratch.len() as u32);
    }
    let line_cow = buf.line_cow_without_newline(target_line);
    let (sub_row, vis_col) = physical_to_visual_in_line(
        line_cow.as_ref(),
        char_offset_in_line,
        wrap_cols,
        tab_width,
        &mut scratch,
    );
    (cur_row.saturating_add(sub_row), vis_col)
}

/// Moves the primary cursor one visual row up or down under soft word wrap.
#[must_use]
pub fn move_cursor_visual_vertical(
    buf: &TextBuffer,
    hidden_ranges: &[(u32, u32)],
    wrap_cols: u32,
    tab_width: u32,
    down: bool,
) -> usize {
    let head = buf.selections().primary().head;
    let pt = buf.char_to_point(head);
    let line_start = buf.rope().line_to_char(pt.line as usize);
    let off = head.saturating_sub(line_start);
    let (vis_row, vis_col) =
        buffer_pos_to_visual_row(buf, hidden_ranges, pt.line, off, wrap_cols, tab_width);
    let target_row = if down {
        vis_row.saturating_add(1)
    } else {
        vis_row.saturating_sub(1)
    };
    let (_, next_char) =
        visual_row_to_buffer_pos(buf, hidden_ranges, target_row, vis_col, wrap_cols, tab_width);
    next_char
}

#[inline]
pub(crate) fn is_line_hidden(line: u32, hidden_ranges: &[(u32, u32)]) -> bool {
    hidden_ranges.iter().any(|&(s, e)| line >= s && line <= e)
}
