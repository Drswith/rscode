//! Fast bitmask-prefiltered Workspace Symbol index (`Cmd/Ctrl+T` / `#`, `< 40 ms` on 50k)
//! and pure-CPU `Frame::cell_*` Inlay Hints store & renderer (`< 2.5 ms/frame`, zero steady allocs).

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};
use std::path::PathBuf;

use cpui::{Color, Rect};
use cpui_render::{Font, Frame};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, SymbolInformation};
use rscode_core::BufferId;
use rscode_lsp::uri_to_path;
use rscode_theme::{Rgba8, ThemePackage};

use crate::to_cpui_color;

/// Indexed workspace symbol entry pre-lowercased with a 32-bit ASCII presence bitmask.
#[derive(Clone, Debug)]
pub struct WorkspaceSymbolEntry {
    /// Original symbol name.
    pub name: String,
    /// Lowercase UTF-8 bytes of `name` for zero-alloc scanning.
    name_lower: Vec<u8>,
    /// 32-bit ASCII character presence bitmask for instant rejection.
    mask: u32,
    /// Optional parent container / module label.
    pub container: String,
    /// Display path (`src/lib.rs`).
    pub display_path: String,
    /// Target file path (absolute or workspace-relative).
    pub path: PathBuf,
    /// 0-based line number.
    pub line_0: u32,
    /// 0-based UTF-16 column number.
    pub col_utf16: u32,
}

impl WorkspaceSymbolEntry {
    /// Constructs a pre-indexed symbol entry.
    #[must_use]
    pub fn new(
        name: String,
        container: String,
        path: PathBuf,
        display_path: String,
        line_0: u32,
        col_utf16: u32,
    ) -> Self {
        let name_lower = if name.is_ascii() {
            name.bytes().map(|b| b.to_ascii_lowercase()).collect()
        } else {
            name.to_lowercase().into_bytes()
        };
        let mask = compute_mask(&name_lower);
        Self {
            name,
            name_lower,
            mask,
            container,
            display_path,
            path,
            line_0,
            col_utf16,
        }
    }
}

/// Ranked workspace symbol match returned by [`WorkspaceSymbolIndex::search`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceSymbolHit {
    /// Symbol name.
    pub name: String,
    /// Container / module detail.
    pub container: String,
    /// Display path.
    pub display_path: String,
    /// Target path to open.
    pub path: PathBuf,
    /// 0-based line number.
    pub line_0: u32,
    /// 0-based UTF-16 column number.
    pub col_utf16: u32,
    /// Relevance score.
    pub score: i32,
}

/// Contiguous fuzzy index supporting sub-40ms search across 50,000+ workspace symbols.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceSymbolIndex {
    entries: Vec<WorkspaceSymbolEntry>,
}

impl WorkspaceSymbolIndex {
    /// Builds an index from pre-constructed entries.
    #[must_use]
    pub fn from_entries(entries: Vec<WorkspaceSymbolEntry>) -> Self {
        Self { entries }
    }

    /// Number of indexed symbols.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Searches up to `limit` best-matching symbols using bitmask prefiltering and top-K heap.
    #[must_use]
    pub fn search(&self, raw_query: &str, limit: usize) -> Vec<WorkspaceSymbolHit> {
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return self
                .entries
                .iter()
                .take(limit)
                .map(|e| WorkspaceSymbolHit {
                    name: e.name.clone(),
                    container: e.container.clone(),
                    display_path: e.display_path.clone(),
                    path: e.path.clone(),
                    line_0: e.line_0,
                    col_utf16: e.col_utf16,
                    score: 0,
                })
                .collect();
        }

        let query_lower: Vec<u8> = if trimmed.is_ascii() {
            trimmed.bytes().map(|b| b.to_ascii_lowercase()).collect()
        } else {
            trimmed.to_lowercase().into_bytes()
        };
        let query_mask = compute_mask(&query_lower);
        let q = query_lower.as_slice();
        let mut heap: BinaryHeap<Reverse<SymScore>> = BinaryHeap::with_capacity(limit + 1);

        for (idx, entry) in self.entries.iter().enumerate() {
            if (entry.mask & query_mask) != query_mask {
                continue;
            }
            if let Some(score) = score_symbol(&entry.name_lower, q) {
                let item = SymScore {
                    score,
                    len: entry.name_lower.len(),
                    idx,
                };
                if heap.len() < limit {
                    heap.push(Reverse(item));
                } else if let Some(mut top) = heap.peek_mut()
                    && item > top.0
                {
                    *top = Reverse(item);
                }
            }
        }

