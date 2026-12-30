//! Pure-CPU `Frame::cell_*` viewport painting and revision hashing for integrated terminals.

use cpui::{Color, Rect};
use cpui_render::{Font, Frame};
use rscode_terminal::{TermCellFlags, TermCursorShape, TerminalPalette, TerminalSession};
use rscode_theme::Rgba8;

use crate::to_cpui_color;

use super::{TERMINAL_FONT_SIZE, TERMINAL_LINE_HEIGHT, TERMINAL_PAD_X, TERMINAL_PAD_Y};

// xtermTerminal.ts:59–64,577–595.
fn ruler_width(modern: bool) -> f32 {
    if modern { 10.0 } else { 14.0 }
}

// terminal.css:78 reserves a 20px gutter. xtermTerminal.ts:60 reserves
// the opposite edge for the overview ruler. The grid already has two pads.
pub(super) fn grid_rect(rect: Rect, app: &crate::WorkbenchApp, line_height: f32) -> Rect {
    use crate::settings::runtime::TerminalTabsLocation;
    use crate::vsc_ui::STROKE_THICKNESS;

    let modern = app.shell_metrics.is_modern();
    let tabs = (app.terminal_tabs_visible()).then_some(app.terminal_settings.tabs_location);
    // The outermost element on each side owns the floating card stroke.
    let edge = |side| if modern && tabs != Some(side) { STROKE_THICKNESS } else { 0.0 };
    let left = 20.0 - TERMINAL_PAD_X + edge(TerminalTabsLocation::Left);
    let right = ruler_width(modern) - TERMINAL_PAD_X + edge(TerminalTabsLocation::Right);
    // terminal.css:92 bottom-aligns xterm. Keep the Modern padding.css inset.
    let top = if modern || rect.h < TERMINAL_PAD_Y {
        0.0
    } else {
        (rect.h - TERMINAL_PAD_Y).rem_euclid(line_height)
    };
    Rect::new(rect.x + left, rect.y + top, (rect.w - left - right).max(0.0), rect.h - top)
}

pub(super) fn paint_chrome(
    frame: &mut Frame<'_>, rect: Rect, grid: Rect, app: &crate::WorkbenchApp,
    session: &TerminalSession, snap: &super::TerminalPaintSnapshot,
) {
    use rscode_theme::IconThemeProvider;
    let line_height = snap.line_height;
    let bg = to_cpui_color(snap.palette.background);
    frame.rect_clipped(Rect::new(rect.x, rect.y, grid.x - rect.x, rect.h), 0.0, bg, rect);
    if grid.y > rect.y {
        frame.rect_clipped(Rect::new(grid.x, rect.y, grid.w, grid.y - rect.y), 0.0, bg, rect);
    }
    if rect.right() > grid.right() {
        frame.rect_clipped(Rect::new(grid.right(), rect.y, rect.right() - grid.right(), rect.h), 0.0, bg, rect);
    }
    // terminal.css:90–97 bottom-aligns xterm. Modern padding.css:354–359 pins it to the top.
    let modern = app.shell_metrics.is_modern();
    let top = if modern { rect.y } else { grid.y + TERMINAL_PAD_Y };
    let ruler = grid.right() - TERMINAL_PAD_X;
    let stroke = 1.0 / frame.scale();
    let track = ruler_width(modern) - stroke;
    let border = to_cpui_color(app.colors.editor_overview_ruler_border);
    frame.rect_clipped(Rect::new(ruler, top, stroke, (rect.bottom() - top).max(0.0)), 0.0, border, rect);
    frame.rect_clipped(Rect::new(ruler + stroke, top, track, stroke), 0.0, border, rect);

    // decorationStyles.ts:16, terminalIcons.ts:19. Only mark a known initial prompt.
    let cursor = session.cursor_state();
    if session.is_alt_screen() || session.scrollback_len() != 0 || cursor.row != 0
        || cursor.col == 0 || (app.live_pty_enabled && app.terminal_split.initial_hint != Some(session.id))
    {
        return;
    }
    // decorationAddon.ts:293–299 uses the same pending-command color in both gutters.
    let ink = to_cpui_color(app.colors.terminal_decoration_bg);
    let marker = prompt_marker(modern, frame.scale(), line_height);
    frame.rect_clipped(Rect::new(ruler + stroke, top, marker.0, marker.1), 0.0, ink, rect);
    let icons = if app.is_dark_theme { &app.icon_theme_dark } else { &app.icon_theme_light };
    if let Some(circle) = icons.codicon_char("circle") {
        let font = Font::new(app.font_kinds.codicon, 16.0);
        let m = frame.metrics(font);
        let baseline = grid.y + TERMINAL_PAD_Y + ((line_height + m.ascent - m.descent) * 0.5).round();
        frame.cell_char(font, (grid.x + TERMINAL_PAD_X - 17.0, baseline), 16.0, 1, circle, ink, rect);
    }
}

