//! Pure-CPU `Frame::cell_*` code editor viewport orchestration (unwrapped & soft-wrapped).

use std::collections::BTreeSet;

use cpui::{Color, Rect};
use cpui_render::{Font, Frame, Path};
use lsp_types::Diagnostic;
use rscode_core::{LineDiffMark, Selection, TextBuffer};
use rscode_lsp::PositionEncoding;
use rscode_syntax::SyntaxSnapshot;
use rscode_theme::ThemePackage;

use super::draw::{
    char_range_x_on_line, draw_caret, draw_highlighted_slice, draw_line_diagnostic_squiggles,
    draw_rect_outline, draw_styled_segment, draw_whitespace_markers, right_aligned_ascii_digits,
};
use super::folds::{buffer_line_to_display_row, collect_visible_lines_into, hidden_ranges_into};
use super::wrap::{WrapSegment, compute_wrap_segments_into, effective_wrap_columns, is_line_hidden};
use super::{
    CODE_PAD_LEFT, EditorLayout, EditorPaintSnapshot, EditorRenderOptions, GUTTER_DIFF_W,
    LineNumbersMode, RenderWhitespaceMode, char_cell_width, string_cell_width,
    visual_cell_col_of_char,
};
use crate::to_cpui_color;

/// Paints the full pure-CPU code editor viewport in strict `O(visible_rows)` time.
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
        frame, rect, buf, syntax, gutter_diff, &[], PositionEncoding::Utf16, folded_starts,
        theme, snap, &mut visible_lines_buf, &mut hidden_ranges_buf, &mut squiggle_path,
    )
}

/// Zero-allocation variant of [`paint_editor_viewport`] using default [`EditorRenderOptions`].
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
    let opts = EditorRenderOptions::default();
    paint_editor_viewport_with_options(
        frame, rect, buf, syntax, gutter_diff, diagnostics, diag_encoding, folded_starts,
        theme, snap, &opts, visible_lines, hidden_ranges, squiggle_path,
    )
}

