//! Pure-CPU dual-pane & inline Diff editor (`Frame::cell_*` + `cpui_render::Path::cubic_to`
//! / `Frame::fill_path` Bezier connector ribbons via `zeno`) (`M5-AC4`).

use std::ops::Range;
use std::path::PathBuf;

use cpui::{Color, CursorIcon, Rect, Style, Ui};
use cpui_render::{FillRule, Font, Frame, Path};
use ropey::Rope;
use rscode_core::{AlignedDiff, DiffRowKind, TextBuffer, compute_aligned_diff};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};

use crate::editor_canvas::{
    EDITOR_FONT_SIZE, EDITOR_LINE_HEIGHT, EDITOR_PAD_TOP, EDITOR_TAB_WIDTH, char_cell_width,
};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Width of the center Bezier connector strip between left and right diff panes (logical px).
pub const DIFF_CENTER_STRIP_W: f32 = 28.0;
/// Top padding before diff row 0.
pub const DIFF_PAD_TOP: f32 = EDITOR_PAD_TOP;
/// Line height of every diff row (aligned with code editor).
pub const DIFF_LINE_HEIGHT: f32 = EDITOR_LINE_HEIGHT;

/// Semantic origin of a [`DiffTabState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffSource {
    /// `HEAD` (left read-only) vs live editable workspace `TextBuffer` (right).
    WorkingTree,
    /// `HEAD` (left read-only) vs Git index blob (right read-only).
    Staged,
    /// In-memory dirty buffer (left) vs modified on-disk bytes (right).
    ExternalConflict,
}

/// Actions emitted by the Diff editor header toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffHeaderAction {
    /// No action this frame.
    None,
    /// Switch between Side-by-Side and Inline unified diff modes.
    ToggleInline,
    /// Jump to previous diff hunk (`Shift+F7`).
    PrevHunk,
    /// Jump to next diff hunk (`F7`).
    NextHunk,
    /// Stage the active hunk patch into the Git index.
    StageHunk(u32),
    /// Revert the active hunk patch from the working tree.
    RevertHunk(u32),
}

/// State backing one open Diff editor tab inside `WorkbenchApp::diff_tabs`.
#[derive(Clone, Debug)]
pub struct DiffTabState {
    /// Stable diff tab state identifier.
    pub id: u64,
    /// Repository-relative file path.
    pub rel_path: PathBuf,
    /// Source comparison mode.
    pub source: DiffSource,
    /// Left pane label (e.g. `"HEAD"`, `"Memory"`).
    pub left_title: String,
    /// Right pane label (e.g. `"Working Tree"`, `"Index"`, `"Disk"`).
    pub right_title: String,
    /// Read-only baseline rope rendered on the left side.
    pub left_rope: Rope,
    /// Optional fixed right-side rope (used for `Staged` / `ExternalConflict`; `None` uses live `TextBuffer`).
    pub right_rope_override: Option<Rope>,
    /// Whether Inline unified single-column mode is active.
    pub inline_mode: bool,
    /// Cached aligned diff recomputed only when left/right versions change.
    pub aligned: AlignedDiff,
    /// Currently selected hunk index inside `aligned.hunks`.
    pub active_hunk: usize,
    /// Vertical scroll offset in logical pixels (synchronized across both panes).
    pub scroll_y: f32,
    /// Horizontal scroll offset in logical pixels.
    pub scroll_x: f32,
    /// Version tag of `left_rope`.
    pub left_version: u64,
    /// Last `left_version` reflected in `aligned`.
    computed_left_version: u64,
    /// Last right-side version reflected in `aligned`.
    computed_right_version: u64,
    /// Last right-side override version tag.
    pub right_override_version: u64,
    /// Optional unchanged-line collapsing threshold (`None` keeps all rows aligned 1:1).
    pub collapse_unchanged_threshold: Option<u32>,
    /// Cached viewport rectangle from the previous layout pass.
    pub last_rect: Rect,
    /// Cached monospace cell width from the latest paint pass.
    pub last_cell_width: f32,
    /// Whether this diff canvas currently holds focus.
    pub focused: bool,
    /// Cached display string `"Change 1 of N"` / `"No changes"` (zero steady alloc).
    pub hunk_status_label: String,
    /// Cached inline display rows (flattened from `aligned` only when `aligned` updates).
    pub inline_rows: Vec<InlineDiffRow>,
}

