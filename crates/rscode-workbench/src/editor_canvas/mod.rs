//! Pure-CPU `Frame::cell_*` code editor viewport, gutter, soft word wrap, hit-testing,
//! and IME caret geometry.

mod decorations;
mod draw;
pub mod folds;
pub mod ink;
pub mod minimap;
pub(crate) mod overlays;
pub mod paint;
pub(crate) mod scrollbar;
pub mod wrap;

use std::ops::Range;
use std::sync::Arc;

use cpui::Rect;
use rscode_core::{BufferId, TextBuffer};
use rscode_syntax::FoldRange;

pub use folds::{
    buffer_line_to_display_row, collect_visible_lines, collect_visible_lines_into,
    display_row_to_buffer_line, hidden_ranges_from_folds, hidden_ranges_into, total_display_rows,
};
pub use paint::{
    paint_editor_viewport, paint_editor_viewport_with_buf, paint_editor_viewport_with_options,
};
pub use wrap::{
    WordWrapMode, WrapSegment, buffer_pos_to_visual_row, compute_wrap_segments_into,
    effective_wrap_columns, move_cursor_visual_vertical, physical_to_visual_in_line,
    total_visual_rows_for_buffer, visual_row_to_buffer_pos, visual_to_physical_in_line,
};

/// Default monospace font size used in the pure-CPU editor viewport (logical pixels).
/// Matches `Code - OSS 1.151.1` `fontInfo.ts:239` (`12px` macOS, `14px` Windows/Linux).
pub const EDITOR_FONT_SIZE: f32 = rscode_workspace::DEFAULT_MONO_FONT_SIZE as f32;
/// Default line height of every row in the pure-CPU editor viewport (logical pixels).
pub const EDITOR_LINE_HEIGHT: f32 = 20.0;
/// Top padding inside the editor viewport before line 0 (logical pixels).
pub const EDITOR_PAD_TOP: f32 = 0.0;
/// Left padding before the gutter line-diff bar (logical pixels).
pub const GUTTER_PAD_LEFT: f32 = 6.0;
/// Width of the Git/saved line-diff bar inside the gutter (logical pixels).
pub const GUTTER_DIFF_W: f32 = 3.0;
/// Width of the fold chevron slot inside the gutter (logical pixels).
pub const GUTTER_FOLD_W: f32 = 16.0;
/// Horizontal padding between line numbers and the code grid (logical pixels).
pub const GUTTER_PAD_RIGHT: f32 = 8.0;
/// Padding between the gutter divider and column 0 of the code grid (logical pixels).
pub const CODE_PAD_LEFT: f32 = 0.0;
/// Default visual tab stop width in cells.
pub const EDITOR_TAB_WIDTH: u32 = 4;

/// Line number gutter rendering mode (`editor.lineNumbers`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineNumbersMode {
    /// Absolute 1-based line numbers (`"on"`).
    #[default]
    On,
    /// Hide line numbers (`"off"`).
    Off,
    /// Show distance relative to active line (`"relative"`).
    Relative,
}

/// Whitespace glyph visualization mode (`editor.renderWhitespace`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderWhitespaceMode {
    /// Render no whitespace markers (`"none"`).
    None,
    /// Render whitespace only within selections (`"selection"`).
    #[default]
    Selection,
    /// Render all spaces/tabs (`"all"`).
    All,
    /// Render boundary whitespace only (`"boundary"`).
    Boundary,
    /// Render trailing whitespace only (`"trailing"`).
    Trailing,
}

/// Caret visual shape (`editor.cursorStyle` / `terminal.integrated.cursorStyle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorStyleMode {
    /// Thin 2px vertical bar (`"line"`).
    #[default]
    Line,
    /// Full monospace cell block (`"block"`).
    Block,
    /// Bottom horizontal underline bar (`"underline"`).
    Underline,
}

