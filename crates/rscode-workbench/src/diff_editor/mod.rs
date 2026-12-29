//! Pure-CPU dual-pane & inline Diff editor (`Frame::cell_*` + `cpui_render::Path::cubic_to`
//! / `Frame::fill_path` Bezier connector ribbons via `zeno`) (`M5-AC4`).

pub mod paint;

use std::ops::Range;
use std::path::PathBuf;

use cpui::{Color, CursorIcon, Rect, Style, Ui};
use ropey::Rope;
use rscode_core::{AlignedDiff, DiffRowKind, TextBuffer, compute_aligned_diff};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::editor_canvas::{
    CursorStyleMode, EDITOR_FONT_SIZE, EDITOR_LINE_HEIGHT, EDITOR_PAD_TOP, EDITOR_TAB_WIDTH,
    char_cell_width,
};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

pub use paint::{paint_diff_viewport, paint_diff_viewport_with_options};

/// Width of the center Bezier connector strip between left and right diff panes (logical px).
pub const DIFF_CENTER_STRIP_W: f32 = 28.0;
/// Top padding before diff row 0.
pub const DIFF_PAD_TOP: f32 = EDITOR_PAD_TOP;
/// Default line height of every diff row (aligned with code editor).
pub const DIFF_LINE_HEIGHT: f32 = EDITOR_LINE_HEIGHT;

/// Dynamic rendering options for the Diff editor resolved from `ResolvedSettings`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffRenderOptions {
    /// Monospace font size (`editor.fontSize`).
    pub font_size: f32,
    /// Row line height (`editor.lineHeight`).
    pub line_height: f32,
    /// Visual tab stop width (`editor.tabSize`).
    pub tab_width: u32,
    /// Cursor shape (`editor.cursorStyle`).
    pub cursor_style: CursorStyleMode,
    /// Whether the caret is visible in the current blink phase.
    pub blink_visible: bool,
}

impl Default for DiffRenderOptions {
    fn default() -> Self {
        Self {
            font_size: EDITOR_FONT_SIZE,
            line_height: DIFF_LINE_HEIGHT,
            tab_width: EDITOR_TAB_WIDTH,
            cursor_style: CursorStyleMode::Line,
            blink_visible: true,
        }
    }
}

/// Semantic origin of a [`DiffTabState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffSource {
    /// `HEAD` (left read-only) vs live editable workspace `TextBuffer` (right).
    WorkingTree,
    /// `HEAD` (left read-only) vs Git index blob (right read-only).
    Staged,
    /// In-memory dirty buffer (left) vs modified on-disk bytes (right).
    ExternalConflict,
    /// Historical Git commit revision (left read-only) vs working tree buffer (right).
    Timeline,
    /// Read-only snapshots of two user-selected files.
    Comparison,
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
        self.scroll_to_active_hunk_with_line_height(DIFF_LINE_HEIGHT);
    }

    /// Scrolls the viewport using a live `line_h` value.
    pub fn scroll_to_active_hunk_with_line_height(&mut self, line_h: f32) {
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
        let max_scroll = ((self.total_rows() as f32 * line_h) - self.last_rect.h * 0.5).max(0.0);
        self.scroll_y = ((target_row as f32 - margin_rows).max(0.0) * line_h).min(max_scroll);
    }

    /// Clamps vertical scroll bounds after a font size or line height change.
    pub fn clamp_scroll(&mut self, line_h: f32) {
        let max_scroll = ((self.total_rows() as f32 * line_h) - self.last_rect.h * 0.5).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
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
                DiffRowKind::Unchanged => self.inline_rows.push(InlineDiffRow {
                    left_line: row.left_line,
                    right_line: row.right_line,
                    kind: InlineRowKind::Unchanged,
                    char_highlights: Vec::new(),
                    hunk_index: None,
                }),
                DiffRowKind::Collapsed { hidden_count } => self.inline_rows.push(InlineDiffRow {
                    left_line: None,
                    right_line: None,
                    kind: InlineRowKind::Collapsed { hidden_count },
                    char_highlights: Vec::new(),
                    hunk_index: None,
                }),
                DiffRowKind::Removed => self.inline_rows.push(InlineDiffRow {
                    left_line: row.left_line,
                    right_line: None,
                    kind: InlineRowKind::Removed,
                    char_highlights: row.left_char_highlights.clone(),
                    hunk_index: row.hunk_index,
                }),
                DiffRowKind::Inserted => self.inline_rows.push(InlineDiffRow {
                    left_line: None,
                    right_line: row.right_line,
                    kind: InlineRowKind::Added,
                    char_highlights: row.right_char_highlights.clone(),
                    hunk_index: row.hunk_index,
                }),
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
        self.hit_test_right_pane_with_metrics(
            local_x,
            local_y,
            right_buf,
            DIFF_LINE_HEIGHT,
            EDITOR_TAB_WIDTH,
        )
    }

    /// Live-metric variant of [`Self::hit_test_right_pane`].
    #[must_use]
    pub fn hit_test_right_pane_with_metrics(
        &self,
        local_x: f32,
        local_y: f32,
        right_buf: &TextBuffer,
        line_h: f32,
        tab_width: u32,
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
        let row_idx = ((local_y - DIFF_PAD_TOP + self.scroll_y) / line_h.max(8.0))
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
            let cw = char_cell_width(ch, col, tab_width);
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

            ui.row().gap(4).items_center().children(|ui| {
                ui.text(state.hunk_status_label.as_str())
                    .text_size(11)
                    .text_color(muted);
                if header_icon_btn(ui, icons, font_kinds, "arrow-up", "↑", "Previous Change", fg, hover_bg) {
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
                let toggle_label = if state.inline_mode { "Side-by-Side" } else { "Inline" };
                if header_text_btn(ui, toggle_label, fg, hover_bg) {
                    action = DiffHeaderAction::ToggleInline;
                }
            });
        });
        ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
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
    tip: &str,
    fg: Color,
    hover_bg: Color,
) -> bool {
    let (_, resp) = ui
        .container(Style::row().size(22, 20).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, codicon, fallback, 13.0, fg);
        });
    let command = if codicon == "arrow-up" { "workbench.action.compareEditor.previousChange" }
        else { "workbench.action.compareEditor.nextChange" };
    crate::vsc_ui::action::bind(ui, &resp, command, tip);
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
    let (id, title) = match label {
        "Stage Hunk" => ("git.diff.stageHunk", "Stage Block"),
        "Revert Hunk" => ("diffEditor.revert", "Revert Block"),
        _ => ("toggle.diff.renderSideBySide", label),
    };
    crate::vsc_ui::action::bind(ui, &resp, id, title);
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

#[inline]
pub(crate) fn diff_gutter_width(max_lines: u32, cell_w: f32) -> f32 {
    let digits = max_lines.max(1).ilog10() + 1;
    let cols = digits.max(3);
    8.0 + cols as f32 * cell_w + 10.0
}
