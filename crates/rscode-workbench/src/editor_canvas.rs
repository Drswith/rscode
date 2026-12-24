//! Pure-CPU `Frame::cell_*` code editor viewport, gutter, hit-testing, and IME caret geometry.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use cpui::{Color, Rect};
use cpui_render::{Font, Frame, LineCap, LineJoin, Path, StrokeStyle};
use lsp_types::{Diagnostic, DiagnosticSeverity};
use rscode_core::{BufferId, LineDiffMark, Selection, TextBuffer};
use rscode_lsp::{PositionEncoding, lsp_position_to_char_idx};
use rscode_syntax::{FoldRange, HighlightSpan, SyntaxSnapshot};
use rscode_theme::{Rgba8, ThemePackage};

use crate::to_cpui_color;

/// Monospace font size used in the pure-CPU editor viewport (logical pixels).
pub const EDITOR_FONT_SIZE: f32 = 13.0;
/// Line height of every row in the pure-CPU editor viewport (logical pixels).
pub const EDITOR_LINE_HEIGHT: f32 = 20.0;
/// Top padding inside the editor viewport before line 0 (logical pixels).
pub const EDITOR_PAD_TOP: f32 = 6.0;
/// Left padding before the gutter line-diff bar (logical pixels).
pub const GUTTER_PAD_LEFT: f32 = 6.0;
/// Width of the Git/saved line-diff bar inside the gutter (logical pixels).
pub const GUTTER_DIFF_W: f32 = 3.0;
/// Width of the fold chevron slot inside the gutter (logical pixels).
pub const GUTTER_FOLD_W: f32 = 14.0;
/// Horizontal padding between line numbers and the code grid (logical pixels).
pub const GUTTER_PAD_RIGHT: f32 = 8.0;
/// Padding between the gutter divider and column 0 of the code grid (logical pixels).
pub const CODE_PAD_LEFT: f32 = 6.0;
/// Default visual tab stop width in cells.
pub const EDITOR_TAB_WIDTH: u32 = 4;

/// Computed horizontal geometry of an editor viewport's gutter and code area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorLayout {
    /// Width of one ASCII monospace cell in logical pixels.
    pub cell_w: f32,
    /// Total width of the left gutter (diff bar + line numbers + fold chevron).
    pub gutter_w: f32,
    /// X offset where line numbers end (right-aligned edge).
    pub line_num_right_x: f32,
    /// X offset of the 3px Git/saved line-diff indicator bar.
    pub diff_bar_x: f32,
    /// X offset of the fold chevron slot (`▾` / `▸`).
    pub fold_x: f32,
    /// X offset where column 0 of code begins (before subtracting `scroll_x`).
    pub code_origin_x: f32,
    /// Vertical line height in logical pixels.
    pub line_h: f32,
    /// Top padding in logical pixels.
    pub pad_top: f32,
}

impl EditorLayout {
    /// Computes gutter and code grid geometry for a buffer with `line_count` lines.
    #[must_use]
    pub fn compute(line_count: u32, cell_w: f32) -> Self {
        let cell_w = cell_w.max(4.0);
        let digits = line_count.max(1).ilog10() + 1;
        let line_num_cols = digits.max(3);
        let line_num_w = line_num_cols as f32 * cell_w;
        let diff_bar_x = GUTTER_PAD_LEFT;
        let line_num_right_x = diff_bar_x + GUTTER_DIFF_W + 6.0 + line_num_w;
        let fold_x = line_num_right_x + 4.0;
        let gutter_w = fold_x + GUTTER_FOLD_W + GUTTER_PAD_RIGHT;
        Self {
            cell_w,
            gutter_w,
            line_num_right_x,
            diff_bar_x,
            fold_x,
            code_origin_x: gutter_w + CODE_PAD_LEFT,
            line_h: EDITOR_LINE_HEIGHT,
            pad_top: EDITOR_PAD_TOP,
        }
    }
}

/// Per-frame paint snapshot stored by `App::ui()` for `App::paint(tag, ...)`.
#[derive(Clone, Debug)]
pub struct EditorPaintSnapshot {
    /// Target open buffer identifier.
    pub buffer_id: BufferId,
    /// Owning tab identifier (indexes scroll/fold state).
    pub tab_id: u64,
    /// Owning leaf editor group identifier.
    pub group_id: u64,
    /// Whether this leaf editor group is the active group.
    pub is_group_active: bool,
    /// Whether this editor canvas owns keyboard focus.
    pub is_editor_focused: bool,
    /// Horizontal scroll offset in logical pixels.
    pub scroll_x: f32,
    /// Vertical scroll offset in logical pixels.
    pub scroll_y: f32,
    /// Active IME preedit text (empty when not composing).
    pub preedit: String,
    /// Active IME cursor byte range within `preedit`.
    pub preedit_cursor: Option<Range<usize>>,
    /// Cached sorted char-offset find match ranges when the Find widget is open.
    pub find_matches: Option<Arc<Vec<Range<usize>>>>,
    /// Index of the active find match inside `find_matches`.
    pub active_find_match: usize,
    /// Cached window-space rect of the editor canvas from the previous layout.
    pub last_rect: Rect,
}

/// Result of hit-testing a local canvas point `(local_x, local_y)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorHitTarget {
    /// Pointer landed on a gutter fold chevron for 0-based `line`.
    FoldChevron {
        /// Zero-based buffer line owning the fold range.
        line: u32,
    },
    /// Pointer landed inside the code grid or line-number gutter.
    Text {
        /// Char offset inside the `TextBuffer`.
        char_idx: usize,
    },
}