/// Flattened row used in Inline unified diff mode.
#[derive(Clone, Debug)]
pub struct InlineDiffRow {
    /// Zero-based line index in left rope, if applicable.
    pub left_line: Option<u32>,
    /// Zero-based line index in right rope, if applicable.
    pub right_line: Option<u32>,
    /// Visual row kind.
    pub kind: InlineRowKind,
    /// Highlighted UTF-8 byte ranges within this line.
    pub char_highlights: Vec<Range<usize>>,
    /// Index into `aligned.hunks` when this row belongs to a hunk.
    pub hunk_index: Option<u32>,
}

/// Classification of one row in Inline unified diff mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlineRowKind {
    /// Identical line on both sides.
    Unchanged,
    /// Deleted/old line (`-`).
    Removed,
    /// Inserted/new line (`+`).
    Added,
    /// Collapsed unchanged region marker.
    Collapsed {
        /// Number of hidden unchanged lines.
        hidden_count: u32,
    },
}

impl DiffTabState {
    /// Constructs a new [`DiffTabState`] and computes its initial [`AlignedDiff`].
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: u64,
        rel_path: PathBuf,
        source: DiffSource,
        left_title: String,
        right_title: String,
        left_rope: Rope,
        right_rope_override: Option<Rope>,
        live_right: Option<&Rope>,
    ) -> Self {
        let mut state = Self {
            id,
            rel_path,
            source,
            left_title,
            right_title,
            left_rope,
            right_rope_override,
            inline_mode: false,
            aligned: AlignedDiff::default(),
            active_hunk: 0,
            scroll_y: 0.0,
            scroll_x: 0.0,
            left_version: 1,
            computed_left_version: 0,
            computed_right_version: 0,
            right_override_version: 1,
            collapse_unchanged_threshold: None,
            last_rect: Rect::default(),
            last_cell_width: 7.8,
            focused: false,
            hunk_status_label: String::new(),
            inline_rows: Vec::new(),
        };
        state.recompute_if_needed(live_right, 1);
        state
    }

    /// Recomputes `aligned` and `inline_rows` only when left or right buffer version changed.
    pub fn recompute_if_needed(&mut self, live_right: Option<&Rope>, live_right_version: u64) {
        let r_ver = if self.right_rope_override.is_some() {
            self.right_override_version
        } else {
            live_right_version
        };
        if self.computed_left_version == self.left_version && self.computed_right_version == r_ver {
            return;
        }
        let empty = Rope::new();
        let right_rope = self
            .right_rope_override
            .as_ref()
            .or(live_right)
            .unwrap_or(&empty);
        self.aligned = compute_aligned_diff(
            &self.left_rope,
            right_rope,
            self.collapse_unchanged_threshold,
        );
        self.rebuild_inline_rows();
        self.computed_left_version = self.left_version;
        self.computed_right_version = r_ver;
        if self.aligned.hunks.is_empty() {
            self.active_hunk = 0;
        } else if self.active_hunk >= self.aligned.hunks.len() {
            self.active_hunk = self.aligned.hunks.len() - 1;
        }
        self.refresh_hunk_status_label();
    }

    /// Updates the read-only left baseline rope and marks the cached diff dirty.
    pub fn set_left_rope(&mut self, rope: Rope) {
        self.left_rope = rope;
        self.left_version = self.left_version.wrapping_add(1).max(1);
    }

    /// Updates the fixed right-side rope (for `Staged` / `ExternalConflict`).
    pub fn set_right_override(&mut self, rope: Rope) {
        self.right_rope_override = Some(rope);
        self.right_override_version = self.right_override_version.wrapping_add(1).max(1);
    }

    /// Toggles between Side-by-Side and Inline diff modes.
    pub fn toggle_inline(&mut self) {
        self.inline_mode = !self.inline_mode;
        self.scroll_y = 0.0;
        self.scroll_to_active_hunk();
    }

    /// Jumps to the next diff hunk (`F7`), wrapping cleanly around.
    pub fn next_change(&mut self) -> Option<u32> {
        let count = self.aligned.hunks.len();
        if count == 0 {
            return None;
        }
        self.active_hunk = (self.active_hunk + 1) % count;
        self.refresh_hunk_status_label();
        self.scroll_to_active_hunk();
        Some(self.aligned.hunks[self.active_hunk].index)
    }

    /// Jumps to the previous diff hunk (`Shift+F7`), wrapping cleanly around.
    pub fn prev_change(&mut self) -> Option<u32> {
        let count = self.aligned.hunks.len();
        if count == 0 {
            return None;
        }
        self.active_hunk = if self.active_hunk == 0 {
            count - 1
        } else {
            self.active_hunk - 1
        };
        self.refresh_hunk_status_label();
        self.scroll_to_active_hunk();
        Some(self.aligned.hunks[self.active_hunk].index)
    }

    /// Returns the total scrollable row count for the active view mode.
    #[must_use]
    pub fn total_rows(&self) -> usize {
        if self.inline_mode {
            self.inline_rows.len()
        } else {
            self.aligned.rows.len()
        }
    }

    /// Returns the active [`rscode_core::DiffHunk`] index, if any hunk exists.
    #[must_use]
    pub fn active_hunk_index(&self) -> Option<u32> {
        self.aligned.hunks.get(self.active_hunk).map(|h| h.index)
    }

    /// Scrolls the viewport so the active hunk sits near the top quarter of the viewport.
    pub fn scroll_to_active_hunk(&mut self) {
        let Some(hunk) = self.aligned.hunks.get(self.active_hunk) else {
            return;
        };
        let target_row = if self.inline_mode {
            self.inline_rows
                .iter()
                .position(|r| r.hunk_index == Some(hunk.index))
                .unwrap_or(0)
        } else {
            hunk.first_row
        };
        let margin_rows = 2.0_f32;
        let max_scroll = ((self.total_rows() as f32 * DIFF_LINE_HEIGHT) - self.last_rect.h * 0.5)
            .max(0.0);
        self.scroll_y =
            ((target_row as f32 - margin_rows).max(0.0) * DIFF_LINE_HEIGHT).min(max_scroll);
    }

    fn refresh_hunk_status_label(&mut self) {
        self.hunk_status_label.clear();
        use std::fmt::Write as _;
        if self.aligned.hunks.is_empty() {
            let _ = write!(&mut self.hunk_status_label, "No changes");
        } else {
            let _ = write!(
                &mut self.hunk_status_label,
                "{}/{}",
                self.active_hunk + 1,
                self.aligned.hunks.len()
            );
        }
    }

    fn rebuild_inline_rows(&mut self) {
        self.inline_rows.clear();
        self.inline_rows.reserve(self.aligned.rows.len());
        for row in &self.aligned.rows {
            match row.kind {
                DiffRowKind::Unchanged => {
                    self.inline_rows.push(InlineDiffRow {
                        left_line: row.left_line,
                        right_line: row.right_line,
                        kind: InlineRowKind::Unchanged,
                        char_highlights: Vec::new(),
                        hunk_index: None,
                    });
                }
                DiffRowKind::Collapsed { hidden_count } => {
                    self.inline_rows.push(InlineDiffRow {
                        left_line: None,
                        right_line: None,
                        kind: InlineRowKind::Collapsed { hidden_count },
                        char_highlights: Vec::new(),
                        hunk_index: None,
                    });
                }
                DiffRowKind::Removed => {
                    self.inline_rows.push(InlineDiffRow {
                        left_line: row.left_line,
                        right_line: None,
                        kind: InlineRowKind::Removed,
                        char_highlights: row.left_char_highlights.clone(),
                        hunk_index: row.hunk_index,
                    });
                }
                DiffRowKind::Inserted => {
                    self.inline_rows.push(InlineDiffRow {
                        left_line: None,
                        right_line: row.right_line,
                        kind: InlineRowKind::Added,
                        char_highlights: row.right_char_highlights.clone(),
                        hunk_index: row.hunk_index,
                    });
                }
                DiffRowKind::Modified => {
                    self.inline_rows.push(InlineDiffRow {
                        left_line: row.left_line,
                        right_line: None,
                        kind: InlineRowKind::Removed,
                        char_highlights: row.left_char_highlights.clone(),
                        hunk_index: row.hunk_index,
                    });
                    self.inline_rows.push(InlineDiffRow {
                        left_line: None,
                        right_line: row.right_line,
                        kind: InlineRowKind::Added,
                        char_highlights: row.right_char_highlights.clone(),
                        hunk_index: row.hunk_index,
                    });
                }
            }
        }
    }

    /// Maps a local pointer coordinate inside the right pane of a side-by-side `WorkingTree`
    /// diff to a char offset inside `right_buf`.
    #[must_use]
    pub fn hit_test_right_pane(
        &self,
        local_x: f32,
        local_y: f32,
        right_buf: &TextBuffer,
    ) -> Option<usize> {
        if self.inline_mode {
            return None;
        }
        let cell_w = self.last_cell_width.max(4.0);
        let left_w = ((self.last_rect.w - DIFF_CENTER_STRIP_W) * 0.5).max(80.0);
        let right_origin_x = left_w + DIFF_CENTER_STRIP_W;
        if local_x < right_origin_x {
            return None;
        }
        let gutter_w = diff_gutter_width(right_buf.line_count(), cell_w);
        let row_idx = ((local_y - DIFF_PAD_TOP + self.scroll_y) / DIFF_LINE_HEIGHT)
            .floor()
            .max(0.0) as usize;
        let row = self.aligned.rows.get(row_idx)?;
        let line_idx = row.right_line?;
        let line_str = right_buf.line_cow_without_newline(line_idx);
        let rel_x = (local_x - right_origin_x - gutter_w - 6.0 + self.scroll_x).max(0.0);
        let target_col = (rel_x / cell_w).round() as u32;
        let mut col = 0_u32;
        let mut char_offset = 0_usize;
        for ch in line_str.chars() {
            let cw = char_cell_width(ch, col, EDITOR_TAB_WIDTH);
            if col + cw > target_col {
                break;
            }
            col += cw;
            char_offset += 1;
        }
        let line_start = right_buf.rope().line_to_char(line_idx as usize);
        Some(line_start + char_offset)
    }
}

