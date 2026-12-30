//! Pure-CPU `Frame::cell_*` + `zeno` Bezier ribbon renderer for dual-pane & inline Diff tabs.

use std::ops::Range;

use cpui::{Color, Rect};
use cpui_render::{FillRule, Font, Frame, Path};
use ropey::Rope;
use rscode_core::{DiffRowKind, TextBuffer};
use rscode_theme::{Rgba8, ThemePackage};

use super::{
    DIFF_CENTER_STRIP_W, DIFF_OVERVIEW_W, DIFF_PAD_TOP, DiffRenderOptions, DiffSource, DiffTabState, InlineRowKind,
    diff_gutter_width,
};
use crate::editor_canvas::{CursorStyleMode, char_cell_width};
use crate::to_cpui_color;

#[derive(Clone, Copy)]
struct DiffPalette {
    editor_bg: Color,
    editor_fg: Color,
    gutter_fg: Color,
    gutter_divider: Color,
    center_bg: Color,
    filler_bg: Color,
    inserted_row_bg: Color,
    inserted_char_bg: Color,
    inserted_ribbon: Color,
    removed_row_bg: Color,
    removed_char_bg: Color,
    removed_ribbon: Color,
    modified_ribbon: Color,
    active_hunk_accent: Color,
    collapsed_bg: Color,
    collapsed_fg: Color,
    cursor_fg: Color,
}

impl DiffPalette {
    fn from_theme(theme: &ThemePackage) -> Self {
        let c = &theme.colors;
        if theme.is_dark {
            Self {
                editor_bg: to_cpui_color(c.editor_bg),
                editor_fg: to_cpui_color(c.editor_fg),
                gutter_fg: to_cpui_color(c.editor_line_number_fg),
                gutter_divider: to_cpui_color(c.side_bar_border),
                center_bg: to_cpui_color(c.editor_bg),
                filler_bg: to_cpui_color(Rgba8::rgba(0xFFFFFF0A)),
                inserted_row_bg: to_cpui_color(Rgba8::rgba(0x2EA04330)),
                inserted_char_bg: to_cpui_color(Rgba8::rgba(0x3FB95062)),
                inserted_ribbon: to_cpui_color(Rgba8::rgba(0x2EA04358)),
                removed_row_bg: to_cpui_color(Rgba8::rgba(0xF8514930)),
                removed_char_bg: to_cpui_color(Rgba8::rgba(0xF8514968)),
                removed_ribbon: to_cpui_color(Rgba8::rgba(0xF8514958)),
                modified_ribbon: to_cpui_color(Rgba8::rgba(0xD2992255)),
                active_hunk_accent: to_cpui_color(c.activity_bar_active_border),
                collapsed_bg: to_cpui_color(Rgba8::rgba(0x3B445444)),
                collapsed_fg: to_cpui_color(c.tab_inactive_fg),
                cursor_fg: to_cpui_color(c.editor_cursor_fg),
            }
        } else {
            Self {
                editor_bg: to_cpui_color(c.editor_bg),
                editor_fg: to_cpui_color(c.editor_fg),
                gutter_fg: to_cpui_color(c.editor_line_number_fg),
                gutter_divider: to_cpui_color(c.side_bar_border),
                center_bg: to_cpui_color(c.editor_bg),
                filler_bg: to_cpui_color(Rgba8::rgba(0x0000000C)),
                inserted_row_bg: to_cpui_color(Rgba8::rgba(0xABF2BC66)),
                inserted_char_bg: to_cpui_color(Rgba8::rgba(0x4AC26B80)),
                inserted_ribbon: to_cpui_color(Rgba8::rgba(0x2DA44E48)),
                removed_row_bg: to_cpui_color(Rgba8::rgba(0xFFCECB66)),
                removed_char_bg: to_cpui_color(Rgba8::rgba(0xFF818280)),
                removed_ribbon: to_cpui_color(Rgba8::rgba(0xCF222E48)),
                modified_ribbon: to_cpui_color(Rgba8::rgba(0xBF870044)),
                active_hunk_accent: to_cpui_color(c.activity_bar_active_border),
                collapsed_bg: to_cpui_color(Rgba8::rgba(0xE8ECF099)),
                collapsed_fg: to_cpui_color(c.tab_inactive_fg),
                cursor_fg: to_cpui_color(c.editor_cursor_fg),
            }
        }
    }
}