/// Returns `true` for East Asian wide / fullwidth characters occupying 2 monospace cells.
#[must_use]
pub const fn is_wide_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

/// Returns the monospace cell width (`1` or `2`, or tab stop distance) of a character.
#[must_use]
pub const fn char_cell_width(c: char, col: u32, tab_width: u32) -> u32 {
    if c == '\t' {
        let tw = if tab_width == 0 { 4 } else { tab_width };
        tw - (col % tw)
    } else if is_wide_cjk_char(c) {
        2
    } else {
        1
    }
}

/// Computes the visual cell width of a UTF-8 string starting at column `start_col`.
#[must_use]
pub fn string_cell_width(text: &str, start_col: u32, tab_width: u32) -> u32 {
    let mut col = start_col;
    for c in text.chars() {
        col += char_cell_width(c, col, tab_width);
    }
    col - start_col
}

/// Computes the 0-based visual cell column of `char_idx` within its line (accounting for tabs and CJK).
#[must_use]
pub fn visual_cell_col_of_char(buf: &TextBuffer, char_idx: usize, tab_width: u32) -> (u32, u32) {
    let pt = buf.char_to_point(char_idx);
    let line_start = buf.rope().line_to_char(pt.line as usize);
    let line_str = buf.line_cow_without_newline(pt.line);
    let target_chars = char_idx.saturating_sub(line_start);
    let mut col = 0_u32;
    for (i, c) in line_str.chars().enumerate() {
        if i >= target_chars {
            break;
        }
        col += char_cell_width(c, col, tab_width);
    }
    (pt.line, col)
}

/// Builds sorted, merged hidden 0-based line ranges into `out` without reallocating.
pub fn hidden_ranges_into(
    folds: &[FoldRange],
    folded_starts: &BTreeSet<u32>,
    out: &mut Vec<(u32, u32)>,
) {
    out.clear();
    if folded_starts.is_empty() || folds.is_empty() {
        return;
    }
    for fold in folds {
        if folded_starts.contains(&fold.start_line) && fold.end_line > fold.start_line {
            out.push((fold.start_line + 1, fold.end_line));
        }
    }
    if out.len() <= 1 {
        return;
    }
    out.sort_unstable();
    let mut write_idx = 0_usize;
    for read_idx in 1..out.len() {
        let (s, e) = out[read_idx];
        if s <= out[write_idx].1.saturating_add(1) {
            out[write_idx].1 = out[write_idx].1.max(e);
        } else {
            write_idx += 1;
            out[write_idx] = (s, e);
        }
    }
    out.truncate(write_idx + 1);
}

/// Builds sorted, merged hidden 0-based line ranges `(first_hidden, last_hidden)` from collapsed folds.
#[must_use]
pub fn hidden_ranges_from_folds(
    folds: &[FoldRange],
    folded_starts: &BTreeSet<u32>,
) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    hidden_ranges_into(folds, folded_starts, &mut out);
    out
}

/// Maps a 0-based visual display row (after collapsing folds) to a 0-based buffer line.
///
/// Runs in `O(1)` when `hidden_ranges` is empty and `O(active_folds)` otherwise.
#[must_use]
pub fn display_row_to_buffer_line(
    display_row: u32,
    line_count: u32,
    hidden_ranges: &[(u32, u32)],
) -> Option<u32> {
    if line_count == 0 {
        return None;
    }
    if hidden_ranges.is_empty() {
        return (display_row < line_count).then_some(display_row);
    }
    let mut target = display_row;
    for &(s, e) in hidden_ranges {
        if target < s {
            break;
        }
        let span = e.saturating_sub(s).saturating_add(1);
        target = target.saturating_add(span);
    }
    (target < line_count).then_some(target)
}

/// Maps a 0-based buffer line to its 0-based visual display row (skipping hidden lines).
///
/// Returns `None` if `line` itself lies inside a collapsed fold region.
#[must_use]
pub fn buffer_line_to_display_row(line: u32, hidden_ranges: &[(u32, u32)]) -> Option<u32> {
    if hidden_ranges.is_empty() {
        return Some(line);
    }
    let mut hidden_before = 0_u32;
    for &(s, e) in hidden_ranges {
        if line < s {
            break;
        }
        if line <= e {
            return None;
        }
        hidden_before = hidden_before.saturating_add(e - s + 1);
    }
    Some(line.saturating_sub(hidden_before))
}

/// Returns total visible display rows after subtracting collapsed fold regions.
#[must_use]
pub fn total_display_rows(line_count: u32, hidden_ranges: &[(u32, u32)]) -> u32 {
    let hidden: u32 = hidden_ranges
        .iter()
        .map(|&(s, e)| {
            if s >= line_count {
                0
            } else {
                e.min(line_count - 1).saturating_sub(s).saturating_add(1)
            }
        })
        .sum();
    line_count.saturating_sub(hidden).max(1)
}