/// Dynamic rendering options resolved from `ResolvedSettings` per active buffer language.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorRenderOptions {
    /// Monospace font size in logical pixels (`editor.fontSize`).
    pub font_size: f32,
    /// Vertical line height in logical pixels (`editor.lineHeight`).
    pub line_height: f32,
    /// Visual tab stop width in cells (`editor.tabSize`).
    pub tab_width: u32,
    /// Gutter line numbering mode (`editor.lineNumbers`).
    pub line_numbers: LineNumbersMode,
    /// Whether ASCII operator ligatures are shaped (`editor.fontLigatures`).
    pub font_ligatures: bool,
    /// Whitespace indicator visibility (`editor.renderWhitespace`).
    pub render_whitespace: RenderWhitespaceMode,
    /// Whether the active line receives background highlight (`editor.renderLineHighlight`).
    pub render_line_highlight: bool,
    /// Vertical column ruler positions (`editor.rulers`).
    pub rulers: Vec<u32>,
    /// Whether matching brackets receive distinct colorization (`editor.bracketPairColorization.enabled`).
    pub bracket_pair_colorization: bool,
    /// Cursor shape (`editor.cursorStyle`).
    pub cursor_style: CursorStyleMode,
    /// Soft word wrap mode (`editor.wordWrap` + `editor.wordWrapColumn`).
    pub word_wrap: WordWrapMode,
    /// Whether the right-side pure-CPU minimap strip is rendered (`editor.minimap.enabled`).
    pub minimap_enabled: bool,
}

impl Default for EditorRenderOptions {
    fn default() -> Self {
        Self {
            font_size: EDITOR_FONT_SIZE,
            line_height: EDITOR_LINE_HEIGHT,
            tab_width: EDITOR_TAB_WIDTH,
            line_numbers: LineNumbersMode::On,
            font_ligatures: true,
            render_whitespace: RenderWhitespaceMode::Selection,
            render_line_highlight: true,
            rulers: Vec::new(),
            bracket_pair_colorization: true,
            cursor_style: CursorStyleMode::Line,
            word_wrap: WordWrapMode::Off,
            minimap_enabled: true,
        }
    }
}

/// Computed horizontal geometry of an editor viewport's gutter and code area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorLayout {
    /// Width of one ASCII monospace cell in logical pixels.
    pub cell_w: f32,
    /// Total width of the left gutter (diff bar + line numbers + fold chevron).
    pub gutter_w: f32,
    /// X offset where line numbers end (right-aligned edge).
    pub line_num_right_x: f32,
    /// X offset of the 3px Git/saved line-diff indicator bar.
    pub diff_bar_x: f32,
    /// X offset of the fold chevron slot (`▾` / `▸`).
    pub fold_x: f32,
    /// X offset where column 0 of code begins (before subtracting `scroll_x`).
    pub code_origin_x: f32,
    /// Vertical line height in logical pixels.
    pub line_h: f32,
    /// Top padding in logical pixels.
    pub pad_top: f32,
}

impl EditorLayout {
    pub(crate) fn minimap_width(&self, width: f32, opts: &EditorRenderOptions) -> f32 {
        if !opts.minimap_enabled {
            return 0.;
        }
        let remaining = width - self.gutter_w;
        (minimap::strip_width(remaining, self.cell_w, opts.font_size) + minimap::OVERVIEW_RULER_WIDTH)
            .min((remaining - 40.).max(0.))
    }

    pub(crate) fn code_width(&self, width: f32, opts: &EditorRenderOptions) -> f32 {
        (width - self.code_origin_x - self.minimap_width(width, opts)).max(0.)
    }

    /// Computes gutter and code grid geometry for a buffer with `line_count` lines.
    #[must_use]
    pub fn compute(line_count: u32, cell_w: f32) -> Self {
        Self::compute_with_metrics(line_count, cell_w, EDITOR_LINE_HEIGHT, LineNumbersMode::On)
    }

    /// Computes gutter and code grid geometry using live line height and line-number settings.
    #[must_use]
    pub fn compute_with_metrics(
        line_count: u32,
        cell_w: f32,
        line_h: f32,
        line_numbers: LineNumbersMode,
    ) -> Self {
        let cell_w = cell_w.max(4.0);
        let digits = line_count.max(1).ilog10() + 1;
        let line_num_cols = if line_numbers == LineNumbersMode::Off {
            0
        } else {
            digits.max(3)
        };
        // textEditor.ts:168 and editorOptions.ts:3102-3121: one glyph lane, then tabular digits.
        let line_h = line_h.max(8.0);
        let line_num_right_x = line_h + (line_num_cols as f32 * cell_w).round();
        // folding.css reserves 2px before the icon within the 10px decoration margin.
        let fold_x = line_num_right_x + 2.0;
        let gutter_w = fold_x + GUTTER_FOLD_W + GUTTER_PAD_RIGHT;
        Self {
            cell_w,
            gutter_w,
            line_num_right_x,
            diff_bar_x: GUTTER_PAD_LEFT,
            fold_x,
            code_origin_x: gutter_w + CODE_PAD_LEFT,
            line_h,
            pad_top: EDITOR_PAD_TOP,
        }
    }
}

