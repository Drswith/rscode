//! Explorer UX state & compact single-child folder rendering (`explorer.compactFolders`),
//! per-segment hover underline, `Left`/`Right`/`Home`/`End` segment focus navigation,
//! segment-scoped context menus, and `list.filterMatchBackground` highlights
//! (`ADR-0007` Decision D / `DRS-339`).

use std::path::PathBuf;

use cpui::{Color, CursorIcon, Key, Style, Ui};
use rscode_workspace::{CompactSegment, CompactTreeRow, GitFileStatus};

use super::filter::{TreeFilterState, TypeNavState};

/// Combined runtime UX state for Explorer compact folders, keyboard segment focus,
/// `TypeNavigation`, and the `Cmd/Ctrl+Alt+F` (`F3`) inline filter overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerUxState {
    /// Mirrors Tier A `explorer.compactFolders` (default `true`).
    pub compact_folders: bool,
    /// Focused tree row index (for keyboard `Left`/`Right`/`Home`/`End` & `TypeNavigation`).
    pub focused_row_idx: Option<usize>,
    /// Stable node ID of the focused row.
    pub focused_node_id: Option<u64>,
    last_editor: Option<u64>,
    pub(crate) editor_picker: Option<crate::quick_input::EditorPicker>,
    /// Resource, directory flag and tab that was active on invocation.
    pub(crate) timeline_target: Option<(PathBuf, bool, Option<u64>)>,
    /// The file picker must not replace Explorer's independent Select for Compare source.
    pub(crate) compare_picker: Option<(PathBuf, PathBuf)>,
    pub(crate) comparison_source: Option<PathBuf>,
    /// Absolute source and cut flag. Cut is deferred until Paste is confirmed.
    pub(crate) file_clipboard: Option<(PathBuf, bool)>,
    pub(crate) pending_reveal: Option<PathBuf>,
    pub(super) selection_cleared: bool,
    pub(super) reveal_editor: bool,
    /// Active segment index inside a compacted `a/b/c` directory row.
    pub focused_segment_idx: usize,
    /// Currently hovered `(row_node_id, segment_idx)` for per-segment hover underline.
    pub hovered_segment: Option<(u64, usize)>,
    /// Last tracked vertical scroll offset (saved & restored by the filter overlay).
    pub scroll_y: f32,
    pub(super) viewport: cpui::Rect,
    /// Prefix-jump buffer (`800ms` reset).
    pub type_nav: TypeNavState,
    /// Inline filter overlay state (`Highlight` | `Filter`).
    pub filter: TreeFilterState,
    /// Cached uncollapsed view to avoid steady-frame heap allocation when `compact_folders == false`.
    pub cached_flat_uncollapsed: Vec<CompactTreeRow>,
    /// Revision guard for `cached_flat_uncollapsed`.
    cached_flat_sig: (usize, u64),
    /// Cached `list.filterMatchBackground` query results (zero alloc when query is idle/unchanged).
    pub cached_filter_query: String,
    /// Cached filtered rows.
    pub cached_filtered_rows: Vec<CompactTreeRow>,
    /// Cached descendant match count badges per directory path.
    pub cached_match_badges: std::collections::HashMap<PathBuf, usize>,
    /// Signature guarding `cached_filtered_rows`.
    cached_filter_compact: bool,
    cached_fuzzy: bool,
}

impl Default for ExplorerUxState {
    fn default() -> Self {
        Self::new()
    }
}