/// Renders the header toolbar inside a Diff editor tab.
pub fn render_diff_header(
    ui: &mut Ui<'_>,
    state: &DiffTabState,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> DiffHeaderAction {
    let colors = &theme.colors;
    let bg = to_cpui_color(colors.tab_bar_bg);
    let fg = to_cpui_color(colors.editor_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.tab_border);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let mut action = DiffHeaderAction::None;

    let file_name = state
        .rel_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("diff");

    ui.container(Style::column().w_fill().h(30).bg(bg)).children(|ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(29)
                .px(10)
                .gap(8)
                .items_center()
                .justify_between()
                .overflow_hidden(),
        )
        .children(|ui| {
            // Left: file title + comparison labels
            ui.container(Style::row().w_fill().gap(6).items_center().overflow_hidden())
                .children(|ui| {
                    render_codicon(ui, icons, font_kinds, "diff", "⇄", 13.0, muted);
                    ui.text(file_name)
                        .text_size(12)
                        .font_semibold()
                        .text_color(fg);
                    ui.text(format_args!("({} ↔ {})", state.left_title, state.right_title))
                        .text_size(11)
                        .truncate()
                        .w_fill()
                        .text_color(muted);
                });

            // Right: hunk counter, Prev/Next, Stage/Revert Hunk, Side-by-Side/Inline toggle
            ui.row().gap(4).items_center().children(|ui| {
                ui.text(state.hunk_status_label.as_str())
                    .text_size(11)
                    .text_color(muted);

                if header_icon_btn(ui, icons, font_kinds, "arrow-up", "↑", "Prev Change", fg, hover_bg) {
                    action = DiffHeaderAction::PrevHunk;
                }
                if header_icon_btn(ui, icons, font_kinds, "arrow-down", "↓", "Next Change", fg, hover_bg) {
                    action = DiffHeaderAction::NextHunk;
                }

                if state.source == DiffSource::WorkingTree
                    && let Some(hunk_idx) = state.active_hunk_index()
                {
                    if header_text_btn(ui, "Stage Hunk", fg, hover_bg) {
                        action = DiffHeaderAction::StageHunk(hunk_idx);
                    }
                    if header_text_btn(ui, "Revert Hunk", fg, hover_bg) {
                        action = DiffHeaderAction::RevertHunk(hunk_idx);
                    }
                }

                let toggle_label = if state.inline_mode {
                    "Side-by-Side"
                } else {
                    "Inline"
                };
                if header_text_btn(ui, toggle_label, fg, hover_bg) {
                    action = DiffHeaderAction::ToggleInline;
                }
            });
        });
        ui.container(Style::row().w_fill().h(1).bg(border))
            .children(|_| {});
    });

    action
}