/// Per-frame paint snapshot stored by `App::ui()` for `App::paint(tag, ...)`.
#[derive(Clone, Debug)]
pub struct EditorPaintSnapshot {
    /// Target open buffer identifier.
    pub buffer_id: BufferId,
    /// Owning tab identifier (indexes scroll/fold state).
    pub tab_id: u64,
    /// Owning leaf editor group identifier.
    pub group_id: u64,
    /// Whether this leaf editor group is the active group.
    pub is_group_active: bool,
    /// Whether this editor canvas owns keyboard focus.
    pub is_editor_focused: bool,
    /// Whether the 2 Hz cursor blink state machine currently shows the caret bar.
    pub blink_visible: bool,
    /// Horizontal scroll offset in logical pixels.
    pub scroll_x: f32,
    /// Vertical scroll offset in logical pixels.
    pub scroll_y: f32,
    /// One-based inclusive preview range for the current tab.
    pub preview: Option<(u32, u32)>,
    /// Active IME preedit text (empty when not composing).
    pub preedit: String,
    /// Active IME cursor byte range within `preedit`.
    pub preedit_cursor: Option<Range<usize>>,
    /// Cached sorted char-offset find match ranges when the Find widget is open.
    pub find_matches: Option<Arc<Vec<Range<usize>>>>,
    /// Index of the active find match inside `find_matches`.
    pub active_find_match: usize,
    /// Cached window-space rect of the editor canvas from the previous layout.
    pub last_rect: Rect,
}

/// Result of hit-testing a local canvas point `(local_x, local_y)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorHitTarget {
    /// Pointer landed on a gutter fold chevron for 0-based `line`.
    FoldChevron {
        /// Zero-based buffer line owning the fold range.
        line: u32,
    },
    /// Pointer landed inside the code grid or line-number gutter.
    Text {
        /// Char offset inside the `TextBuffer`.
        char_idx: usize,
    },
}

/// Returns `true` for East Asian wide / fullwidth characters occupying 2 monospace cells.
#[must_use]
pub const fn is_wide_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

/// Returns the monospace cell width (`1` or `2`, or tab stop distance) of a character.
#[must_use]
pub const fn char_cell_width(c: char, col: u32, tab_width: u32) -> u32 {
    if c == '\t' {
        let tw = if tab_width == 0 { 4 } else { tab_width };
        tw - (col % tw)
    } else if is_wide_cjk_char(c) {
        2
    } else {
        1
    }
}

/// Computes the visual cell width of a UTF-8 string starting at column `start_col`.
#[must_use]
pub fn string_cell_width(text: &str, start_col: u32, tab_width: u32) -> u32 {
    if text.is_ascii() && !text.as_bytes().contains(&b'\t') {
        return text.len() as u32;
    }
    let mut col = start_col;
    for c in text.chars() {
        col += char_cell_width(c, col, tab_width);
    }
    col - start_col
}

/// Computes the 0-based visual cell column of `char_idx` within its line (accounting for tabs and CJK).
#[must_use]
pub fn visual_cell_col_of_char(buf: &TextBuffer, char_idx: usize, tab_width: u32) -> (u32, u32) {
    let pt = buf.char_to_point(char_idx);
    let line_start = buf.rope().line_to_char(pt.line as usize);
    let line_str = buf.line_cow_without_newline(pt.line);
    let target_chars = char_idx.saturating_sub(line_start);
    let mut col = 0_u32;
    for (i, c) in line_str.chars().enumerate() {
        if i >= target_chars {
            break;
        }
        col += char_cell_width(c, col, tab_width);
    }
    (pt.line, col)
}

/// Computes the caret rectangle in local `custom_area` coordinates, accounting for
/// gutter width, `(scroll_x, scroll_y)`, collapsed folds, and active IME preedit offset.
#[must_use]
pub fn compute_ime_caret_local_rect(
    buf: &TextBuffer,
    layout: &EditorLayout,
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    preedit: &str,
    preedit_cursor: Option<Range<usize>>,
) -> Rect {
    compute_ime_caret_local_rect_with_tab(
        buf,
        layout,
        hidden_ranges,
        scroll_x,
        scroll_y,
        preedit,
        preedit_cursor,
        EDITOR_TAB_WIDTH,
    )
}