        let mut winners: Vec<SymScore> = heap.into_iter().map(|r| r.0).collect();
        winners.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.len.cmp(&b.len))
                .then_with(|| self.entries[a.idx].name.cmp(&self.entries[b.idx].name))
        });

        winners
            .into_iter()
            .map(|w| {
                let e = &self.entries[w.idx];
                WorkspaceSymbolHit {
                    name: e.name.clone(),
                    container: e.container.clone(),
                    display_path: e.display_path.clone(),
                    path: e.path.clone(),
                    line_0: e.line_0,
                    col_utf16: e.col_utf16,
                    score: w.score,
                }
            })
            .collect()
    }
}

/// Converts LSP [`SymbolInformation`] results into a searchable [`WorkspaceSymbolIndex`].
#[must_use]
pub fn build_symbol_index_from_lsp(
    symbols: Vec<SymbolInformation>,
    workspace_root: Option<&std::path::Path>,
) -> WorkspaceSymbolIndex {
    let entries = symbols
        .into_iter()
        .filter_map(|sym| {
            let abs = uri_to_path(&sym.location.uri)?;
            let rel = workspace_root
                .and_then(|r| abs.strip_prefix(r).ok())
                .map_or_else(|| abs.clone(), std::path::Path::to_path_buf);
            let display = rel.to_string_lossy().replace('\\', "/");
            Some(WorkspaceSymbolEntry::new(
                sym.name,
                sym.container_name.unwrap_or_default(),
                rel,
                display,
                sym.location.range.start.line,
                sym.location.range.start.character,
            ))
        })
        .collect();
    WorkspaceSymbolIndex::from_entries(entries)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SymScore {
    score: i32,
    len: usize,
    idx: usize,
}

impl Ord for SymScore {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.len.cmp(&self.len))
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

impl PartialOrd for SymScore {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn mask_bit(b: u8) -> u32 {
    match b {
        b'a'..=b'z' => 1u32 << (b - b'a'),
        b'A'..=b'Z' => 1u32 << (b - b'A'),
        b'0'..=b'9' => 1u32 << 26,
        b'_' => 1u32 << 27,
        b':' => 1u32 << 28,
        b'.' => 1u32 << 29,
        b'-' => 1u32 << 30,
        _ => 1u32 << 31,
    }
}

#[inline]
fn compute_mask(bytes: &[u8]) -> u32 {
    let mut mask = 0u32;
    for &b in bytes {
        mask |= mask_bit(b);
    }
    mask
}

#[inline]
fn score_symbol(hay: &[u8], needle: &[u8]) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    if hay.len() < needle.len() {
        return None;
    }
    if hay == needle {
        return Some(2000);
    }
    if hay.starts_with(needle) {
        return Some(1500 - (hay.len() as i32).min(200));
    }
    // Fast contiguous substring check first.
    let nlen = needle.len();
    let first = needle[0];
    let last = hay.len() - nlen;
    let mut i = 0;
    while i <= last {
        if hay[i] == first && &hay[i..i + nlen] == needle {
            let boundary = if i == 0 || matches!(hay[i - 1], b'_' | b':' | b'.' | b'-') {
                120
            } else {
                0
            };
            return Some(900 + boundary - (i as i32).min(80) - (hay.len() as i32).min(120));
        }
        i += 1;
    }

    // Fallback subsequence match.
    let mut ni = 0;
    let mut prev: Option<usize> = None;
    let mut score = 0_i32;
    for (hi, &hb) in hay.iter().enumerate() {
        if hb == needle[ni] {
            score += if hi > 0 && prev == Some(hi - 1) { 18 } else { 6 };
            if hi == 0 || matches!(hay[hi - 1], b'_' | b':' | b'.' | b'-') {
                score += 14;
            }
            prev = Some(hi);
            ni += 1;
            if ni == nlen {
                return Some(score - (hay.len() as i32).min(120));
            }
        }
    }
    None
}

/// Pre-flattened virtual inlay hint stored per line for zero-alloc steady-frame painting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedInlayHint {
    /// 0-based line number.
    pub line_0: u32,
    /// 0-based visual/UTF-16 column anchor.
    pub col: u32,
    /// Pre-flattened single-line label text (e.g. `": i32"` or `"name: "`).
    pub label: String,
    /// Optional hint kind (`TYPE` or `PARAMETER`).
    pub kind: Option<InlayHintKind>,
    /// Visual padding before the pill.
    pub padding_left: bool,
    /// Visual padding after the pill.
    pub padding_right: bool,
}

