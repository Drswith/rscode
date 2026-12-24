//! Pure-CPU `Frame::cell_*` integrated terminal panel, multi-session header, and input bridge.

use cpui::{Color, CursorIcon, Key, KeyCode, Rect, Side, Style, Ui};
use cpui_render::{Font, Frame};
use rscode_terminal::{
    TermCellFlags, TermCursorShape, TermKeyMods, TerminalKey, TerminalPalette, TerminalSession,
    encode_terminal_key,
};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Unique `custom_area` paint tag reserved for the integrated terminal canvas.
pub const TERMINAL_CANVAS_TAG: u32 = 0x5445_524D;
/// Monospace font size used inside the pure-CPU terminal panel (logical pixels).
pub const TERMINAL_FONT_SIZE: f32 = 13.0;
/// Line height of every terminal row in logical pixels.
pub const TERMINAL_LINE_HEIGHT: f32 = 18.0;
/// Horizontal inner padding inside the terminal viewport (logical pixels).
pub const TERMINAL_PAD_X: f32 = 8.0;
/// Vertical inner padding inside the terminal viewport (logical pixels).
pub const TERMINAL_PAD_Y: f32 = 6.0;

/// Active text selection inside the terminal grid using signed rows (`< 0` = scrollback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalSelection {
    /// Anchor cell `(signed_row, col)`.
    pub start: (i32, u16),
    /// Moving end cell `(signed_row, col)`.
    pub end: (i32, u16),
    /// Whether the primary mouse button is currently dragging the selection.
    pub dragging: bool,
}

impl TerminalSelection {
    /// Returns normalized `((r0, c0), (r1, c1))` with `start <= end`.
    #[must_use]
    pub fn normalized(self) -> ((i32, u16), (i32, u16)) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }

    /// Returns `true` when the selection covers a non-empty range or moved off the anchor.
    #[must_use]
    pub fn is_non_empty(self) -> bool {
        self.start != self.end
    }
}

/// Snapshot captured in `App::ui()` for `App::paint(TERMINAL_CANVAS_TAG, ...)`.
#[derive(Clone, Copy, Debug)]
pub struct TerminalPaintSnapshot {
    /// Active session index in `WorkbenchApp::terminals`.
    pub session_index: usize,
    /// Resolved active terminal palette.
    pub palette: TerminalPalette,
    /// Whether the terminal canvas currently owns keyboard focus.
    pub focused: bool,
    /// Whether the 2 Hz cursor blink state machine currently shows the cursor.
    pub blink_visible: bool,
    /// Active normalized selection range, if any.
    pub selection: Option<((i32, u16), (i32, u16))>,
    /// Selection highlight fill color.
    pub selection_bg: Color,
    /// Cached canvas rect from the previous layout pass.
    pub last_rect: Rect,
}

/// User actions emitted from the terminal panel header controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalPanelAction {
    /// No action this frame.
    None,
    /// Switch active terminal session tab to `index`.
    SelectSession(usize),
    /// Spawn a new terminal session (`+`).
    NewTerminal,
    /// Clear the active terminal screen and scrollback.
    ClearTerminal,
    /// Kill and close the active terminal session (`trash`).
    KillActive,
}

/// Computes `(cols, rows)` fitting inside `rect` given the measured monospace `cell_w`.
#[must_use]
pub fn compute_terminal_grid_size(rect: Rect, cell_w: f32) -> (u16, u16) {
    let cw = cell_w.max(4.0);
    let inner_w = (rect.w - TERMINAL_PAD_X * 2.0).max(cw * 2.0);
    let inner_h = (rect.h - TERMINAL_PAD_Y * 2.0).max(TERMINAL_LINE_HEIGHT);
    let cols = (inner_w / cw).floor().clamp(2.0, 500.0) as u16;
    let rows = (inner_h / TERMINAL_LINE_HEIGHT).floor().clamp(1.0, 300.0) as u16;
    (cols, rows)
}