impl ExplorerUxState {
    /// Creates default Explorer UX state (`compact_folders = true`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            compact_folders: true,
            focused_row_idx: None,
            focused_node_id: None,
            last_editor: None,
            editor_picker: None,
            timeline_target: None,
            comparison_source: None,
            compare_picker: None,
            file_clipboard: None,
            pending_reveal: None,
            selection_cleared: false,
            reveal_editor: false,
            focused_segment_idx: 0,
            hovered_segment: None,
            scroll_y: 0.0,
            viewport: cpui::Rect::default(),
            type_nav: TypeNavState::new(),
            filter: TreeFilterState::default(),
            cached_flat_uncollapsed: Vec::new(),
            cached_flat_sig: (0, 0),
            cached_filter_query: String::new(),
            cached_filtered_rows: Vec::new(),
            cached_match_badges: std::collections::HashMap::new(),
            cached_filter_compact: true,
            cached_fuzzy: true,
        }
    }

    /// Invalidates cached filter projection so the next render recomputes matches.
    pub fn invalidate_filter_cache(&mut self) {
        self.cached_filter_query.clear();
    }

    pub(super) fn clear_focus(&mut self) {
        self.focused_node_id = None;
        self.focused_row_idx = None;
        self.focused_segment_idx = 0;
        self.reveal_editor = false;
    }

    // listWidget.ts onViewPointer: blank space clears both focus and selection.
    pub(super) fn clear_selection(&mut self) {
        self.clear_focus();
        self.selection_cleared = true;
    }

    // explorerView.ts selectActiveFile: preserve manual tree navigation until the editor changes.
    pub(super) fn sync_editor_focus(
        &mut self,
        rows: &[CompactTreeRow],
        editor: Option<(u64, &std::path::Path)>,
    ) {
        let id = editor.map(|(id, _)| id);
        let reveal = self.pending_reveal.take();
        if reveal.is_some() || self.last_editor != id {
            self.last_editor = id;
            self.selection_cleared = false;
            let target = reveal.as_deref().or(editor.map(|(_, path)| path));
            self.reveal_editor = target.is_some();
            self.focused_row_idx = target.and_then(|path| rows.iter().position(|r| {
                r.rel_path == path || (reveal.is_some() && r.segments.iter().any(|s| s.rel_path == path))
            }));
            let row = self.focused_row_idx.map(|idx| &rows[idx]);
            self.focused_node_id = row.map(|r| r.node_id);
            self.focused_segment_idx = row
                .and_then(|r| r.segments.iter().position(|s| Some(s.rel_path.as_path()) == target))
                .unwrap_or_default();
        } else if let Some(node) = self.focused_node_id
            && self.focused_row_idx.and_then(|idx| rows.get(idx)).is_none_or(|r| r.node_id != node)
        {
            self.focused_row_idx = rows.iter().position(|row| row.node_id == node);
            if self.focused_row_idx.is_none() {
                self.focused_node_id = None;
            }
        }
    }

    /// Rebuilds the cached uncollapsed [`CompactTreeRow`] slice only when input changed
    /// (zero allocations on steady frames).
    pub fn ensure_uncollapsed_cache(
        &mut self,
        rows: &[rscode_workspace::FlatTreeRow],
    ) -> &[CompactTreeRow] {
        let sig = (
            rows.len(),
            rows.first().map_or(0, |r| r.node_id)
                ^ rows.last().map_or(0, |r| r.node_id.rotate_left(17)),
        );
        if self.cached_flat_sig != sig {
            self.cached_flat_uncollapsed =
                rscode_workspace::flat_rows_to_compact_uncollapsed(rows);
            self.cached_flat_sig = sig;
        }
        &self.cached_flat_uncollapsed
    }

    /// Rebuilds the cached filter projection only when query, match type or compact flag changed.
    pub fn sync_filter_cache(
        &mut self,
        index: &rscode_workspace::WorkspaceIndex,
    ) {
        let trimmed = self.filter.query.trim();
        if trimmed.is_empty() {
            if !self.cached_filtered_rows.is_empty() || !self.cached_match_badges.is_empty() {
                self.cached_filtered_rows.clear();
                self.cached_match_badges.clear();
                self.cached_filter_query.clear();
            }
            return;
        }
        if self.cached_filter_query == trimmed
            && self.cached_filter_compact == self.compact_folders
            && self.cached_fuzzy == self.filter.fuzzy
        {
            return;
        }
        let (rows, badges) = index.filter_tree_rows_with_match_type(
            trimmed, self.compact_folders, self.filter.fuzzy,
        );
        self.cached_fuzzy = self.filter.fuzzy;
        self.cached_filtered_rows = rows;
        self.cached_match_badges = badges;
        self.cached_filter_query.clear();
        self.cached_filter_query.push_str(trimmed);
        self.cached_filter_compact = self.compact_folders;
    }

    /// Updates segment focus using keyboard `Left` / `Right` / `Home` / `End`.
    /// Returns the newly focused segment index when changed.
    pub fn step_segment_focus(&mut self, key: Key, segment_count: usize) -> Option<usize> {
        if segment_count <= 1 {
            self.focused_segment_idx = 0;
            return None;
        }
        let prev = self.focused_segment_idx.min(segment_count - 1);
        let next = match key {
            Key::Left => prev.saturating_sub(1),
            Key::Right => (prev + 1).min(segment_count - 1),
            Key::Home => 0,
            Key::End => segment_count - 1,
            _ => return None,
        };
        self.focused_segment_idx = next;
        (next != prev).then_some(next)
    }

    /// Returns the target segment for context-menu/action scoping on a compacted directory row.
    #[must_use]
    pub fn target_segment<'a>(&self, row: &'a CompactTreeRow) -> Option<&'a CompactSegment> {
        if row.segments.is_empty() {
            return None;
        }
        if let Some((nid, idx)) = self.hovered_segment
            && nid == row.node_id
            && let Some(seg) = row.segments.get(idx)
        {
            return Some(seg);
        }
        if self.focused_node_id == Some(row.node_id)
            && let Some(seg) = row.segments.get(self.focused_segment_idx)
        {
            return Some(seg);
        }
        row.segments.last()
    }

    // fileActions.contribution.ts:54–63. Use the focused segment even if the mouse has moved.
    pub(super) fn take_rename(
        &self,
        ui: &mut Ui<'_>,
        rows: &[CompactTreeRow],
        platform: rscode_workspace::Platform,
    ) -> Option<super::ExplorerAction> {
        let row = rows.get(self.focused_row_idx?)?;
        let key = if platform == rscode_workspace::Platform::MacOs { Key::Enter } else { Key::F2 };
        let input = ui.input();
        if input.command || input.shift || input.shortcuts.iter().any(|s| {
            s.key == cpui::KeyCode::Named(key) && s.mods != cpui::Mods::default()
        }) || !ui.take_key(key) {
            return None;
        }
        let (path, name) = row.segments.get(self.focused_segment_idx)
            .map_or((&row.rel_path, &row.name), |s| (&s.rel_path, &s.name));
        Some(super::tree::row_command("renameFile")?(path, name, row.is_dir))
    }

    /// Polls `Left`/`Right`/`Home`/`End` keys on the currently focused compacted row.
    pub fn poll_segment_keys(&mut self, ui: &mut Ui<'_>, rows: &[CompactTreeRow]) {
        let Some(row_idx) = self.focused_row_idx else {
            return;
        };
        let Some(row) = rows.get(row_idx) else {
            return;
        };
        if row.segments.len() <= 1 {
            return;
        }
        let len = row.segments.len();
        if ui.take_key(Key::Left) {
            let _ = self.step_segment_focus(Key::Left, len);
        } else if ui.take_key(Key::Right) {
            let _ = self.step_segment_focus(Key::Right, len);
        } else if ui.take_key(Key::Home) {
            let _ = self.step_segment_focus(Key::Home, len);
        } else if ui.take_key(Key::End) {
            let _ = self.step_segment_focus(Key::End, len);
        }
    }
}

