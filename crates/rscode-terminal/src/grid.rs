//! Terminal screen grid, scrollback ring buffer, line reflow, and `vte::Perform` implementation.

#![forbid(unsafe_code)]

use std::collections::VecDeque;

use rscode_theme::Rgba8;
use unicode_width::UnicodeWidthChar;
use vte::{Params, Perform};

use crate::ansi::{TermColor, TerminalPalette};
use crate::{TermCell, TermCellFlags};

/// Default maximum number of rows retained in scrollback history.
pub const DEFAULT_SCROLLBACK_LIMIT: usize = 10_000;

/// Visual shape of the terminal cursor (`DECSCUSR`, `CSI Ps SP q`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TermCursorShape {
    /// Filled rectangular block cursor.
    #[default]
    Block,
    /// Vertical bar / I-beam cursor.
    Beam,
    /// Horizontal underline cursor.
    Underline,
}

/// Public snapshot of the terminal cursor state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermCursor {
    /// Zero-based visible row index (`0..rows`).
    pub row: u16,
    /// Zero-based column index (`0..cols`).
    pub col: u16,
    /// Whether the cursor is currently visible (`DECTCEM`, `?25h` / `?25l`).
    pub visible: bool,
    /// Active cursor glyph shape.
    pub shape: TermCursorShape,
}

impl Default for TermCursor {
    fn default() -> Self {
        Self {
            row: 0,
            col: 0,
            visible: true,
            shape: TermCursorShape::Block,
        }
    }
}

/// Compact dirty-row bitset tracking visible rows modified since the last render pass.
#[derive(Clone, Debug, Default)]
pub struct DirtyRows {
    words: Vec<u64>,
    rows: usize,
}

impl DirtyRows {
    /// Allocates a new dirty-row bitset for `rows` visible rows (all initially clean).
    #[must_use]
    pub fn new(rows: usize) -> Self {
        let word_count = rows.div_ceil(64);
        Self {
            words: vec![0; word_count],
            rows,
        }
    }

    /// Resizes the bitset for a new row count and marks all rows dirty.
    pub fn resize_and_mark_all(&mut self, rows: usize) {
        self.rows = rows;
        self.words.resize(rows.div_ceil(64), 0);
        self.mark_all();
    }

    /// Marks a single visible row dirty.
    pub fn mark(&mut self, row: usize) {
        if row < self.rows {
            self.words[row / 64] |= 1u64 << (row % 64);
        }
    }

    /// Marks every visible row dirty.
    pub fn mark_all(&mut self) {
        self.words.fill(u64::MAX);
        let rem = self.rows % 64;
        if rem != 0
            && let Some(last) = self.words.last_mut()
        {
            *last = (1u64 << rem) - 1;
        }
    }

    /// Returns `true` if `row` is currently marked dirty.
    #[must_use]
    pub fn is_dirty(&self, row: u16) -> bool {
        let idx = row as usize;
        if idx >= self.rows {
            return false;
        }
        (self.words[idx / 64] & (1u64 << (idx % 64))) != 0
    }

    /// Returns `true` if at least one row is marked dirty.
    #[must_use]
    pub fn any(&self) -> bool {
        self.words.iter().any(|&w| w != 0)
    }

    /// Clears all dirty bits.
    pub fn clear(&mut self) {
        self.words.fill(0);
    }