/// Maps local canvas coordinates `(local_x, local_y)` to a signed terminal cell `(row, col)`
/// matching `TerminalSession::selection_text` (`< 0` = scrollback history).
#[must_use]
pub fn hit_test_terminal_cell(
    session: &TerminalSession,
    local_x: f32,
    local_y: f32,
    cell_w: f32,
) -> (i32, u16) {
    let cw = cell_w.max(4.0);
    let col_raw = ((local_x - TERMINAL_PAD_X).max(0.0) / cw).floor() as u16;
    let row_raw = ((local_y - TERMINAL_PAD_Y).max(0.0) / TERMINAL_LINE_HEIGHT).floor() as i32;
    let col = col_raw.min(session.cols.saturating_sub(1));
    let vis_row = row_raw.clamp(0, i32::from(session.rows.saturating_sub(1)));
    let signed_row = vis_row - session.display_offset() as i32;
    (signed_row, col)
}

/// Encodes a pressed `cpui::Key` (non-printable navigation/control key) into VT bytes.
#[must_use]
pub fn encode_cpui_terminal_key(
    key: Key,
    mods: TermKeyMods,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    let tk = match key {
        Key::Up => TerminalKey::Up,
        Key::Down => TerminalKey::Down,
        Key::Left => TerminalKey::Left,
        Key::Right => TerminalKey::Right,
        Key::Home => TerminalKey::Home,
        Key::End => TerminalKey::End,
        Key::PageUp => TerminalKey::PageUp,
        Key::PageDown => TerminalKey::PageDown,
        Key::Backspace => TerminalKey::Backspace,
        Key::Delete => TerminalKey::Delete,
        Key::Enter => TerminalKey::Enter,
        Key::Tab => TerminalKey::Tab,
        Key::Escape => TerminalKey::Escape,
        Key::F1 => TerminalKey::F(1),
        Key::F2 => TerminalKey::F(2),
        Key::F3 => TerminalKey::F(3),
        Key::F4 => TerminalKey::F(4),
        Key::F5 => TerminalKey::F(5),
        Key::F6 => TerminalKey::F(6),
        Key::F7 => TerminalKey::F(7),
        Key::F8 => TerminalKey::F(8),
        Key::F9 => TerminalKey::F(9),
        Key::F10 => TerminalKey::F(10),
        Key::F11 => TerminalKey::F(11),
        Key::F12 => TerminalKey::F(12),
        _ => return None,
    };
    Some(encode_terminal_key(tk, mods, app_cursor))
}

/// Encodes a `Ctrl+<key>` shortcut into raw terminal control bytes.
#[must_use]
pub fn encode_ctrl_shortcut(key_code: KeyCode, shift: bool, alt: bool, app_cursor: bool) -> Option<Vec<u8>> {
    let KeyCode::Char(ch) = key_code else {
        return None;
    };
    let mods = TermKeyMods {
        shift,
        alt,
        ctrl: true,
    };
    Some(encode_terminal_key(TerminalKey::Char(ch), mods, app_cursor))
}

