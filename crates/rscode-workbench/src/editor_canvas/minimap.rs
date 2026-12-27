//! Pure-CPU zero-allocation editor minimap strip & overview ruler (`ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/editor/browser/viewParts/minimap/minimap.css`
//! - `src/vs/editor/common/config/editorOptions.ts` (`editor.minimap.enabled`)

use cpui::{Color, Rect};
use cpui_render::Frame;
use rscode_core::TextBuffer;
use rscode_syntax::SyntaxSnapshot;
use rscode_theme::ThemePackage;

use crate::to_cpui_color;

/// editorOptions.ts caps the minimap at 120 single-pixel columns.
pub const MINIMAP_STRIP_WIDTH: f32 = 120.0;
/// Width of the overview ruler gutter on the far right edge.
pub const OVERVIEW_RULER_WIDTH: f32 = 14.0;
/// Combined right gutter width reserved when `editor.minimap.enabled == true`.
pub const MINIMAP_TOTAL_WIDTH: f32 = MINIMAP_STRIP_WIDTH + OVERVIEW_RULER_WIDTH;

thread_local! {
    // ui() and custom-area paint() run on the same thread, with one pointer per window.
    static POINTER: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn pointer_in(rect: Rect) -> bool {
    POINTER.get().is_some_and(|(x, y)| rect.contains(x, y))
}

pub(crate) fn update_pointer(canvas: Rect, pointer: Option<(f32, f32)>) -> bool {
    POINTER.set(pointer);
    pointer.is_some_and(|(x, y)| {
        canvas.contains(x, y) && x >= canvas.x + canvas.w - MINIMAP_TOTAL_WIDTH
            && x < canvas.x + canvas.w - OVERVIEW_RULER_WIDTH
    })
}

#[test]
fn minimap_hover_excludes_editor_and_overview_ruler() {
    let canvas = Rect::new(300.0, 90.0, 600.0, 400.0);
    assert!(!update_pointer(canvas, Some((760.0, 100.0))));
    assert!(update_pointer(canvas, Some((820.0, 100.0))));
    assert!(!update_pointer(canvas, Some((895.0, 100.0))));
    assert!(!update_pointer(canvas, None));
}

// editorOptions.ts:3044, 1px per column, leaving 2px for the cursor.
pub(crate) fn strip_width(remaining: f32, cell_w: f32, font_size: f32) -> f32 {
    let cell_w = editor_cell_width(cell_w, font_size);
    let columns = ((remaining - OVERVIEW_RULER_WIDTH - 2.0) / (cell_w + 1.0)).floor();
    (columns.max(0.0) + 8.0).min(MINIMAP_STRIP_WIDTH)
}

pub(super) fn editor_cell_width(cell_w: f32, font_size: f32) -> f32 {
    // fontInfo.ts defaults to Menlo on macOS. Its 'n' advances 1233 units per 2048 em
    // (fontMeasurements.ts), whereas cpui's fallback monospace cell uses 0.6 em.
    if cfg!(target_os = "macos") { font_size * (1233.0 / 2048.0) } else { cell_w }
}

#[test]
fn minimap_fits_visible_columns_and_caps_wide_editors() {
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
    if minimap_rect.w < 16.0 || minimap_rect.h < 8.0 {
        return;
    }

    let bg = to_cpui_color(theme.colors.editor_bg);
    let fg_dim = to_cpui_color(theme.colors.editor_fg).alpha(0.32);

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
        let char_px = 1.0_f32;
        let avail_w = (strip_w - pad_x * 2.0).max(0.0);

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

            // Use syntax span colors when present; fall back to single dimmed run per token chunk.
            if let Some(spans) = syntax.line_highlights.get(line as usize)
                && !spans.is_empty()
            {
                let bytes = s.as_bytes();
                let mut col = 0usize;
                let mut idx = 0usize;
                while idx < bytes.len() && (col as f32) < avail_w {
                    if bytes[idx] == b' ' || bytes[idx] == b'\t' {
                        col += if bytes[idx] == b'\t' { 4 } else { 1 };
                        idx += 1;
                        continue;
                    }
                    let start = idx;
                    let start_col = col;
                    while idx < bytes.len()
                        && bytes[idx] != b' '
                        && bytes[idx] != b'\t'
                        && (col as f32) < avail_w
                    {
                        col += 1;
                        idx += 1;
                    }
                    let span_color = spans
                        .iter()
                        .find(|sp| sp.byte_range.start <= start && start < sp.byte_range.end)
                        .and_then(|sp| theme.style_for(sp.style_id).fg)
                        .map_or(fg_dim, |c| to_cpui_color(c).alpha(0.45));
                    let rx = strip_rect.x + pad_x + start_col as f32 * char_px;
                    let rw = ((col - start_col) as f32 * char_px).min(strip_rect.x + strip_w - rx);
                    if rw >= 1.0 {
                        frame.rect(Rect::new(rx, y, rw, run_h), span_color);
                    }
                }
            } else {
                paint_plain_minimap_line(frame, strip_rect, pad_x, y, run_h, avail_w, s, fg_dim);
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

#[allow(clippy::too_many_arguments)]
fn paint_plain_minimap_line(
    frame: &mut Frame<'_>,
    strip_rect: Rect,
    pad_x: f32,
    y: f32,
    run_h: f32,
    avail_w: f32,
    line: &str,
    color: Color,
) {
    let mut lead = 0usize;
    let mut total = 0usize;
    let mut started = false;
    for b in line.bytes() {
        let step = if b == b'\t' { 4 } else { 1 };
        if !started && (b == b' ' || b == b'\t') {
            lead += step;
        } else {
            started = true;
        }
        total += step;
    }
    if !started || total <= lead {
        return;
    }
    let rx = strip_rect.x + pad_x + (lead as f32).min(avail_w);
    let rw = ((total - lead) as f32).min((strip_rect.x + strip_rect.w - rx).max(0.0));
    if rw >= 1.0 {
        frame.rect(Rect::new(rx, y, rw, run_h), color);
    }
}