/// Collects up to `max_rows` visible 0-based buffer lines into `out` without reallocating.
pub fn collect_visible_lines_into(
    first_display_row: u32,
    max_rows: usize,
    line_count: u32,
    hidden_ranges: &[(u32, u32)],
    out: &mut Vec<(u32, u32)>,
) {
    out.clear();
    let Some(mut line) = display_row_to_buffer_line(first_display_row, line_count, hidden_ranges)
    else {
        return;
    };
    let mut range_idx = hidden_ranges.partition_point(|&(_, e)| e < line);
    for row_offset in 0..max_rows {
        while range_idx < hidden_ranges.len() && line >= hidden_ranges[range_idx].0 {
            if line <= hidden_ranges[range_idx].1 {
                line = hidden_ranges[range_idx].1.saturating_add(1);
            }
            range_idx += 1;
        }
        if line >= line_count {
            break;
        }
        out.push((first_display_row + row_offset as u32, line));
        line = line.saturating_add(1);
    }
}

/// Collects up to `max_rows` visible 0-based buffer lines starting at `first_display_row`.
#[must_use]
pub fn collect_visible_lines(
    first_display_row: u32,
    max_rows: usize,
    line_count: u32,
    hidden_ranges: &[(u32, u32)],
) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(max_rows);
    collect_visible_lines_into(first_display_row, max_rows, line_count, hidden_ranges, &mut out);
    out
}

/// Computes the caret rectangle in local `custom_area` coordinates, accounting for
/// gutter width, `(scroll_x, scroll_y)`, collapsed folds, and active IME preedit offset.
#[must_use]
pub fn compute_ime_caret_local_rect(
    buf: &TextBuffer,
    layout: &EditorLayout,
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    preedit: &str,
    preedit_cursor: Option<Range<usize>>,
) -> Rect {
    let primary = buf.selections().primary();
    let (line, col) = visual_cell_col_of_char(buf, primary.head, EDITOR_TAB_WIDTH);
    let display_row = buffer_line_to_display_row(line, hidden_ranges).unwrap_or(0);
    let preedit_prefix = if preedit.is_empty() {
        ""
    } else if let Some(cursor) = preedit_cursor {
        let end = cursor.start.min(preedit.len());
        if preedit.is_char_boundary(end) {
            &preedit[..end]
        } else {
            preedit
        }
    } else {
        preedit
    };
    let preedit_cells = string_cell_width(preedit_prefix, col, EDITOR_TAB_WIDTH);
    let x = layout.code_origin_x + (col + preedit_cells) as f32 * layout.cell_w - scroll_x;
    let y = layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
    Rect::new(x, y, 2.0, layout.line_h)
}

/// Hit-tests a local canvas coordinate `(local_x, local_y)` against gutter folds and the code grid.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn hit_test_editor_point(
    buf: &TextBuffer,
    layout: &EditorLayout,
    folds: &[FoldRange],
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    local_x: f32,
    local_y: f32,
) -> EditorHitTarget {
    let line_count = buf.line_count().max(1);
    let rel_y = (local_y - layout.pad_top + scroll_y).max(0.0);
    let display_row = (rel_y / layout.line_h).floor() as u32;
    let max_row = total_display_rows(line_count, hidden_ranges).saturating_sub(1);
    let line = display_row_to_buffer_line(display_row.min(max_row), line_count, hidden_ranges)
        .unwrap_or(line_count - 1);

    if local_x >= layout.fold_x
        && local_x < layout.fold_x + GUTTER_FOLD_W
        && folds.iter().any(|f| f.start_line == line)
    {
        return EditorHitTarget::FoldChevron { line };
    }

    let rel_x = (local_x - layout.code_origin_x + scroll_x).max(0.0);
    let target_cell = (rel_x / layout.cell_w + 0.35).floor().max(0.0) as u32;
    let line_str = buf.line_cow_without_newline(line);
    let line_start = buf.rope().line_to_char(line as usize);
    let mut col = 0_u32;
    let mut char_offset = 0_usize;
    for c in line_str.chars() {
        let w = char_cell_width(c, col, EDITOR_TAB_WIDTH);
        if col + w > target_cell {
            break;
        }
        col += w;
        char_offset += 1;
    }
    EditorHitTarget::Text {
        char_idx: line_start + char_offset,
    }
}

/// Checks whether a byte slice consists exclusively of ASCII multi-char operator symbols
/// eligible for ligature shaping (`->`, `=>`, `::`, `==`, `!=`, `<=`, `>=`, etc.).
fn is_ligature_candidate(slice: &str) -> bool {
    if slice.len() < 2 || !slice.is_ascii() {
        return false;
    }
    matches!(
        slice,
        "->" | "=>" | "::" | "==" | "!=" | "<=" | ">=" | "===" | "!==" | "<<=" | ">>="
    ) || slice
        .bytes()
        .all(|b| matches!(b, b'-' | b'=' | b'>' | b'<' | b'!' | b':' | b'&' | b'|'))
}