    /// Drains all dirty row indices in ascending order and clears the bitset.
    pub fn take_indices(&mut self) -> Vec<u16> {
        let mut out = Vec::new();
        for (word_idx, word) in self.words.iter_mut().enumerate() {
            let mut bits = *word;
            *word = 0;
            while bits != 0 {
                let tz = bits.trailing_zeros() as usize;
                let row = word_idx * 64 + tz;
                if row < self.rows {
                    out.push(row as u16);
                }
                bits &= bits - 1;
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CellColors {
    fg: TermColor,
    bg: TermColor,
}

impl CellColors {
    const DEFAULT: Self = Self {
        fg: TermColor::DefaultFg,
        bg: TermColor::DefaultBg,
    };
}

#[derive(Clone, Debug)]
struct GridRow {
    cells: Vec<TermCell>,
    colors: Vec<CellColors>,
    /// `true` if this row soft-wrapped into the immediately following row.
    wrapped: bool,
}

impl GridRow {
    fn blank(cols: usize, fg: Rgba8, bg: Rgba8) -> Self {
        Self {
            cells: vec![TermCell::blank(fg, bg); cols],
            colors: vec![CellColors::DEFAULT; cols],
            wrapped: false,
        }
    }

    fn blank_with_style(
        cols: usize,
        fg_color: TermColor,
        bg_color: TermColor,
        palette: &TerminalPalette,
    ) -> Self {
        let fg = palette.resolve(fg_color);
        let bg = palette.resolve(bg_color);
        Self {
            cells: vec![TermCell::blank(fg, bg); cols],
            colors: vec![
                CellColors {
                    fg: fg_color,
                    bg: bg_color,
                };
                cols
            ],
            wrapped: false,
        }
    }

    fn clear_range(
        &mut self,
        start: usize,
        end: usize,
        fg_color: TermColor,
        bg_color: TermColor,
        palette: &TerminalPalette,
    ) {
        let end = end.min(self.cells.len());
        let fg = palette.resolve(fg_color);
        let bg = palette.resolve(bg_color);
        let blank_cell = TermCell::blank(fg, bg);
        let blank_colors = CellColors {
            fg: fg_color,
            bg: bg_color,
        };
        for col in start..end {
            self.cells[col] = blank_cell;
            self.colors[col] = blank_colors;
        }
    }

    fn set_cell(
        &mut self,
        col: usize,
        ch: char,
        fg_color: TermColor,
        bg_color: TermColor,
        flags: TermCellFlags,
        palette: &TerminalPalette,
    ) {
        if col >= self.cells.len() {
            return;
        }
        self.cells[col] = TermCell {
            ch,
            fg: palette.resolve(fg_color),
            bg: palette.resolve(bg_color),
            flags,
        };
        self.colors[col] = CellColors {
            fg: fg_color,
            bg: bg_color,
        };
    }

    fn recolor(&mut self, palette: &TerminalPalette) {
        for (cell, colors) in self.cells.iter_mut().zip(self.colors.iter()) {
            if colors.fg.is_palette_dependent() {
                cell.fg = palette.resolve(colors.fg);
            }
            if colors.bg.is_palette_dependent() {
                cell.bg = palette.resolve(colors.bg);
            }
        }
    }

    fn is_blank(&self) -> bool {
        self.cells
            .iter()
            .zip(self.colors.iter())
            .all(|(c, col)| {
                c.ch == ' '
                    && c.flags.is_empty()
                    && col.fg == TermColor::DefaultFg
                    && col.bg == TermColor::DefaultBg
            })
    }

    fn last_content_len(&self) -> usize {
        if self.wrapped {
            return self.cells.len();
        }
        let mut len = self.cells.len();
        while len > 0 {
            let cell = &self.cells[len - 1];
            let col = &self.colors[len - 1];
            if cell.ch == ' '
                && cell.flags.is_empty()
                && col.fg == TermColor::DefaultFg
                && col.bg == TermColor::DefaultBg
            {
                len -= 1;
            } else {
                break;
            }
        }
        len
    }

    fn clear_wide_partner(&mut self, col: usize, palette: &TerminalPalette) {
        let len = self.cells.len();
        if col >= len {
            return;
        }
        let flags = self.cells[col].flags;
        if flags.contains(TermCellFlags::WIDE_CHAR)
            && col + 1 < len
            && self.cells[col + 1].flags.contains(TermCellFlags::WIDE_SPACER)
        {
            self.set_cell(
                col + 1,
                ' ',
                TermColor::DefaultFg,
                TermColor::DefaultBg,
                TermCellFlags::empty(),
                palette,
            );
        } else if flags.contains(TermCellFlags::WIDE_SPACER)
            && col > 0
            && self.cells[col - 1].flags.contains(TermCellFlags::WIDE_CHAR)
        {
            self.set_cell(
                col - 1,
                ' ',
                TermColor::DefaultFg,
                TermColor::DefaultBg,
                TermCellFlags::empty(),
                palette,
            );
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SavedCursor {
    row: usize,
    col: usize,
    pending_wrap: bool,
    fg: TermColor,
    bg: TermColor,
    flags: TermCellFlags,
    autowrap: bool,
    shape: TermCursorShape,
    visible: bool,
}

#[derive(Clone, Debug)]
struct SavedPrimaryScreen {
    rows: Vec<GridRow>,
    cols: usize,
    row_count: usize,
    scroll_top: usize,
    scroll_bottom: usize,
    cursor: SavedCursor,
}

/// Complete headless terminal screen grid with scrollback, reflow, and VT state machine.
pub struct TerminalGrid {
    cols: usize,
    rows: usize,
    lines: Vec<GridRow>,
    scrollback: VecDeque<GridRow>,
    scrollback_limit: usize,
    display_offset: usize,
    palette: TerminalPalette,
    cursor_row: usize,
    cursor_col: usize,
    pending_wrap: bool,
    cursor_visible: bool,
    cursor_shape: TermCursorShape,
    cur_fg: TermColor,
    cur_bg: TermColor,
    cur_flags: TermCellFlags,
    scroll_top: usize,
    scroll_bottom: usize,
    autowrap: bool,
    application_cursor_keys: bool,
    bracketed_paste: bool,
    in_alt_screen: bool,
    saved_primary: Option<SavedPrimaryScreen>,
    saved_cursor: SavedCursor,
    saved_alt_cursor: Option<SavedCursor>,
    title: String,
    dirty: DirtyRows,
    revision: u64,
    bell_count: u64,
    blank_row_cache: GridRow,
}

impl TerminalGrid {
    /// Creates a new terminal grid with the given dimensions, palette, and scrollback capacity.
    #[must_use]
    pub fn new(cols: u16, rows: u16, palette: TerminalPalette, scrollback_limit: usize) -> Self {
        let cols = usize::from(cols.max(2));
        let rows = usize::from(rows.max(1));
        let lines = (0..rows)
            .map(|_| GridRow::blank(cols, palette.foreground, palette.background))
            .collect();
        let initial_saved = SavedCursor {
            row: 0,
            col: 0,
            pending_wrap: false,
            fg: TermColor::DefaultFg,
            bg: TermColor::DefaultBg,
            flags: TermCellFlags::empty(),
            autowrap: true,
            shape: TermCursorShape::Block,
            visible: true,
        };
        let mut dirty = DirtyRows::new(rows);
        dirty.mark_all();
        Self {
            cols,
            rows,
            lines,
            scrollback: VecDeque::new(),
            scrollback_limit,
            display_offset: 0,
            palette,
            cursor_row: 0,
            cursor_col: 0,
            pending_wrap: false,
            cursor_visible: true,
            cursor_shape: TermCursorShape::Block,
            cur_fg: TermColor::DefaultFg,
            cur_bg: TermColor::DefaultBg,
            cur_flags: TermCellFlags::empty(),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            autowrap: true,
            application_cursor_keys: false,
            bracketed_paste: false,
            in_alt_screen: false,
            saved_primary: None,
            saved_cursor: initial_saved,
            saved_alt_cursor: None,
            title: String::new(),
            dirty,
            revision: 1,
            bell_count: 0,
            blank_row_cache: GridRow::blank(cols, palette.foreground, palette.background),
        }
    }

    /// Current column count.
    #[must_use]
    pub fn cols(&self) -> u16 {
        self.cols as u16
    }

    /// Current visible row count.
    #[must_use]
    pub fn rows(&self) -> u16 {
        self.rows as u16
    }

    /// Dynamic terminal title set by OSC `0` or OSC `2`.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Number of rows currently stored in scrollback history.
    #[must_use]
    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// Configured maximum scrollback rows.
    #[must_use]
    pub fn scrollback_limit(&self) -> usize {
        self.scrollback_limit
    }

    /// Current viewport scroll offset above the live bottom screen (`0` = live bottom).
    #[must_use]
    pub fn display_offset(&self) -> usize {
        self.display_offset
    }

    /// Current cursor state snapshot.
    #[must_use]
    pub fn cursor_state(&self) -> TermCursor {
        TermCursor {
            row: self.cursor_row.min(self.rows.saturating_sub(1)) as u16,
            col: self.cursor_col.min(self.cols.saturating_sub(1)) as u16,
            visible: self.cursor_visible,
            shape: self.cursor_shape,
        }
    }

    /// Active color palette.
    #[must_use]
    pub fn palette(&self) -> &TerminalPalette {
        &self.palette
    }

    /// Monotonic revision counter bumped on every mutation to content, cursor, modes, or palette.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Total number of BEL (`\x07`) events received.
    #[must_use]
    pub fn bell_count(&self) -> u64 {
        self.bell_count
    }

    /// Whether the Alternate Screen buffer is active.
    #[must_use]
    pub fn is_alt_screen(&self) -> bool {
        self.in_alt_screen
    }

    /// Whether DECCKM (`?1h`) application cursor key mode is enabled.
    #[must_use]
    pub fn application_cursor_keys(&self) -> bool {
        self.application_cursor_keys
    }

    /// Whether bracketed paste mode (`?2004h`) is enabled.
    #[must_use]
    pub fn bracketed_paste(&self) -> bool {
        self.bracketed_paste
    }

    /// Returns `true` if the specified visible row is marked dirty.
    #[must_use]
    pub fn is_row_dirty(&self, row: u16) -> bool {
        self.dirty.is_dirty(row)
    }

    /// Drains and returns all dirty visible row indices in ascending order.
    pub fn take_dirty_rows(&mut self) -> Vec<u16> {
        self.dirty.take_indices()
    }

    /// Returns a contiguous slice of cells for the live bottom screen row `row`.
    #[must_use]
    pub fn visible_row(&self, row: u16) -> &[TermCell] {
        self.lines
            .get(row as usize)
            .map_or(&self.blank_row_cache.cells, |r| &r.cells)
    }

    /// Returns a contiguous slice of cells for viewport row `row` shifted by `display_offset`.
    #[must_use]
    pub fn display_row(&self, row: u16) -> &[TermCell] {
        let r = row as usize;
        if r >= self.rows {
            return &self.blank_row_cache.cells;
        }
        let sb_len = self.scrollback.len();
        let offset = self.display_offset.min(sb_len);
        if r < offset {
            let sb_idx = sb_len - offset + r;
            self.scrollback
                .get(sb_idx)
                .map_or(&self.blank_row_cache.cells, |line| &line.cells)
        } else {
            let screen_idx = r - offset;
            self.lines
                .get(screen_idx)
                .map_or(&self.blank_row_cache.cells, |line| &line.cells)
        }
    }

    /// Scrolls the viewport by `delta_lines` (positive scrolls up into history, negative scrolls down).
    pub fn scroll_display(&mut self, delta_lines: i32) {
        if self.in_alt_screen || delta_lines == 0 {
            return;
        }
        let max_offset = self.scrollback.len() as i64;
        let next = (self.display_offset as i64 + i64::from(delta_lines)).clamp(0, max_offset) as usize;
        if next != self.display_offset {
            self.display_offset = next;
            self.dirty.mark_all();
            self.bump_revision();
        }
    }

    /// Resets the viewport scroll offset to the live bottom screen.
    pub fn scroll_to_bottom(&mut self) {
        if self.display_offset != 0 {
            self.display_offset = 0;
            self.dirty.mark_all();
            self.bump_revision();
        }
    }

    /// Replaces the active color palette and immediately re-resolves all palette-dependent cells.
    pub fn set_palette(&mut self, palette: TerminalPalette) {
        if self.palette == palette {
            return;
        }
        self.palette = palette;
        for row in &mut self.lines {
            row.recolor(&self.palette);
        }
        for row in &mut self.scrollback {
            row.recolor(&self.palette);
        }
        if let Some(saved) = &mut self.saved_primary {
            for row in &mut saved.rows {
                row.recolor(&self.palette);
            }
        }
        self.blank_row_cache = GridRow::blank(
            self.cols,
            self.palette.foreground,
            self.palette.background,
        );
        self.dirty.mark_all();
        self.bump_revision();
    }

    /// Clears the screen and scrollback history and homes the cursor.
    pub fn clear(&mut self) {
        self.scrollback.clear();
        self.display_offset = 0;
        let fg = self.palette.foreground;
        let bg = self.palette.background;
        for row in &mut self.lines {
            *row = GridRow::blank(self.cols, fg, bg);
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.pending_wrap = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows.saturating_sub(1);
        self.dirty.mark_all();
        self.bump_revision();
    }

    /// Resizes the terminal grid to `(cols, rows)`.
    ///
    /// On the primary screen, soft-wrapped lines across scrollback and the active screen are
    /// dynamically reflowed to the new column width while preserving the logical cursor position.
    /// On the alternate screen, the alternate buffer resizes without reflow and the saved primary
    /// screen is reflowed on exit.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let new_cols = usize::from(cols.max(2));
        let new_rows = usize::from(rows.max(1));
        if new_cols == self.cols && new_rows == self.rows {
            return;
        }

        if self.in_alt_screen {
            let fg = self.palette.foreground;
            let bg = self.palette.background;
            for line in &mut self.lines {
                resize_row_no_reflow(line, new_cols, fg, bg, &self.palette);
            }
            if new_rows > self.rows {
                self.lines
                    .resize_with(new_rows, || GridRow::blank(new_cols, fg, bg));
            } else {
                self.lines.truncate(new_rows);
            }
            self.cols = new_cols;
            self.rows = new_rows;
            self.cursor_row = self.cursor_row.min(new_rows - 1);
            self.cursor_col = self.cursor_col.min(new_cols - 1);
            self.pending_wrap = false;
            self.scroll_top = 0;
            self.scroll_bottom = new_rows - 1;
            self.blank_row_cache = GridRow::blank(new_cols, fg, bg);
            self.dirty.resize_and_mark_all(new_rows);
            self.bump_revision();
            return;
        }

        let (new_scrollback, new_lines, new_cursor_row, new_cursor_col) = reflow_primary(
            &self.scrollback,
            &self.lines,
            self.cols,
            new_cols,
            new_rows,
            self.scrollback_limit,
            self.cursor_row,
            self.cursor_col,
            self.pending_wrap,
            &self.palette,
        );

        self.scrollback = new_scrollback;
        self.lines = new_lines;
        self.cols = new_cols;
        self.rows = new_rows;
        self.cursor_row = new_cursor_row.min(new_rows - 1);
        self.cursor_col = new_cursor_col.min(new_cols - 1);
        self.pending_wrap = false;
        self.scroll_top = 0;
        self.scroll_bottom = new_rows - 1;
        self.display_offset = self.display_offset.min(self.scrollback.len());
        self.blank_row_cache = GridRow::blank(
            new_cols,
            self.palette.foreground,
            self.palette.background,
        );
        self.dirty.resize_and_mark_all(new_rows);
        self.bump_revision();
    }

    /// Extracts plain text between inclusive coordinates `start` and `end`.
    ///
    /// Row coordinate convention (independent of `display_offset`):
    /// - `0..rows as i32`: live screen rows (`visible_row`).
    /// - negative values: scrollback history (`-1` is the most recent scrollback row,
    ///   `-(scrollback_len as i32)` is the oldest).
    ///
    /// Trailing `WIDE_SPACER` cells are skipped and soft-wrapped rows are joined without `\n`.
    #[must_use]
    pub fn selection_text(&self, start: (i32, u16), end: (i32, u16)) -> String {
        let ((sr, sc), (er, ec)) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };

        let sb_len = self.scrollback.len() as i32;
        let min_row = -sb_len;
        let max_row = self.rows as i32 - 1;
        if max_row < min_row || er < min_row || sr > max_row {
            return String::new();
        }

        let start_row = sr.clamp(min_row, max_row);
        let end_row = er.clamp(min_row, max_row);
        let mut out = String::new();

        for row_idx in start_row..=end_row {
            let Some(row) = self.row_by_signed_index(row_idx) else {
                continue;
            };
            let max_col = row.cells.len().saturating_sub(1);
            let col_start = if row_idx == start_row {
                usize::from(sc).min(row.cells.len())
            } else {
                0
            };
            let col_end = if row_idx == end_row {
                usize::from(ec).min(max_col)
            } else {
                max_col
            };

            let mut line = String::new();
            if col_start <= col_end && col_start < row.cells.len() {
                for cell in &row.cells[col_start..=col_end] {
                    if cell.flags.contains(TermCellFlags::WIDE_SPACER) {
                        continue;
                    }
                    line.push(cell.ch);
                }
            }

            let trim_trailing = row_idx == end_row || !row.wrapped;
            if trim_trailing {
                let trimmed_len = line.trim_end_matches(' ').len();
                line.truncate(trimmed_len);
            }
            out.push_str(&line);

            if row_idx < end_row && !row.wrapped {
                out.push('\n');
            }
        }

        out
    }

    /// Feeds raw VT/ANSI bytes through a fresh parser (convenience helper for tests/batch updates).
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut parser = vte::Parser::new();
        parser.advance(self, bytes);
    }

    fn row_by_signed_index(&self, row_idx: i32) -> Option<&GridRow> {
        if row_idx >= 0 {
            self.lines.get(row_idx as usize)
        } else {
            let sb_len = self.scrollback.len() as i32;
            let idx = sb_len + row_idx;
            if idx < 0 {
                None
            } else {
                self.scrollback.get(idx as usize)
            }
        }
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn mark_cursor_dirty(&mut self) {
        self.dirty.mark(self.cursor_row);
    }

    fn snapshot_cursor(&self) -> SavedCursor {
        SavedCursor {
            row: self.cursor_row,
            col: self.cursor_col,
            pending_wrap: self.pending_wrap,
            fg: self.cur_fg,
            bg: self.cur_bg,
            flags: self.cur_flags,
            autowrap: self.autowrap,
            shape: self.cursor_shape,
            visible: self.cursor_visible,
        }
    }

    fn restore_cursor_state(&mut self, saved: SavedCursor) {
        self.cursor_row = saved.row.min(self.rows.saturating_sub(1));
        self.cursor_col = saved.col.min(self.cols.saturating_sub(1));
        self.pending_wrap = saved.pending_wrap;
        self.cur_fg = saved.fg;
        self.cur_bg = saved.bg;
        self.cur_flags = saved.flags;
        self.autowrap = saved.autowrap;
        self.cursor_shape = saved.shape;
        self.cursor_visible = saved.visible;
        self.mark_cursor_dirty();
        self.bump_revision();
    }

    fn enter_alt_screen(&mut self, save_cursor: bool, clear_alt: bool) {
        if save_cursor {
            self.saved_cursor = self.snapshot_cursor();
        }
        if self.in_alt_screen {
            if clear_alt {
                let fg = self.palette.foreground;
                let bg = self.palette.background;
                for row in &mut self.lines {
                    *row = GridRow::blank(self.cols, fg, bg);
                }
                self.cursor_row = 0;
                self.cursor_col = 0;
                self.pending_wrap = false;
                self.dirty.mark_all();
                self.bump_revision();
            }
            return;
        }

        let primary_rows = std::mem::replace(
            &mut self.lines,
            (0..self.rows)
                .map(|_| {
                    GridRow::blank(self.cols, self.palette.foreground, self.palette.background)
                })
                .collect(),
        );
        let saved = SavedPrimaryScreen {
            rows: primary_rows,
            cols: self.cols,
            row_count: self.rows,
            scroll_top: self.scroll_top,
            scroll_bottom: self.scroll_bottom,
            cursor: self.snapshot_cursor(),
        };
        self.saved_primary = Some(saved);
        self.in_alt_screen = true;
        self.display_offset = 0;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows.saturating_sub(1);
        if clear_alt {
            self.cursor_row = 0;
            self.cursor_col = 0;
            self.pending_wrap = false;
        } else if let Some(alt_cursor) = self.saved_alt_cursor {
            self.restore_cursor_state(alt_cursor);
        }
        self.dirty.mark_all();
        self.bump_revision();
    }

    fn exit_alt_screen(&mut self, restore_cursor: bool) {
        if !self.in_alt_screen {
            return;
        }
        self.saved_alt_cursor = Some(self.snapshot_cursor());
        let target_cols = self.cols;
        let target_rows = self.rows;
        self.in_alt_screen = false;

        if let Some(saved) = self.saved_primary.take() {
            if saved.cols == target_cols && saved.row_count == target_rows {
                self.lines = saved.rows;
                self.scroll_top = saved.scroll_top.min(target_rows - 1);
                self.scroll_bottom = saved.scroll_bottom.min(target_rows - 1).max(self.scroll_top);
                if restore_cursor {
                    self.restore_cursor_state(saved.cursor);
                } else {
                    self.cursor_row = self.cursor_row.min(target_rows - 1);
                    self.cursor_col = self.cursor_col.min(target_cols - 1);
                    self.pending_wrap = false;
                }
            } else {
                let (sb, new_lines, cr, cc) = reflow_primary(
                    &self.scrollback,
                    &saved.rows,
                    saved.cols,
                    target_cols,
                    target_rows,
                    self.scrollback_limit,
                    saved.cursor.row,
                    saved.cursor.col,
                    saved.cursor.pending_wrap,
                    &self.palette,
                );
                self.scrollback = sb;
                self.lines = new_lines;
                self.scroll_top = 0;
                self.scroll_bottom = target_rows - 1;
                if restore_cursor {
                    let mut c = saved.cursor;
                    c.row = cr;
                    c.col = cc;
                    c.pending_wrap = false;
                    self.restore_cursor_state(c);
                } else {
                    self.cursor_row = cr.min(target_rows - 1);
                    self.cursor_col = cc.min(target_cols - 1);
                    self.pending_wrap = false;
                }
            }
        }
        self.display_offset = self.display_offset.min(self.scrollback.len());
        self.dirty.mark_all();
        self.bump_revision();
    }

    fn scroll_region_up(&mut self, count: usize) {
        let top = self.scroll_top.min(self.rows - 1);
        let bottom = self.scroll_bottom.min(self.rows - 1);
        if top > bottom || count == 0 {
            return;
        }
        let region_len = bottom - top + 1;
        let n = count.min(region_len);
        let fg_color = self.cur_fg;
        let bg_color = self.cur_bg;

        for _ in 0..n {
            let removed = self.lines.remove(top);
            if !self.in_alt_screen && top == 0 && self.scrollback_limit > 0 {
                if self.scrollback.len() >= self.scrollback_limit {
                    self.scrollback.pop_front();
                }
                self.scrollback.push_back(removed);
                if self.display_offset > 0 {
                    self.display_offset = (self.display_offset + 1).min(self.scrollback.len());
                }
            }
            let blank = GridRow::blank_with_style(self.cols, fg_color, bg_color, &self.palette);
            self.lines.insert(bottom, blank);
        }

        for r in top..=bottom {
            self.dirty.mark(r);
        }
        self.bump_revision();
    }

    fn scroll_region_down(&mut self, count: usize) {
        let top = self.scroll_top.min(self.rows - 1);
        let bottom = self.scroll_bottom.min(self.rows - 1);
        if top > bottom || count == 0 {
            return;
        }
        let region_len = bottom - top + 1;
        let n = count.min(region_len);
        let fg_color = self.cur_fg;
        let bg_color = self.cur_bg;

        for _ in 0..n {
            self.lines.remove(bottom);
            let blank = GridRow::blank_with_style(self.cols, fg_color, bg_color, &self.palette);
            self.lines.insert(top, blank);
        }

        for r in top..=bottom {
            self.dirty.mark(r);
        }
        self.bump_revision();
    }

    fn linefeed(&mut self, wrapped: bool) {
        self.pending_wrap = false;
        if wrapped && let Some(row) = self.lines.get_mut(self.cursor_row) {
            row.wrapped = true;
        }
        if self.cursor_row == self.scroll_bottom {
            self.scroll_region_up(1);
        } else if self.cursor_row + 1 < self.rows {
            self.mark_cursor_dirty();
            self.cursor_row += 1;
            self.mark_cursor_dirty();
            self.bump_revision();
        }
    }

    fn reverse_index(&mut self) {
        self.pending_wrap = false;
        if self.cursor_row == self.scroll_top {
            self.scroll_region_down(1);
        } else if self.cursor_row > 0 {
            self.mark_cursor_dirty();
            self.cursor_row -= 1;
            self.mark_cursor_dirty();
            self.bump_revision();
        }
    }

    fn put_char(&mut self, ch: char) {
        let width = ch.width().unwrap_or(0);
        if width == 0 {
            return;
        }

        if width >= 2 && self.cols >= 2 {
            // Double-width CJK / Emoji glyph.
            if self.pending_wrap {
                if self.autowrap {
                    self.cursor_col = 0;
                    self.linefeed(true);
                } else {
                    self.pending_wrap = false;
                }
            }
            if self.cursor_col + 1 >= self.cols {
                if self.autowrap {
                    // Pad the single leftover cell at end of row and soft-wrap.
                    if let Some(row) = self.lines.get_mut(self.cursor_row) {
                        row.clear_wide_partner(self.cols - 1, &self.palette);
                        row.set_cell(
                            self.cols - 1,
                            ' ',
                            TermColor::DefaultFg,
                            TermColor::DefaultBg,
                            TermCellFlags::empty(),
                            &self.palette,
                        );
                    }
                    self.dirty.mark(self.cursor_row);
                    self.cursor_col = 0;
                    self.linefeed(true);
                } else {
                    self.cursor_col = self.cols - 2;
                }
            }

            let col = self.cursor_col;
            let row_idx = self.cursor_row;
            if let Some(row) = self.lines.get_mut(row_idx) {
                row.clear_wide_partner(col, &self.palette);
                row.clear_wide_partner(col + 1, &self.palette);
                row.set_cell(
                    col,
                    ch,
                    self.cur_fg,
                    self.cur_bg,
                    self.cur_flags | TermCellFlags::WIDE_CHAR,
                    &self.palette,
                );
                row.set_cell(
                    col + 1,
                    ' ',
                    self.cur_fg,
                    self.cur_bg,
                    self.cur_flags | TermCellFlags::WIDE_SPACER,
                    &self.palette,
                );
            }
            self.dirty.mark(row_idx);
            if col + 2 >= self.cols {
                self.cursor_col = self.cols - 1;
                self.pending_wrap = self.autowrap;
            } else {
                self.cursor_col = col + 2;
            }
            self.bump_revision();
            return;
        }

        // Normal single-width glyph.
        if self.pending_wrap {
            if self.autowrap {
                self.cursor_col = 0;
                self.linefeed(true);
            } else {
                self.pending_wrap = false;
            }
        }

        let col = self.cursor_col.min(self.cols - 1);
        let row_idx = self.cursor_row;
        if let Some(row) = self.lines.get_mut(row_idx) {
            row.clear_wide_partner(col, &self.palette);
            row.set_cell(
                col,
                ch,
                self.cur_fg,
                self.cur_bg,
                self.cur_flags,
                &self.palette,
            );
        }
        self.dirty.mark(row_idx);
        if col + 1 >= self.cols {
            self.cursor_col = self.cols - 1;
            self.pending_wrap = self.autowrap;
        } else {
            self.cursor_col = col + 1;
        }
        self.bump_revision();
    }

    fn erase_in_display(&mut self, mode: u16) {
        self.pending_wrap = false;
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        match mode {
            0 => {
                let row = self.cursor_row;
                let col = self.cursor_col;
                if let Some(line) = self.lines.get_mut(row) {
                    line.clear_wide_partner(col, &self.palette);
                    line.clear_range(col, self.cols, fg, bg, &self.palette);
                    line.wrapped = false;
                }
                self.dirty.mark(row);
                for r in (row + 1)..self.rows {
                    self.lines[r] = GridRow::blank_with_style(self.cols, fg, bg, &self.palette);
                    self.dirty.mark(r);
                }
                self.bump_revision();
            }
            1 => {
                let row = self.cursor_row;
                let col = self.cursor_col;
                for r in 0..row {
                    self.lines[r] = GridRow::blank_with_style(self.cols, fg, bg, &self.palette);
                    self.dirty.mark(r);
                }
                if let Some(line) = self.lines.get_mut(row) {
                    line.clear_wide_partner(col, &self.palette);
                    line.clear_range(0, col + 1, fg, bg, &self.palette);
                }
                self.dirty.mark(row);
                self.bump_revision();
            }
            2 => {
                for r in 0..self.rows {
                    self.lines[r] = GridRow::blank_with_style(self.cols, fg, bg, &self.palette);
                    self.dirty.mark(r);
                }
                self.bump_revision();
            }
            3 => {
                self.scrollback.clear();
                self.display_offset = 0;
                self.dirty.mark_all();
                self.bump_revision();
            }
            _ => {}
        }
    }

    fn erase_in_line(&mut self, mode: u16) {
        self.pending_wrap = false;
        let row = self.cursor_row;
        let col = self.cursor_col;
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        if let Some(line) = self.lines.get_mut(row) {
            match mode {
                0 => {
                    line.clear_wide_partner(col, &self.palette);
                    line.clear_range(col, self.cols, fg, bg, &self.palette);
                    line.wrapped = false;
                }
                1 => {
                    line.clear_wide_partner(col, &self.palette);
                    line.clear_range(0, col + 1, fg, bg, &self.palette);
                }
                2 => {
                    line.clear_range(0, self.cols, fg, bg, &self.palette);
                    line.wrapped = false;
                }
                _ => return,
            }
            self.dirty.mark(row);
            self.bump_revision();
        }
    }

    fn erase_chars(&mut self, count: usize) {
        self.pending_wrap = false;
        let row = self.cursor_row;
        let col = self.cursor_col;
        let end = (col + count).min(self.cols);
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        if let Some(line) = self.lines.get_mut(row) {
            line.clear_wide_partner(col, &self.palette);
            if end > 0 {
                line.clear_wide_partner(end - 1, &self.palette);
            }
            line.clear_range(col, end, fg, bg, &self.palette);
            self.dirty.mark(row);
            self.bump_revision();
        }
    }

    fn insert_chars(&mut self, count: usize) {
        self.pending_wrap = false;
        let row = self.cursor_row;
        let col = self.cursor_col;
        let n = count.min(self.cols.saturating_sub(col));
        if n == 0 {
            return;
        }
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        if let Some(line) = self.lines.get_mut(row) {
            line.clear_wide_partner(col, &self.palette);
            let blank_cell = TermCell::blank(self.palette.resolve(fg), self.palette.resolve(bg));
            let blank_col = CellColors { fg, bg };
            for i in 0..n {
                line.cells.insert(col + i, blank_cell);
                line.colors.insert(col + i, blank_col);
            }
            line.cells.truncate(self.cols);
            line.colors.truncate(self.cols);
            if line.cells[self.cols - 1]
                .flags
                .contains(TermCellFlags::WIDE_CHAR)
            {
                line.set_cell(
                    self.cols - 1,
                    ' ',
                    TermColor::DefaultFg,
                    TermColor::DefaultBg,
                    TermCellFlags::empty(),
                    &self.palette,
                );
            }
            line.wrapped = false;
            self.dirty.mark(row);
            self.bump_revision();
        }
    }

    fn delete_chars(&mut self, count: usize) {
        self.pending_wrap = false;
        let row = self.cursor_row;
        let col = self.cursor_col;
        let n = count.min(self.cols.saturating_sub(col));
        if n == 0 {
            return;
        }
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        if let Some(line) = self.lines.get_mut(row) {
            line.clear_wide_partner(col, &self.palette);
            let end = col + n;
            if end < self.cols {
                line.clear_wide_partner(end, &self.palette);
            }
            line.cells.drain(col..end);
            line.colors.drain(col..end);
            let blank_cell = TermCell::blank(self.palette.resolve(fg), self.palette.resolve(bg));
            let blank_col = CellColors { fg, bg };
            line.cells.resize(self.cols, blank_cell);
            line.colors.resize(self.cols, blank_col);
            line.wrapped = false;
            self.dirty.mark(row);
            self.bump_revision();
        }
    }

    fn insert_lines(&mut self, count: usize) {
        self.pending_wrap = false;
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let n = count.min(self.scroll_bottom - self.cursor_row + 1);
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        for _ in 0..n {
            self.lines.remove(self.scroll_bottom);
            let blank = GridRow::blank_with_style(self.cols, fg, bg, &self.palette);
            self.lines.insert(self.cursor_row, blank);
        }
        for r in self.cursor_row..=self.scroll_bottom {
            self.dirty.mark(r);
        }
        self.bump_revision();
    }

    fn delete_lines(&mut self, count: usize) {
        self.pending_wrap = false;
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let n = count.min(self.scroll_bottom - self.cursor_row + 1);
        let fg = self.cur_fg;
        let bg = self.cur_bg;
        for _ in 0..n {
            self.lines.remove(self.cursor_row);
            let blank = GridRow::blank_with_style(self.cols, fg, bg, &self.palette);
            self.lines.insert(self.scroll_bottom, blank);
        }
        for r in self.cursor_row..=self.scroll_bottom {
            self.dirty.mark(r);
        }
        self.bump_revision();
    }

    fn apply_sgr(&mut self, params: &Params) {
        if params.is_empty() {
            self.reset_sgr();
            return;
        }
        let mut iter = params.iter();
        while let Some(sub) = iter.next() {
            let code = sub.first().copied().unwrap_or(0);
            match code {
                0 => self.reset_sgr(),
                1 => self.cur_flags.insert(TermCellFlags::BOLD),
                3 => self.cur_flags.insert(TermCellFlags::ITALIC),
                4 => self.cur_flags.insert(TermCellFlags::UNDERLINE),
                7 => self.cur_flags.insert(TermCellFlags::INVERSE),
                22 => self.cur_flags.remove(TermCellFlags::BOLD),
                23 => self.cur_flags.remove(TermCellFlags::ITALIC),
                24 => self.cur_flags.remove(TermCellFlags::UNDERLINE),
                27 => self.cur_flags.remove(TermCellFlags::INVERSE),
                30..=37 => self.cur_fg = TermColor::Ansi((code - 30) as u8),
                38 => {
                    if let Some(color) = parse_extended_sgr_color(sub, &mut iter) {
                        self.cur_fg = color;
                    }
                }
                39 => self.cur_fg = TermColor::DefaultFg,
                40..=47 => self.cur_bg = TermColor::Ansi((code - 40) as u8),
                48 => {
                    if let Some(color) = parse_extended_sgr_color(sub, &mut iter) {
                        self.cur_bg = color;
                    }
                }
                49 => self.cur_bg = TermColor::DefaultBg,
                90..=97 => self.cur_fg = TermColor::Ansi((code - 90 + 8) as u8),
                100..=107 => self.cur_bg = TermColor::Ansi((code - 100 + 8) as u8),
                _ => {}
            }
        }
    }

    fn reset_sgr(&mut self) {
        self.cur_fg = TermColor::DefaultFg;
        self.cur_bg = TermColor::DefaultBg;
        self.cur_flags = TermCellFlags::empty();
    }

    fn set_private_mode(&mut self, mode: u16, enabled: bool) {
        match mode {
            1 => {
                self.application_cursor_keys = enabled;
                self.bump_revision();
            }
            7 => {
                self.autowrap = enabled;
                self.bump_revision();
            }
            25 => {
                if self.cursor_visible != enabled {
                    self.cursor_visible = enabled;
                    self.mark_cursor_dirty();
                    self.bump_revision();
                }
            }
            47 => {
                if enabled {
                    self.enter_alt_screen(false, false);
                } else {
                    self.exit_alt_screen(false);
                }
            }
            1047 => {
                if enabled {
                    self.enter_alt_screen(false, true);
                } else {
                    self.exit_alt_screen(false);
                }
            }
            1049 => {
                if enabled {
                    self.enter_alt_screen(true, true);
                } else {
                    self.exit_alt_screen(true);
                }
            }
            2004 => {
                self.bracketed_paste = enabled;
                self.bump_revision();
            }
            _ => {}
        }
    }

    fn reset_full(&mut self) {
        self.in_alt_screen = false;
        self.saved_primary = None;
        self.saved_alt_cursor = None;
        self.application_cursor_keys = false;
        self.bracketed_paste = false;
        self.autowrap = true;
        self.cursor_visible = true;
        self.cursor_shape = TermCursorShape::Block;
        self.reset_sgr();
        self.clear();
    }
}

impl Perform for TerminalGrid {
    fn print(&mut self, c: char) {
        self.put_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => {
                self.bell_count = self.bell_count.wrapping_add(1);
                self.bump_revision();
            }
            0x08 => {
                self.pending_wrap = false;
                if self.cursor_col > 0 {
                    self.mark_cursor_dirty();
                    self.cursor_col -= 1;
                    self.mark_cursor_dirty();
                    self.bump_revision();
                }
            }
            0x09 => {
                self.pending_wrap = false;
                let next_stop = ((self.cursor_col / 8) + 1) * 8;
                let new_col = next_stop.min(self.cols.saturating_sub(1));
                if new_col != self.cursor_col {
                    self.mark_cursor_dirty();
                    self.cursor_col = new_col;
                    self.mark_cursor_dirty();
                    self.bump_revision();
                }
            }
            0x0a..=0x0c => {
                self.linefeed(false);
            }
            0x0d => {
                self.pending_wrap = false;
                if self.cursor_col != 0 {
                    self.mark_cursor_dirty();
                    self.cursor_col = 0;
                    self.mark_cursor_dirty();
                    self.bump_revision();
                }
            }
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if params.len() >= 2 && (params[0] == b"0" || params[0] == b"2") {
            let new_title = String::from_utf8_lossy(params[1]).into_owned();
            if self.title != new_title {
                self.title = new_title;
                self.bump_revision();
            }
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        ignore: bool,
        action: char,
    ) {
        if ignore {
            return;
        }

        // DEC private modes: `CSI ? Pm h` / `CSI ? Pm l`.
        if intermediates == b"?" {
            match action {
                'h' | 'l' => {
                    let enabled = action == 'h';
                    for sub in params.iter() {
                        if let Some(&mode) = sub.first() {
                            self.set_private_mode(mode, enabled);
                        }
                    }
                }
                _ => {}
            }
            return;
        }

        // DECSCUSR cursor shape: `CSI Ps SP q`.
        if intermediates == b" " && action == 'q' {
            let code = param_at(params, 0, 0);
            let shape = match code {
                0..=2 => TermCursorShape::Block,
                3..=4 => TermCursorShape::Underline,
                5..=6 => TermCursorShape::Beam,
                _ => self.cursor_shape,
            };
            if self.cursor_shape != shape {
                self.cursor_shape = shape;
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            return;
        }

        if !intermediates.is_empty() {
            return;
        }

        match action {
            'A' => {
                // CUU - Cursor Up
                self.pending_wrap = false;
                let n = param_at(params, 0, 1).max(1) as usize;
                self.mark_cursor_dirty();
                self.cursor_row = self.cursor_row.saturating_sub(n);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'B' => {
                // CUD - Cursor Down
                self.pending_wrap = false;
                let n = param_at(params, 0, 1).max(1) as usize;
                self.mark_cursor_dirty();
                self.cursor_row = (self.cursor_row + n).min(self.rows - 1);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'C' => {
                // CUF - Cursor Forward
                self.pending_wrap = false;
                let n = param_at(params, 0, 1).max(1) as usize;
                self.mark_cursor_dirty();
                self.cursor_col = (self.cursor_col + n).min(self.cols - 1);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'D' => {
                // CUB - Cursor Backward
                self.pending_wrap = false;
                let n = param_at(params, 0, 1).max(1) as usize;
                self.mark_cursor_dirty();
                self.cursor_col = self.cursor_col.saturating_sub(n);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'E' => {
                // CNL - Cursor Next Line
                self.pending_wrap = false;
                let n = param_at(params, 0, 1).max(1) as usize;
                self.mark_cursor_dirty();
                self.cursor_row = (self.cursor_row + n).min(self.rows - 1);
                self.cursor_col = 0;
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'F' => {
                // CPL - Cursor Previous Line
                self.pending_wrap = false;
                let n = param_at(params, 0, 1).max(1) as usize;
                self.mark_cursor_dirty();
                self.cursor_row = self.cursor_row.saturating_sub(n);
                self.cursor_col = 0;
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'G' | '`' => {
                // CHA / HPA - Cursor Character Absolute (1-based)
                self.pending_wrap = false;
                let col = param_at(params, 0, 1).max(1) as usize - 1;
                self.mark_cursor_dirty();
                self.cursor_col = col.min(self.cols - 1);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'H' | 'f' => {
                // CUP / HVP - Cursor Position (1-based row;col)
                self.pending_wrap = false;
                let row = param_at(params, 0, 1).max(1) as usize - 1;
                let col = param_at(params, 1, 1).max(1) as usize - 1;
                self.mark_cursor_dirty();
                self.cursor_row = row.min(self.rows - 1);
                self.cursor_col = col.min(self.cols - 1);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'd' => {
                // VPA - Line Position Absolute (1-based)
                self.pending_wrap = false;
                let row = param_at(params, 0, 1).max(1) as usize - 1;
                self.mark_cursor_dirty();
                self.cursor_row = row.min(self.rows - 1);
                self.mark_cursor_dirty();
                self.bump_revision();
            }
            'J' => {
                let mode = param_at(params, 0, 0);
                self.erase_in_display(mode);
            }
            'K' => {
                let mode = param_at(params, 0, 0);
                self.erase_in_line(mode);
            }
            'X' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.erase_chars(n);
            }
            'L' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.insert_lines(n);
            }
            'M' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.delete_lines(n);
            }
            '@' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.insert_chars(n);
            }
            'P' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.delete_chars(n);
            }
            'S' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.scroll_region_up(n);
            }
            'T' => {
                let n = param_at(params, 0, 1).max(1) as usize;
                self.scroll_region_down(n);
            }
            'r' => {
                // DECSTBM - Set Scrolling Region
                let top = param_at(params, 0, 1).max(1) as usize - 1;
                let bottom = param_at(params, 1, self.rows as u16).max(1) as usize - 1;
                let top = top.min(self.rows - 1);
                let bottom = bottom.min(self.rows - 1);
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                } else {
                    self.scroll_top = 0;
                    self.scroll_bottom = self.rows - 1;
                }
                self.cursor_row = 0;
                self.cursor_col = 0;
                self.pending_wrap = false;
                self.dirty.mark_all();
                self.bump_revision();
            }
            's' => {
                self.saved_cursor = self.snapshot_cursor();
            }
            'u' => {
                let saved = self.saved_cursor;
                self.restore_cursor_state(saved);
            }
            'm' => {
                self.apply_sgr(params);
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore || !intermediates.is_empty() {
            return;
        }
        match byte {
            b'M' => self.reverse_index(),
            b'D' => self.linefeed(false),
            b'E' => {
                self.cursor_col = 0;
                self.linefeed(false);
            }
            b'7' => {
                self.saved_cursor = self.snapshot_cursor();
            }
            b'8' => {
                let saved = self.saved_cursor;
                self.restore_cursor_state(saved);
            }
            b'c' => {
                self.reset_full();
            }
            _ => {}
        }
    }
}

fn param_at(params: &Params, index: usize, default: u16) -> u16 {
    params
        .iter()
        .nth(index)
        .and_then(|sub| sub.first().copied())
        .filter(|&v| v != 0 || default == 0)
        .unwrap_or(default)
}

fn parse_extended_sgr_color<'a>(
    head: &[u16],
    iter: &mut vte::ParamsIter<'a>,
) -> Option<TermColor> {
    if head.len() >= 2 {
        // Colon-separated subparameter form: e.g. `38:5:196` or `38:2::255:0:128` or `38:2:255:0:128`.
        match head[1] {
            5 => head
                .get(2)
                .map(|&idx| TermColor::Indexed256((idx.min(255)) as u8)),
            2 => {
                if head.len() >= 6 {
                    Some(TermColor::TrueColor(Rgba8 {
                        r: head[3].min(255) as u8,
                        g: head[4].min(255) as u8,
                        b: head[5].min(255) as u8,
                        a: 0xff,
                    }))
                } else if head.len() >= 5 {
                    Some(TermColor::TrueColor(Rgba8 {
                        r: head[2].min(255) as u8,
                        g: head[3].min(255) as u8,
                        b: head[4].min(255) as u8,
                        a: 0xff,
                    }))
                } else {
                    None
                }
            }
            _ => None,
        }
    } else {
        // Semicolon-separated parameter form: `38;5;n` or `38;2;r;g;b`.
        let mode = iter.next()?.first().copied()?;
        match mode {
            5 => {
                let idx = iter.next()?.first().copied()?;
                Some(TermColor::Indexed256(idx.min(255) as u8))
            }
            2 => {
                let r = iter.next()?.first().copied()?.min(255) as u8;
                let g = iter.next()?.first().copied()?.min(255) as u8;
                let b = iter.next()?.first().copied()?.min(255) as u8;
                Some(TermColor::TrueColor(Rgba8 { r, g, b, a: 0xff }))
            }
            _ => None,
        }
    }
}

fn resize_row_no_reflow(
    row: &mut GridRow,
    new_cols: usize,
    fg: Rgba8,
    bg: Rgba8,
    palette: &TerminalPalette,
) {
    if new_cols > row.cells.len() {
        row.cells.resize(new_cols, TermCell::blank(fg, bg));
        row.colors.resize(new_cols, CellColors::DEFAULT);
    } else if new_cols < row.cells.len() {
        row.cells.truncate(new_cols);
        row.colors.truncate(new_cols);
        if row.cells[new_cols - 1]
            .flags
            .contains(TermCellFlags::WIDE_CHAR)
        {
            row.set_cell(
                new_cols - 1,
                ' ',
                TermColor::DefaultFg,
                TermColor::DefaultBg,
                TermCellFlags::empty(),
                palette,
            );
        }
    }
    row.wrapped = false;
}

#[allow(clippy::too_many_arguments)]
fn reflow_primary(
    scrollback: &VecDeque<GridRow>,
    lines: &[GridRow],
    _old_cols: usize,
    new_cols: usize,
    new_rows: usize,
    scrollback_limit: usize,
    cursor_row: usize,
    cursor_col: usize,
    pending_wrap: bool,
    palette: &TerminalPalette,
) -> (VecDeque<GridRow>, Vec<GridRow>, usize, usize) {
    let fg = palette.foreground;
    let bg = palette.background;

    // Trim completely blank trailing rows below the cursor row so shrinking height doesn't
    // needlessly push empty lines into scrollback.
    let mut active_len = lines.len();
    while active_len > cursor_row + 1
        && lines[active_len - 1].is_blank()
        && (active_len < 2 || !lines[active_len - 2].wrapped)
    {
        active_len -= 1;
    }

    let sb_len = scrollback.len();
    let total_rows = sb_len + active_len;
    let cursor_abs_row = sb_len + cursor_row;
    let cursor_target_col = if pending_wrap {
        cursor_col + 1
    } else {
        cursor_col
    };

    // Group consecutive soft-wrapped rows into logical lines and reflow each into `new_cols`.
    let mut reflowed: Vec<GridRow> = Vec::with_capacity(total_rows);
    let mut new_cursor_abs_row = 0usize;
    let mut new_cursor_col = 0usize;
    let mut cursor_placed = false;

    let mut row_cursor = 0usize;
    while row_cursor < total_rows {
        let mut flat_cells: Vec<(TermCell, CellColors)> = Vec::new();
        let mut cursor_offset_in_line: Option<usize> = None;

        loop {
            let row = if row_cursor < sb_len {
                &scrollback[row_cursor]
            } else {
                &lines[row_cursor - sb_len]
            };

            let is_cursor_row = row_cursor == cursor_abs_row;
            if is_cursor_row {
                cursor_offset_in_line = Some(flat_cells.len() + cursor_target_col);
            }

            let wrapped = row.wrapped && row_cursor + 1 < total_rows;
            let content_len = if wrapped {
                row.cells.len()
            } else {
                let mut len = row.last_content_len();
                if is_cursor_row {
                    len = len.max((cursor_target_col + 1).min(row.cells.len()));
                }
                len
            };

            // Skip a single trailing blank padding cell that was inserted before a wrapped wide char.
            let mut take_len = content_len;
            if wrapped
                && take_len > 0
                && row.cells[take_len - 1].ch == ' '
                && row.cells[take_len - 1].flags.is_empty()
                && row.colors[take_len - 1] == CellColors::DEFAULT
            {
                let next_row = if row_cursor + 1 < sb_len {
                    &scrollback[row_cursor + 1]
                } else {
                    &lines[row_cursor + 1 - sb_len]
                };
                if next_row
                    .cells
                    .first()
                    .is_some_and(|c| c.flags.contains(TermCellFlags::WIDE_CHAR))
                {
                    take_len -= 1;
                }
            }

            for i in 0..take_len {
                flat_cells.push((row.cells[i], row.colors[i]));
            }

            row_cursor += 1;
            if !wrapped {
                break;
            }
        }

        // Trim trailing default blanks beyond any cursor offset.
        let min_keep = cursor_offset_in_line.map_or(0, |off| off + 1);
        while flat_cells.len() > min_keep {
            let (cell, col) = flat_cells[flat_cells.len() - 1];
            if cell.ch == ' ' && cell.flags.is_empty() && col == CellColors::DEFAULT {
                flat_cells.pop();
            } else {
                break;
            }
        }

        if flat_cells.is_empty() {
            if cursor_offset_in_line.is_some() {
                new_cursor_abs_row = reflowed.len();
                new_cursor_col = 0;
                cursor_placed = true;
            }
            reflowed.push(GridRow::blank(new_cols, fg, bg));
            continue;
        }

        let mut cur_row = GridRow::blank(new_cols, fg, bg);
        let mut col = 0usize;
        let mut i = 0usize;

        while i < flat_cells.len() {
            let (cell, colors) = flat_cells[i];
            if cell.flags.contains(TermCellFlags::WIDE_SPACER) {
                i += 1;
                continue;
            }
            let is_wide = cell.flags.contains(TermCellFlags::WIDE_CHAR) && new_cols >= 2;
            let width = if is_wide { 2 } else { 1 };

            if col + width > new_cols {
                cur_row.wrapped = true;
                reflowed.push(cur_row);
                cur_row = GridRow::blank(new_cols, fg, bg);
                col = 0;
            }

            if cursor_offset_in_line == Some(i) {
                new_cursor_abs_row = reflowed.len();
                new_cursor_col = col;
                cursor_placed = true;
            }

            if is_wide {
                cur_row.cells[col] = cell;
                cur_row.colors[col] = colors;
                if i + 1 < flat_cells.len()
                    && flat_cells[i + 1]
                        .0
                        .flags
                        .contains(TermCellFlags::WIDE_SPACER)
                {
                    cur_row.cells[col + 1] = flat_cells[i + 1].0;
                    cur_row.colors[col + 1] = flat_cells[i + 1].1;
                    i += 2;
                } else {
                    cur_row.cells[col + 1] = TermCell {
                        ch: ' ',
                        fg: cell.fg,
                        bg: cell.bg,
                        flags: TermCellFlags::WIDE_SPACER,
                    };
                    cur_row.colors[col + 1] = colors;
                    i += 1;
                }
                col += 2;
            } else {
                cur_row.cells[col] = cell;
                cur_row.colors[col] = colors;
                col += 1;
                i += 1;
            }
        }

        if let Some(off) = cursor_offset_in_line
            && !cursor_placed
            && off >= flat_cells.len()
        {
            if col >= new_cols {
                new_cursor_abs_row = reflowed.len();
                new_cursor_col = new_cols - 1;
            } else {
                new_cursor_abs_row = reflowed.len();
                new_cursor_col = col;
            }
            cursor_placed = true;
        }

        reflowed.push(cur_row);
    }

    if !cursor_placed {
        new_cursor_abs_row = reflowed.len().saturating_sub(1);
        new_cursor_col = 0;
    }

    // Partition `reflowed` into `(scrollback, visible_lines)` keeping cursor visible.
    let screen_start = if reflowed.len() > new_rows {
        let bottom_start = reflowed.len() - new_rows;
        if new_cursor_abs_row < bottom_start {
            new_cursor_abs_row
        } else {
            bottom_start
        }
    } else {
        0
    };

    let sb_start = screen_start.saturating_sub(scrollback_limit);
    let mut new_scrollback = VecDeque::with_capacity(screen_start - sb_start);
    let mut new_lines = Vec::with_capacity(new_rows);

    for (idx, row) in reflowed.into_iter().enumerate() {
        if idx < sb_start {
            continue;
        } else if idx < screen_start {
            new_scrollback.push_back(row);
        } else if new_lines.len() < new_rows {
            new_lines.push(row);
        }
    }

    while new_lines.len() < new_rows {
        new_lines.push(GridRow::blank(new_cols, fg, bg));
    }

    let final_cursor_row = new_cursor_abs_row.saturating_sub(screen_start).min(new_rows - 1);
    let final_cursor_col = new_cursor_col.min(new_cols - 1);
    (new_scrollback, new_lines, final_cursor_row, final_cursor_col)
}