/// Renders text with an inline `list.filterMatchBackground` span highlight when `query` matches,
/// plus a crisp `1px` bottom underline bar on hovered compact folder segments.
pub fn render_highlighted_label(
    ui: &mut Ui<'_>,
    text: &str,
    filter: &TreeFilterState,
    fg: Color,
    match_bg: Color,
    underline: bool,
) {
    let draw = |ui: &mut Ui<'_>| {
        let mut spans = filter.spans(text).peekable();
        if spans.peek().is_some() {
            ui.row().items_center().children(|ui| {
                let mut cursor = 0;
                for (start, end) in spans {
                    if cursor < start {
                        super::tree::render_name(ui, &text[cursor..start], fg);
                    }
                    ui.container(Style::row().rounded(2).bg(match_bg).items_center())
                        .children(|ui| {
                            super::tree::render_name(ui, &text[start..end], fg);
                        });
                    cursor = end;
                }
                if cursor < text.len() {
                    super::tree::render_name(ui, &text[cursor..], fg);
                }
            });
        } else {
            super::tree::render_name(ui, text, fg);
        }
    };
    if underline {
        ui.column().items_start().children(|ui| {
            draw(ui);
            ui.container(Style::row().w_fill().h(1).bg(fg))
                .children(|_| {});
        });
    } else {
        draw(ui);
    }
}

/// Outcome of clicking or hovering a segment inside a compacted `a/b/c` row.
#[derive(Clone, Debug, Default)]
pub struct CompactLabelOutcome {
    /// Segment index clicked this frame, if any.
    pub clicked_segment: Option<usize>,
    /// Segment index hovered this frame, if any.
    pub hovered_segment: Option<usize>,
    /// Preserve both the segment and its menu owner when the pointer leaves the label.
    pub context_segment: Option<(usize, cpui::Response)>,
}

