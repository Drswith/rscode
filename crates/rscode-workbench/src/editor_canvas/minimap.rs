//! Pure-CPU zero-allocation editor minimap strip & overview ruler (`ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/editor/browser/viewParts/minimap/minimap.css`
//! - `src/vs/editor/common/config/editorOptions.ts` (`editor.minimap.enabled`)

use cpui::Rect;
use cpui_render::Frame;
use rscode_core::{BufferId, TextBuffer};
use rscode_syntax::SyntaxSnapshot;
use rscode_theme::{Rgba8, ThemePackage};
use std::cell::RefCell;

use crate::to_cpui_color;

/// editorOptions.ts caps the minimap at 120 single-pixel columns.
pub const MINIMAP_STRIP_WIDTH: f32 = 120.0;
/// Width of the overview ruler gutter on the far right edge.
pub const OVERVIEW_RULER_WIDTH: f32 = 14.0;
/// Combined right gutter width reserved when `editor.minimap.enabled == true`.
pub const MINIMAP_TOTAL_WIDTH: f32 = MINIMAP_STRIP_WIDTH + OVERVIEW_RULER_WIDTH;

struct MinimapBitmapCache {
    buffer_id: BufferId,
    buffer_version: u64,
    syntax_version: u64,
    language: rscode_syntax::LanguageId,
    line_count: u32,
    len_bytes: usize,
    sample_hash: u64,
    theme_id: String,
    is_dark: bool,
    default_fg: Option<Rgba8>,
    syntax_hash: u64,
    columns: u32,
    height_px: u32,
    max_draw_lines: u32,
    tab_width: u32,
    rgba: Vec<u8>,
}

impl Default for MinimapBitmapCache {
    fn default() -> Self {
        Self {
            buffer_id: BufferId(u64::MAX),
            buffer_version: u64::MAX,
            syntax_version: u64::MAX,
            language: rscode_syntax::LanguageId::PlainText,
            line_count: 0,
            len_bytes: 0,
            sample_hash: 0,
            theme_id: String::new(),
            is_dark: true,
            default_fg: None,
            syntax_hash: 0,
            columns: 0,
            height_px: 0,
            max_draw_lines: 0,
            tab_width: 0,
            rgba: Vec::new(),
        }
    }
}

fn minimap_syntax_hash(theme: &ThemePackage) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    theme.syntax_table.len().hash(&mut h);
    for style in &theme.syntax_table {
        style.fg.map(|c| (c.r, c.g, c.b, c.a)).hash(&mut h);
    }
    h.finish()
}

fn minimap_sample_hash(buf: &TextBuffer, line_count: u32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for line in [0, 1, line_count.saturating_sub(1)] {
        if line < line_count {
            buf.line_cow_without_newline(line).hash(&mut h);
        }
    }
    h.finish()
}

thread_local! {
    // ui() and custom-area paint() run on the same thread, with one pointer per window.
    static POINTER: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
    static BITMAP_CACHE: RefCell<MinimapBitmapCache> = RefCell::new(MinimapBitmapCache::default());
}

pub(crate) fn pointer_in(rect: Rect) -> bool {
    POINTER.get().is_some_and(|(x, y)| rect.contains(x, y))
}

pub(crate) fn update_pointer(canvas: Rect, width: f32, pointer: Option<(f32, f32)>) -> bool {
    POINTER.set(pointer);
    pointer.is_some_and(|(x, y)| {
        let strip = Rect::new(canvas.right() - width, canvas.y, (width - OVERVIEW_RULER_WIDTH).max(0.), canvas.h);
        crate::vsc_ui::hit::visible_bounds(strip, canvas).contains(x, y)
    })
}

