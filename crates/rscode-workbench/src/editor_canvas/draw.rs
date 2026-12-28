//! Low-level `Frame::cell_*` text run, whitespace, caret, and wavy diagnostic primitives.

use cpui::{Color, Rect};
use cpui_render::{Font, Frame, LineCap, LineJoin, Path, StrokeStyle};
use lsp_types::{Diagnostic, DiagnosticSeverity};
use rscode_core::{Selection, TextBuffer};
use rscode_lsp::{PositionEncoding, lsp_position_to_char_idx};
use rscode_syntax::HighlightSpan;
use rscode_theme::{Rgba8, ThemePackage};

use super::{CursorStyleMode, RenderWhitespaceMode, char_cell_width};
use crate::to_cpui_color;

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

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_styled_segment(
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
    tab_width: u32,
    ligatures: bool,
) {
    if seg.is_empty() {
        return;
    }
    if seg.is_ascii() {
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
            if ligatures
                && is_ligature_candidate(visible)
                && frame.cell_ligatures(font, (draw_x, baseline), cell_w, visible, color, clip)
            {
                return;
            }
            frame.cell_ascii_run(font, (draw_x, baseline), cell_w, visible, color, clip);
            return;
        }
        for part in seg.split_inclusive('\t') {
            if let Some(prefix) = part.strip_suffix('\t') {
                if !prefix.is_empty() {
                    draw_styled_segment(
                        frame, font, (code_x0, baseline), cell_w, prefix, col, min_col, max_col,
                        color, clip, tab_width, ligatures,
                    );
                }
                *col += char_cell_width('\t', *col, tab_width);
            } else {
                draw_styled_segment(
                    frame, font, (code_x0, baseline), cell_w, part, col, min_col, max_col, color,
                    clip, tab_width, ligatures,
                );
            }
        }
        return;
    }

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
            let mut tmp_col = start_c;
            draw_styled_segment(
                frame, font, (code_x0, baseline), cell_w, &seg[start_b..byte_idx],
                &mut tmp_col, min_col, max_col, color, clip, tab_width, ligatures,
            );
        }
        let w = char_cell_width(c, *col, tab_width);
        if c != '\t' && *col + w > min_col && *col < max_col {
            let draw_x = code_x0 + *col as f32 * cell_w;
            if w > 1 || c.is_ascii() {
                frame.cell_char(font, (draw_x, baseline), cell_w, w as usize, c, color, clip);
            } else {
                let mut buf = [0_u8; 4];
                frame.cell_text(font, (draw_x, baseline), cell_w, 1, c.encode_utf8(&mut buf), color, clip);
            }
        }
        *col += w;
    }
    if let Some((start_b, start_c)) = ascii_start {
        let mut tmp_col = start_c;
        draw_styled_segment(
            frame, font, (code_x0, baseline), cell_w, &seg[start_b..],
            &mut tmp_col, min_col, max_col, color, clip, tab_width, ligatures,
        );
    }
}

pub(super) fn word_token(span: &HighlightSpan) -> bool {
    use rscode_theme::SyntaxCapture::{Attribute, Constant, Keyword, KeywordControl};
    span.style_id == Keyword.style_id() || span.style_id == KeywordControl.style_id()
        || (Constant.style_id().0..=Attribute.style_id().0).contains(&span.style_id.0)
}

// textualHighlightProvider.ts uses whole words, including language keywords.
// shortcut: match complete syntax tokens until documentHighlights supplies semantic ranges.
pub(super) fn focused_word<'a>(
    buf: &'a TextBuffer, syntax: &rscode_syntax::SyntaxSnapshot, focused: bool,
) -> Option<ropey::RopeSlice<'a>> {
    let caret = buf.selections().primary();
    if !focused || !caret.is_caret() || buf.selections().as_slice().len() != 1 || syntax.version != buf.version() {
        return None;
    }
    let point = buf.char_to_point(caret.head);
    let spans = syntax.line_highlights.get(point.line as usize)?;
    let byte = point.col_utf8 as usize;
    let span = spans.iter().find(|s| word_token(s) && (s.byte_range.start..=s.byte_range.end).contains(&byte))?;
    buf.rope().line(point.line as usize).get_byte_slice(span.byte_range.clone())
}