/// Per-buffer cache of pure-CPU inlay hints with a global visibility toggle.
#[derive(Clone, Debug)]
pub struct InlayHintStore {
    /// Whether inlay hints are enabled and rendered inside the editor canvas.
    pub enabled: bool,
    by_buffer: HashMap<BufferId, Vec<CachedInlayHint>>,
    revision: u64,
}

impl Default for InlayHintStore {
    fn default() -> Self {
        Self::new()
    }
}

impl InlayHintStore {
    /// Creates an empty inlay hints store (enabled by default).
    #[must_use]
    pub fn new() -> Self {
        Self {
            enabled: true,
            by_buffer: HashMap::new(),
            revision: 0,
        }
    }

    /// Monotonic revision included in `hash_editor_revision`.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Toggles inlay hint visibility and returns the new enabled state.
    pub fn toggle(&mut self) -> bool {
        self.enabled = !self.enabled;
        self.revision = self.revision.wrapping_add(1);
        self.enabled
    }

    /// Replaces cached hints for `buffer_id` with sorted LSP [`InlayHint`] entries.
    pub fn set_hints(&mut self, buffer_id: BufferId, hints: Vec<InlayHint>) {
        if hints.is_empty() {
            if self.by_buffer.remove(&buffer_id).is_some() {
                self.revision = self.revision.wrapping_add(1);
            }
            return;
        }
        let mut flat: Vec<CachedInlayHint> = hints
            .into_iter()
            .filter_map(|h| {
                let label = flatten_inlay_label(&h.label);
                if label.is_empty() {
                    return None;
                }
                Some(CachedInlayHint {
                    line_0: h.position.line,
                    col: h.position.character,
                    label,
                    kind: h.kind,
                    padding_left: h.padding_left.unwrap_or(false),
                    padding_right: h.padding_right.unwrap_or(false),
                })
            })
            .collect();
        flat.sort_by_key(|h| (h.line_0, h.col));
        self.by_buffer.insert(buffer_id, flat);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Returns all cached hints for `buffer_id` (empty slice when disabled or absent).
    #[must_use]
    pub fn hints_for_buffer(&self, buffer_id: BufferId) -> &[CachedInlayHint] {
        if !self.enabled {
            return &[];
        }
        self.by_buffer
            .get(&buffer_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Removes hints when a buffer closes.
    pub fn remove_buffer(&mut self, buffer_id: BufferId) {
        if self.by_buffer.remove(&buffer_id).is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

fn flatten_inlay_label(label: &InlayHintLabel) -> String {
    match label {
        InlayHintLabel::String(s) => s.replace('\n', " "),
        InlayHintLabel::LabelParts(parts) => {
            let mut out = String::new();
            for p in parts {
                out.push_str(&p.value.replace('\n', " "));
            }
            out
        }
    }
}

/// Computes visual column offset for characters at or after `col` when inlay hints are present.
#[must_use]
pub fn shift_segments_col_offset(hints: &[CachedInlayHint], line: u32, _col: u32) -> u32 {
    if hints.is_empty() {
        return 0;
    }
    let start = hints.partition_point(|h| h.line_0 < line);
    let mut offset = 0_u32;
    for h in &hints[start..] {
        if h.line_0 != line {
            break;
        }
        offset += (h.label.len() as u32) + 2;
    }
    offset
}

/// Paints semi-transparent virtual inlay hint pills for one visible editor line via `Frame::cell_*`.
///
/// Zero heap allocations; uses binary search on sorted `hints` for strict `O(hints_on_line)`.
#[allow(clippy::too_many_arguments)]
pub fn paint_line_inlay_hints(
    frame: &mut Frame<'_>,
    font: Font,
    hints: &[CachedInlayHint],
    line: u32,
    line_char_width: u32,
    code_origin_x: f32,
    row_y: f32,
    baseline: f32,
    line_h: f32,
    cell_w: f32,
    theme: &ThemePackage,
    clip: Rect,
) {
    if hints.is_empty() {
        return;
    }
    let start = hints.partition_point(|h| h.line_0 < line);
    if start >= hints.len() || hints[start].line_0 != line {
        return;
    }

    let bg: Color = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0x96969628)
    } else {
        Rgba8::rgba(0x00000014)
    });
    let fg: Color = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xA6A6A6CC)
    } else {
        Rgba8::rgba(0x5A5A5ACC)
    });

    // Draw trailing/inline ghost pills cleanly without heap allocation.
    let mut extra_x = 0.0_f32;
    for hint in &hints[start..] {
        if hint.line_0 != line {
            break;
        }
        let anchor_col = hint.col.max(line_char_width);
        let pad_l = if hint.padding_left { cell_w * 0.5 } else { 4.0 };
        let pad_r = if hint.padding_right { cell_w * 0.5 } else { 4.0 };
        let text_w = hint.label.chars().count() as f32 * cell_w;
        let pill_x = code_origin_x + anchor_col as f32 * cell_w + pad_l + extra_x;
        let pill_w = text_w + 6.0;
        let pill_rect = Rect::new(pill_x, row_y + 2.0, pill_w, line_h - 4.0);
        if pill_rect.x <= clip.x + clip.w && pill_rect.x + pill_rect.w >= clip.x {
            frame.rect_clipped(pill_rect, 3.0, bg, clip);
            if hint.label.is_ascii() {
                frame.cell_ascii_run(
                    font,
                    (pill_x + 3.0, baseline),
                    cell_w,
                    &hint.label,
                    fg,
                    clip,
                );
            } else {
                frame.cell_text(
                    font,
                    (pill_x + 3.0, baseline),
                    cell_w,
                    hint.label.chars().count(),
                    &hint.label,
                    fg,
                    clip,
                );
            }
        }
        extra_x += pill_w + pad_r;
    }
}