// xterm OverviewRulerRenderer.ts:108–131,198–210. The first line is centered on
// the canvas top, leaving only the lower half of its left-lane mark visible.
fn prompt_marker(modern: bool, scale: f32, line_height: f32) -> (f32, f32) {
    let track = (ruler_width(modern) * scale).round() - 1.0;
    let height = ((line_height * scale).clamp(6.0, 12.0) * scale).round();
    ((track / 3.0).floor() / scale, (height / 2.0).ceil() / scale)
}

#[test]
fn first_command_uses_the_left_overview_lane() {
    assert_eq!(prompt_marker(true, 1.0, 14.0), (3.0, 6.0));
    assert_eq!(prompt_marker(false, 1.0, 14.0), (4.0, 6.0));
    assert_eq!(prompt_marker(false, 2.0, 14.0), (4.5, 6.0));
}

fn cell_is_selected(signed_row: i32, col: u16, selection: Option<((i32, u16), (i32, u16))>) -> bool {
    let Some(((r0, c0), (r1, c1))) = selection else {
        return false;
    };
    if signed_row < r0 || signed_row > r1 {
        return false;
    }
    if r0 == r1 {
        col >= c0 && col <= c1
    } else if signed_row == r0 {
        col >= c0
    } else if signed_row == r1 {
        col <= c1
    } else {
        true
    }
}

// terminalColorRegistry.ts:184–236 shares these four bright colors across light and dark.
// Replace the legacy defaults before SGR resolution, leaving customized palettes intact.
pub(super) fn resolve_bright_ansi(mut palette: TerminalPalette) -> TerminalPalette {
    if palette.ansi == TerminalPalette::light_modern().ansi {
        let shared = TerminalPalette::dark_modern().ansi;
        palette.ansi[9] = shared[9];
        palette.ansi[12..15].copy_from_slice(&shared[12..15]);
    }
    palette
}

// terminalConfiguration.ts:242 and base/common/color.ts:329–449 (xterm minimum contrast).
fn terminal_ink(fg: Rgba8, bg: Rgba8) -> Rgba8 {
    const MIN_RATIO: f32 = 4.5;
    if fg.contrast_ratio(bg) >= MIN_RATIO {
        return fg;
    }
    let lighter = fg.relative_luminance() >= bg.relative_luminance();
    for increase in [lighter, !lighter] {
        let step = |v: u8| {
            if increase { v + (255 - v).div_ceil(10) } else { v - v.div_ceil(10) }
        };
        let mut ink = fg;
        loop {
            let next = Rgba8 { r: step(ink.r), g: step(ink.g), b: step(ink.b), ..ink };
            if next == ink {
                break;
            }
            ink = next;
            if ink.contrast_ratio(bg) >= MIN_RATIO {
                return ink;
            }
        }
    }
    fg
}

#[test]
fn terminal_contrast_preserves_legible_ink_and_adjusts_in_both_directions() {
    let light = TerminalPalette::light_modern();
    let dark = TerminalPalette::dark_modern();
    let resolved = resolve_bright_ansi(light);
    assert_eq!(resolved.ansi[..8], light.ansi[..8]);
    assert_eq!(resolved.ansi[12], dark.ansi[12]);
    let mut custom = light;
    custom.ansi[12] = light.foreground;
    assert_eq!(resolve_bright_ansi(custom), custom);
    for bg in [light.background, dark.background] {
        for fg in dark.ansi {
            let ink = terminal_ink(fg, bg);
            assert!(ink.contrast_ratio(bg) >= 4.5);
            if fg.contrast_ratio(bg) >= 4.5 {
                assert_eq!(ink, fg);
            }
        }
    }
}