/// Settings-aware pure-CPU `Frame::cell_*` code editor viewport renderer supporting
/// dynamic font size, line height, tab size, line numbers, rulers, ligatures, whitespace,
/// cursor styles, bracket colorization, and soft word wrap.
#[allow(clippy::too_many_arguments)]
pub fn paint_editor_viewport_with_options(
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
    opts: &EditorRenderOptions,
    visible_lines: &mut Vec<(u32, u32)>,
    hidden_ranges: &mut Vec<(u32, u32)>,
    squiggle_path: &mut Path,
) -> f32 {
    let c = &theme.colors;
    let editor_bg = to_cpui_color(c.editor_bg);
    let editor_fg = to_cpui_color(c.editor_fg);
    let sel_bg = to_cpui_color(c.editor_selection_bg);
    let cursor_fg = to_cpui_color(c.editor_cursor_fg);
    let gutter_fg = to_cpui_color(c.editor_line_number_fg);
    let gutter_active_fg = to_cpui_color(c.editor_line_number_active_fg);
    // editorColorRegistry.ts: indent guides inherit editorWhitespace.foreground.
    let ws_color = to_cpui_color(c.editor_whitespace_fg);
    let indent_guide_color = c.editor_indent_guide.map_or(ws_color, to_cpui_color);
    let bracket_color = to_cpui_color(c.focus_border);
    let find_bg = to_cpui_color(c.editor_find_match_highlight_bg);
    let find_active_bg = sel_bg;
    let diff_added = to_cpui_color(c.diff_inserted_char_bg.opaque());
    let diff_modified = to_cpui_color(c.activity_bar_active_border);
    let diff_removed = to_cpui_color(c.editor_error_fg);
    let font = Font::mono(opts.font_size.clamp(6.0, 120.0));
    let metrics = frame.metrics(font);
    let cell_w = super::minimap::editor_cell_width(metrics.cell, font.size).max(4.0);
    let line_count = buf.line_count().max(1);
    let layout = EditorLayout::compute_with_metrics(line_count, cell_w, opts.line_height, opts.line_numbers);
    // viewLineOptions.ts: center the font box, leaving odd leading below the baseline.
    let baseline_offset = ((layout.line_h + metrics.ascent - metrics.descent) * 0.5).floor();
    let tab_width = opts.tab_width.max(1);

    hidden_ranges_into(&syntax.folds, folded_starts, hidden_ranges);
    let remaining = rect.w - layout.gutter_w;
    let minimap_w = if opts.minimap_enabled {
        (super::minimap::strip_width(remaining, cell_w, opts.font_size) + super::minimap::OVERVIEW_RULER_WIDTH)
            .min((remaining - 40.0).max(0.0))
    } else {
        0.0
    };
    let code_x = rect.x + layout.gutter_w;
    let code_w = (rect.w - layout.gutter_w - minimap_w).max(0.0);
    let wrap_cols = effective_wrap_columns(opts.word_wrap, code_w - CODE_PAD_LEFT, cell_w);
    let eff_scroll_x = if wrap_cols.is_some() { 0.0 } else { snap.scroll_x };

    let gutter_clip = Rect::new(rect.x, rect.y, layout.gutter_w.min(rect.w), rect.h);
    let code_clip = Rect::new(code_x, rect.y, code_w, rect.h);
    let code_origin_x = rect.x + layout.code_origin_x - eff_scroll_x;
    let min_col = ((eff_scroll_x - CODE_PAD_LEFT).max(0.0) / cell_w).floor() as u32;
    let max_col = min_col + ((code_w / cell_w).ceil() as u32).saturating_add(4);

    let primary_sel = buf.selections().primary();
    let primary_line = buf.char_to_point(primary_sel.head).line;
    let selections: &[Selection] = buf.selections().as_slice();
    let selection_empty = selection_is_empty(buf, snap);
    let matching_brackets = if primary_sel.is_caret() && snap.is_group_active && opts.bracket_pair_colorization {
        buf.matching_bracket_char(primary_sel.head)
    } else {
        None
    };
    let first_display_row = ((snap.scroll_y - layout.pad_top).max(0.0) / layout.line_h).floor() as u32;
    let visible_row_cap = ((rect.h / layout.line_h).ceil() as usize).saturating_add(2);
    let overlay = super::overlays::snapshot(snap.group_id);
    let decorations = overlay.decorations.as_deref().filter(|atlas| atlas.scale == frame.scale());
    let word = super::draw::focused_word(buf, syntax, snap.is_editor_focused && !overlay.covered);
    // renderLineHighlightOnlyWhenFocus defaults to false. Keep covered inactive panes dimmed.
    let show_current = snap.is_group_active || !overlay.covered;
    let mut widest = 0;
    frame.within(rect, |frame| {
        frame.rect(rect, editor_bg);
        for &r_col in &opts.rulers {
            let rx = code_origin_x + r_col as f32 * cell_w;
            if rx >= code_clip.x && rx <= code_clip.x + code_clip.w {
                frame.rect(Rect::new(rx, rect.y, 1.0, rect.h), indent_guide_color);
            }
        }

        if let Some(cols) = wrap_cols {
            paint_wrapped_rows(
                frame, rect, font, cell_w, baseline_offset, &layout, buf, syntax, gutter_diff,
                folded_starts, hidden_ranges, theme, snap, opts, cols, tab_width,
                first_display_row, visible_row_cap, primary_line, editor_fg, sel_bg,
                cursor_fg, gutter_fg, gutter_active_fg, diff_added, diff_modified, diff_removed,
                gutter_clip, code_clip, code_origin_x, word, show_current, decorations,
            );
            return;
        }
        collect_visible_lines_into(first_display_row, visible_row_cap, line_count, hidden_ranges, visible_lines);
        if visible_lines.is_empty() {
            return;
        }

        let (vis_first_char, vis_last_char) = if let (Some(&(_, first_l)), Some(&(_, last_l))) =
            (visible_lines.first(), visible_lines.last())
        {
            (
                buf.rope().line_to_char(first_l as usize),
                buf.rope().line_to_char((last_l as usize + 1).min(buf.rope().len_lines())),
            )
        } else {
            (0, 0)
        };

        let mut num_buf = [0_u8; 16];
        let preview = crate::group_view::symbol_preview(snap.group_id, snap.tab_id);
        for &(display_row, line) in visible_lines.iter() {
            let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - snap.scroll_y;
            if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
                continue;
            }
            let baseline = row_y + baseline_offset;
            let is_active_line = line == primary_line && show_current;
            paint_line_background(
                frame, Rect::new(code_clip.x, row_y, code_clip.w, layout.line_h), theme,
                is_active_line && opts.render_line_highlight && selection_empty,
                preview.is_some_and(|(start, end)| start <= line + 1 && line < end),
            );

            paint_gutter_row(
                frame, font, decorations, rect.x, row_y, &layout, opts.line_numbers,
                line, primary_line, is_active_line, gutter_diff, syntax, folded_starts,
                gutter_fg, gutter_active_fg, diff_added, diff_modified, diff_removed,
                gutter_clip, &mut num_buf,
            );

            let line_cow = buf.line_cow_without_newline(line);
            let line_str = line_cow.as_ref();
            widest = widest.max(string_cell_width(line_str, 0, tab_width));

            if !line_str.is_empty() {
                let mut lead_cells = 0_u32;
                for c in line_str.chars() {
                    if c == ' ' {
                        lead_cells += 1;
                    } else if c == '\t' {
                        lead_cells += char_cell_width('\t', lead_cells, tab_width);
                    } else {
                        break;
                    }
                }
                let mut guide_col = tab_width;
                while guide_col <= lead_cells {
                    let gx = code_origin_x + guide_col as f32 * cell_w;
                    if gx >= code_clip.x && gx <= code_clip.x + code_clip.w {
                        frame.rect(Rect::new(gx, row_y, 1.0, layout.line_h), indent_guide_color);
                    }
                    guide_col += tab_width;
                }
            }

            if let Some(matches) = &snap.find_matches
                && !matches.is_empty()
            {
                let start_idx = matches.partition_point(|r| r.end <= vis_first_char);
                for (offset, m) in matches[start_idx..].iter().enumerate() {
                    if m.start >= vis_last_char {
                        break;
                    }
                    let match_idx = start_idx + offset;
                    if let Some((x0, x1)) = char_range_x_on_line(buf, line, line_str, m.start, m.end, cell_w, tab_width) {
                        let bg = if match_idx == snap.active_find_match { find_active_bg } else { find_bg };
                        frame.rect_clipped(
                            Rect::new(code_origin_x + x0, row_y + 1.0, (x1 - x0).max(2.0), layout.line_h - 2.0),
                            0.0, bg, code_clip,
                        );
                    }
                }
            }

            for sel in selections {
                if sel.is_caret() {
                    continue;
                }
                if let Some((x0, x1)) = char_range_x_on_line(buf, line, line_str, sel.start(), sel.end(), cell_w, tab_width) {
                    frame.rect_clipped(Rect::new(code_origin_x + x0, row_y, x1 - x0, layout.line_h), 0.0, sel_bg, code_clip);
                }
            }

            if let Some((b1, b2)) = matching_brackets {
                for b_char in [b1, b2] {
                    if let Some((x0, x1)) = char_range_x_on_line(buf, line, line_str, b_char, b_char + 1, cell_w, tab_width) {
                        let br = Rect::new(code_origin_x + x0, row_y + 1.0, (x1 - x0).max(cell_w), layout.line_h - 2.0);
                        if br.x + br.w >= code_clip.x && br.x <= code_clip.x + code_clip.w {
                            draw_rect_outline(frame, br, bracket_color);
                        }
                    }
                }
            }

            let spans = syntax.line_highlights.get(line as usize).map_or(&[][..], Vec::as_slice);
            draw_highlighted_slice(
                frame, font, theme, editor_fg, (code_origin_x, baseline), cell_w, line_str,
                0, line_str.len(), spans, min_col, max_col, code_clip, tab_width, opts, word, row_y, decorations,
            );

            if opts.render_whitespace != RenderWhitespaceMode::None {
                let line_start_char = buf.rope().line_to_char(line as usize);
                draw_whitespace_markers(
                    frame, opts.render_whitespace, line_str, line_start_char, selections,
                    code_origin_x, row_y, layout.line_h, cell_w, tab_width, ws_color, code_clip,
                );
            }

            if !diagnostics.is_empty() {
                draw_line_diagnostic_squiggles(
                    frame, squiggle_path, buf, line, line_str, diagnostics, diag_encoding,
                    code_origin_x, row_y, layout.line_h, cell_w, tab_width, theme, code_clip,
                );
            }

            if folded_starts.contains(&line) {
                let end_col = string_cell_width(line_str, 0, tab_width);
                let ex = code_origin_x + (end_col + 1) as f32 * cell_w;
                frame.rect_clipped(Rect::new(ex - 2.0, row_y + 2.0, cell_w * 3.0 + 4.0, layout.line_h - 4.0), 0.0, sel_bg, code_clip);
                frame.cell_ascii_run(font, (ex, baseline), cell_w, "...", gutter_active_fg, code_clip);
            }
        }

        if overlay.bulb && selection_empty && diagnostics.is_empty() && snap.preedit.is_empty() {
            super::overlays::paint_bulb(frame, buf, syntax, theme, primary_line, &layout, tab_width,
                (code_origin_x, rect.y + layout.pad_top - snap.scroll_y), code_clip, visible_lines);
        }
        if minimap_w >= 16.0 {
            let minimap_rect = Rect::new(rect.x + rect.w - minimap_w, rect.y, minimap_w, rect.h);
            super::minimap::paint_editor_minimap_with_tabs(
                frame, minimap_rect, buf, syntax, theme, snap.scroll_y, layout.line_h, rect.h, tab_width, word,
            );
        }

        if snap.is_group_active {
            for sel in selections {
                let (c_line, c_col) = visual_cell_col_of_char(buf, sel.head, tab_width);
                let Some(display_row) = buffer_line_to_display_row(c_line, hidden_ranges) else {
                    continue;
                };
                let cy = rect.y + layout.pad_top + display_row as f32 * layout.line_h - snap.scroll_y;
                if cy + layout.line_h < rect.y || cy > rect.y + rect.h {
                    continue;
                }
                let mut cx = code_origin_x + c_col as f32 * cell_w;
                if *sel == primary_sel && !snap.preedit.is_empty() {
                    let pre_cells = string_cell_width(&snap.preedit, c_col, tab_width);
                    let pre_w = pre_cells as f32 * cell_w;
                    frame.rect_clipped(Rect::new(cx, cy, pre_w, layout.line_h), 0.0, editor_bg, code_clip);
                    let mut tmp_col = c_col;
                    draw_styled_segment(
                        frame, font, (code_origin_x, cy + baseline_offset), cell_w, &snap.preedit,
                        &mut tmp_col, min_col, max_col, editor_fg, code_clip, tab_width, opts.font_ligatures,
                    );
                    frame.rect_clipped(Rect::new(cx, cy + layout.line_h - 2.0, pre_w, 1.0), 0.0, editor_fg, code_clip);
                    let before = snap
                        .preedit_cursor
                        .as_ref()
                        .map(|r| r.start.min(snap.preedit.len()))
                        .filter(|&i| snap.preedit.is_char_boundary(i))
                        .map_or(snap.preedit.as_str(), |i| &snap.preedit[..i]);
                    cx += string_cell_width(before, c_col, tab_width) as f32 * cell_w;
                }
                if snap.blink_visible && cx >= code_clip.x - 1.0 && cx <= code_clip.x + code_clip.w {
                    draw_caret(frame, opts.cursor_style, cx, cy, cell_w, layout.line_h, cursor_fg, code_clip);
                }
            }
        }
    });

    // decorationsOverviewRuler.ts strokes at x=0 and y=0, half inside the canvas.
    let ruler_w = super::minimap::OVERVIEW_RULER_WIDTH.min(rect.w);
    if ruler_w > 1.0 && rect.h >= 1.0 {
        let left = rect.x + rect.w - ruler_w;
        let border = to_cpui_color(c.editor_overview_ruler_border);
        let stroke = border.alpha(border.a * 0.5);
        frame.rect(Rect::new(left, rect.y, 1.0, rect.h), stroke);
        frame.rect(Rect::new(left + 1.0, rect.y, ruler_w - 1.0, 1.0), stroke);
    }
    if wrap_cols.is_none() {
        let widest = buf.record_line_width(tab_width, widest);
        super::overlays::paint_scrollbar(frame, rect, buf, hidden_ranges,
            layout.line_h, snap, theme, overlay.opacity, (code_clip, widest, cell_w));
    }
    if snap.is_group_active && overlay.find_mounted && snap.find_matches.is_none() {
        crate::find_widget::paint_hidden_shadow(frame, rect, theme);
    }
    cell_w
}