/// Pure-CPU `Frame::cell_*` + `zeno` Bezier connector ribbon renderer using default metrics.
#[allow(clippy::too_many_arguments)]
pub fn paint_diff_viewport(
    frame: &mut Frame<'_>,
    rect: Rect,
    state: &DiffTabState,
    live_right: Option<&TextBuffer>,
    theme: &ThemePackage,
    bezier_path: &mut Path,
) -> f32 {
    paint_diff_viewport_with_options(
        frame,
        rect,
        state,
        live_right,
        theme,
        &DiffRenderOptions::default(),
        bezier_path,
    )
}

/// Settings-aware pure-CPU Diff viewport renderer driven by [`DiffRenderOptions`].
#[allow(clippy::too_many_arguments)]
pub fn paint_diff_viewport_with_options(
    frame: &mut Frame<'_>,
    rect: Rect,
    state: &DiffTabState,
    live_right: Option<&TextBuffer>,
    theme: &ThemePackage,
    opts: &DiffRenderOptions,
    bezier_path: &mut Path,
) -> f32 {
    let pal = DiffPalette::from_theme(theme);
    frame.rect(rect, pal.editor_bg);
    let rect = Rect::new(rect.x, rect.y, (rect.w - DIFF_OVERVIEW_W).max(0.0), rect.h);
    if rect.w < 16.0 || rect.h < 16.0 {
        return 7.8;
    }

    let font = Font::mono(opts.font_size.clamp(6.0, 120.0));
    let metrics = frame.metrics(font);
    let cell_w = metrics.cell.max(4.0);
    let line_h = opts.line_height.max(8.0);
    let tab_width = opts.tab_width.max(1);
    let baseline_offset = ((line_h + metrics.ascent - metrics.descent) * 0.5).round();

    if state.inline_mode {
        paint_inline_diff(
            frame, rect, font, cell_w, line_h, tab_width, baseline_offset, state, live_right, &pal,
        );
    } else {
        paint_side_by_side_diff(
            frame, rect, font, cell_w, line_h, tab_width, baseline_offset, state, live_right,
            &pal, opts, bezier_path,
        );
    }

    cell_w
}