/// Tab-width-aware variant of [`compute_ime_caret_local_rect`].
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn compute_ime_caret_local_rect_with_tab(
    buf: &TextBuffer,
    layout: &EditorLayout,
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    preedit: &str,
    preedit_cursor: Option<Range<usize>>,
    tab_width: u32,
) -> Rect {
    let primary = buf.selections().primary();
    let (line, col) = visual_cell_col_of_char(buf, primary.head, tab_width);
    let display_row = buffer_line_to_display_row(line, hidden_ranges).unwrap_or(0);
    let preedit_prefix = if preedit.is_empty() {
        ""
    } else if let Some(cursor) = preedit_cursor {
        let end = cursor.start.min(preedit.len());
        if preedit.is_char_boundary(end) {
            &preedit[..end]
        } else {
            preedit
        }
    } else {
        preedit
    };
    let preedit_cells = string_cell_width(preedit_prefix, col, tab_width);
    let x = layout.code_origin_x + (col + preedit_cells) as f32 * layout.cell_w - scroll_x;
    let y = layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
    Rect::new(x, y, 2.0, layout.line_h)
}

/// Hit-tests a local canvas coordinate `(local_x, local_y)` against gutter folds and the code grid.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn hit_test_editor_point(
    buf: &TextBuffer,
    layout: &EditorLayout,
    folds: &[FoldRange],
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    local_x: f32,
    local_y: f32,
) -> EditorHitTarget {
    hit_test_editor_point_with_options(
        buf,
        layout,
        folds,
        hidden_ranges,
        scroll_x,
        scroll_y,
        local_x,
        local_y,
        EDITOR_TAB_WIDTH,
        None,
    )
}