/// Renders the Terminal panel sub-header containing the M1-compatible geometry label
/// (`"Integrated Terminal Panel ({cols}x{rows})"`), live session switcher pills, `+`, Clear,
/// and Kill Active buttons.
#[allow(clippy::too_many_arguments)]
pub fn render_terminal_header(
    ui: &mut Ui<'_>,
    sessions: &[TerminalSession],
    active_idx: usize,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> TerminalPanelAction {
    let colors = &theme.colors;
    let fg = to_cpui_color(colors.editor_fg);
    let muted = to_cpui_color(colors.panel_title_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let active_bg = to_cpui_color(colors.list_active_selection_bg);
    let border = to_cpui_color(colors.panel_border);
    let (cols, rows) = sessions
        .get(active_idx)
        .map_or((80, 24), |s| (s.cols, s.rows));

    let mut action = TerminalPanelAction::None;

    ui.container(Style::column().w_fill()).children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(25)
                .px(12)
                .items_center()
                .justify_between(),
        )
        .children(|ui| {
            ui.row().gap(10).items_center().children(|ui| {
                // Zero-alloc label required by M1 test compatibility (`Integrated Terminal Panel (80x24)`).
                ui.text(format_args!("Integrated Terminal Panel ({cols}x{rows})"))
                    .mono()
                    .text_size(11)
                    .text_color(fg);

                ui.row().gap(4).items_center().children(|ui| {
                    for (idx, sess) in sessions.iter().enumerate() {
                        let is_active = idx == active_idx;
                        let (_, pill_resp) = ui.key(sess.id, |ui| {
                            ui.container(
                                Style::row()
                                    .h(20)
                                    .px(8)
                                    .gap(4)
                                    .rounded(3)
                                    .items_center()
                                    .bg(if is_active { active_bg } else { transparent() }),
                            )
                            .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                            .children_with_response(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    "terminal",
                                    "$",
                                    11.0,
                                    if is_active { fg } else { muted },
                                );
                                ui.text(sess.title.as_str())
                                    .text_size(11)
                                    .text_color(if is_active { fg } else { muted });
                            })
                        });
                        if pill_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if pill_resp.clicked() {
                            action = TerminalPanelAction::SelectSession(idx);
                        }
                    }
                });
            });

            ui.row().gap(4).items_center().children(|ui| {
                for (icon, fallback, tip, cmd, evt) in [
                    ("add", "+", "New Terminal", CommandId::TERMINAL_NEW, TerminalPanelAction::NewTerminal),
                    ("clear-all", "⌫", "Clear Terminal", CommandId::TERMINAL_CLEAR, TerminalPanelAction::ClearTerminal),
                    ("trash", "🗑", "Kill Terminal", CommandId::TERMINAL_KILL, TerminalPanelAction::KillActive),
                ] {
                    let (_, r) = ui
                        .container(Style::row().size(22, 20).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, icon, fallback, 13.0, muted);
                        });
                    workbench_tooltip(ui, &r, tip, Some(cmd), Side::Top, keymap, when_ctx);
                    if r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if r.clicked() {
                        action = evt;
                    }
                }
            });
        });
        ui.container(Style::row().w_fill().h(1).bg(border))
            .children(|_| {});
    });

    action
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
    let default_bg = to_cpui_color(palette.background);
    let default_fg = to_cpui_color(palette.foreground);
    let cursor_color = to_cpui_color(palette.cursor);

    let base_font = Font::mono(TERMINAL_FONT_SIZE);
    let metrics = frame.metrics(base_font);
    let cell_w = metrics.cell.max(4.0);
    let baseline_offset =
        ((TERMINAL_LINE_HEIGHT + metrics.ascent - metrics.descent) * 0.5).round();
    let x0 = rect.x + TERMINAL_PAD_X;
    let y0 = rect.y + TERMINAL_PAD_Y;
    let display_offset = session.display_offset() as i32;
    let cols = session.cols;
    let rows = session.rows;

    frame.within(rect, |frame| {
        frame.rect(rect, default_bg);

        for vis_row in 0..rows {
            let row_y = y0 + f32::from(vis_row) * TERMINAL_LINE_HEIGHT;
            if row_y + TERMINAL_LINE_HEIGHT < rect.y || row_y > rect.y + rect.h {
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
                    if run_bg_color == Some(bg) {
                        // Extend current background run.
                    } else {
                        if let Some(prev_bg) = run_bg_color {
                            let rx = x0 + f32::from(run_bg_start) * cell_w;
                            let rw = f32::from(col - run_bg_start) * cell_w;
                            frame.rect_clipped(
                                Rect::new(rx, row_y, rw, TERMINAL_LINE_HEIGHT),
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
                    let rw = f32::from(col - run_bg_start) * cell_w;
                    frame.rect_clipped(
                        Rect::new(rx, row_y, rw, TERMINAL_LINE_HEIGHT),
                        0.0,
                        prev_bg,
                        rect,
                    );
                }

                let selected = cell_is_selected(signed_row, col, selection);
                if selected && sel_start.is_none() {
                    sel_start = Some(col);
                } else if !selected
                    && let Some(s) = sel_start.take()
                {
                    let rx = x0 + f32::from(s) * cell_w;
                    let rw = f32::from(col - s) * cell_w;
                    frame.rect_clipped(
                        Rect::new(rx, row_y, rw, TERMINAL_LINE_HEIGHT),
                        0.0,
                        selection_bg,
                        rect,
                    );
                }

                if cell.flags.contains(TermCellFlags::UNDERLINE) {
                    let ux = x0 + f32::from(col) * cell_w;
                    let uw = if cell.flags.contains(TermCellFlags::WIDE_CHAR) {
                        cell_w * 2.0
                    } else {
                        cell_w
                    };
                    frame.rect_clipped(
                        Rect::new(ux, row_y + TERMINAL_LINE_HEIGHT - 2.0, uw, 1.0),
                        0.0,
                        to_cpui_color(fg_rgba),
                        rect,
                    );
                }
            }
            if let Some(prev_bg) = run_bg_color {
                let rx = x0 + f32::from(run_bg_start) * cell_w;
                let rw = f32::from(cells.len() as u16 - run_bg_start) * cell_w;
                frame.rect_clipped(
                    Rect::new(rx, row_y, rw, TERMINAL_LINE_HEIGHT),
                    0.0,
                    prev_bg,
                    rect,
                );
            }
            if let Some(s) = sel_start {
                let rx = x0 + f32::from(s) * cell_w;
                let rw = f32::from(cells.len() as u16 - s) * cell_w;
                frame.rect_clipped(
                    Rect::new(rx, row_y, rw, TERMINAL_LINE_HEIGHT),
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
                let fg_rgba = if cell.flags.contains(TermCellFlags::INVERSE) {
                    cell.bg
                } else {
                    cell.fg
                };
                let fg = to_cpui_color(fg_rgba);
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
        let cursor = session.cursor_state();
        if display_offset == 0
            && cursor.visible
            && blink_visible
            && cursor.row < rows
            && cursor.col < cols
        {
            let cx = x0 + f32::from(cursor.col) * cell_w;
            let cy = y0 + f32::from(cursor.row) * TERMINAL_LINE_HEIGHT;
            match cursor.shape {
                TermCursorShape::Block => {
                    if focused {
                        frame.rect_clipped(
                            Rect::new(cx, cy, cell_w, TERMINAL_LINE_HEIGHT),
                            0.0,
                            cursor_color.alpha(0.75),
                            rect,
                        );
                    } else {
                        frame.rect_clipped(Rect::new(cx, cy, cell_w, 1.0), 0.0, cursor_color, rect);
                        frame.rect_clipped(
                            Rect::new(cx, cy + TERMINAL_LINE_HEIGHT - 1.0, cell_w, 1.0),
                            0.0,
                            cursor_color,
                            rect,
                        );
                        frame.rect_clipped(
                            Rect::new(cx, cy, 1.0, TERMINAL_LINE_HEIGHT),
                            0.0,
                            cursor_color,
                            rect,
                        );
                        frame.rect_clipped(
                            Rect::new(cx + cell_w - 1.0, cy, 1.0, TERMINAL_LINE_HEIGHT),
                            0.0,
                            cursor_color,
                            rect,
                        );
                    }
                }
                TermCursorShape::Beam => {
                    frame.rect_clipped(
                        Rect::new(cx, cy + 1.0, 2.0, TERMINAL_LINE_HEIGHT - 2.0),
                        0.0,
                        cursor_color,
                        rect,
                    );
                }
                TermCursorShape::Underline => {
                    frame.rect_clipped(
                        Rect::new(cx, cy + TERMINAL_LINE_HEIGHT - 2.0, cell_w, 2.0),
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

pub(crate) fn hash_terminal_revision(
    session: &TerminalSession,
    focused: bool,
    blink_visible: bool,
    selection: Option<((i32, u16), (i32, u16))>,
    theme_id: &str,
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
    focused.hash(&mut hasher);
    blink_visible.hash(&mut hasher);
    selection.hash(&mut hasher);
    theme_id.hash(&mut hasher);
    rect_w.to_bits().hash(&mut hasher);
    rect_h.to_bits().hash(&mut hasher);
    hasher.finish()
}

pub(crate) fn seed_headless_terminal(id: u64, palette: TerminalPalette) -> TerminalSession {
    let mut sess = TerminalSession::headless(id, "shell", 80, 24, palette);
    sess.feed_output(b"rscode pure-CPU shell ready \xe2\x80\x94 zero GPU context.\r\n$ ");
    sess
}