// currentLineHighlight.ts suppresses the fill during a selection, including findModel.ts matches.
fn selection_is_empty(buf: &TextBuffer, snap: &EditorPaintSnapshot) -> bool {
    buf.selections().as_slice().iter().all(|s| s.is_caret())
        && snap.find_matches.as_ref().and_then(|m| m.get(snap.active_find_match)).is_none_or(|m| m.is_empty())
}

// editorOptions.ts defaults to "line". currentLineHighlight.ts uses a 2px border
// when the theme supplies no fill. Outline previews layer above the current line.
fn paint_line_background(frame: &mut Frame<'_>, row: Rect, theme: &ThemePackage, current: bool, preview: bool) {
    let colors = &theme.colors;
    if current {
        if colors.editor_line_highlight_bg.a != 0 {
            frame.rect(row, to_cpui_color(colors.editor_line_highlight_bg));
        } else if colors.editor_line_highlight_border.a != 0 {
            let border = to_cpui_color(colors.editor_line_highlight_border);
            draw_rect_outline(frame, row, border);
            if row.w > 2.0 {
                draw_rect_outline(frame, Rect::new(row.x + 1.0, row.y + 1.0, row.w - 2.0, row.h - 2.0), border);
            }
        }
    }
    if preview {
        frame.rect(row, to_cpui_color(colors.range_highlight_bg));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_gutter_row(
    frame: &mut Frame<'_>,
    font: Font,
    decorations: Option<&super::decorations::Decorations>,
    rect_x: f32,
    row_y: f32,
    layout: &EditorLayout,
    line_numbers: LineNumbersMode,
    line: u32,
    primary_line: u32,
    is_active_line: bool,
    gutter_diff: &[(u32, LineDiffMark)],
    syntax: &SyntaxSnapshot,
    folded_starts: &BTreeSet<u32>,
    gutter_fg: Color,
    gutter_active_fg: Color,
    diff_added: Color,
    diff_modified: Color,
    diff_removed: Color,
    gutter_clip: Rect,
    num_buf: &mut [u8; 16],
) {
    if !gutter_diff.is_empty() {
        let idx = gutter_diff.partition_point(|&(l, _)| l < line);
        if let Some(&(_, mark)) = gutter_diff.get(idx).filter(|&&(l, _)| l == line) {
            let bar_x = rect_x + layout.diff_bar_x;
            match mark {
                LineDiffMark::Added => {
                    frame.rect(Rect::new(bar_x, row_y + 1.0, GUTTER_DIFF_W, layout.line_h - 2.0), diff_added);
                }
                LineDiffMark::Modified => {
                    frame.rect(Rect::new(bar_x, row_y + 1.0, GUTTER_DIFF_W, layout.line_h - 2.0), diff_modified);
                }
                LineDiffMark::RemovedBelow => {
                    frame.rect(Rect::new(bar_x, row_y + layout.line_h - 3.0, GUTTER_DIFF_W + 3.0, 3.0), diff_removed);
                }
            }
        }
    }
    let m = frame.metrics(font);
    let baseline = row_y + ((layout.line_h + m.ascent - m.descent) * 0.5).round();
    if line_numbers != LineNumbersMode::Off {
        let val = if line_numbers == LineNumbersMode::Relative && line != primary_line {
            line.abs_diff(primary_line)
        } else {
            line + 1
        };
        let text = right_aligned_ascii_digits(num_buf, val);
        let right = rect_x + layout.line_num_right_x;
        if let Some(atlas) = decorations {
            atlas.draw_number(frame, right, row_y + layout.line_h * 0.5, text, is_active_line, gutter_clip);
        } else {
            let x = right - text.len() as f32 * layout.cell_w;
            let fg = if is_active_line { gutter_active_fg } else { gutter_fg };
            frame.cell_ascii_run(font, (x, baseline), layout.cell_w, text, fg, gutter_clip);
        }
    }
    // folding.css shows expanded controls only on margin hover.
    if (folded_starts.contains(&line) || super::minimap::pointer_in(gutter_clip))
        && let Some(fold) = syntax.folds.binary_search_by_key(&line, |f| f.start_line).ok().and_then(|i| syntax.folds.get(i)) {
        let chevron = if folded_starts.contains(&fold.start_line) { '▸' } else { '▾' };
        frame.cell_char(
            font, (rect_x + layout.fold_x, baseline), layout.cell_w, 1, chevron,
            if is_active_line { gutter_active_fg } else { gutter_fg },
            gutter_clip,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_wrapped_rows(
    frame: &mut Frame<'_>,
    rect: Rect,
    font: Font,
    cell_w: f32,
    baseline_offset: f32,
    layout: &EditorLayout,
    buf: &TextBuffer,
    syntax: &SyntaxSnapshot,
    gutter_diff: &[(u32, LineDiffMark)],
    folded_starts: &BTreeSet<u32>,
    hidden_ranges: &[(u32, u32)],
    theme: &ThemePackage,
    snap: &EditorPaintSnapshot,
    opts: &EditorRenderOptions,
    wrap_cols: u32,
    tab_width: u32,
    first_display_row: u32,
    visible_row_cap: usize,
    primary_line: u32,
    editor_fg: Color,
    sel_bg: Color,
    cursor_fg: Color,
    gutter_fg: Color,
    gutter_active_fg: Color,
    diff_added: Color,
    diff_modified: Color,
    diff_removed: Color,
    gutter_clip: Rect,
    code_clip: Rect,
    code_origin_x: f32,
    word: Option<ropey::RopeSlice<'_>>,
    show_current: bool,
    decorations: Option<&super::decorations::Decorations>,
) {
    let line_count = buf.line_count().max(1);
    let mut segs: Vec<WrapSegment> = Vec::new();
    let mut num_buf = [0_u8; 16];
    let preview = crate::group_view::symbol_preview(snap.group_id, snap.tab_id);
    let mut vis_row = 0_u32;
    let end_vis_row = first_display_row.saturating_add(visible_row_cap as u32);
    let selections = buf.selections().as_slice();
    let selection_empty = selection_is_empty(buf, snap);

    for line in 0..line_count {
        if is_line_hidden(line, hidden_ranges) {
            continue;
        }
        let line_cow = buf.line_cow_without_newline(line);
        let line_str = line_cow.as_ref();
        compute_wrap_segments_into(line_str, wrap_cols, tab_width, &mut segs);
        let line_start_char = buf.rope().line_to_char(line as usize);
        let spans = syntax.line_highlights.get(line as usize).map_or(&[][..], Vec::as_slice);
        let is_active_line = line == primary_line && show_current;

        for (seg_idx, seg) in segs.iter().enumerate() {
            let cur_row = vis_row;
            vis_row = vis_row.saturating_add(1);
            if cur_row < first_display_row {
                continue;
            }
            if cur_row >= end_vis_row {
                return;
            }
            let row_y = rect.y + layout.pad_top + cur_row as f32 * layout.line_h - snap.scroll_y;
            let baseline = row_y + baseline_offset;
            paint_line_background(
                frame, Rect::new(code_clip.x, row_y, code_clip.w, layout.line_h), theme,
                is_active_line && opts.render_line_highlight && selection_empty,
                preview.is_some_and(|(start, end)| start <= line + 1 && line < end),
            );
            if seg_idx == 0 {
                paint_gutter_row(
                    frame, font, decorations, rect.x, row_y, layout, opts.line_numbers,
                    line, primary_line, is_active_line, gutter_diff, syntax, folded_starts,
                    gutter_fg, gutter_active_fg, diff_added, diff_modified, diff_removed,
                    gutter_clip, &mut num_buf,
                );
            }
            for sel in selections {
                if sel.is_caret() {
                    continue;
                }
                let s_abs = line_start_char + seg.char_start;
                let e_abs = line_start_char + seg.char_end;
                let os = sel.start().max(s_abs);
                let oe = sel.end().min(e_abs);
                if os < oe {
                    let sub_str = &line_str[seg.byte_start..seg.byte_end];
                    let rel_s = os - s_abs;
                    let rel_e = oe - s_abs;
                    let mut c = seg.start_col;
                    let mut x0 = 0.0_f32;
                    let mut x1 = seg.cell_len as f32 * cell_w;
                    for (ci, ch) in sub_str.chars().enumerate() {
                        if ci == rel_s {
                            x0 = (c - seg.start_col) as f32 * cell_w;
                        }
                        if ci == rel_e {
                            x1 = (c - seg.start_col) as f32 * cell_w;
                            break;
                        }
                        c += char_cell_width(ch, c, tab_width);
                    }
                    frame.rect_clipped(Rect::new(code_origin_x + x0, row_y, (x1 - x0).max(2.0), layout.line_h), 0.0, sel_bg, code_clip);
                }
            }
            draw_highlighted_slice(
                frame, font, theme, editor_fg, (code_origin_x, baseline), cell_w, line_str,
                seg.byte_start, seg.byte_end, spans, 0, wrap_cols.saturating_add(4), code_clip,
                tab_width, opts, word, row_y, decorations,
            );
            if snap.is_group_active && snap.blink_visible {
                for sel in selections {
                    let s_abs = line_start_char + seg.char_start;
                    let e_abs = line_start_char + seg.char_end;
                    let on_this_seg = if seg_idx + 1 == segs.len() {
                        sel.head >= s_abs && sel.head <= e_abs
                    } else {
                        sel.head >= s_abs && sel.head < e_abs
                    };
                    if on_this_seg {
                        let rel = sel.head - s_abs;
                        let mut c = seg.start_col;
                        for ch in line_str[seg.byte_start..seg.byte_end].chars().take(rel) {
                            c += char_cell_width(ch, c, tab_width);
                        }
                        let cx = code_origin_x + (c - seg.start_col) as f32 * cell_w;
                        draw_caret(frame, opts.cursor_style, cx, row_y, cell_w, layout.line_h, cursor_fg, code_clip);
                    }
                }
            }
        }
    }
}