#[test]
fn minimap_hover_excludes_editor_and_overview_ruler() {
    let canvas = Rect::new(300.0, 90.0, 600.0, 400.0);
    assert!(!update_pointer(canvas, MINIMAP_TOTAL_WIDTH, Some((760.0, 100.0))));
    assert!(update_pointer(canvas, MINIMAP_TOTAL_WIDTH, Some((820.0, 100.0))));
    assert!(!update_pointer(canvas, MINIMAP_TOTAL_WIDTH, Some((895.0, 100.0))));
    assert!(!update_pointer(canvas, 48., Some((820., 100.))));
    assert!(update_pointer(canvas, 48., Some((852., 100.))));
    assert!(!update_pointer(canvas, 0., Some((852., 100.))));
    assert!(!update_pointer(canvas, 0., None));
}

// editorOptions.ts:3044, 1px per column, leaving 2px for the cursor.
pub(crate) fn strip_width(remaining: f32, cell_w: f32, font_size: f32) -> f32 {
    let cell_w = editor_cell_width(cell_w, font_size);
    let columns = ((remaining - OVERVIEW_RULER_WIDTH - 2.0) / (cell_w + 1.0)).floor();
    (columns.max(0.0) + 8.0).min(MINIMAP_STRIP_WIDTH)
}

pub(crate) fn editor_cell_width(cell_w: f32, font_size: f32) -> f32 {
    // fontInfo.ts defaults to Menlo on macOS. Its 'n' advances 1233 units per 2048 em
    // (fontMeasurements.ts), whereas cpui's fallback monospace cell uses 0.6 em.
    // charWidthReader.ts:115–135 measures the integer offsetWidth of 256 copies.
    if cfg!(target_os = "macos") {
        (font_size * (1233.0 / 2048.0) * 256.0).round() / 256.0
    } else {
        cell_w
    }
}

#[test]
fn minimap_fits_visible_columns_and_caps_wide_editors() {
    #[cfg(target_os = "macos")]
    assert_eq!(editor_cell_width(0.0, 13.0), 2004.0 / 256.0);
    assert_eq!(strip_width(853.0, 7.828125, 13.0), 102.0);
    assert_eq!(strip_width(862.0, 7.828125, 13.0), 103.0);
    assert_eq!(strip_width(2000.0, 7.828125, 13.0), 120.0);
}

/// Returns the maximum reserved right gutter width (`0.0` when disabled).
#[inline]
#[must_use]
pub const fn minimap_gutter_width(enabled: bool) -> f32 {
    if enabled {
        MINIMAP_TOTAL_WIDTH
    } else {
        0.0
    }
}

// Code OSS 1.151.1 minimapPreBaked.ts, scale 1, two coverage bytes per glyph.
// Copyright (c) Microsoft Corporation. MIT license.
const COVERAGE: [u8; 192] = [
    0, 0, 81, 29, 99, 0, 207, 96, 156, 112, 150, 69, 167, 132, 50, 0,
    86, 66, 87, 65, 113, 72, 112, 33, 0, 60, 69, 25, 0, 39, 77, 53,
    215, 98, 117, 94, 139, 98, 156, 91, 168, 86, 175, 87, 186, 100, 149, 48,
    193, 103, 209, 81, 42, 39, 42, 63, 96, 56, 96, 68, 96, 57, 133, 38,
    188, 162, 169, 104, 219, 111, 137, 87, 199, 104, 190, 95, 190, 47, 180, 103,
    207, 93, 141, 91, 121, 93, 199, 98, 91, 93, 255, 80, 222, 100, 196, 102,
    219, 47, 196, 124, 216, 96, 166, 94, 154, 46, 185, 108, 181, 76, 224, 109,
    167, 99, 171, 46, 162, 104, 96, 82, 77, 55, 99, 83, 102, 1, 0, 81,
    22, 0, 129, 119, 168, 112, 94, 83, 171, 115, 142, 106, 152, 47, 136, 186,
    163, 91, 95, 91, 98, 109, 156, 99, 107, 68, 155, 115, 126, 91, 123, 103,
    133, 152, 134, 154, 102, 47, 107, 91, 133, 66, 112, 108, 112, 76, 128, 115,
    106, 96, 117, 120, 104, 91, 112, 89, 74, 73, 113, 90, 69, 34, 231, 146,
];