/// Paints the terminal cell grid strictly in pure CPU using `Frame::rect`, `Frame::cell_ascii_run`,
/// and `Frame::cell_char`. Reuses `ascii_run_buf` so steady frames allocate zero bytes.
///
/// Returns the measured monospace cell width in logical pixels.
#[allow(clippy::too_many_arguments)]
pub fn paint_terminal_viewport(
    frame: &mut Frame<'_>,
    rect: Rect,
    session: &TerminalSession,
    palette: TerminalPalette,
    focused: bool,
    blink_visible: bool,
    selection: Option<((i32, u16), (i32, u16))>,
    selection_bg: Color,
    ascii_run_buf: &mut String,
) -> f32 {
    paint_terminal_viewport_with_metrics(
        frame,
        rect,
        session,
        palette,
        focused,
        blink_visible,
        selection,
        selection_bg,
        TERMINAL_FONT_SIZE,
        TERMINAL_LINE_HEIGHT,
        session.cursor_state().shape,
        ascii_run_buf,
    )
}

/// Settings-aware terminal viewport renderer honoring
/// `terminal.integrated.{fontSize,lineHeight,cursorStyle}`.
#[allow(clippy::too_many_arguments)]
pub fn paint_terminal_viewport_with_metrics(
    frame: &mut Frame<'_>,
    rect: Rect,
    session: &TerminalSession,
    palette: TerminalPalette,
    focused: bool,
    blink_visible: bool,
    selection: Option<((i32, u16), (i32, u16))>,
    selection_bg: Color,
    font_size: f32,
    line_height: f32,
    cursor_shape: TermCursorShape,
    ascii_run_buf: &mut String,
) -> f32 {
    let default_bg = to_cpui_color(palette.background);
    let default_fg = to_cpui_color(palette.foreground);
    let cursor_color = to_cpui_color(palette.cursor);

    let base_font = Font::mono(font_size.clamp(6.0, 100.0));
    let line_h = line_height.max(8.0);
    let metrics = frame.metrics(base_font);
    // terminalConfigurationService.ts snaps xterm cell widths to whole device pixels.
    let scale = frame.scale();
    let cell_w = ((metrics.cell * scale).floor() / scale).max(4.0);
    let baseline_offset = ((line_h + metrics.ascent - metrics.descent) * 0.5).round();
    let x0 = rect.x + TERMINAL_PAD_X;
    let y0 = rect.y + TERMINAL_PAD_Y;
    let display_offset = session.display_offset() as i32;
    let cols = session.cols;
    let rows = session.rows;
    let resolved = resolve_bright_ansi(palette);
    let mut last_ink = None;

    frame.within(rect, |frame| {
        frame.rect(rect, default_bg);

        for vis_row in 0..rows {
            let row_y = y0 + f32::from(vis_row) * line_h;
            if row_y + line_h < rect.y || row_y > rect.y + rect.h {
                continue;
            }
            let baseline = row_y + baseline_offset;
            let cells = session.display_row(vis_row);
            let signed_row = i32::from(vis_row) - display_offset;

            // Pass 1: Coalesced background runs, selection fills, and underline bars.
            let mut run_bg_color: Option<Color> = None;
            let mut run_bg_start: u16 = 0;
            let mut sel_start: Option<u16> = None;
            for (c_idx, cell) in cells.iter().enumerate() {
                let col = c_idx as u16;
                let (fg_rgba, bg_rgba) = if cell.flags.contains(TermCellFlags::INVERSE) {
                    (cell.bg, cell.fg)
                } else {
                    (cell.fg, cell.bg)
                };
                let bg = to_cpui_color(bg_rgba);
                let needs_bg = bg_rgba != palette.background;
                if needs_bg {
                    if run_bg_color != Some(bg) {
                        if let Some(prev_bg) = run_bg_color {
                            let rx = x0 + f32::from(run_bg_start) * cell_w;
                            frame.rect_clipped(
                                Rect::new(rx, row_y, f32::from(col - run_bg_start) * cell_w, line_h),
                                0.0,
                                prev_bg,
                                rect,
                            );
                        }
                        run_bg_color = Some(bg);
                        run_bg_start = col;
                    }
                } else if let Some(prev_bg) = run_bg_color.take() {
                    let rx = x0 + f32::from(run_bg_start) * cell_w;
                    frame.rect_clipped(
                        Rect::new(rx, row_y, f32::from(col - run_bg_start) * cell_w, line_h),
                        0.0,
                        prev_bg,
                        rect,
                    );
                }

                let selected = cell_is_selected(signed_row, col, selection);
                if selected && sel_start.is_none() {
                    sel_start = Some(col);
                } else if !selected && let Some(s) = sel_start.take() {
                    frame.rect_clipped(
                        Rect::new(x0 + f32::from(s) * cell_w, row_y, f32::from(col - s) * cell_w, line_h),
                        0.0,
                        selection_bg,
                        rect,
                    );
                }

                if cell.flags.contains(TermCellFlags::UNDERLINE) {
                    let uw = if cell.flags.contains(TermCellFlags::WIDE_CHAR) {
                        cell_w * 2.0
                    } else {
                        cell_w
                    };
                    frame.rect_clipped(
                        Rect::new(x0 + f32::from(col) * cell_w, row_y + line_h - 2.0, uw, 1.0),
                        0.0,
                        to_cpui_color(fg_rgba),
                        rect,
                    );
                }
            }
            if let Some(prev_bg) = run_bg_color {
                frame.rect_clipped(
                    Rect::new(
                        x0 + f32::from(run_bg_start) * cell_w,
                        row_y,
                        f32::from(cells.len() as u16 - run_bg_start) * cell_w,
                        line_h,
                    ),
                    0.0,
                    prev_bg,
                    rect,
                );
            }
            if let Some(s) = sel_start {
                frame.rect_clipped(
                    Rect::new(
                        x0 + f32::from(s) * cell_w,
                        row_y,
                        f32::from(cells.len() as u16 - s) * cell_w,
                        line_h,
                    ),
                    0.0,
                    selection_bg,
                    rect,
                );
            }

            // Pass 2: Batched ASCII runs by `(fg, bold, italic)` and `cell_char` for non-ASCII/wide.
            ascii_run_buf.clear();
            let mut run_start_col: u16 = 0;
            let mut run_style: (Color, bool, bool) = (default_fg, false, false);

            let flush_run = |frame: &mut Frame<'_>,
                             buf: &mut String,
                             start_col: u16,
                             style: (Color, bool, bool)| {
                if buf.is_empty() {
                    return;
                }
                let mut font = base_font;
                if style.1 {
                    font = font.bold();
                }
                if style.2 {
                    font = font.italic();
                }
                let draw_x = x0 + f32::from(start_col) * cell_w;
                frame.cell_ascii_run(font, (draw_x, baseline), cell_w, buf.as_str(), style.0, rect);
                buf.clear();
            };

            for (c_idx, cell) in cells.iter().enumerate() {
                if c_idx as u16 >= cols {
                    break;
                }
                if cell.flags.contains(TermCellFlags::WIDE_SPACER) {
                    continue;
                }
                let (fg, bg) = if cell.flags.contains(TermCellFlags::INVERSE) {
                    (cell.bg, cell.fg)
                } else {
                    (cell.fg, cell.bg)
                };
                // Keep contrast work per color run. Powerline separators must match adjoining fills.
                let fg = if matches!(cell.ch, '\u{e0a0}'..='\u{e0d7}') {
                    to_cpui_color(fg)
                } else if let Some((key, ink)) = last_ink && key == (fg, bg) {
                    ink
                } else {
                    // Only adjust bright ANSI foregrounds. Keep normal ANSI output unchanged.
                    let ink = to_cpui_color(if resolved.ansi[8..].contains(&fg) {
                        terminal_ink(fg, bg)
                    } else {
                        fg
                    });
                    last_ink = Some(((fg, bg), ink));
                    ink
                };
                let bold = cell.flags.contains(TermCellFlags::BOLD);
                let italic = cell.flags.contains(TermCellFlags::ITALIC);
                let style = (fg, bold, italic);

                if cell.ch.is_ascii()
                    && !cell.flags.contains(TermCellFlags::WIDE_CHAR)
                    && cell.ch >= ' '
                {
                    if ascii_run_buf.is_empty() {
                        run_start_col = c_idx as u16;
                        run_style = style;
                    } else if run_style != style {
                        flush_run(frame, ascii_run_buf, run_start_col, run_style);
                        run_start_col = c_idx as u16;
                        run_style = style;
                    }
                    ascii_run_buf.push(cell.ch);
                } else {
                    flush_run(frame, ascii_run_buf, run_start_col, run_style);
                    if cell.ch != ' ' && cell.ch != '\0' {
                        let mut font = base_font;
                        if bold {
                            font = font.bold();
                        }
                        if italic {
                            font = font.italic();
                        }
                        let cell_span = if cell.flags.contains(TermCellFlags::WIDE_CHAR) {
                            2
                        } else {
                            1
                        };
                        let draw_x = x0 + c_idx as f32 * cell_w;
                        frame.cell_char(font, (draw_x, baseline), cell_w, cell_span, cell.ch, fg, rect);
                    }
                }
            }
            flush_run(frame, ascii_run_buf, run_start_col, run_style);
        }

        // Pass 3: Cursor rendering (Block / Beam / Underline) when viewport is at live bottom.
        if let Some(cursor) = painted_cursor(session, blink_visible) {
            let cx = x0 + f32::from(cursor.col) * cell_w;
            let cy = y0 + f32::from(cursor.row) * line_h;
            match cursor_shape {
                TermCursorShape::Block => {
                    if focused {
                        frame.rect_clipped(
                            Rect::new(cx, cy, cell_w, line_h),
                            0.0,
                            cursor_color,
                            rect,
                        );
                    } else {
                        frame.rect_clipped(Rect::new(cx, cy, cell_w, 1.0), 0.0, cursor_color, rect);
                        frame.rect_clipped(
                            Rect::new(cx, cy + line_h - 1.0, cell_w, 1.0),
                            0.0,
                            cursor_color,
                            rect,
                        );
                        frame.rect_clipped(Rect::new(cx, cy, 1.0, line_h), 0.0, cursor_color, rect);
                        frame.rect_clipped(
                            Rect::new(cx + cell_w - 1.0, cy, 1.0, line_h),
                            0.0,
                            cursor_color,
                            rect,
                        );
                    }
                }
                TermCursorShape::Beam => {
                    frame.rect_clipped(
                        Rect::new(cx, cy + 1.0, 2.0, line_h - 2.0),
                        0.0,
                        cursor_color,
                        rect,
                    );
                }
                TermCursorShape::Underline => {
                    frame.rect_clipped(
                        Rect::new(cx, cy + line_h - 2.0, cell_w, 2.0),
                        0.0,
                        cursor_color,
                        rect,
                    );
                }
            }
        }
    });

    cell_w
}