/// Draws a single line segment `[byte_start..byte_end]` strictly clipped to `[min_col..max_col]`
/// using `cell_ascii_run`, `cell_ligatures` (with fallback), and `cell_char` for CJK/non-ASCII.
#[allow(clippy::too_many_arguments)]
fn draw_styled_segment(
    frame: &mut Frame<'_>,
    font: Font,
    (code_x0, baseline): (f32, f32),
    cell_w: f32,
    seg: &str,
    col: &mut u32,
    min_col: u32,
    max_col: u32,
    color: Color,
    clip: Rect,
) {
    if seg.is_empty() {
        return;
    }
    if seg.is_ascii() {
        // Fast path for pure ASCII: no UTF-8 decoding or width table lookups needed except `\t`.
        if !seg.as_bytes().contains(&b'\t') {
            let len = seg.len() as u32;
            let start_col = *col;
            let end_col = start_col + len;
            *col = end_col;
            if end_col <= min_col || start_col >= max_col {
                return;
            }
            let trim_left = min_col.saturating_sub(start_col) as usize;
            let trim_right = end_col.saturating_sub(max_col) as usize;
            let slice_end = seg.len().saturating_sub(trim_right);
            if trim_left >= slice_end {
                return;
            }
            let visible = &seg[trim_left..slice_end];
            let draw_x = code_x0 + (start_col + trim_left as u32) as f32 * cell_w;
            if is_ligature_candidate(visible)
                && frame.cell_ligatures(font, (draw_x, baseline), cell_w, visible, color, clip)
            {
                return;
            }
            frame.cell_ascii_run(font, (draw_x, baseline), cell_w, visible, color, clip);
            return;
        }
        // ASCII containing tabs: split on `\t`.
        for part in seg.split_inclusive('\t') {
            if let Some(prefix) = part.strip_suffix('\t') {
                if !prefix.is_empty() {
                    draw_styled_segment(
                        frame, font, (code_x0, baseline), cell_w, prefix, col, min_col, max_col,
                        color, clip,
                    );
                }
                *col += char_cell_width('\t', *col, EDITOR_TAB_WIDTH);
            } else {
                draw_styled_segment(
                    frame, font, (code_x0, baseline), cell_w, part, col, min_col, max_col, color,
                    clip,
                );
            }
        }
        return;
    }

    // Mixed ASCII + CJK/Unicode path.
    let mut ascii_start: Option<(usize, u32)> = None;
    for (byte_idx, c) in seg.char_indices() {
        if c.is_ascii() && c != '\t' {
            if ascii_start.is_none() {
                ascii_start = Some((byte_idx, *col));
            }
            *col += 1;
            continue;
        }
        if let Some((start_b, start_c)) = ascii_start.take() {
            let run = &seg[start_b..byte_idx];
            let mut tmp_col = start_c;
            draw_styled_segment(
                frame,
                font,
                (code_x0, baseline),
                cell_w,
                run,
                &mut tmp_col,
                min_col,
                max_col,
                color,
                clip,
            );
        }
        let w = char_cell_width(c, *col, EDITOR_TAB_WIDTH);
        if c != '\t' && *col + w > min_col && *col < max_col {
            let draw_x = code_x0 + *col as f32 * cell_w;
            if w > 1 || c.is_ascii() {
                frame.cell_char(font, (draw_x, baseline), cell_w, w as usize, c, color, clip);
            } else {
                let mut buf = [0_u8; 4];
                let s = c.encode_utf8(&mut buf);
                frame.cell_text(font, (draw_x, baseline), cell_w, 1, s, color, clip);
            }
        }
        *col += w;
    }
    if let Some((start_b, start_c)) = ascii_start {
        let run = &seg[start_b..];
        let mut tmp_col = start_c;
        draw_styled_segment(
            frame,
            font,
            (code_x0, baseline),
            cell_w,
            run,
            &mut tmp_col,
            min_col,
            max_col,
            color,
            clip,
        );
    }
}

/// Paints a single visible editor line merged with sorted non-overlapping `HighlightSpan`s.
#[allow(clippy::too_many_arguments)]
fn draw_highlighted_line(
    frame: &mut Frame<'_>,
    base_font: Font,
    theme: &ThemePackage,
    default_fg: Color,
    (code_x0, baseline): (f32, f32),
    cell_w: f32,
    line_str: &str,
    spans: &[HighlightSpan],
    min_col: u32,
    max_col: u32,
    clip: Rect,
) {
    if line_str.is_empty() {
        return;
    }
    let len = line_str.len();
    let mut cursor = 0_usize;
    let mut col = 0_u32;

    if spans.is_empty() {
        draw_styled_segment(
            frame, base_font, (code_x0, baseline), cell_w, line_str, &mut col, min_col, max_col,
            default_fg, clip,
        );
        return;
    }

    for span in spans {
        if col >= max_col {
            break;
        }
        let s = span.byte_range.start.min(len);
        let e = span.byte_range.end.min(len);
        if s >= e || !line_str.is_char_boundary(s) || !line_str.is_char_boundary(e) {
            continue;
        }
        if s > cursor && line_str.is_char_boundary(cursor) {
            draw_styled_segment(
                frame,
                base_font,
                (code_x0, baseline),
                cell_w,
                &line_str[cursor..s],
                &mut col,
                min_col,
                max_col,
                default_fg,
                clip,
            );
        }
        let style = theme.style_for(span.style_id);
        let color = style.fg.map_or(default_fg, to_cpui_color);
        let mut font = base_font;
        if style.bold {
            font = font.bold();
        }
        if style.italic {
            font = font.italic();
        }
        draw_styled_segment(
            frame,
            font,
            (code_x0, baseline),
            cell_w,
            &line_str[s..e],
            &mut col,
            min_col,
            max_col,
            color,
            clip,
        );
        cursor = e;
    }

    if cursor < len && col < max_col && line_str.is_char_boundary(cursor) {
        draw_styled_segment(
            frame,
            base_font,
            (code_x0, baseline),
            cell_w,
            &line_str[cursor..len],
            &mut col,
            min_col,
            max_col,
            default_fg,
            clip,
        );
    }
}