// minimapCharSheet.ts maps out-of-range codepoints modulo CHAR_COUNT at scale 1.
fn glyph_coverage(ch: char) -> [u8; 2] {
    let index = 2 * ((ch as usize + 96 - 32) % 96);
    [COVERAGE[index], COVERAGE[index + 1]]
}

#[test]
fn minimap_samples_both_rows_and_wraps_non_ascii() {
    assert_eq!(glyph_coverage(' '), [0, 0]);
    assert_eq!(glyph_coverage('d'), [171, 115]);
    assert_eq!(glyph_coverage('Ä'), glyph_coverage('d'));
}

/// Paints a lightweight, zero-allocation pure-CPU minimap strip + subtle overview ruler
/// strictly over the visible minimap vertical slice (`O(minimap_rows)`).
#[allow(clippy::too_many_arguments)]
pub fn paint_editor_minimap(
    frame: &mut Frame<'_>,
    minimap_rect: Rect,
    buf: &TextBuffer,
    syntax: &SyntaxSnapshot,
    theme: &ThemePackage,
    scroll_y: f32,
    line_h: f32,
    viewport_h: f32,
) {
    paint_editor_minimap_with_tabs(
        frame, minimap_rect, buf, syntax, theme, scroll_y, line_h, viewport_h, super::EDITOR_TAB_WIDTH, None,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_editor_minimap_with_tabs(
    frame: &mut Frame<'_>,
    minimap_rect: Rect,
    buf: &TextBuffer,
    syntax: &SyntaxSnapshot,
    theme: &ThemePackage,
    scroll_y: f32,
    line_h: f32,
    viewport_h: f32,
    tab_width: u32,
    word: Option<ropey::RopeSlice<'_>>,
) {
    if minimap_rect.w < 16.0 || minimap_rect.h < 8.0 {
        return;
    }

    let bg = to_cpui_color(theme.colors.editor_bg);
    let default_fg = to_cpui_color(theme.colors.editor_fg);

    let strip_w = (minimap_rect.w - OVERVIEW_RULER_WIDTH).max(0.0);
    let strip_rect = Rect::new(minimap_rect.x, minimap_rect.y, strip_w, minimap_rect.h);
    let line_count = buf.line_count().max(1);

    frame.within(minimap_rect, |frame| {
        frame.rect(minimap_rect, bg);

        // editorOptions.ts: character mode uses two rows per glyph and an 8px gutter.
        let row_step = 2.0_f32;
        let run_h = 2.0_f32;
        let pad_x = 8.0_f32;
        let max_rows = (minimap_rect.h / row_step).floor().max(0.0) as u32;
        let max_draw_lines = max_rows.min(line_count);
        let columns = (strip_w - pad_x).max(0.0) as u32;
        // minimapCharRenderer.ts softens the same sheet differently on light surfaces.
        let soften = if theme.is_dark { 12.0 / 15.0 } else { 50.0 / 60.0 };

        let highlight = word.map(|word| {
            // wordHighlighter.ts:846–851 registers model IDs and a separate editor
            // collection (codeEditorWidget.ts:2506). minimap.ts:2156,2228 deduplicates
            // the row highlight only. Composite both inline decorations in one fill.
            let ink = theme.colors.minimap_selection_occurrence_highlight();
            (word, to_cpui_color(ink), to_cpui_color(ink.composite_over(ink)))
        });
        // minimapColors.ts marks repeated selections. Defer the first hit until a second
        // is visible so a lone symbol needs neither a marker nor a separate search.
        let mut first_hit = None;
        let mut highlighted_y = None;
        let height_px = max_draw_lines.saturating_mul(2);
        let default_fg_rgba = theme.colors.editor_fg;
        if columns > 0 && height_px > 0 && (frame.scale() - 1.0).abs() < f32::EPSILON {
            let len_bytes = buf.rope().len_bytes();
            let sample_hash = minimap_sample_hash(buf, line_count);
            let syntax_hash = minimap_syntax_hash(theme);
            BITMAP_CACHE.with_borrow_mut(|cache| {
                let valid = cache.buffer_id == syntax.buffer_id
                    && cache.buffer_version == buf.version()
                    && cache.syntax_version == syntax.version
                    && cache.language == syntax.language
                    && cache.line_count == line_count
                    && cache.len_bytes == len_bytes
                    && cache.sample_hash == sample_hash
                    && cache.is_dark == theme.is_dark
                    && cache.default_fg == Some(default_fg_rgba)
                    && cache.syntax_hash == syntax_hash
                    && cache.columns == columns
                    && cache.height_px == height_px
                    && cache.max_draw_lines == max_draw_lines
                    && cache.tab_width == tab_width
                    && cache.theme_id == theme.id;
                if !valid {
                    let needed = (columns as usize) * (height_px as usize) * 4;
                    if cache.rgba.len() != needed {
                        cache.rgba.resize(needed, 0);
                    }
                    cache.rgba.fill(0);
                    let stride = (columns as usize) * 4;
                    for line in 0..max_draw_lines {
                        let line_cow = buf.line_cow_without_newline(line);
                        let s = line_cow.as_ref();
                        if s.is_empty() {
                            continue;
                        }
                        let row_spans = syntax.line_highlights.get(line as usize).map_or(&[][..], Vec::as_slice);
                        let mut spans = row_spans;
                        let mut col = 0_u32;
                        let row_y = (line as usize) * 2;
                        for (byte, ch) in s.char_indices() {
                            if col >= columns {
                                break;
                            }
                            let width = super::char_cell_width(ch, col, tab_width);
                            if ch != ' ' && ch != '\t' {
                                while spans.first().is_some_and(|span| span.byte_range.end <= byte) {
                                    spans = &spans[1..];
                                }
                                let fg = spans.first()
                                    .filter(|span| span.byte_range.contains(&byte))
                                    .and_then(|span| theme.style_for(span.style_id).fg)
                                    .unwrap_or(default_fg_rgba);
                                let end_col = col.saturating_add(width).min(columns) as usize;
                                for (dy, coverage) in glyph_coverage(ch).into_iter().enumerate() {
                                    if coverage == 0 {
                                        continue;
                                    }
                                    let alpha = (f32::from(coverage) * soften).floor() as u8;
                                    if alpha == 0 {
                                        continue;
                                    }
                                    let row_off = (row_y + dy) * stride;
                                    for cx in (col as usize)..end_col {
                                        let px = row_off + cx * 4;
                                        cache.rgba[px] = fg.r;
                                        cache.rgba[px + 1] = fg.g;
                                        cache.rgba[px + 2] = fg.b;
                                        cache.rgba[px + 3] = alpha;
                                    }
                                }
                            }
                            col += width;
                        }
                    }
                    cache.buffer_id = syntax.buffer_id;
                    cache.buffer_version = buf.version();
                    cache.syntax_version = syntax.version;
                    cache.language = syntax.language;
                    cache.line_count = line_count;
                    cache.len_bytes = len_bytes;
                    cache.sample_hash = sample_hash;
                    if cache.theme_id != theme.id {
                        cache.theme_id.clear();
                        cache.theme_id.push_str(&theme.id);
                    }
                    cache.is_dark = theme.is_dark;
                    cache.default_fg = Some(default_fg_rgba);
                    cache.syntax_hash = syntax_hash;
                    cache.columns = columns;
                    cache.height_px = height_px;
                    cache.max_draw_lines = max_draw_lines;
                    cache.tab_width = tab_width;
                }
                frame.pixels((strip_rect.x + pad_x, minimap_rect.y), columns, height_px, &cache.rgba, strip_rect);
            });
            if let Some((word, ink, inline)) = highlight {
                for line in 0..max_draw_lines {
                    let line_cow = buf.line_cow_without_newline(line);
                    let s = line_cow.as_ref();
                    if s.is_empty() {
                        continue;
                    }
                    let y = minimap_rect.y + line as f32 * row_step;
                    if y + run_h > minimap_rect.y + minimap_rect.h {
                        break;
                    }
                    let row_spans = syntax.line_highlights.get(line as usize).map_or(&[][..], Vec::as_slice);
                    let mut visible_end = s.len();
                    let mut col = 0_u32;
                    for (byte, ch) in s.char_indices() {
                        if col >= columns {
                            visible_end = byte;
                            break;
                        }
                        col += super::char_cell_width(ch, col, tab_width);
                    }
                    for span in row_spans {
                        let start = span.byte_range.start;
                        if start >= visible_end { break; }
                        if !super::draw::word_token(span) { continue; }
                        let Some(token) = s.get(span.byte_range.clone()).filter(|&text| word == text) else { continue };
                        let col = super::string_cell_width(&s[..start], 0, tab_width);
                        let width = super::string_cell_width(token, col, tab_width).min(columns - col);
                        let hit = Rect::new(strip_rect.x + pad_x + col as f32, y, width as f32, run_h);
                        if highlighted_y.is_none() && first_hit.is_none() {
                            first_hit = Some(hit);
                            continue;
                        }
                        for rect in first_hit.take().into_iter().chain([hit]) {
                            // minimap.ts draws a half-opacity line behind each inline occurrence.
                            if highlighted_y != Some(rect.y) {
                                frame.rect(Rect::new(strip_rect.x + pad_x, rect.y, columns as f32, run_h),
                                    ink.alpha(ink.a * 0.5));
                                highlighted_y = Some(rect.y);
                            }
                            frame.rect(rect, inline);
                        }
                    }
                }
            }
        } else {
        for line in 0..max_draw_lines {
            let line_cow = buf.line_cow_without_newline(line);
            let s = line_cow.as_ref();
            if s.is_empty() {
                continue;
            }
            let y = minimap_rect.y + line as f32 * row_step;
            if y + run_h > minimap_rect.y + minimap_rect.h {
                break;
            }

            let row_spans = syntax.line_highlights.get(line as usize).map_or(&[][..], Vec::as_slice);
            let mut spans = row_spans;
            let mut visible_end = s.len();
            let mut col = 0;
            for (byte, ch) in s.char_indices() {
                if col >= columns {
                    visible_end = byte;
                    break;
                }
                let width = super::char_cell_width(ch, col, tab_width);
                if ch != ' ' && ch != '\t' {
                    while spans.first().is_some_and(|span| span.byte_range.end <= byte) {
                        spans = &spans[1..];
                    }
                    let fg = spans.first()
                        .filter(|span| span.byte_range.contains(&byte))
                        .and_then(|span| theme.style_for(span.style_id).fg)
                        .map_or(default_fg, to_cpui_color);
                    for (dy, coverage) in glyph_coverage(ch).into_iter().enumerate() {
                        if coverage == 0 {
                            continue;
                        }
                        let alpha = (f32::from(coverage) * soften).floor() / 255.0;
                        let x = strip_rect.x + pad_x + col as f32;
                        let w = width.min(columns - col) as f32;
                        frame.rect(Rect::new(x, y + dy as f32, w, 1.0), fg.alpha(alpha));
                    }
                }
                col += width;
            }
            let Some((word, ink, inline)) = highlight else { continue };
            for span in row_spans {
                let start = span.byte_range.start;
                if start >= visible_end { break; }
                if !super::draw::word_token(span) { continue; }
                let Some(token) = s.get(span.byte_range.clone()).filter(|&text| word == text) else { continue };
                let col = super::string_cell_width(&s[..start], 0, tab_width);
                let width = super::string_cell_width(token, col, tab_width).min(columns - col);
                let hit = Rect::new(strip_rect.x + pad_x + col as f32, y, width as f32, run_h);
                if highlighted_y.is_none() && first_hit.is_none() {
                    first_hit = Some(hit);
                    continue;
                }
                for rect in first_hit.take().into_iter().chain([hit]) {
                    // minimap.ts draws a half-opacity line behind each inline occurrence.
                    if highlighted_y != Some(rect.y) {
                        frame.rect(Rect::new(strip_rect.x + pad_x, rect.y, columns as f32, run_h),
                            ink.alpha(ink.a * 0.5));
                        highlighted_y = Some(rect.y);
                    }
                    frame.rect(rect, inline);
                }
            }
        }
        }

        // editorOptions.ts defaults to slider-mouseover (minimap.css).
        let Some((x, y)) = POINTER.get().filter(|&(x, y)| strip_rect.contains(x, y)) else {
            return;
        };
        let safe_lh = line_h.max(1.0);
        let first_line = (scroll_y / safe_lh).max(0.0);
        let vis_lines = (viewport_h / safe_lh).max(1.0);
        let slider_y = (minimap_rect.y + first_line * row_step)
            .clamp(minimap_rect.y, minimap_rect.y + minimap_rect.h);
        let slider_h = (vis_lines * row_step)
            .max(12.0)
            .min((minimap_rect.y + minimap_rect.h - slider_y).max(0.0));
        if slider_h >= 1.0 {
            let slider = Rect::new(strip_rect.x, slider_y, strip_w, slider_h);
            let surface = &theme.colors.widget_surface;
            let color = to_cpui_color(if slider.contains(x, y) {
                surface.scrollbar_slider_hover_background
            } else {
                surface.scrollbar_slider_background
            });
            // minimapColors.ts derives the slider at half scrollbar opacity.
            frame.rect(slider, color.alpha(color.a * 0.5));
        }
    });
}

#[test]
fn minimap_cache_invalidates_on_token_color_customizations() {
    use rscode_syntax::{LanguageId, SyntaxEngine};

    let id = BufferId(9001);
    let buf = TextBuffer::from_str(id, "fn main() {}\n");
    let syntax = SyntaxEngine::new().parse_full(id, buf.version(), LanguageId::Rust, buf.rope());
    let base = ThemePackage::dark_2026();
    let custom = base.with_token_color_customizations(&serde_json::json!({
        "keywords": "#FF00AA"
    }));
    assert_eq!(base.id, custom.id);
    assert_eq!(base.is_dark, custom.is_dark);
    assert_eq!(base.colors.editor_fg, custom.colors.editor_fg);

    let fonts = cpui::FontSet::default();
    let mut renderer = cpui_render::Renderer::offscreen_with(
        MINIMAP_TOTAL_WIDTH,
        32.0,
        1.0,
        to_cpui_color(base.colors.editor_bg),
        &fonts,
    )
    .unwrap();
    let rect = Rect::new(0.0, 0.0, MINIMAP_TOTAL_WIDTH, 32.0);
    let sample = |r: &mut cpui_render::Renderer, theme: &ThemePackage| {
        let img = r.draw_transparent(MINIMAP_TOTAL_WIDTH, 32.0, |frame| {
            paint_editor_minimap(frame, rect, &buf, &syntax, theme, 0.0, 20.0, 32.0);
        });
        let px = img.pixels[8];
        [(px >> 16) & 0xff, (px >> 8) & 0xff, px & 0xff]
    };

    let before = sample(&mut renderer, &base);
    let after = sample(&mut renderer, &custom);
    assert_ne!(before, after, "minimap cache must invalidate when tokenColorCustomizations changes");
    assert!(
        after[2] > before[2] + 15 && after[1] + 40 < before[1],
        "expected custom #FF00AA keyword shift, before={before:?} after={after:?}"
    );
}