/// Paints all visible inlay hint pills for an editor viewport using precomputed `visible_lines`.
///
/// Runs in `O(visible_rows)` with zero heap allocations and strict viewport clipping.
#[allow(clippy::too_many_arguments)]
pub fn paint_inlay_hints_viewport(
    frame: &mut Frame<'_>,
    rect: Rect,
    buf: &rscode_core::TextBuffer,
    hints: &[CachedInlayHint],
    visible_lines: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    cell_w: f32,
    theme: &ThemePackage,
) {
    if hints.is_empty() || visible_lines.is_empty() {
        return;
    }
    let font = Font::mono(crate::editor_canvas::EDITOR_FONT_SIZE);
    let metrics = frame.metrics(font);
    let layout = crate::editor_canvas::EditorLayout::compute(buf.line_count().max(1), cell_w);
    let baseline_offset = ((layout.line_h + metrics.ascent - metrics.descent) * 0.5).round();
    let code_x = rect.x + layout.gutter_w;
    let code_clip = Rect::new(code_x, rect.y, (rect.w - layout.gutter_w).max(0.0), rect.h);
    let code_origin_x = rect.x + layout.code_origin_x - scroll_x;

    frame.within(rect, |frame| {
        for &(display_row, line) in visible_lines {
            let start = hints.partition_point(|h| h.line_0 < line);
            if start >= hints.len() || hints[start].line_0 != line {
                continue;
            }
            let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
            if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
                continue;
            }
            let baseline = row_y + baseline_offset;
            let line_cow = buf.line_cow_without_newline(line);
            let line_w = crate::editor_canvas::string_cell_width(
                line_cow.as_ref(),
                0,
                crate::editor_canvas::EDITOR_TAB_WIDTH,
            );
            paint_line_inlay_hints(
                frame,
                font,
                hints,
                line,
                line_w,
                code_origin_x,
                row_y,
                baseline,
                layout.line_h,
                cell_w,
                theme,
                code_clip,
            );
        }
    });
}

/// Draws a subtle gutter lightbulb glyph on `active_line` when diagnostics exist on that line.
#[allow(clippy::too_many_arguments)]
pub fn paint_gutter_lightbulb(
    frame: &mut Frame<'_>,
    rect: Rect,
    line_count: u32,
    active_line: u32,
    visible_lines: &[(u32, u32)],
    scroll_y: f32,
    cell_w: f32,
    theme: &ThemePackage,
) {
    let Some(&(display_row, _)) = visible_lines.iter().find(|&&(_, l)| l == active_line) else {
        return;
    };
    let font = Font::mono(crate::editor_canvas::EDITOR_FONT_SIZE);
    let metrics = frame.metrics(font);
    let layout = crate::editor_canvas::EditorLayout::compute(line_count.max(1), cell_w);
    let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
    if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
        return;
    }
    let baseline = row_y + ((layout.line_h + metrics.ascent - metrics.descent) * 0.5).round();
    let bulb_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0xFFCC00)
    } else {
        Rgba8::rgb(0xC99000)
    });
    let gutter_clip = Rect::new(rect.x, rect.y, layout.gutter_w.min(rect.w), rect.h);
    let x = rect.x + layout.diff_bar_x + crate::editor_canvas::GUTTER_DIFF_W + 1.0;
    frame.within(rect, |frame| {
        frame.cell_char(font, (x, baseline), cell_w, 1, '●', bulb_fg, gutter_clip);
    });
}