/// Tab-width and soft-wrap-aware variant of [`hit_test_editor_point`].
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn hit_test_editor_point_with_options(
    buf: &TextBuffer,
    layout: &EditorLayout,
    folds: &[FoldRange],
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    local_x: f32,
    local_y: f32,
    tab_width: u32,
    wrap_cols: Option<u32>,
) -> EditorHitTarget {
    pointer_target(buf, layout, folds, hidden_ranges, scroll_x, scroll_y, local_x, local_y, tab_width, wrap_cols).0
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pointer_target(
    buf: &TextBuffer,
    layout: &EditorLayout,
    folds: &[FoldRange],
    hidden_ranges: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    local_x: f32,
    local_y: f32,
    tab_width: u32,
    wrap_cols: Option<u32>,
) -> (EditorHitTarget, Option<u32>, Option<u32>) {
    let line_count = buf.line_count().max(1);
    let rel_y = (local_y - layout.pad_top + scroll_y).max(0.0);
    let display_row = (rel_y / layout.line_h).floor() as u32;
    let eff_scroll_x = if wrap_cols.is_some() { 0.0 } else { scroll_x };
    let rel_x = (local_x - layout.code_origin_x + eff_scroll_x).max(0.0);
    let target_cell = (rel_x / layout.cell_w + 0.35).floor().max(0.0) as u32;

    // Both gutter lanes use the painted model row, never the clamped caret below EOF.
    let text_hit = |char_idx, row: Option<u32>| {
        let row = row.filter(|_| local_y + scroll_y >= layout.pad_top);
        (EditorHitTarget::Text { char_idx },
         row.filter(|_| (0.0..layout.line_h).contains(&local_x)),
         row.filter(|_| (layout.line_h..layout.line_num_right_x).contains(&local_x)))
    };
    let fold = |line| local_x >= layout.fold_x
        && local_x < layout.fold_x + GUTTER_FOLD_W
        && folds.iter().any(|f| f.start_line == line);
    if let Some(cols) = wrap_cols {
        let ((line, char_idx), first) =
            wrap::wrapped_hit(buf, hidden_ranges, display_row, target_cell, cols, tab_width);
        if first && fold(line) {
            return (EditorHitTarget::FoldChevron { line }, None, None);
        }
        return text_hit(char_idx, first.then_some(line));
    }

    let row = display_row_to_buffer_line(display_row, line_count, hidden_ranges);
    let line = row.unwrap_or_else(|| {
        let last = total_display_rows(line_count, hidden_ranges).saturating_sub(1);
        display_row_to_buffer_line(last, line_count, hidden_ranges).unwrap_or(line_count - 1)
    });
    if row.is_some() && fold(line) {
        return (EditorHitTarget::FoldChevron { line }, None, None);
    }

    let line_str = buf.line_cow_without_newline(line);
    let line_start = buf.rope().line_to_char(line as usize);
    let mut col = 0_u32;
    let mut char_offset = 0_usize;
    for c in line_str.chars() {
        let w = char_cell_width(c, col, tab_width);
        if col + w > target_cell {
            break;
        }
        col += w;
        char_offset += 1;
    }
    text_hit(line_start + char_offset, row)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn hash_editor_revision(
    entry: &crate::BufferEntry,
    is_group_active: bool,
    is_editor_focused: bool,
    blink_visible: bool,
    scroll_x: f32,
    scroll_y: f32,
    preedit: &str,
    preedit_cursor: Option<(usize, usize)>,
    find_revision: Option<u64>,
    active_find_match: usize,
    folded: &std::collections::BTreeSet<u32>,
    diagnostics_revision: u64,
    inlay_hints_revision: u64,
    debug_gutter_revision: u64,
    settings_revision: u64,
    theme_id: &str,
    rect_w: f32,
    rect_h: f32,
) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    entry.buffer.id().hash(&mut hasher);
    entry.buffer.version().hash(&mut hasher);
    entry.syntax.version.hash(&mut hasher);
    entry.syntax.line_highlights.len().hash(&mut hasher);
    diagnostics_revision.hash(&mut hasher);
    inlay_hints_revision.hash(&mut hasher);
    debug_gutter_revision.hash(&mut hasher);
    settings_revision.hash(&mut hasher);
    entry.syntax.folds.len().hash(&mut hasher);
    entry.buffer.selections().primary().head.hash(&mut hasher);
    for sel in entry.buffer.selections().as_slice() {
        sel.anchor.hash(&mut hasher);
        sel.head.hash(&mut hasher);
    }
    scroll_x.to_bits().hash(&mut hasher);
    scroll_y.to_bits().hash(&mut hasher);
    is_group_active.hash(&mut hasher);
    is_editor_focused.hash(&mut hasher);
    if is_group_active {
        blink_visible.hash(&mut hasher);
        (preedit, preedit_cursor).hash(&mut hasher);
        find_revision.map(|rev| (rev, active_find_match)).hash(&mut hasher);
    }
    for f in folded {
        f.hash(&mut hasher);
    }
    theme_id.hash(&mut hasher);
    rect_w.to_bits().hash(&mut hasher);
    rect_h.to_bits().hash(&mut hasher);
    hasher.finish()
}

#[test]
fn workbench_gutter_reserves_one_glyph_lane_and_fold_decorations() {
    let layout = EditorLayout::compute(14, 7.828125);
    assert_eq!((layout.line_num_right_x, layout.code_origin_x), (43.0, 69.0));
    let wide = EditorLayout::compute_with_metrics(1000, 8.0, 24.0, LineNumbersMode::Relative);
    assert_eq!((wide.line_num_right_x, wide.code_origin_x), (56.0, 82.0));
    let off = EditorLayout::compute_with_metrics(1000, 8.0, 24.0, LineNumbersMode::Off);
    assert_eq!(off.code_origin_x, 50.0);
}

#[test]
fn glyph_lane_tracks_visible_rows_and_excludes_numbers_wrap_continuations_and_eof() {
    let buf = TextBuffer::from_str(BufferId(1), "abcdefghij\nfolded\nlast");
    let layout = EditorLayout::compute_with_metrics(3, 8., 24., LineNumbersMode::On);
    let hit = |x, y, wrap| pointer_target(&buf, &layout, &[], &[(1, 1)], 0., 0., x, y, 4, wrap).1;
    assert_eq!(hit(23., 0., None), Some(0));
    assert_eq!(hit(24., 0., None), None);
    assert_eq!(hit(0., 24., None), Some(2));
    assert_eq!(hit(0., 48., None), None);
    assert_eq!(hit(0., 24., Some(5)), None);
    assert_eq!(hit(0., 48., Some(5)), Some(2));
    assert_eq!(hit(0., 72., Some(5)), None);
}

#[test]
fn inactive_group_ignores_active_input_but_tracks_its_primary_cursor() {
    use rscode_core::{Selection, SelectionSet};
    use rscode_syntax::LanguageId;

    let buffer = TextBuffer::from_str(BufferId(1), "abc");
    let lang = LanguageId::PlainText;
    let syntax = crate::empty_syntax_snapshot(buffer.id(), buffer.version(), lang);
    let mut entry = crate::BufferEntry::new(buffer, lang, Arc::new(syntax));
    let set = |primary| SelectionSet::from_selections(
        vec![Selection::caret(0), Selection::caret(2)], primary,
    );
    let revision = |entry: &crate::BufferEntry, active, blink| hash_editor_revision(
        entry, active, false, blink, 0., 0., "", None, None, 0,
        &Default::default(), 0, 0, 0, 0, "dark", 800., 600.,
    );
    entry.buffer.set_selections(set(0));
    let first = revision(&entry, false, false);
    assert_eq!(first, revision(&entry, false, true));
    assert_ne!(revision(&entry, true, false), revision(&entry, true, true));
    entry.buffer.set_selections(set(1));
    assert_ne!(first, revision(&entry, false, false));
}
