//! Geometry shared with the diff painter. Coordinates here are canvas-local.
use ropey::Rope;
use rscode_core::TextBuffer;

use super::{DIFF_CENTER_STRIP_W, DIFF_PAD_TOP, DiffSource, DiffTabState, diff_gutter_width};
use crate::editor_canvas::char_cell_width;

#[derive(Clone, Copy)]
pub(crate) enum DiffTarget {
    Gutter(Option<u32>),
    Snapshot { right: bool, line: u32 },
    Editable(usize),
}

pub(super) fn left_width(width: f32) -> f32 {
    ((width - DIFF_CENTER_STRIP_W) * 0.5).max(40.0)
}

pub(super) fn inline_gutters(state: &DiffTabState, right: &Rope, cell: f32) -> (f32, f32) {
    let lines = state.left_rope.len_lines().max(right.len_lines());
    let number = diff_gutter_width(lines as u32, cell);
    (number, number * 2.0 + cell * 2.0)
}

impl DiffTabState {
    pub(super) fn row_at(&self, y: f32, line_height: f32) -> usize {
        ((y - DIFF_PAD_TOP + self.scroll_y) / line_height.max(8.0)).floor() as usize
    }

    pub(super) fn char_at(&self, buffer: &TextBuffer, line: u32, x: f32, tab_width: u32) -> Option<usize> {
        let start = buffer.rope().try_line_to_char(line as usize).ok()?;
        let x = (x - 6.0 + self.scroll_x).max(0.0);
        let target = (x / self.last_cell_width.max(4.0)).round() as u32;
        let mut col = 0;
        let mut offset = start;
        for ch in buffer.line_cow_without_newline(line).chars() {
            col += char_cell_width(ch, col, tab_width.max(1));
            if col > target {
                break;
            }
            offset += 1;
        }
        Some(offset)
    }

    pub(crate) fn context_target(
        &self,
        x: f32,
        y: f32,
        live: Option<&TextBuffer>,
        line_h: f32,
        tab_width: u32,
    ) -> Option<DiffTarget> {
        let right = self.right_rope_override.as_ref().or_else(|| live.map(TextBuffer::rope))?;
        let editable = self.source == DiffSource::WorkingTree && self.right_rope_override.is_none();
        let cell = self.last_cell_width.max(4.0);
        let row = self.row_at(y, line_h);
        // mouseTarget.ts:getFullLineRangeAtCoord maps the space below the document to EOF.
        let eof = row >= self.total_rows();
        let (left_line, right_line) = if eof {
            (Some(self.left_rope.len_lines() as u32 - 1), Some(right.len_lines() as u32 - 1))
        } else if self.inline_mode {
            let row = &self.inline_rows[row];
            (row.left_line, row.right_line)
        } else {
            let row = &self.aligned.rows[row];
            (row.left_line, row.right_line)
        };
        let (on_right, text_x) = if self.inline_mode {
            let (number, gutter) = inline_gutters(self, right, cell);
            (x >= number && (x < 2.0 * number || right_line.is_some()), x - gutter)
        } else {
            let split = left_width(self.last_rect.w);
            let origin = split + DIFF_CENTER_STRIP_W;
            if x < split {
                (false, x - diff_gutter_width(self.left_rope.len_lines() as u32, cell))
            } else if x >= origin {
                (true, x - origin - diff_gutter_width(right.len_lines() as u32, cell))
            } else {
                return None;
            }
        };
        // A spacer or collapsed row is a view zone, never a line in either document.
        let line = if on_right { right_line? } else { left_line? };
        if text_x < 0.0 {
            // DAP binds the working file. Map original lines across insertions via the aligned row.
            return Some(DiffTarget::Gutter(right_line.filter(|_| editable).map(|l| l + 1)));
        }
        if on_right && editable {
            let pos = if eof { right.len_chars() } else { self.char_at(live?, line, text_x, tab_width)? };
            return Some(DiffTarget::Editable(pos));
        }
        Some(DiffTarget::Snapshot { right: on_right, line })
    }
}
