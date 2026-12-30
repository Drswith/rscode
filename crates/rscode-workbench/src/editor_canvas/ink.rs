//! Read-only, on-demand tight cell-ink bounding box extraction for visual parity verification.
//!
//! Never invoked inside `WorkbenchApp::ui()` (zero settled-frame heap allocations). Replaces
//! full-width `"editor-line"` and `"term-line"` row masks so empty line backgrounds, active-line
//! borders, indent guides, fold chevrons, cursors, selections, split sashes, and scrollbars stay
//! 100% unmasked.

use cpui::Rect;

use crate::diff_editor::{DIFF_CENTER_STRIP_W, DIFF_OVERVIEW_W, InlineRowKind, diff_gutter_width, inline_gutters};
use crate::editor_canvas::{
    EditorLayout, char_cell_width, collect_visible_lines_into, hidden_ranges_into,
};
use crate::editor_groups::TabKind;
use crate::terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
use crate::{PanelTab, WorkbenchApp};

const MAX_CANVAS_INK_BOXES: usize = 4096;

/// Emits tight horizontal non-whitespace character-run rects for one line of text.
#[allow(clippy::too_many_arguments)]
fn push_line_ink_runs(
    out: &mut Vec<(Rect, String)>,
    line_str: &str,
    origin_x: f32,
    row_y: f32,
    cell_w: f32,
    line_h: f32,
    tab_width: u32,
    clip: Rect,
) {
    let mut col = 0_u32;
    let mut run_start: Option<u32> = None;
    let mut run_end = 0_u32;
    let mut run_text = String::new();

    let flush = |out: &mut Vec<(Rect, String)>,
                 start: u32,
                 end: u32,
                 text: &mut String| {
        if text.is_empty() || out.len() >= MAX_CANVAS_INK_BOXES {
            text.clear();
            return;
        }
        let x0 = (origin_x + start as f32 * cell_w).max(clip.x);
        let x1 = (origin_x + end as f32 * cell_w).min(clip.x + clip.w);
        let y0 = row_y.max(clip.y);
        let y1 = (row_y + line_h).min(clip.y + clip.h);
        if x1 > x0 + 0.5 && y1 > y0 + 0.5 {
            out.push((Rect::new(x0, y0, x1 - x0, y1 - y0), std::mem::take(text)));
        } else {
            text.clear();
        }
    };

    for ch in line_str.chars() {
        let w = char_cell_width(ch, col, tab_width);
        if ch.is_whitespace() || ch == '\0' {
            if let Some(s) = run_start.take() {
                flush(out, s, run_end, &mut run_text);
            }
        } else {
            if run_start.is_none() {
                run_start = Some(col);
            }
            run_text.push(ch);
            run_end = col + w;
        }
        col += w;
    }
    if let Some(s) = run_start.take() {
        flush(out, s, run_end, &mut run_text);
    }
}

fn push_line_number_box(
    out: &mut Vec<(Rect, String)>,
    line_1based: u32,
    line_num_right_x: f32,
    row_y: f32,
    cell_w: f32,
    line_h: f32,
    clip: Rect,
) {
    if out.len() >= MAX_CANVAS_INK_BOXES {
        return;
    }
    let label = line_1based.to_string();
    let w = label.len() as f32 * cell_w;
    let x0 = (line_num_right_x - w).max(clip.x);
    let x1 = line_num_right_x.min(clip.x + clip.w);
    let y0 = row_y.max(clip.y);
    let y1 = (row_y + line_h).min(clip.y + clip.h);
    if x1 > x0 + 0.5 && y1 > y0 + 0.5 {
        out.push((Rect::new(x0, y0, x1 - x0, y1 - y0), label));
    }
}

impl WorkbenchApp {
    /// Collects tight per-token non-whitespace cell-ink rectangles for visible code editor,
    /// diff editor, and terminal canvases. Called strictly on-demand by tests (never in `ui()`).
    #[must_use]
    pub fn collect_visible_canvas_ink_boxes(&self) -> Vec<(Rect, String)> {
        let mut out = Vec::new();
        self.collect_active_editor_ink_boxes(&mut out);
        self.collect_visible_terminal_ink_boxes(&mut out);
        out
    }