/// Converts a char range `[start, end)` intersecting `line` into visual `(x0, x1)` relative to `code_x0`.
fn char_range_x_on_line(
    buf: &TextBuffer,
    line: u32,
    line_str: &str,
    range_start: usize,
    range_end: usize,
    cell_w: f32,
) -> Option<(f32, f32)> {
    let line_start = buf.rope().line_to_char(line as usize);
    let line_len_chars = line_str.chars().count();
    let line_end = line_start + line_len_chars;
    let s = range_start.max(line_start);
    let e = range_end.min(line_end);
    if s > line_end || e < line_start {
        return None;
    }
    if s == e {
        return None;
    }
    let rel_s = s - line_start;
    let rel_e = e - line_start;
    let mut col = 0_u32;
    let mut x0 = 0.0_f32;
    let mut x1 = 0.0_f32;
    let mut got_s = false;
    for (i, c) in line_str.chars().enumerate() {
        if i == rel_s {
            x0 = col as f32 * cell_w;
            got_s = true;
        }
        if i == rel_e {
            x1 = col as f32 * cell_w;
            break;
        }
        col += char_cell_width(c, col, EDITOR_TAB_WIDTH);
    }
    if !got_s {
        x0 = col as f32 * cell_w;
    }
    if rel_e >= line_len_chars {
        x1 = col as f32 * cell_w;
    }
    if x1 <= x0 {
        return None;
    }
    Some((x0, x1))
}

fn draw_rect_outline(frame: &mut Frame<'_>, rect: Rect, color: Color) {
    frame.rect(Rect::new(rect.x, rect.y, rect.w, 1.0), color);
    frame.rect(Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0), color);
    frame.rect(Rect::new(rect.x, rect.y, 1.0, rect.h), color);
    frame.rect(Rect::new(rect.x + rect.w - 1.0, rect.y, 1.0, rect.h), color);
}