#[test]
fn word_highlight_includes_focused_keywords_and_identifiers() {
    use rscode_core::{BufferId, SelectionSet};
    let id = BufferId(1);
    let mut buf = TextBuffer::from_str(id, "export function greet() { greet(); }");
    let syntax = rscode_syntax::SyntaxEngine::new().parse_full(
        id, buf.version(), rscode_syntax::LanguageId::TypeScript, buf.rope(),
    );
    assert_eq!(focused_word(&buf, &syntax, true).unwrap(), "export");
    buf.set_selections(SelectionSet::single(Selection::caret(23)));
    assert!(focused_word(&buf, &syntax, true).is_none());
    buf.set_selections(SelectionSet::single(Selection::caret(17)));
    assert!(focused_word(&buf, &syntax, false).is_none());
    assert_eq!(focused_word(&buf, &syntax, true).unwrap(), "greet");
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_highlighted_slice(
    frame: &mut Frame<'_>,
    base_font: Font,
    theme: &ThemePackage,
    default_fg: Color,
    (code_x0, baseline): (f32, f32),
    cell_w: f32,
    line_str: &str,
    slice_byte_start: usize,
    slice_byte_end: usize,
    spans: &[HighlightSpan],
    min_col: u32,
    max_col: u32,
    clip: Rect,
    tab_width: u32,
    opts: &super::EditorRenderOptions,
    word: Option<ropey::RopeSlice<'_>>,
    row_y: f32,
    decorations: Option<&super::decorations::Decorations>,
) {
    let seg_str = &line_str[slice_byte_start..slice_byte_end];
    if seg_str.is_empty() {
        return;
    }
    let ligatures = opts.font_ligatures;
    let mut cursor = slice_byte_start;
    let mut col = 0_u32;

    if spans.is_empty() {
        draw_styled_segment(
            frame, base_font, (code_x0, baseline), cell_w, seg_str, &mut col, min_col, max_col,
            default_fg, clip, tab_width, ligatures,
        );
        return;
    }

    for span in spans {
        if col >= max_col || span.byte_range.start >= slice_byte_end {
            break;
        }
        if span.byte_range.end <= slice_byte_start {
            continue;
        }
        let s = span.byte_range.start.max(slice_byte_start).min(slice_byte_end);
        let e = span.byte_range.end.min(slice_byte_end);
        if s >= e || !line_str.is_char_boundary(s) || !line_str.is_char_boundary(e) {
            continue;
        }
        if s > cursor && line_str.is_char_boundary(cursor) {
            draw_styled_segment(
                frame, base_font, (code_x0, baseline), cell_w, &line_str[cursor..s], &mut col,
                min_col, max_col, default_fg, clip, tab_width, ligatures,
            );
        }
        if word_token(span)
            && let Some(word) = word
            && line_str.get(span.byte_range.clone()).is_some_and(|text| word == text)
        {
            let x = code_x0 + col as f32 * cell_w;
            let width = super::string_cell_width(&line_str[s..e], col, tab_width) as f32 * cell_w;
            let bg = to_cpui_color(theme.colors.editor_word_highlight_bg);
            frame.rect_clipped(Rect::new(x, row_y, width, opts.line_height), 0.0, bg, clip);
        }
        let style = theme.style_for_span(span, opts.bracket_pair_colorization);
        // colorizedBracketPairsDecorationProvider.ts:53–66 emits inline decorations.
        if opts.bracket_pair_colorization && span.bracket_class.is_some()
            && !style.bold && !style.italic && col >= min_col
            && let (Some(atlas), Some(fg)) = (decorations, style.fg)
            && atlas.bracket(frame, (code_x0 + col as f32 * cell_w, row_y + opts.line_height * 0.5),
                &line_str[s..e], fg, clip)
        {
            col += 1;
            cursor = e;
            continue;
        }
        let token = &line_str[s..e];
        // viewLineRenderer.ts keeps template delimiters on the same monospace grid as identifiers.
        if (word_token(span) || span.style_id == rscode_theme::SyntaxCapture::TemplateExpression.style_id())
            && !style.bold && !style.italic
            && col >= min_col && col + token.len() as u32 <= max_col
            && !(ligatures && is_ligature_candidate(token))
            && let (Some(atlas), Some(fg)) = (decorations, style.fg)
            && atlas.word(frame, (code_x0 + col as f32 * cell_w, row_y + opts.line_height * 0.5),
                cell_w, token, fg, clip)
        {
            col += token.len() as u32;
            cursor = e;
            continue;
        }
        let color = style.fg.map_or(default_fg, to_cpui_color);
        let mut font = base_font;
        if style.bold {
            font = font.bold();
        }
        if style.italic {
            font = font.italic();
        }
        draw_styled_segment(
            frame, font, (code_x0, baseline), cell_w, &line_str[s..e], &mut col, min_col,
            max_col, color, clip, tab_width, ligatures,
        );
        cursor = e;
    }

    if cursor < slice_byte_end && col < max_col && line_str.is_char_boundary(cursor) {
        draw_styled_segment(
            frame, base_font, (code_x0, baseline), cell_w, &line_str[cursor..slice_byte_end],
            &mut col, min_col, max_col, default_fg, clip, tab_width, ligatures,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_whitespace_markers(
    frame: &mut Frame<'_>,
    mode: RenderWhitespaceMode,
    line_str: &str,
    line_start_char: usize,
    selections: &[Selection],
    code_origin_x: f32,
    row_y: f32,
    line_h: f32,
    cell_w: f32,
    tab_width: u32,
    color: Color,
    clip: Rect,
) {
    if mode == RenderWhitespaceMode::None || line_str.is_empty() {
        return;
    }
    let last_non_ws = line_str
        .char_indices()
        .rfind(|&(_, c)| c != ' ' && c != '\t')
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let mut col = 0_u32;
    let mid_y = (row_y + line_h * 0.5).round();
    for (i, (byte_idx, c)) in line_str.char_indices().enumerate() {
        let w = char_cell_width(c, col, tab_width);
        let draw = match mode {
            RenderWhitespaceMode::None => false,
            RenderWhitespaceMode::All => c == ' ' || c == '\t',
            RenderWhitespaceMode::Trailing => (c == ' ' || c == '\t') && byte_idx >= last_non_ws,
            RenderWhitespaceMode::Boundary => (c == ' ' || c == '\t') && (i == 0 || byte_idx >= last_non_ws),
            RenderWhitespaceMode::Selection => {
                let ci = line_start_char + i;
                (c == ' ' || c == '\t')
                    && selections.iter().any(|s| !s.is_caret() && ci >= s.start() && ci < s.end())
            }
        };
        if draw {
            let x = code_origin_x + col as f32 * cell_w;
            if x >= clip.x && x <= clip.x + clip.w {
                if c == ' ' {
                    frame.rect_clipped(Rect::new(x + cell_w * 0.4, mid_y, 2.0, 2.0), 0.0, color, clip);
                } else {
                    frame.rect_clipped(Rect::new(x + 2.0, mid_y, (w as f32 * cell_w - 4.0).max(2.0), 1.0), 0.0, color, clip);
                }
            }
        }
        col += w;
    }
}

pub(crate) fn char_range_x_on_line(
    buf: &TextBuffer,
    line: u32,
    line_str: &str,
    range_start: usize,
    range_end: usize,
    cell_w: f32,
    tab_width: u32,
) -> Option<(f32, f32)> {
    let line_start = buf.rope().line_to_char(line as usize);
    let line_len_chars = line_str.chars().count();
    let line_end = line_start + line_len_chars;
    let s = range_start.max(line_start);
    let e = range_end.min(line_end);
    if s > line_end || e < line_start || s == e {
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
        col += char_cell_width(c, col, tab_width);
    }
    if !got_s {
        x0 = col as f32 * cell_w;
    }
    if rel_e >= line_len_chars {
        x1 = col as f32 * cell_w;
    }
    (x1 > x0).then_some((x0, x1))
}

pub(crate) fn draw_rect_outline(frame: &mut Frame<'_>, rect: Rect, color: Color) {
    frame.rect(Rect::new(rect.x, rect.y, rect.w, 1.0), color);
    frame.rect(Rect::new(rect.x, rect.y + rect.h - 1.0, rect.w, 1.0), color);
    frame.rect(Rect::new(rect.x, rect.y, 1.0, rect.h), color);
    frame.rect(Rect::new(rect.x + rect.w - 1.0, rect.y, 1.0, rect.h), color);
}

pub(crate) fn right_aligned_ascii_digits(buf: &mut [u8; 16], mut value: u32) -> &str {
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_caret(
    frame: &mut Frame<'_>,
    style: CursorStyleMode,
    cx: f32,
    cy: f32,
    cell_w: f32,
    line_h: f32,
    color: Color,
    clip: Rect,
) {
    match style {
        CursorStyleMode::Line => {
            frame.rect_clipped(Rect::new(cx, cy + 1.0, 2.0, line_h - 2.0), 0.0, color, clip);
        }
        CursorStyleMode::Block => {
            frame.rect_clipped(Rect::new(cx, cy + 1.0, cell_w, line_h - 2.0), 0.0, color.alpha(0.65), clip);
        }
        CursorStyleMode::Underline => {
            frame.rect_clipped(Rect::new(cx, cy + line_h - 2.0, cell_w, 2.0), 0.0, color, clip);
        }
    }
}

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
pub(crate) fn draw_line_diagnostic_squiggles(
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
    tab_width: u32,
    theme: &ThemePackage,
    clip: Rect,
) {
    let base_y = row_y + line_h - 3.0;
    let style = StrokeStyle::new(1.2).cap(LineCap::Round).join(LineJoin::Round);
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
            match char_range_x_on_line(buf, line, line_str, start_c, end_c, cell_w, tab_width) {
                Some(pair) => pair,
                None => continue,
            }
        } else {
            let rel = start_c.saturating_sub(line_start_char).min(line_len_chars);
            let mut col = 0_u32;
            for c in line_str.chars().take(rel) {
                col += char_cell_width(c, col, tab_width);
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
