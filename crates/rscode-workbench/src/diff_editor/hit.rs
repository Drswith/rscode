//! Geometry shared with the diff painter. Coordinates here are canvas-local.
use ropey::Rope;
use rscode_core::TextBuffer;

use super::{DIFF_CENTER_STRIP_W, DIFF_OVERVIEW_W, DIFF_PAD_TOP, DiffSource, DiffTabState, diff_gutter_width};
use crate::editor_canvas::char_cell_width;

#[derive(Clone, Copy)]
pub(crate) enum DiffTarget {
    Gutter(Option<u32>),
    Snapshot { right: bool, line: u32 },
    Editable(usize),
}

pub(crate) fn inline_gutters(state: &DiffTabState, right: &Rope, cell: f32) -> (f32, f32) {
    let lines = state.left_rope.len_lines().max(right.len_lines());
    let number = diff_gutter_width(lines as u32, cell, 8.0);
    (number, number * 2.0 + cell * 2.0)
}

#[derive(Clone, Copy)]
pub(super) struct BreakpointMargin {
    pub line: u32,
    pub on_right: bool,
    pub glyph: bool,
}

struct Hit {
    on_right: bool,
    pane_x: f32,
    line: u32,
    right_line: Option<u32>,
    text_x: f32,
    eof: bool,
}

impl DiffTabState {
    // gutterFeature.ts:112–121. Both handles move the same split.
    pub(super) fn sash_at(&self, x: f32, width: f32) -> Option<f32> {
        if self.inline_mode || width <= 200.0 {
            return None;
        }
        let left = self.left_width(width);
        let right = left + DIFF_CENTER_STRIP_W;
        if crate::sash::split_hit_range(right).contains(&x) {
            Some(right)
        } else if self.source == DiffSource::WorkingTree && self.right_rope_override.is_none()
            && crate::sash::split_hit_range(left).contains(&x)
        {
            Some(left)
        } else {
            None
        }
    }

    // diffEditorSash.ts: the change gutter sits entirely to the left of the divider.
    pub(crate) fn left_width(&self, width: f32) -> f32 {
        let sash = if width <= 200.0 {
            (width * 0.5).floor()
        } else {
            (width * self.split_ratio).floor().clamp(100.0, width - 100.0)
        };
        (sash - DIFF_CENTER_STRIP_W).max(0.0)
    }

    pub(crate) fn resize_panes(&mut self, ui: &mut cpui::Ui<'_>, group: u64, resp: &cpui::Response) -> bool {
        let rect = resp.rect();
        let width = rect.w - DIFF_OVERVIEW_W;
        let Some((x, _)) = ui.pointer().filter(|_| !self.inline_mode && width > 200.0) else {
            self.sash_drag = None;
            return false;
        };
        let over = resp.hovered() && self.sash_at(x - rect.x, width).is_some();
        if over && resp.double_clicked() {
            self.sash_drag = None;
            self.split_ratio = 0.5;
        } else if over && ui.input().pressed {
            self.sash_drag = Some((group, x, self.left_width(width) + DIFF_CENTER_STRIP_W));
        }
        let dragging = self.sash_drag.is_some_and(|(id, _, _)| id == group);
        if let Some((id, start_x, start)) = self.sash_drag && id == group {
            let target = crate::sash::compute_sash_drag(start, start_x, x, false, 100.0, width - 100.0);
            self.split_ratio = target / width;
            if !ui.input().down || ui.input().released {
                self.sash_drag = None;
            }
        }
        if over || dragging {
            ui.set_cursor(cpui::CursorIcon::ResizeColumn);
        }
        over || dragging
    }

    fn row_at(&self, y: f32, line_height: f32) -> usize {
        ((y - DIFF_PAD_TOP + self.scroll_y) / line_height.max(8.0)).floor() as usize
    }

    fn char_at(&self, buffer: &TextBuffer, line: u32, x: f32, tab_width: u32) -> Option<usize> {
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

    fn hit(&self, x: f32, y: f32, right: &Rope, line_h: f32) -> Option<Hit> {
        if !(0.0..self.last_rect.w - DIFF_OVERVIEW_W).contains(&x)
            || !(0.0..self.last_rect.h).contains(&y)
        {
            return None;
        }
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
        let (on_right, pane_x, text_x) = if self.inline_mode {
            let (number, gutter) = inline_gutters(self, right, cell);
            (x >= number && (x < 2.0 * number || right_line.is_some()), x, x - gutter)
        } else {
            let split = self.left_width(self.last_rect.w - DIFF_OVERVIEW_W);
            if self.sash_at(x, self.last_rect.w - DIFF_OVERVIEW_W).is_some() {
                return None;
            }
            let origin = split + DIFF_CENTER_STRIP_W;
            if x < split {
                (false, x, x - diff_gutter_width(self.left_rope.len_lines() as u32, cell, line_h))
            } else if x >= origin {
                (true, x - origin, x - origin - diff_gutter_width(right.len_lines() as u32, cell, line_h))
            } else {
                return None;
            }
        };
        // A spacer or collapsed row is a view zone, never a line in either document.
        let line = if on_right { right_line? } else { left_line? };
        Some(Hit { on_right, pane_x, line, right_line, text_x, eof })
    }

    // breakpointEditorContribution.ts:258,373. Both margins show a hint. Only the glyph toggles.
    pub(super) fn breakpoint_margin(
        &self, x: f32, y: f32, right: &Rope, line_h: f32,
    ) -> Option<BreakpointMargin> {
        if self.inline_mode || self.sash_drag.is_some() {
            return None;
        }
        let hit = self.hit(x, y, right, line_h)?;
        if hit.eof || hit.text_x > -super::DECORATION_WIDTH {
            return None;
        }
        Some(BreakpointMargin {
            line: hit.right_line? + 1,
            on_right: hit.on_right,
            // mouseTarget.ts:710 includes the right edge of the glyph lane.
            glyph: hit.pane_x <= line_h,
        })
    }

    pub(crate) fn over_text(&self, x: f32, y: f32, live: Option<&TextBuffer>, line_h: f32) -> bool {
        self.right_rope_override.as_ref().or_else(|| live.map(TextBuffer::rope))
            .and_then(|right| self.hit(x, y, right, line_h))
            .is_some_and(|hit| hit.text_x >= 0.0)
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
        let Hit { on_right, line, right_line, text_x, eof, .. } = self.hit(x, y, right, line_h)?;
        if text_x < 0.0 {
            // DAP binds the working file. Map original lines across insertions via the aligned row.
            let mapped = if editable { Some(right_line? + 1) } else { None };
            return Some(DiffTarget::Gutter(mapped));
        }
        if on_right && editable {
            let pos = if eof { right.len_chars() } else { self.char_at(live?, line, text_x, tab_width)? };
            return Some(DiffTarget::Editable(pos));
        }
        Some(DiffTarget::Snapshot { right: on_right, line })
    }
}