fn right_aligned_ascii_digits(buf: &mut [u8; 16], mut value: u32) -> &str {
    if value == 0 {
        buf[15] = b'0';
        return std::str::from_utf8(&buf[15..]).unwrap_or("0");
    }
    let mut idx = 16_usize;
    while value > 0 && idx > 0 {
        idx -= 1;
        buf[idx] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    std::str::from_utf8(&buf[idx..]).unwrap_or("0")
}

/// Paints the full pure-CPU code editor viewport in strict `O(visible_rows)` time.
///
/// Returns the measured monospace cell width so hit-testing and IME caret placement stay exact.
#[allow(clippy::too_many_arguments)]
pub fn paint_editor_viewport(
    frame: &mut Frame<'_>,
    rect: Rect,
    buf: &TextBuffer,
    syntax: &SyntaxSnapshot,
    gutter_diff: &[(u32, LineDiffMark)],
    folded_starts: &BTreeSet<u32>,
    theme: &ThemePackage,
    snap: &EditorPaintSnapshot,
) -> f32 {
    let mut visible_lines_buf = Vec::new();
    let mut hidden_ranges_buf = Vec::new();
    let mut squiggle_path = Path::new();
    paint_editor_viewport_with_buf(
        frame,
        rect,
        buf,
        syntax,
        gutter_diff,
        &[],
        PositionEncoding::Utf16,
        folded_starts,
        theme,
        snap,
        &mut visible_lines_buf,
        &mut hidden_ranges_buf,
        &mut squiggle_path,
    )
}

/// Zero-allocation variant of [`paint_editor_viewport`] reusing caller-owned scratch buffers.
#[allow(clippy::too_many_arguments)]
pub fn paint_editor_viewport_with_buf(
    frame: &mut Frame<'_>,
    rect: Rect,
    buf: &TextBuffer,
    syntax: &SyntaxSnapshot,
    gutter_diff: &[(u32, LineDiffMark)],
    diagnostics: &[Diagnostic],
    diag_encoding: PositionEncoding,
    folded_starts: &BTreeSet<u32>,
    theme: &ThemePackage,
    snap: &EditorPaintSnapshot,
    visible_lines: &mut Vec<(u32, u32)>,
    hidden_ranges: &mut Vec<(u32, u32)>,
    squiggle_path: &mut Path,
) -> f32 {
    let colors = &theme.colors;
    let editor_bg = to_cpui_color(colors.editor_bg);
    let editor_fg = to_cpui_color(colors.editor_fg);
    let line_hi = to_cpui_color(colors.editor_line_highlight_bg);
    let sel_bg = to_cpui_color(colors.editor_selection_bg);
    let cursor_fg = to_cpui_color(colors.editor_cursor_fg);
    let gutter_fg = to_cpui_color(colors.editor_line_number_fg);
    let gutter_active_fg = to_cpui_color(colors.editor_line_number_active_fg);
    let indent_guide_color = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xFFFFFF1C)
    } else {
        Rgba8::rgba(0x00000018)
    });
    let bracket_color = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0x88888888)
    } else {
        Rgba8::rgba(0x0066B866)
    });
    let find_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0x515C6ACC)
    } else {
        Rgba8::rgba(0xA8AC9488)
    });
    let find_active_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xEA5C00AA)
    } else {
        Rgba8::rgba(0xF89820AA)
    });
    let diff_added = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x487E02)
    } else {
        Rgba8::rgb(0x587C0C)
    });
    let diff_modified = to_cpui_color(colors.activity_bar_active_border);
    let diff_removed = to_cpui_color(colors.editor_error_fg);

    let font = Font::mono(EDITOR_FONT_SIZE);
    let metrics = frame.metrics(font);
    let cell_w = metrics.cell.max(4.0);
    let line_count = buf.line_count().max(1);
    let layout = EditorLayout::compute(line_count, cell_w);
    let baseline_offset = ((layout.line_h + metrics.ascent - metrics.descent) * 0.5).round();

    hidden_ranges_into(&syntax.folds, folded_starts, hidden_ranges);
    let first_display_row = ((snap.scroll_y - layout.pad_top).max(0.0) / layout.line_h).floor() as u32;
    let visible_row_cap = ((rect.h / layout.line_h).ceil() as usize).saturating_add(2);
    collect_visible_lines_into(
        first_display_row,
        visible_row_cap,
        line_count,
        hidden_ranges,
        visible_lines,
    );

    let gutter_clip = Rect::new(rect.x, rect.y, layout.gutter_w.min(rect.w), rect.h);
    let code_x = rect.x + layout.gutter_w;
    let code_w = (rect.w - layout.gutter_w).max(0.0);
    let code_clip = Rect::new(code_x, rect.y, code_w, rect.h);
    let code_origin_x = rect.x + layout.code_origin_x - snap.scroll_x;

    let min_col = ((snap.scroll_x - CODE_PAD_LEFT).max(0.0) / cell_w).floor() as u32;
    let max_col = min_col + ((code_w / cell_w).ceil() as u32).saturating_add(4);

    let primary_sel = buf.selections().primary();
    let primary_line = buf.char_to_point(primary_sel.head).line;
    let selections: &[Selection] = buf.selections().as_slice();
    let matching_brackets = if primary_sel.is_caret() && snap.is_group_active {
        buf.matching_bracket_char(primary_sel.head)
    } else {
        None
    };

    // Binary search window into find_matches intersecting visible lines.
    let (vis_first_char, vis_last_char) = if let (Some(&(_, first_l)), Some(&(_, last_l))) =
        (visible_lines.first(), visible_lines.last())
    {
        let start_c = buf.rope().line_to_char(first_l as usize);
        let end_l_end = buf.rope().line_to_char((last_l as usize + 1).min(buf.rope().len_lines()));
        (start_c, end_l_end)
    } else {
        (0, 0)
    };

    frame.within(rect, |frame| {
        frame.rect(rect, editor_bg);

        if visible_lines.is_empty() {
            return;
        }

        // Subtle vertical separator between gutter and code grid.
        frame.rect(
            Rect::new(
                code_x - 1.0,
                rect.y,
                1.0,
                rect.h,
            ),
            indent_guide_color,
        );

        let mut num_buf = [0_u8; 16];
        for &(display_row, line) in visible_lines.iter() {
            let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - snap.scroll_y;
            if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
                continue;
            }
            let baseline = row_y + baseline_offset;
            let is_active_line = line == primary_line && snap.is_group_active;

            // Active line highlight across both gutter and code area.
            if is_active_line {
                frame.rect(Rect::new(rect.x, row_y, rect.w, layout.line_h), line_hi);
            }

            // ── Gutter ───────────────────────────────────────────────────────
            // 3px Git/saved line-diff bar (binary search sorted diff marks).
            if !gutter_diff.is_empty() {
                let idx = gutter_diff.partition_point(|&(l, _)| l < line);
                if let Some(&(_, mark)) = gutter_diff.get(idx).filter(|&&(l, _)| l == line) {
                    let bar_x = rect.x + layout.diff_bar_x;
                    match mark {
                        LineDiffMark::Added => {
                            frame.rect(
                                Rect::new(bar_x, row_y + 1.0, GUTTER_DIFF_W, layout.line_h - 2.0),
                                diff_added,
                            );
                        }
                        LineDiffMark::Modified => {
                            frame.rect(
                                Rect::new(bar_x, row_y + 1.0, GUTTER_DIFF_W, layout.line_h - 2.0),
                                diff_modified,
                            );
                        }
                        LineDiffMark::RemovedBelow => {
                            frame.rect(
                                Rect::new(
                                    bar_x,
                                    row_y + layout.line_h - 3.0,
                                    GUTTER_DIFF_W + 3.0,
                                    3.0,
                                ),
                                diff_removed,
                            );
                        }
                    }
                }
            }

            // Right-aligned 1-based line number.
            let num_str = right_aligned_ascii_digits(&mut num_buf, line + 1);
            let num_x = rect.x + layout.line_num_right_x - num_str.len() as f32 * cell_w;
            frame.cell_ascii_run(
                font,
                (num_x, baseline),
                cell_w,
                num_str,
                if is_active_line {
                    gutter_active_fg
                } else {
                    gutter_fg
                },
                gutter_clip,
            );

            // Fold chevron on foldable lines.
            if let Some(fold) = syntax
                .folds
                .binary_search_by_key(&line, |f| f.start_line)
                .ok()
                .and_then(|i| syntax.folds.get(i))
            {
                let chevron = if folded_starts.contains(&fold.start_line) {
                    '▸'
                } else {
                    '▾'
                };
                frame.cell_char(
                    font,
                    (rect.x + layout.fold_x, baseline),
                    cell_w,
                    1,
                    chevron,
                    if is_active_line {
                        gutter_active_fg
                    } else {
                        gutter_fg
                    },
                    gutter_clip,
                );
            }

            // ── Code Area ────────────────────────────────────────────────────
            let line_cow = buf.line_cow_without_newline(line);
            let line_str = line_cow.as_ref();

            // Vertical indent guides every `EDITOR_TAB_WIDTH` leading cells.
            if !line_str.is_empty() {
                let mut lead_cells = 0_u32;
                for c in line_str.chars() {
                    if c == ' ' {
                        lead_cells += 1;
                    } else if c == '\t' {
                        lead_cells += char_cell_width('\t', lead_cells, EDITOR_TAB_WIDTH);
                    } else {
                        break;
                    }
                }
                let mut guide_col = EDITOR_TAB_WIDTH;
                while guide_col <= lead_cells {
                    let gx = code_origin_x + guide_col as f32 * cell_w;
                    if gx >= code_clip.x && gx <= code_clip.x + code_clip.w {
                        frame.rect(Rect::new(gx, row_y, 1.0, layout.line_h), indent_guide_color);
                    }
                    guide_col += EDITOR_TAB_WIDTH;
                }
            }

            // Find match highlights intersecting this line.
            if let Some(matches) = &snap.find_matches
                && !matches.is_empty()
            {
                let start_idx = matches.partition_point(|r| r.end <= vis_first_char);
                for (offset, m) in matches[start_idx..].iter().enumerate() {
                    if m.start >= vis_last_char {
                        break;
                    }
                    let match_idx = start_idx + offset;
                    if let Some((x0, x1)) =
                        char_range_x_on_line(buf, line, line_str, m.start, m.end, cell_w)
                    {
                        let rx = code_origin_x + x0;
                        let bg = if match_idx == snap.active_find_match {
                            find_active_bg
                        } else {
                            find_bg
                        };
                        frame.rect_clipped(
                            Rect::new(rx, row_y + 1.0, (x1 - x0).max(2.0), layout.line_h - 2.0),
                            0.0,
                            bg,
                            code_clip,
                        );
                    }
                }
            }

            // Multi-cursor selection highlight rects.
            for sel in selections {
                if sel.is_caret() {
                    continue;
                }
                if let Some((x0, x1)) =
                    char_range_x_on_line(buf, line, line_str, sel.start(), sel.end(), cell_w)
                {
                    frame.rect_clipped(
                        Rect::new(code_origin_x + x0, row_y, x1 - x0, layout.line_h),
                        0.0,
                        sel_bg,
                        code_clip,
                    );
                }
            }

            // Matching bracket highlight outlines.
            if let Some((b1, b2)) = matching_brackets {
                for b_char in [b1, b2] {
                    if let Some((x0, x1)) =
                        char_range_x_on_line(buf, line, line_str, b_char, b_char + 1, cell_w)
                    {
                        let br = Rect::new(
                            code_origin_x + x0,
                            row_y + 1.0,
                            (x1 - x0).max(cell_w),
                            layout.line_h - 2.0,
                        );
                        if br.x + br.w >= code_clip.x && br.x <= code_clip.x + code_clip.w {
                            draw_rect_outline(frame, br, bracket_color);
                        }
                    }
                }
            }

            // Syntax-colored line text via O(1) ThemePackage::style_for.
            let spans = syntax
                .line_highlights
                .get(line as usize)
                .map_or(&[][..], Vec::as_slice);
            draw_highlighted_line(
                frame,
                font,
                theme,
                editor_fg,
                (code_origin_x, baseline),
                cell_w,
                line_str,
                spans,
                min_col,
                max_col,
                code_clip,
            );

            // Pure-CPU anti-aliased wavy diagnostic squiggles (`M4-AC3`).
            if !diagnostics.is_empty() {
                draw_line_diagnostic_squiggles(
                    frame,
                    squiggle_path,
                    buf,
                    line,
                    line_str,
                    diagnostics,
                    diag_encoding,
                    code_origin_x,
                    row_y,
                    layout.line_h,
                    cell_w,
                    theme,
                    code_clip,
                );
            }

            // Collapsed fold ellipsis pill `...`.
            if folded_starts.contains(&line) {
                let end_col = string_cell_width(line_str, 0, EDITOR_TAB_WIDTH);
                let ex = code_origin_x + (end_col + 1) as f32 * cell_w;
                frame.rect_clipped(
                    Rect::new(ex - 2.0, row_y + 2.0, cell_w * 3.0 + 4.0, layout.line_h - 4.0),
                    0.0,
                    sel_bg,
                    code_clip,
                );
                frame.cell_ascii_run(
                    font,
                    (ex, baseline),
                    cell_w,
                    "...",
                    gutter_active_fg,
                    code_clip,
                );
            }
        }

        // ── Carets & Active IME Preedit ──────────────────────────────────────
        if snap.is_group_active {
            for sel in selections {
                let (c_line, c_col) = visual_cell_col_of_char(buf, sel.head, EDITOR_TAB_WIDTH);
                let Some(display_row) = buffer_line_to_display_row(c_line, hidden_ranges) else {
                    continue;
                };
                let cy = rect.y + layout.pad_top + display_row as f32 * layout.line_h - snap.scroll_y;
                if cy + layout.line_h < rect.y || cy > rect.y + rect.h {
                    continue;
                }
                let mut cx = code_origin_x + c_col as f32 * cell_w;

                // Draw underlined IME preedit at the primary caret.
                if *sel == primary_sel && !snap.preedit.is_empty() {
                    let pre_cells = string_cell_width(&snap.preedit, c_col, EDITOR_TAB_WIDTH);
                    let pre_w = pre_cells as f32 * cell_w;
                    frame.rect_clipped(
                        Rect::new(cx, cy, pre_w, layout.line_h),
                        0.0,
                        editor_bg,
                        code_clip,
                    );
                    let mut tmp_col = c_col;
                    draw_styled_segment(
                        frame,
                        font,
                        (code_origin_x, cy + baseline_offset),
                        cell_w,
                        &snap.preedit,
                        &mut tmp_col,
                        min_col,
                        max_col,
                        editor_fg,
                        code_clip,
                    );
                    frame.rect_clipped(
                        Rect::new(cx, cy + layout.line_h - 2.0, pre_w, 1.0),
                        0.0,
                        editor_fg,
                        code_clip,
                    );
                    let before = snap
                        .preedit_cursor
                        .as_ref()
                        .map(|r| r.start.min(snap.preedit.len()))
                        .filter(|&i| snap.preedit.is_char_boundary(i))
                        .map_or(snap.preedit.as_str(), |i| &snap.preedit[..i]);
                    cx += string_cell_width(before, c_col, EDITOR_TAB_WIDTH) as f32 * cell_w;
                }

                // Static deterministic 2px caret bar (zero blink timer so idle repaint == false).
                if cx >= code_clip.x - 1.0 && cx <= code_clip.x + code_clip.w {
                    frame.rect_clipped(
                        Rect::new(cx, cy + 1.0, 2.0, layout.line_h - 2.0),
                        0.0,
                        cursor_fg,
                        code_clip,
                    );
                }
            }
        }
    });

    cell_w
}