#[allow(clippy::too_many_arguments)]
fn paint_side_by_side_diff(
    frame: &mut Frame<'_>,
    rect: Rect,
    font: Font,
    cell_w: f32,
    line_h: f32,
    tab_width: u32,
    baseline_offset: f32,
    state: &DiffTabState,
    live_right: Option<&TextBuffer>,
    pal: &DiffPalette,
    opts: &DiffRenderOptions,
    bezier_path: &mut Path,
) {
    let empty_rope = Rope::new();
    let right_rope = state
        .right_rope_override
        .as_ref()
        .or_else(|| live_right.map(TextBuffer::rope))
        .unwrap_or(&empty_rope);

    let left_pane_w = state.left_width(rect.w);
    let center_x = rect.x + left_pane_w;
    let right_x = center_x + DIFF_CENTER_STRIP_W;
    let right_pane_w = (rect.w - left_pane_w - DIFF_CENTER_STRIP_W).max(0.0);

    let left_gutter_w = diff_gutter_width(state.left_rope.len_lines() as u32, cell_w, line_h);
    let right_gutter_w = diff_gutter_width(right_rope.len_lines() as u32, cell_w, line_h);

    let left_pane_clip = Rect::new(rect.x, rect.y, left_pane_w, rect.h);
    let left_code_clip = Rect::new(rect.x + left_gutter_w, rect.y, (left_pane_w - left_gutter_w).max(0.0), rect.h);
    let center_clip = Rect::new(center_x, rect.y, DIFF_CENTER_STRIP_W, rect.h);
    let right_pane_clip = Rect::new(right_x, rect.y, right_pane_w, rect.h);
    let right_code_clip = Rect::new(right_x + right_gutter_w, rect.y, (right_pane_w - right_gutter_w).max(0.0), rect.h);

    let first_row = ((state.scroll_y - DIFF_PAD_TOP).max(0.0) / line_h).floor() as usize;
    let max_visible = (rect.h / line_h).ceil() as usize + 2;
    let end_row = (first_row + max_visible).min(state.aligned.rows.len());

    let mut num_buf = [0_u8; 16];
    let active_hunk_idx = state.active_hunk_index();

    frame.within(rect, |frame| {
        frame.rect(center_clip, pal.center_bg);
        frame.rect(Rect::new(center_x, rect.y, 1.0, rect.h), pal.gutter_divider);
        frame.rect(Rect::new(right_x - 1.0, rect.y, 1.0, rect.h), pal.gutter_divider);
        frame.rect(Rect::new(rect.x + left_gutter_w - 1.0, rect.y, 1.0, rect.h), pal.gutter_divider.alpha(0.5));
        frame.rect(Rect::new(right_x + right_gutter_w - 1.0, rect.y, 1.0, rect.h), pal.gutter_divider.alpha(0.5));

        paint_center_bezier_ribbons(
            frame, bezier_path, rect, center_x, center_clip, state, first_row, end_row, line_h, pal,
        );

        for row_idx in first_row..end_row {
            let row = &state.aligned.rows[row_idx];
            let row_y = rect.y + DIFF_PAD_TOP + row_idx as f32 * line_h - state.scroll_y;
            let baseline = row_y + baseline_offset;
            let is_active_hunk = active_hunk_idx.is_some() && row.hunk_index == active_hunk_idx;

            if let DiffRowKind::Collapsed { hidden_count } = row.kind {
                frame.rect(Rect::new(rect.x, row_y, rect.w, line_h), pal.collapsed_bg);
                let label_x = rect.x + 16.0;
                frame.cell_ascii_run(font, (label_x, baseline), cell_w, "... unchanged lines ...", pal.collapsed_fg, rect);
                let digits = format_u32_ascii(&mut num_buf, hidden_count);
                frame.cell_ascii_run(font, (label_x + 25.0 * cell_w, baseline), cell_w, digits, pal.collapsed_fg, rect);
                continue;
            }

            let (left_bg, right_bg) = match row.kind {
                DiffRowKind::Unchanged => (None, None),
                DiffRowKind::Modified => (Some(pal.removed_row_bg), Some(pal.inserted_row_bg)),
                DiffRowKind::Removed => (Some(pal.removed_row_bg), Some(pal.filler_bg)),
                DiffRowKind::Inserted => (Some(pal.filler_bg), Some(pal.inserted_row_bg)),
                DiffRowKind::Collapsed { .. } => (None, None),
            };
            if let Some(bg) = left_bg {
                frame.rect(Rect::new(rect.x, row_y, left_pane_w, line_h), bg);
            }
            if let Some(bg) = right_bg {
                frame.rect(Rect::new(right_x, row_y, right_pane_w, line_h), bg);
            }
            if is_active_hunk {
                frame.rect(Rect::new(rect.x, row_y, 2.5, line_h), pal.active_hunk_accent);
            }

            if let Some(l_idx) = row.left_line {
                let digits = format_u32_ascii(&mut num_buf, l_idx + 1);
                let nx = rect.x + left_gutter_w - 8.0 - digits.len() as f32 * cell_w;
                frame.cell_ascii_run(font, (nx, baseline), cell_w, digits, pal.gutter_fg, left_pane_clip);
                let code_x = rect.x + left_gutter_w + 6.0 - state.scroll_x;
                draw_rope_line_with_highlights(
                    frame, font, &state.left_rope, l_idx, code_x, row_y, baseline, cell_w, line_h,
                    tab_width, &row.left_char_highlights, pal.removed_char_bg, pal.editor_fg, left_code_clip,
                );
            }

            if let Some(r_idx) = row.right_line {
                let digits = format_u32_ascii(&mut num_buf, r_idx + 1);
                let nx = right_x + right_gutter_w - 8.0 - digits.len() as f32 * cell_w;
                frame.cell_ascii_run(font, (nx, baseline), cell_w, digits, pal.gutter_fg, right_pane_clip);
                let code_x = right_x + right_gutter_w + 6.0 - state.scroll_x;
                draw_rope_line_with_highlights(
                    frame, font, right_rope, r_idx, code_x, row_y, baseline, cell_w, line_h,
                    tab_width, &row.right_char_highlights, pal.inserted_char_bg, pal.editor_fg, right_code_clip,
                );
            }
        }

        if state.focused
            && opts.blink_visible
            && state.source == DiffSource::WorkingTree
            && let Some(buf) = live_right
        {
            let head = buf.selections().primary().head;
            let pt = buf.char_to_point(head);
            if let Some(row_idx) = state.aligned.rows[first_row.min(end_row)..end_row]
                .iter()
                .position(|r| r.right_line == Some(pt.line))
            {
                let abs_row = first_row + row_idx;
                let line_start = buf.rope().line_to_char(pt.line as usize);
                let line_str = buf.line_cow_without_newline(pt.line);
                let target_chars = head.saturating_sub(line_start);
                let mut col = 0_u32;
                for (i, ch) in line_str.chars().enumerate() {
                    if i >= target_chars {
                        break;
                    }
                    col += char_cell_width(ch, col, tab_width);
                }
                let cy = rect.y + DIFF_PAD_TOP + abs_row as f32 * line_h - state.scroll_y;
                let cx = right_x + right_gutter_w + 6.0 - state.scroll_x + col as f32 * cell_w;
                match opts.cursor_style {
                    CursorStyleMode::Line => {
                        frame.rect_clipped(Rect::new(cx, cy + 1.0, 2.0, line_h - 2.0), 0.0, pal.cursor_fg, right_code_clip);
                    }
                    CursorStyleMode::Block => {
                        frame.rect_clipped(Rect::new(cx, cy + 1.0, cell_w, line_h - 2.0), 0.0, pal.cursor_fg.alpha(0.65), right_code_clip);
                    }
                    CursorStyleMode::Underline => {
                        frame.rect_clipped(Rect::new(cx, cy + line_h - 2.0, cell_w, 2.0), 0.0, pal.cursor_fg, right_code_clip);
                    }
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn paint_center_bezier_ribbons(
    frame: &mut Frame<'_>,
    path: &mut Path,
    rect: Rect,
    center_x: f32,
    center_clip: Rect,
    state: &DiffTabState,
    first_row: usize,
    end_row: usize,
    line_h: f32,
    pal: &DiffPalette,
) {
    let cx0 = center_x;
    let cx1 = center_x + DIFF_CENTER_STRIP_W;
    let mid_x = center_x + DIFF_CENTER_STRIP_W * 0.5;
    let active_hunk_idx = state.active_hunk_index();

    let mut i = first_row;
    while i < end_row {
        let Some(hunk_idx) = state.aligned.rows[i].hunk_index else {
            i += 1;
            continue;
        };
        let run_start = i;
        while i < end_row && state.aligned.rows[i].hunk_index == Some(hunk_idx) {
            i += 1;
        }
        let run_end = i;

        let mut l_min = f32::INFINITY;
        let mut l_max = f32::NEG_INFINITY;
        let mut r_min = f32::INFINITY;
        let mut r_max = f32::NEG_INFINITY;
        for row_idx in run_start..run_end {
            let row = &state.aligned.rows[row_idx];
            let y0 = rect.y + DIFF_PAD_TOP + row_idx as f32 * line_h - state.scroll_y;
            let y1 = y0 + line_h;
            if row.left_line.is_some() {
                l_min = l_min.min(y0);
                l_max = l_max.max(y1);
            }
            if row.right_line.is_some() {
                r_min = r_min.min(y0);
                r_max = r_max.max(y1);
            }
        }

        let ribbon_color = match (l_min.is_finite(), r_min.is_finite()) {
            (false, true) => {
                let anchor_y = rect.y + DIFF_PAD_TOP + run_start as f32 * line_h - state.scroll_y;
                l_min = anchor_y - 1.5;
                l_max = anchor_y + 1.5;
                pal.inserted_ribbon
            }
            (true, false) => {
                let anchor_y = rect.y + DIFF_PAD_TOP + run_start as f32 * line_h - state.scroll_y;
                r_min = anchor_y - 1.5;
                r_max = anchor_y + 1.5;
                pal.removed_ribbon
            }
            (true, true) => pal.modified_ribbon,
            (false, false) => continue,
        };

        let fill_color = if active_hunk_idx == Some(hunk_idx) {
            ribbon_color.alpha((ribbon_color.a * 1.55).min(0.85))
        } else {
            ribbon_color
        };

        path.clear();
        path.move_to(cx0, l_min);
        path.cubic_to(mid_x, l_min, mid_x, r_min, cx1, r_min);
        path.line_to(cx1, r_max);
        path.cubic_to(mid_x, r_max, mid_x, l_max, cx0, l_max);
        path.close();
        frame.fill_path(path, FillRule::NonZero, fill_color, center_clip);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_inline_diff(
    frame: &mut Frame<'_>,
    rect: Rect,
    font: Font,
    cell_w: f32,
    line_h: f32,
    tab_width: u32,
    baseline_offset: f32,
    state: &DiffTabState,
    live_right: Option<&TextBuffer>,
    pal: &DiffPalette,
) {
    let empty_rope = Rope::new();
    let right_rope = state
        .right_rope_override
        .as_ref()
        .or_else(|| live_right.map(TextBuffer::rope))
        .unwrap_or(&empty_rope);
    let (num_w, gutter_w) = super::inline_gutters(state, right_rope, cell_w);
    let code_clip = Rect::new(rect.x + gutter_w, rect.y, (rect.w - gutter_w).max(0.0), rect.h);

    let first_row = ((state.scroll_y - DIFF_PAD_TOP).max(0.0) / line_h).floor() as usize;
    let max_visible = (rect.h / line_h).ceil() as usize + 2;
    let end_row = (first_row + max_visible).min(state.inline_rows.len());
    let mut num_buf = [0_u8; 16];
    let active_hunk_idx = state.active_hunk_index();

    frame.within(rect, |frame| {
        frame.rect(Rect::new(rect.x + gutter_w - 1.0, rect.y, 1.0, rect.h), pal.gutter_divider);

        for row_idx in first_row..end_row {
            let row = &state.inline_rows[row_idx];
            let row_y = rect.y + DIFF_PAD_TOP + row_idx as f32 * line_h - state.scroll_y;
            let baseline = row_y + baseline_offset;
            let is_active_hunk = active_hunk_idx.is_some() && row.hunk_index == active_hunk_idx;

            match row.kind {
                InlineRowKind::Collapsed { hidden_count } => {
                    frame.rect(Rect::new(rect.x, row_y, rect.w, line_h), pal.collapsed_bg);
                    frame.cell_ascii_run(font, (rect.x + 16.0, baseline), cell_w, "... unchanged lines ...", pal.collapsed_fg, rect);
                    let digits = format_u32_ascii(&mut num_buf, hidden_count);
                    frame.cell_ascii_run(font, (rect.x + 16.0 + 25.0 * cell_w, baseline), cell_w, digits, pal.collapsed_fg, rect);
                    continue;
                }
                InlineRowKind::Removed => {
                    frame.rect(Rect::new(rect.x, row_y, rect.w, line_h), pal.removed_row_bg);
                }
                InlineRowKind::Added => {
                    frame.rect(Rect::new(rect.x, row_y, rect.w, line_h), pal.inserted_row_bg);
                }
                InlineRowKind::Unchanged => {}
            }
            if is_active_hunk {
                frame.rect(Rect::new(rect.x, row_y, 2.5, line_h), pal.active_hunk_accent);
            }

            if let Some(l_idx) = row.left_line {
                let digits = format_u32_ascii(&mut num_buf, l_idx + 1);
                let nx = rect.x + num_w - 6.0 - digits.len() as f32 * cell_w;
                frame.cell_ascii_run(font, (nx, baseline), cell_w, digits, pal.gutter_fg, rect);
            }
            if let Some(r_idx) = row.right_line {
                let digits = format_u32_ascii(&mut num_buf, r_idx + 1);
                let nx = rect.x + num_w * 2.0 - 6.0 - digits.len() as f32 * cell_w;
                frame.cell_ascii_run(font, (nx, baseline), cell_w, digits, pal.gutter_fg, rect);
            }

            let sign = match row.kind {
                InlineRowKind::Removed => "-",
                InlineRowKind::Added => "+",
                InlineRowKind::Unchanged | InlineRowKind::Collapsed { .. } => " ",
            };
            frame.cell_ascii_run(font, (rect.x + num_w * 2.0 + 4.0, baseline), cell_w, sign, pal.gutter_fg, rect);

            let code_x = rect.x + gutter_w + 6.0 - state.scroll_x;
            match row.kind {
                InlineRowKind::Removed => {
                    if let Some(l_idx) = row.left_line {
                        draw_rope_line_with_highlights(
                            frame, font, &state.left_rope, l_idx, code_x, row_y, baseline, cell_w,
                            line_h, tab_width, &row.char_highlights, pal.removed_char_bg, pal.editor_fg, code_clip,
                        );
                    }
                }
                InlineRowKind::Added | InlineRowKind::Unchanged => {
                    if let Some(r_idx) = row.right_line {
                        draw_rope_line_with_highlights(
                            frame, font, right_rope, r_idx, code_x, row_y, baseline, cell_w,
                            line_h, tab_width, &row.char_highlights, pal.inserted_char_bg, pal.editor_fg, code_clip,
                        );
                    }
                }
                InlineRowKind::Collapsed { .. } => {}
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_rope_line_with_highlights(
    frame: &mut Frame<'_>,
    font: Font,
    rope: &Rope,
    line_idx: u32,
    code_x: f32,
    row_y: f32,
    baseline: f32,
    cell_w: f32,
    line_h: f32,
    tab_width: u32,
    highlights: &[Range<usize>],
    highlight_bg: Color,
    fg: Color,
    clip: Rect,
) {
    let idx = line_idx as usize;
    if idx >= rope.len_lines() {
        return;
    }
    let slice = rope.line(idx);
    let cow: std::borrow::Cow<'_, str> = match slice.as_str() {
        Some(s) => std::borrow::Cow::Borrowed(s),
        None => std::borrow::Cow::Owned(slice.to_string()),
    };
    let line_str = cow.trim_end_matches(['\r', '\n']);
    if line_str.is_empty() {
        return;
    }

    for range in highlights {
        if range.start >= range.end || range.start >= line_str.len() {
            continue;
        }
        let end = range.end.min(line_str.len());
        let x0 = code_x + byte_offset_to_cell_x(line_str, range.start, cell_w, tab_width);
        let x1 = code_x + byte_offset_to_cell_x(line_str, end, cell_w, tab_width);
        frame.rect_clipped(Rect::new(x0, row_y + 1.0, (x1 - x0).max(cell_w * 0.5), line_h - 2.0), 0.0, highlight_bg, clip);
    }

    if line_str.is_ascii() && !line_str.contains('\t') {
        let vis_start_col = ((clip.x - code_x).max(0.0) / cell_w).floor() as usize;
        let vis_end_col = ((clip.x + clip.w - code_x).max(0.0) / cell_w).ceil() as usize + 1;
        let start = vis_start_col.min(line_str.len());
        let end = vis_end_col.min(line_str.len());
        if start < end {
            frame.cell_ascii_run(font, (code_x + start as f32 * cell_w, baseline), cell_w, &line_str[start..end], fg, clip);
        }
        return;
    }

    let mut col = 0_u32;
    for ch in line_str.chars() {
        let cw = char_cell_width(ch, col, tab_width);
        let x = code_x + col as f32 * cell_w;
        if x > clip.x + clip.w {
            break;
        }
        if ch != '\t' && x + cw as f32 * cell_w >= clip.x {
            frame.cell_char(font, (x, baseline), cell_w, cw as usize, ch, fg, clip);
        }
        col += cw;
    }
}

fn byte_offset_to_cell_x(line_str: &str, byte_offset: usize, cell_w: f32, tab_width: u32) -> f32 {
    if line_str.is_ascii() && !line_str.contains('\t') {
        return byte_offset.min(line_str.len()) as f32 * cell_w;
    }
    let mut col = 0_u32;
    for (idx, ch) in line_str.char_indices() {
        if idx >= byte_offset {
            break;
        }
        col += char_cell_width(ch, col, tab_width);
    }
    col as f32 * cell_w
}

fn format_u32_ascii(buf: &mut [u8; 16], mut value: u32) -> &str {
    if value == 0 {
        buf[15] = b'0';
        return std::str::from_utf8(&buf[15..]).unwrap_or("0");
    }
    let mut pos = buf.len();
    while value > 0 && pos > 0 {
        pos -= 1;
        buf[pos] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    std::str::from_utf8(&buf[pos..]).unwrap_or("0")
}