    fn collect_active_editor_ink_boxes(&self, out: &mut Vec<(Rect, String)>) {
        let Some(group) = self.editor_groups.active_group() else {
            return;
        };
        let Some(tab) = group.active_tab_ref() else {
            return;
        };
        match tab.kind {
            TabKind::Text => {
                let Some(&buf_id) = self.path_to_buffer.get(&tab.rel_path) else {
                    return;
                };
                let Some(entry) = self.buffers.get(&buf_id) else {
                    return;
                };
                let Some(view) = self.tab_views.get(&tab.id) else {
                    return;
                };
                let rect = view.last_rect;
                if rect.w < 8.0 || rect.h < 8.0 {
                    return;
                }
                let eff = self
                    .lang_editor_settings
                    .get(&entry.language)
                    .unwrap_or(&self.default_editor_settings);
                let opts = &eff.render;
                let cell_w = self.last_cell_width.max(4.0);
                let line_count = entry.buffer.line_count().max(1);
                let layout = EditorLayout::compute_with_metrics(
                    line_count,
                    cell_w,
                    opts.line_height,
                    opts.line_numbers,
                );
                let code_x = rect.x + layout.gutter_w;
                let code_w = (rect.w - layout.gutter_w).max(0.0);
                let code_clip = Rect::new(code_x, rect.y, code_w, rect.h);
                let gutter_clip = Rect::new(rect.x, rect.y, layout.gutter_w.min(rect.w), rect.h);
                let code_origin_x = rect.x + layout.code_origin_x - view.scroll_x;

                let mut hidden_ranges = Vec::new();
                hidden_ranges_into(&entry.syntax.folds, &view.folded_lines, &mut hidden_ranges);
                let first_row =
                    ((view.scroll_y - layout.pad_top).max(0.0) / layout.line_h).floor() as u32;
                let cap = ((rect.h / layout.line_h).ceil() as usize).saturating_add(2);
                let mut visible_lines = Vec::new();
                collect_visible_lines_into(first_row, cap, line_count, &hidden_ranges, &mut visible_lines);

                for &(display_row, line) in &visible_lines {
                    let row_y =
                        rect.y + layout.pad_top + display_row as f32 * layout.line_h - view.scroll_y;
                    if row_y + layout.line_h <= rect.y || row_y >= rect.y + rect.h {
                        continue;
                    }
                    push_line_number_box(
                        out,
                        line + 1,
                        rect.x + layout.line_num_right_x,
                        row_y,
                        cell_w,
                        layout.line_h,
                        gutter_clip,
                    );
                    let line_cow = entry.buffer.line_cow_without_newline(line);
                    push_line_ink_runs(
                        out,
                        line_cow.as_ref(),
                        code_origin_x,
                        row_y,
                        cell_w,
                        layout.line_h,
                        opts.tab_width.max(1),
                        code_clip,
                    );
                }
            }
            TabKind::Diff { diff_id } => {
                let Some(diff) = self.diff_tabs.get(&diff_id) else {
                    return;
                };
                let mut rect = diff.last_rect;
                rect.w -= DIFF_OVERVIEW_W;
                if rect.w < 16.0 || rect.h < 16.0 {
                    return;
                }
                let cell_w = diff.last_cell_width.max(4.0);
                let live_entry = self.path_to_buffer.get(&diff.rel_path).and_then(|id| self.buffers.get(id));
                let settings = live_entry.map_or(&self.default_editor_settings, |e| self.editor_settings_for_lang(e.language));
                let line_h = settings.render.line_height.max(8.0);
                let tab_w = settings.render.tab_width.max(1);
                let live_right = live_entry.map(|e| e.buffer.rope());
                let right_rope = diff.right_rope_override.as_ref().or(live_right);

                if diff.inline_mode {
                    let Some(right) = right_rope else { return };
                    let (_, gw) = inline_gutters(diff, right, cell_w);
                    let clip = Rect::new(rect.x + gw, rect.y, (rect.w - gw).max(0.0), rect.h);
                    let first = (diff.scroll_y.max(0.0) / line_h).floor() as usize;
                    let count = ((rect.h / line_h).ceil() as usize).saturating_add(2);
                    for (idx, row) in diff.inline_rows.iter().enumerate().skip(first).take(count) {
                        let row_y = rect.y + idx as f32 * line_h - diff.scroll_y;
                        let text = match row.kind {
                            InlineRowKind::Removed => row.left_line.map(|l| {
                                diff.left_rope.line(l as usize).to_string()
                            }),
                            InlineRowKind::Added | InlineRowKind::Unchanged => {
                                row.right_line.and_then(|l| {
                                    right_rope.map(|r| r.line(l as usize).to_string())
                                })
                            }
                            InlineRowKind::Collapsed { .. } => None,
                        };
                        if let Some(s) = text {
                            push_line_ink_runs(
                                out,
                                s.trim_end_matches(['\r', '\n']),
                                rect.x + gw + 6.0 - diff.scroll_x,
                                row_y,
                                cell_w,
                                line_h,
                                tab_w,
                                clip,
                            );
                        }
                    }
                } else {
                    let pane_w = diff.left_width(rect.w);
                    let right_x = rect.x + pane_w + DIFF_CENTER_STRIP_W;
                    let max_l = diff.left_rope.len_lines() as u32;
                    let max_r = right_rope.map_or(1, ropey::Rope::len_lines) as u32;
                    let gw = diff_gutter_width(max_l, cell_w, line_h);
                    let right_gw = diff_gutter_width(max_r, cell_w, line_h);
                    let left_clip = Rect::new(rect.x + gw, rect.y, (pane_w - gw).max(0.0), rect.h);
                    let right_clip = Rect::new(right_x + right_gw, rect.y, (rect.right() - right_x - right_gw).max(0.0), rect.h);
                    let first = (diff.scroll_y.max(0.0) / line_h).floor() as usize;
                    let count = ((rect.h / line_h).ceil() as usize).saturating_add(2);
                    for (idx, row) in diff.aligned.rows.iter().enumerate().skip(first).take(count) {
                        let row_y = rect.y + idx as f32 * line_h - diff.scroll_y;
                        if let Some(l) = row.left_line
                            && (l as usize) < diff.left_rope.len_lines()
                        {
                            let s = diff.left_rope.line(l as usize).to_string();
                            push_line_ink_runs(
                                out,
                                s.trim_end_matches(['\r', '\n']),
                                rect.x + gw + 6.0 - diff.scroll_x,
                                row_y,
                                cell_w,
                                line_h,
                                tab_w,
                                left_clip,
                            );
                        }
                        if let Some(r_rope) = right_rope
                            && let Some(r) = row.right_line
                            && (r as usize) < r_rope.len_lines()
                        {
                            let s = r_rope.line(r as usize).to_string();
                            push_line_ink_runs(
                                out,
                                s.trim_end_matches(['\r', '\n']),
                                right_x + right_gw + 6.0 - diff.scroll_x,
                                row_y,
                                cell_w,
                                line_h,
                                tab_w,
                                right_clip,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn collect_visible_terminal_ink_boxes(&self, out: &mut Vec<(Rect, String)>) {
        let panel = self.panel_visible && self.panel_tab == PanelTab::Terminal;
        let panes = (0..self.last_terminal_pane_count())
            .filter(|_| panel)
            .filter_map(|slot| self.terminal_pane_snapshot(slot).map(|snap| (slot, snap)));
        let editors = self.editor_terminal_ink().map(|snap| (crate::MAX_SPLIT_TERMINAL_PANES, snap));
        for (slot, snap) in panes.chain(editors) {
            let Some(sess) = self.terminals.get(snap.session_index) else {
                continue;
            };
            let rect = snap.last_rect;
            if rect.w < 8.0 || rect.h < 8.0 {
                continue;
            }
            let cell_w = self
                .terminal_split
                .cell_width_for_slot(slot, self.terminal_cell_width)
                .max(4.0);
            let line_h = snap.line_height.max(8.0);
            let x0 = rect.x + TERMINAL_PAD_X;
            let y0 = rect.y + TERMINAL_PAD_Y;

            for vis_row in 0..sess.rows {
                let row_y = y0 + f32::from(vis_row) * line_h;
                if row_y + line_h <= rect.y || row_y >= rect.y + rect.h {
                    continue;
                }
                let cells = sess.display_row(vis_row);
                let mut run_start: Option<u16> = None;
                let mut run_end = 0_u16;
                let mut run_text = String::new();
                for (c_idx, cell) in cells.iter().enumerate() {
                    if c_idx as u16 >= sess.cols {
                        break;
                    }
                    let is_ink = cell.ch != ' ' && cell.ch != '\0';
                    if !is_ink {
                        if let Some(s) = run_start.take() {
                            if out.len() < MAX_CANVAS_INK_BOXES {
                                let bx = (x0 + f32::from(s) * cell_w).max(rect.x);
                                let bx1 = (x0 + f32::from(run_end) * cell_w).min(rect.x + rect.w);
                                let by = row_y.max(rect.y);
                                let by1 = (row_y + line_h).min(rect.y + rect.h);
                                if bx1 > bx + 0.5 && by1 > by + 0.5 {
                                    out.push((
                                        Rect::new(bx, by, bx1 - bx, by1 - by),
                                        std::mem::take(&mut run_text),
                                    ));
                                } else {
                                    run_text.clear();
                                }
                            } else {
                                run_text.clear();
                            }
                        }
                    } else {
                        if run_start.is_none() {
                            run_start = Some(c_idx as u16);
                        }
                        if cell.ch != '\u{0}' {
                            run_text.push(cell.ch);
                        }
                        run_end = c_idx as u16 + 1;
                    }
                }
                if let Some(s) = run_start.take()
                    && out.len() < MAX_CANVAS_INK_BOXES
                {
                    let bx = (x0 + f32::from(s) * cell_w).max(rect.x);
                    let bx1 = (x0 + f32::from(run_end) * cell_w).min(rect.x + rect.w);
                    let by = row_y.max(rect.y);
                    let by1 = (row_y + line_h).min(rect.y + rect.h);
                    if bx1 > bx + 0.5 && by1 > by + 0.5 {
                        out.push((Rect::new(bx, by, bx1 - bx, by1 - by), run_text));
                    }
                }
            }
        }
    }
}