/// Renders a compacted directory chain `a / b / c` with translucent `/` separators,
/// per-segment hover underline, keyboard segment focus ring, and optional filter highlight.
#[allow(clippy::too_many_arguments)]
pub fn render_compact_dir_segments(
    ui: &mut Ui<'_>,
    row: &CompactTreeRow,
    focused_segment_idx: Option<usize>,
    hovered_segment_idx: Option<usize>,
    filter: &TreeFilterState,
    label_fg: Color,
    muted: Color,
    focus_border: Color,
    match_bg: Color,
) -> CompactLabelOutcome {
    let mut outcome = CompactLabelOutcome::default();
    ui.row().w_fill().items_center().overflow_hidden().children(|ui| {
        for (idx, seg) in row.segments.iter().enumerate() {
            if idx > 0 {
                ui.text("/")
                    .text_size(13)
                    .text_color(muted.alpha(0.55));
            }
            let is_seg_focused = focused_segment_idx == Some(idx);
            let is_seg_hovered = hovered_segment_idx == Some(idx);
            let (_, seg_resp) = ui
                .key(row.node_id.wrapping_mul(31).wrapping_add(idx as u64 + 1), |ui| {
                    ui.container(
                        Style::row()
                            .rounded(2)
                            .pl(if idx == 0 { 0 } else { 1 })
                            .pr(1)
                            .items_center()
                            .border(
                                if is_seg_focused { 1 } else { 0 },
                                if is_seg_focused {
                                    focus_border
                                } else {
                                    Color::hex(0x000000).alpha(0.0)
                                },
                            ),
                    )
                    .children_with_response(|ui| {
                        render_highlighted_label(
                            ui,
                            &seg.name,
                            filter,
                            label_fg,
                            match_bg,
                            is_seg_hovered,
                        );
                    })
                });
            if seg_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
                outcome.hovered_segment = Some(idx);
            }
            if seg_resp.secondary_clicked() || crate::vsc_ui::floating_menu::is_context_menu_open(seg_resp.id()) {
                outcome.context_segment = Some((idx, seg_resp));
            }
            if seg_resp.clicked() {
                outcome.clicked_segment = Some(idx);
            }
        }
    });
    outcome
}

/// Helper converting an uncompacted directory/file node into a single-row [`CompactSegment`] target.
#[must_use]
pub fn fallback_segment(
    node_id: u64,
    name: &str,
    rel_path: &std::path::Path,
    is_expanded: bool,
    git_status: GitFileStatus,
) -> CompactSegment {
    CompactSegment {
        node_id,
        name: name.to_owned(),
        rel_path: rel_path.to_path_buf(),
        is_expanded,
        git_status,
    }
}

#[cfg(test)]
mod tests {
    use super::{CompactTreeRow, ExplorerUxState, GitFileStatus};

    #[test]
    fn editor_switch_reveals_file_but_tree_reordering_preserves_manual_focus() {
        let row = |node_id, name: &str| CompactTreeRow {
            node_id,
            name: name.into(),
            rel_path: name.into(),
            depth: 0,
            is_dir: false,
            is_expanded: false,
            git_status: GitFileStatus::Clean,
            segments: Vec::new(),
        };
        let mut rows = [row(1, "a"), row(2, "b")];
        let mut ux = ExplorerUxState::new();
        let first = Some((10, std::path::Path::new("a")));
        ux.sync_editor_focus(&rows, first);
        assert_eq!(ux.focused_node_id, Some(1));
        assert!(std::mem::take(&mut ux.reveal_editor));
        ux.focused_row_idx = Some(1);
        ux.focused_node_id = Some(2);
        rows.swap(0, 1);
        ux.sync_editor_focus(&rows, first);
        assert_eq!(ux.focused_row_idx, Some(0));
        assert!(!ux.reveal_editor);
        ux.clear_focus();
        assert!(!ux.selection_cleared && ux.focused_node_id.is_none());
        ux.clear_selection();
        ux.sync_editor_focus(&rows, first);
        assert!(ux.selection_cleared && ux.focused_node_id.is_none());
        ux.sync_editor_focus(&rows, Some((11, std::path::Path::new("a"))));
        assert_eq!(ux.focused_row_idx, Some(1));
        assert!(!ux.selection_cleared);
        ux.pending_reveal = Some("b".into());
        ux.sync_editor_focus(&rows, Some((11, std::path::Path::new("a"))));
        assert_eq!(ux.focused_node_id, Some(2));
        assert!(std::mem::take(&mut ux.reveal_editor));
        ux.sync_editor_focus(&rows, Some((11, std::path::Path::new("a"))));
        assert_eq!(ux.focused_node_id, Some(2));
        assert!(!ux.reveal_editor);
        ux.sync_editor_focus(&rows, None);
        assert_eq!(ux.focused_node_id, None);
    }
}