fn painted_cursor(session: &TerminalSession, blink_visible: bool) -> Option<rscode_terminal::TermCursor> {
    let cursor = session.cursor_state();
    (blink_visible && session.display_offset() == 0 && cursor.visible
        && cursor.row < session.rows && cursor.col < session.cols).then_some(cursor)
}

/// Computes a stable revision hash for the terminal viewport canvas.
#[allow(clippy::too_many_arguments)]
pub fn hash_terminal_revision(
    session: &TerminalSession,
    focused: bool,
    blink_visible: bool,
    selection: Option<((i32, u16), (i32, u16))>,
    theme_id: &str,
    settings_revision: u64,
    rect_w: f32,
    rect_h: f32,
) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    session.id.hash(&mut hasher);
    session.revision().hash(&mut hasher);
    session.display_offset().hash(&mut hasher);
    session.cols.hash(&mut hasher);
    session.rows.hash(&mut hasher);
    painted_cursor(session, blink_visible).map(|_| focused).hash(&mut hasher);
    selection.hash(&mut hasher);
    theme_id.hash(&mut hasher);
    settings_revision.hash(&mut hasher);
    rect_w.to_bits().hash(&mut hasher);
    rect_h.to_bits().hash(&mut hasher);
    hasher.finish()
}

/// Seeds a deterministic headless terminal instance for non-PTY tests and initial views.
pub fn seed_headless_terminal(id: u64, palette: TerminalPalette) -> TerminalSession {
    // Defer the prompt until the workspace and its SCM snapshot are available.
    TerminalSession::headless(id, "shell", 80, 24, palette)
}

#[test]
fn terminal_revision_tracks_only_painted_cursor_phases() {
    let mut session = TerminalSession::headless(1, "test", 20, 2, TerminalPalette::dark_modern());
    let revision = |s: &TerminalSession, blink| {
        hash_terminal_revision(s, true, blink, None, "dark", 1, 160., 40.)
    };
    assert_ne!(revision(&session, false), revision(&session, true));
    session.feed_output(b"\x1b[?25l");
    assert_eq!(revision(&session, false), revision(&session, true));
    let hidden = revision(&session, true);
    session.feed_output(b"output");
    assert_ne!(hidden, revision(&session, true));
    session.feed_output(b"\x1b[?25h\r\n1\r\n2");
    session.scroll_display(1);
    assert_ne!(session.display_offset(), 0);
    assert_eq!(revision(&session, false), revision(&session, true));
    session.scroll_to_bottom();
    assert_ne!(revision(&session, false), revision(&session, true));
}