#[allow(clippy::too_many_arguments)]
fn header_icon_btn(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    codicon: &str,
    fallback: &str,
    _tip: &str,
    fg: Color,
    hover_bg: Color,
) -> bool {
    let (_, resp) = ui
        .container(Style::row().size(22, 20).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, codicon, fallback, 13.0, fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn header_text_btn(ui: &mut Ui<'_>, label: &str, fg: Color, hover_bg: Color) -> bool {
    let (_, resp) = ui
        .container(Style::row().h(20).px(7).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.text(label).text_size(11).text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

#[inline]
fn diff_gutter_width(max_lines: u32, cell_w: f32) -> f32 {
    let digits = max_lines.max(1).ilog10() + 1;
    let cols = digits.max(3);
    8.0 + cols as f32 * cell_w + 10.0
}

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

/// Pure-CPU `Frame::cell_*` + `zeno` Bezier connector ribbon renderer for [`DiffTabState`].
///
/// Runs in `O(visible_rows)` with zero steady-frame heap allocations by reusing `bezier_path`.
#[allow(clippy::too_many_arguments)]
pub fn paint_diff_viewport(
    frame: &mut Frame<'_>,
    rect: Rect,
    state: &DiffTabState,
    live_right: Option<&TextBuffer>,
    theme: &ThemePackage,
    bezier_path: &mut Path,
) -> f32 {
    let pal = DiffPalette::from_theme(theme);
    frame.rect(rect, pal.editor_bg);
    if rect.w < 16.0 || rect.h < 16.0 {
        return 7.8;
    }

    let font = Font::mono(EDITOR_FONT_SIZE);
    let metrics = frame.metrics(font);
    let cell_w = metrics.cell.max(4.0);
    let baseline_offset = ((DIFF_LINE_HEIGHT + metrics.ascent - metrics.descent) * 0.5).round();

    if state.inline_mode {
        paint_inline_diff(
            frame,
            rect,
            font,
            cell_w,
            baseline_offset,
            state,
            live_right,
            &pal,
        );
    } else {
        paint_side_by_side_diff(
            frame,
            rect,
            font,
            cell_w,
            baseline_offset,
            state,
            live_right,
            &pal,
            bezier_path,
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
    baseline_offset: f32,
    state: &DiffTabState,
    live_right: Option<&TextBuffer>,
    pal: &DiffPalette,
    bezier_path: &mut Path,
) {
    let empty_rope = Rope::new();
    let right_rope = state
        .right_rope_override
        .as_ref()
        .or_else(|| live_right.map(TextBuffer::rope))
        .unwrap_or(&empty_rope);

    let left_pane_w = ((rect.w - DIFF_CENTER_STRIP_W) * 0.5).max(40.0);
    let center_x = rect.x + left_pane_w;
    let right_x = center_x + DIFF_CENTER_STRIP_W;
    let right_pane_w = (rect.w - left_pane_w - DIFF_CENTER_STRIP_W).max(40.0);

    let left_lines = state.left_rope.len_lines() as u32;
    let right_lines = right_rope.len_lines() as u32;
    let left_gutter_w = diff_gutter_width(left_lines, cell_w);
    let right_gutter_w = diff_gutter_width(right_lines, cell_w);

    let left_pane_clip = Rect::new(rect.x, rect.y, left_pane_w, rect.h);
    let left_code_clip = Rect::new(
        rect.x + left_gutter_w,
        rect.y,
        (left_pane_w - left_gutter_w).max(0.0),
        rect.h,
    );
    let center_clip = Rect::new(center_x, rect.y, DIFF_CENTER_STRIP_W, rect.h);
    let right_pane_clip = Rect::new(right_x, rect.y, right_pane_w, rect.h);
    let right_code_clip = Rect::new(
        right_x + right_gutter_w,
        rect.y,
        (right_pane_w - right_gutter_w).max(0.0),
        rect.h,
    );

    let first_row = ((state.scroll_y - DIFF_PAD_TOP).max(0.0) / DIFF_LINE_HEIGHT).floor() as usize;
    let max_visible = (rect.h / DIFF_LINE_HEIGHT).ceil() as usize + 2;
    let end_row = (first_row + max_visible).min(state.aligned.rows.len());

    let mut num_buf = [0_u8; 16];
    let active_hunk_idx = state.active_hunk_index();

    frame.within(rect, |frame| {
        // Center strip background and subtle divider lines.
        frame.rect(center_clip, pal.center_bg);
        frame.rect(Rect::new(center_x, rect.y, 1.0, rect.h), pal.gutter_divider);
        frame.rect(
            Rect::new(right_x - 1.0, rect.y, 1.0, rect.h),
            pal.gutter_divider,
        );
        frame.rect(
            Rect::new(rect.x + left_gutter_w - 1.0, rect.y, 1.0, rect.h),
            pal.gutter_divider.alpha(0.5),
        );
        frame.rect(
            Rect::new(right_x + right_gutter_w - 1.0, rect.y, 1.0, rect.h),
            pal.gutter_divider.alpha(0.5),
        );

        // ── Smooth zeno Bezier connector ribbons in the center strip ─────────
        paint_center_bezier_ribbons(
            frame,
            bezier_path,
            rect,
            center_x,
            center_clip,
            state,
            first_row,
            end_row,
            pal,
        );

        // ── Row-by-row pure-CPU cell rendering ───────────────────────────────
        for row_idx in first_row..end_row {
            let row = &state.aligned.rows[row_idx];
            let row_y = rect.y + DIFF_PAD_TOP + row_idx as f32 * DIFF_LINE_HEIGHT - state.scroll_y;
            let baseline = row_y + baseline_offset;
            let is_active_hunk = active_hunk_idx.is_some() && row.hunk_index == active_hunk_idx;

            if let DiffRowKind::Collapsed { hidden_count } = row.kind {
                frame.rect(Rect::new(rect.x, row_y, rect.w, DIFF_LINE_HEIGHT), pal.collapsed_bg);
                let label_x = rect.x + 16.0;
                frame.cell_ascii_run(
                    font,
                    (label_x, baseline),
                    cell_w,
                    "... unchanged lines ...",
                    pal.collapsed_fg,
                    rect,
                );
                let digits = format_u32_ascii(&mut num_buf, hidden_count);
                frame.cell_ascii_run(
                    font,
                    (label_x + 25.0 * cell_w, baseline),
                    cell_w,
                    digits,
                    pal.collapsed_fg,
                    rect,
                );
                continue;
            }

            // Row background tints
            let (left_bg, right_bg) = match row.kind {
                DiffRowKind::Unchanged => (None, None),
                DiffRowKind::Modified => (Some(pal.removed_row_bg), Some(pal.inserted_row_bg)),
                DiffRowKind::Removed => (Some(pal.removed_row_bg), Some(pal.filler_bg)),
                DiffRowKind::Inserted => (Some(pal.filler_bg), Some(pal.inserted_row_bg)),
                DiffRowKind::Collapsed { .. } => (None, None),
            };

            if let Some(bg) = left_bg {
                frame.rect(Rect::new(rect.x, row_y, left_pane_w, DIFF_LINE_HEIGHT), bg);
            }
            if let Some(bg) = right_bg {
                frame.rect(Rect::new(right_x, row_y, right_pane_w, DIFF_LINE_HEIGHT), bg);
            }
            if is_active_hunk {
                frame.rect(
                    Rect::new(rect.x, row_y, 2.5, DIFF_LINE_HEIGHT),
                    pal.active_hunk_accent,
                );
            }

            // Left pane line number + inline char highlights + text
            if let Some(l_idx) = row.left_line {
                let digits = format_u32_ascii(&mut num_buf, l_idx + 1);
                let nx = rect.x + left_gutter_w - 8.0 - digits.len() as f32 * cell_w;
                frame.cell_ascii_run(font, (nx, baseline), cell_w, digits, pal.gutter_fg, left_pane_clip);

                let code_x = rect.x + left_gutter_w + 6.0 - state.scroll_x;
                draw_rope_line_with_highlights(
                    frame,
                    font,
                    &state.left_rope,
                    l_idx,
                    code_x,
                    row_y,
                    baseline,
                    cell_w,
                    &row.left_char_highlights,
                    pal.removed_char_bg,
                    pal.editor_fg,
                    left_code_clip,
                );
            }

            // Right pane line number + inline char highlights + text
            if let Some(r_idx) = row.right_line {
                let digits = format_u32_ascii(&mut num_buf, r_idx + 1);
                let nx = right_x + right_gutter_w - 8.0 - digits.len() as f32 * cell_w;
                frame.cell_ascii_run(font, (nx, baseline), cell_w, digits, pal.gutter_fg, right_pane_clip);

                let code_x = right_x + right_gutter_w + 6.0 - state.scroll_x;
                draw_rope_line_with_highlights(
                    frame,
                    font,
                    right_rope,
                    r_idx,
                    code_x,
                    row_y,
                    baseline,
                    cell_w,
                    &row.right_char_highlights,
                    pal.inserted_char_bg,
                    pal.editor_fg,
                    right_code_clip,
                );
            }
        }

        // Static 2px caret in right pane when editing a WorkingTree diff tab.
        if state.focused
            && state.source == DiffSource::WorkingTree
            && let Some(buf) = live_right
        {
            let head = buf.selections().primary().head;
            let pt = buf.char_to_point(head);
            if let Some(row_idx) = state.aligned.rows[first_row..end_row]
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
                    col += char_cell_width(ch, col, EDITOR_TAB_WIDTH);
                }
                let cy = rect.y + DIFF_PAD_TOP + abs_row as f32 * DIFF_LINE_HEIGHT - state.scroll_y;
                let cx = right_x + right_gutter_w + 6.0 - state.scroll_x + col as f32 * cell_w;
                frame.rect_clipped(
                    Rect::new(cx, cy + 1.0, 2.0, DIFF_LINE_HEIGHT - 2.0),
                    0.0,
                    pal.cursor_fg,
                    right_code_clip,
                );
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
    pal: &DiffPalette,
) {
    let cx0 = center_x;
    let cx1 = center_x + DIFF_CENTER_STRIP_W;
    let mid_x = center_x + DIFF_CENTER_STRIP_W * 0.5;
    let active_hunk_idx = state.active_hunk_index();

    // Scan contiguous runs of rows belonging to the same hunk within the visible window.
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

        // Compute left and right Y spans for this visible hunk block.
        let mut l_min = f32::INFINITY;
        let mut l_max = f32::NEG_INFINITY;
        let mut r_min = f32::INFINITY;
        let mut r_max = f32::NEG_INFINITY;
        for row_idx in run_start..run_end {
            let row = &state.aligned.rows[row_idx];
            let y0 = rect.y + DIFF_PAD_TOP + row_idx as f32 * DIFF_LINE_HEIGHT - state.scroll_y;
            let y1 = y0 + DIFF_LINE_HEIGHT;
            if row.left_line.is_some() {
                l_min = l_min.min(y0);
                l_max = l_max.max(y1);
            }
            if row.right_line.is_some() {
                r_min = r_min.min(y0);
                r_max = r_max.max(y1);
            }
        }

        let has_left = l_min.is_finite();
        let has_right = r_min.is_finite();
        let ribbon_color = match (has_left, has_right) {
            (false, true) => {
                let anchor_y = rect.y + DIFF_PAD_TOP + run_start as f32 * DIFF_LINE_HEIGHT
                    - state.scroll_y;
                l_min = anchor_y - 1.5;
                l_max = anchor_y + 1.5;
                pal.inserted_ribbon
            }
            (true, false) => {
                let anchor_y = rect.y + DIFF_PAD_TOP + run_start as f32 * DIFF_LINE_HEIGHT
                    - state.scroll_y;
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

        // Smooth S-curve cubic Bezier ribbon connecting left span [l_min..l_max] to right span [r_min..r_max].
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
    let max_lines = (state.left_rope.len_lines().max(right_rope.len_lines())) as u32;
    let num_w = diff_gutter_width(max_lines, cell_w);
    let gutter_w = num_w * 2.0 + cell_w * 2.0;
    let code_clip = Rect::new(rect.x + gutter_w, rect.y, (rect.w - gutter_w).max(0.0), rect.h);

    let first_row = ((state.scroll_y - DIFF_PAD_TOP).max(0.0) / DIFF_LINE_HEIGHT).floor() as usize;
    let max_visible = (rect.h / DIFF_LINE_HEIGHT).ceil() as usize + 2;
    let end_row = (first_row + max_visible).min(state.inline_rows.len());
    let mut num_buf = [0_u8; 16];
    let active_hunk_idx = state.active_hunk_index();

    frame.within(rect, |frame| {
        frame.rect(
            Rect::new(rect.x + gutter_w - 1.0, rect.y, 1.0, rect.h),
            pal.gutter_divider,
        );

        for row_idx in first_row..end_row {
            let row = &state.inline_rows[row_idx];
            let row_y = rect.y + DIFF_PAD_TOP + row_idx as f32 * DIFF_LINE_HEIGHT - state.scroll_y;
            let baseline = row_y + baseline_offset;
            let is_active_hunk = active_hunk_idx.is_some() && row.hunk_index == active_hunk_idx;

            match row.kind {
                InlineRowKind::Collapsed { hidden_count } => {
                    frame.rect(
                        Rect::new(rect.x, row_y, rect.w, DIFF_LINE_HEIGHT),
                        pal.collapsed_bg,
                    );
                    frame.cell_ascii_run(
                        font,
                        (rect.x + 16.0, baseline),
                        cell_w,
                        "... unchanged lines ...",
                        pal.collapsed_fg,
                        rect,
                    );
                    let digits = format_u32_ascii(&mut num_buf, hidden_count);
                    frame.cell_ascii_run(
                        font,
                        (rect.x + 16.0 + 25.0 * cell_w, baseline),
                        cell_w,
                        digits,
                        pal.collapsed_fg,
                        rect,
                    );
                    continue;
                }
                InlineRowKind::Removed => {
                    frame.rect(
                        Rect::new(rect.x, row_y, rect.w, DIFF_LINE_HEIGHT),
                        pal.removed_row_bg,
                    );
                }
                InlineRowKind::Added => {
                    frame.rect(
                        Rect::new(rect.x, row_y, rect.w, DIFF_LINE_HEIGHT),
                        pal.inserted_row_bg,
                    );
                }
                InlineRowKind::Unchanged => {}
            }
            if is_active_hunk {
                frame.rect(
                    Rect::new(rect.x, row_y, 2.5, DIFF_LINE_HEIGHT),
                    pal.active_hunk_accent,
                );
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
            frame.cell_ascii_run(
                font,
                (rect.x + num_w * 2.0 + 4.0, baseline),
                cell_w,
                sign,
                pal.gutter_fg,
                rect,
            );

            let code_x = rect.x + gutter_w + 6.0 - state.scroll_x;
            match row.kind {
                InlineRowKind::Removed => {
                    if let Some(l_idx) = row.left_line {
                        draw_rope_line_with_highlights(
                            frame,
                            font,
                            &state.left_rope,
                            l_idx,
                            code_x,
                            row_y,
                            baseline,
                            cell_w,
                            &row.char_highlights,
                            pal.removed_char_bg,
                            pal.editor_fg,
                            code_clip,
                        );
                    }
                }
                InlineRowKind::Added | InlineRowKind::Unchanged => {
                    if let Some(r_idx) = row.right_line {
                        draw_rope_line_with_highlights(
                            frame,
                            font,
                            right_rope,
                            r_idx,
                            code_x,
                            row_y,
                            baseline,
                            cell_w,
                            &row.char_highlights,
                            pal.inserted_char_bg,
                            pal.editor_fg,
                            code_clip,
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

    // Inline char-level diff highlights (UTF-8 byte ranges -> cell X spans).
    for range in highlights {
        if range.start >= range.end || range.start >= line_str.len() {
            continue;
        }
        let end = range.end.min(line_str.len());
        let x0 = code_x + byte_offset_to_cell_x(line_str, range.start, cell_w);
        let x1 = code_x + byte_offset_to_cell_x(line_str, end, cell_w);
        let w = (x1 - x0).max(cell_w * 0.5);
        frame.rect_clipped(
            Rect::new(x0, row_y + 1.0, w, DIFF_LINE_HEIGHT - 2.0),
            0.0,
            highlight_bg,
            clip,
        );
    }

    // Fast ASCII zero-alloc cell rendering path.
    if line_str.is_ascii() && !line_str.contains('\t') {
        let vis_start_col = ((clip.x - code_x).max(0.0) / cell_w).floor() as usize;
        let vis_end_col = ((clip.x + clip.w - code_x).max(0.0) / cell_w).ceil() as usize + 1;
        let start = vis_start_col.min(line_str.len());
        let end = vis_end_col.min(line_str.len());
        if start < end {
            frame.cell_ascii_run(
                font,
                (code_x + start as f32 * cell_w, baseline),
                cell_w,
                &line_str[start..end],
                fg,
                clip,
            );
        }
        return;
    }

    // Unicode / tab / wide-CJK path.
    let mut col = 0_u32;
    for ch in line_str.chars() {
        let cw = char_cell_width(ch, col, EDITOR_TAB_WIDTH);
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

fn byte_offset_to_cell_x(line_str: &str, byte_offset: usize, cell_w: f32) -> f32 {
    if line_str.is_ascii() && !line_str.contains('\t') {
        return byte_offset.min(line_str.len()) as f32 * cell_w;
    }
    let mut col = 0_u32;
    for (idx, ch) in line_str.char_indices() {
        if idx >= byte_offset {
            break;
        }
        col += char_cell_width(ch, col, EDITOR_TAB_WIDTH);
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