/// Appends a smooth quadratic-Bezier sine-wave underline between `x0` and `x1` at `base_y`.
fn append_wavy_segment(path: &mut Path, x0: f32, x1: f32, base_y: f32) {
    let half_wave = 3.0_f32;
    let amp = 1.4_f32;
    let end = x1.max(x0 + 6.0);
    path.move_to(x0, base_y);
    let mut x = x0;
    let mut up = true;
    while x < end {
        let next_x = (x + half_wave).min(end);
        let mid_x = (x + next_x) * 0.5;
        let ctrl_y = if up { base_y - amp } else { base_y + amp };
        path.quad_to(mid_x, ctrl_y, next_x, base_y);
        x = next_x;
        up = !up;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_diagnostic_squiggles(
    frame: &mut Frame<'_>,
    squiggle_path: &mut Path,
    buf: &TextBuffer,
    line: u32,
    line_str: &str,
    diagnostics: &[Diagnostic],
    encoding: PositionEncoding,
    code_origin_x: f32,
    row_y: f32,
    line_h: f32,
    cell_w: f32,
    theme: &ThemePackage,
    clip: Rect,
) {
    let base_y = row_y + line_h - 3.0;
    let style = StrokeStyle::new(1.2)
        .cap(LineCap::Round)
        .join(LineJoin::Round);
    let line_start_char = buf.rope().line_to_char(line as usize);
    let line_len_chars = line_str.chars().count();
    let line_end_char = line_start_char + line_len_chars;

    for diag in diagnostics {
        if diag.range.end.line < line || diag.range.start.line > line {
            continue;
        }
        let start_c = if diag.range.start.line < line {
            line_start_char
        } else {
            lsp_position_to_char_idx(buf.rope(), diag.range.start, encoding)
        };
        let end_c = if diag.range.end.line > line {
            line_end_char
        } else {
            lsp_position_to_char_idx(buf.rope(), diag.range.end, encoding)
        };
        let (x0, x1) = if end_c > start_c {
            match char_range_x_on_line(buf, line, line_str, start_c, end_c, cell_w) {
                Some(pair) => pair,
                None => continue,
            }
        } else {
            let rel = start_c.saturating_sub(line_start_char).min(line_len_chars);
            let mut col = 0_u32;
            for c in line_str.chars().take(rel) {
                col += char_cell_width(c, col, EDITOR_TAB_WIDTH);
            }
            let x = col as f32 * cell_w;
            (x, x + cell_w.max(6.0))
        };

        let draw_x0 = code_origin_x + x0;
        let draw_x1 = code_origin_x + x1;
        if draw_x1 < clip.x || draw_x0 > clip.x + clip.w {
            continue;
        }

        let sev = diag.severity.unwrap_or(DiagnosticSeverity::ERROR);
        let color = match sev {
            DiagnosticSeverity::ERROR => to_cpui_color(theme.colors.editor_error_fg),
            DiagnosticSeverity::WARNING => to_cpui_color(theme.colors.editor_warning_fg),
            DiagnosticSeverity::INFORMATION => to_cpui_color(if theme.is_dark {
                Rgba8::rgb(0x3794FF)
            } else {
                Rgba8::rgb(0x1A85FF)
            }),
            _ => to_cpui_color(if theme.is_dark {
                Rgba8::rgba(0x9E9E9ECC)
            } else {
                Rgba8::rgba(0x6E6E6ECC)
            }),
        };

        squiggle_path.clear();
        append_wavy_segment(squiggle_path, draw_x0, draw_x1, base_y);
        frame.stroke_path(squiggle_path, style, color, clip);
    }
}
