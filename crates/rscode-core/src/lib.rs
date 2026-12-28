//! Headless text primitives, multi-cursor selection sets, undo/redo, diff, and find/replace.

#![forbid(unsafe_code)]

mod buffer;
mod cursor;
mod diff;
mod find;
pub mod snippets;
mod undo;

pub use buffer::{ExternalChangeAction, TextBuffer};
pub use cursor::CursorMotion;
pub use diff::{
    AlignedDiff, AlignedDiffRow, DiffHunk, DiffRowKind, LineDiffMark, build_hunk_patch,
    compute_aligned_diff,
};
pub use find::BufferFindOptions;
pub use undo::EditCommand;

/// Unique identifier for an open text buffer inside a workspace session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BufferId(pub u64);

/// Line-ending convention preserved across buffer loads and atomic saves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    /// Unix / macOS `\n`.
    #[default]
    Lf,
    /// Windows `\r\n`.
    CrLf,
}

impl LineEnding {
    /// Returns the literal line-break string for this convention.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

/// Zero-indexed `(line, utf8_column)` document coordinate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPoint {
    /// Zero-based line index.
    pub line: u32,
    /// Zero-based UTF-8 byte column within the line.
    pub col_utf8: u32,
}

/// Incremental byte/point edit descriptor matching tree-sitter `InputEdit` semantics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeSitterEditDelta {
    /// Byte offset where the edit begins.
    pub start_byte: usize,
    /// Byte offset where the replaced range previously ended.
    pub old_end_byte: usize,
    /// Byte offset where the inserted replacement ends.
    pub new_end_byte: usize,
    /// Line/UTF-8 column where the edit begins.
    pub start_point: TextPoint,
    /// Line/UTF-8 column where the replaced range previously ended.
    pub old_end_point: TextPoint,
    /// Line/UTF-8 column where the inserted replacement ends.
    pub new_end_point: TextPoint,
}

/// Result returned after applying an edit, undo, or redo transaction to a [`TextBuffer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditDelta {
    /// Identifier of the mutated buffer.
    pub buffer_id: BufferId,
    /// Buffer version after the operation completed.
    pub version: u64,
    /// `true` when document text actually changed.
    pub changed: bool,
    /// Sequential tree-sitter edit descriptors in execution order.
    pub ts_edits: Vec<TreeSitterEditDelta>,
}

/// A single cursor/selection range represented by `anchor` and active `head` char indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Fixed char offset where the selection started.
    pub anchor: usize,
    /// Active caret char offset.
    pub head: usize,
    /// Remembered visual column during vertical cursor navigation.
    pub preferred_visual_col: Option<u32>,
}

impl Selection {
    /// Creates a collapsed caret at `offset`.
    #[must_use]
    pub const fn caret(offset: usize) -> Self {
        Self {
            anchor: offset,
            head: offset,
            preferred_visual_col: None,
        }
    }

    /// Creates a directed selection from `anchor` to `head`.
    #[must_use]
    pub const fn range(anchor: usize, head: usize) -> Self {
        Self {
            anchor,
            head,
            preferred_visual_col: None,
        }
    }

    /// Inclusive start char offset (`min(anchor, head)`).
    #[must_use]
    pub fn start(self) -> usize {
        self.anchor.min(self.head)
    }

    /// Exclusive end char offset (`max(anchor, head)`).
    #[must_use]
    pub fn end(self) -> usize {
        self.anchor.max(self.head)
    }

    /// Returns `true` when `anchor == head`.
    #[must_use]
    pub const fn is_caret(self) -> bool {
        self.anchor == self.head
    }

    fn overlaps_or_touches(self, other: Self) -> bool {
        if self.is_caret() && other.is_caret() {
            self.anchor == other.anchor
        } else if self.is_caret() {
            self.anchor >= other.start() && self.anchor <= other.end()
        } else if other.is_caret() {
            other.anchor >= self.start() && other.anchor <= self.end()
        } else {
            self.start() <= other.end() && other.start() <= self.end()
        }
    }

    fn merge(self, other: Self) -> Self {
        let start = self.start().min(other.start());
        let end = self.end().max(other.end());
        if other.head >= other.anchor {
            Self::range(start, end)
        } else {
            Self::range(end, start)
        }
    }
}

/// Non-empty collection of selections sorted in ascending document order with overlaps merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionSet {
    ranges: Vec<Selection>,
    has_selection: bool,
    primary_idx: usize,
}

impl Default for SelectionSet {
    fn default() -> Self {
        Self::single(Selection::caret(0))
    }
}

impl SelectionSet {
    /// Creates a selection set containing a single primary selection.
    #[must_use]
    pub fn single(selection: Selection) -> Self {
        Self {
            ranges: vec![selection],
            has_selection: !selection.is_caret(),
            primary_idx: 0,
        }
    }

    /// Builds a normalized selection set, sorting ranges and merging overlapping cursors.
    #[must_use]
    pub fn from_selections(selections: Vec<Selection>, primary_idx: usize) -> Self {
        if selections.is_empty() {
            return Self::default();
        }
        let primary_target = selections
            .get(primary_idx)
            .copied()
            .unwrap_or(selections[0]);
        let mut indexed: Vec<(usize, Selection)> = selections.into_iter().enumerate().collect();
        indexed.sort_by_key(|&(_, s)| (s.start(), s.end()));

        let mut merged: Vec<Selection> = Vec::with_capacity(indexed.len());
        let mut new_primary = 0_usize;
        for (orig_idx, sel) in indexed {
            if let Some(last) = merged.last_mut()
                && last.overlaps_or_touches(sel)
            {
                *last = last.merge(sel);
                if orig_idx == primary_idx || sel == primary_target {
                    new_primary = merged.len() - 1;
                }
                continue;
            }
            if orig_idx == primary_idx {
                new_primary = merged.len();
            }
            merged.push(sel);
        }

        Self {
            has_selection: merged.iter().any(|s| !s.is_caret()),
            ranges: merged,
            primary_idx: new_primary,
        }
    }

    /// Adds an additional selection (such as `Cmd/Ctrl+D` next match) and re-normalizes.
    pub fn push_and_make_primary(&mut self, selection: Selection) {
        let mut next = self.ranges.clone();
        let idx = next.len();
        next.push(selection);
        *self = Self::from_selections(next, idx);
    }

    /// Collapses multi-cursor state back to the primary selection (`Escape` behavior).
    pub fn collapse_to_primary(&mut self) {
        let primary = self.primary();
        *self = Self::single(primary);
    }

    /// Returns all normalized selections in ascending document order.
    #[must_use]
    pub fn as_slice(&self) -> &[Selection] {
        &self.ranges
    }

    /// Returns the primary selection.
    #[must_use]
    pub fn primary(&self) -> Selection {
        self.ranges[self.primary_idx]
    }

    /// Returns `true` when two or more cursors/selections are active.
    #[must_use]
    pub fn is_multi(&self) -> bool {
        self.ranges.len() > 1
    }

    /// Whether any normalized range selects text, including non-primary cursors.
    #[must_use]
    pub fn has_selection(&self) -> bool {
        self.has_selection
    }

    pub(crate) fn primary_index(&self) -> usize {
        self.primary_idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_shape_tracks_secondary_ranges_and_collapse() {
        let mut set = SelectionSet::single(Selection::range(7, 2));
        assert!(set.has_selection());
        set.push_and_make_primary(Selection::caret(12));
        assert!(set.has_selection());
        set.collapse_to_primary();
        assert!(!set.has_selection());
        set.push_and_make_primary(Selection::caret(1));
        assert!(!set.has_selection());
        set.push_and_make_primary(Selection::range(1, 4));
        assert!(set.has_selection());
    }

    #[test]
    fn selection_set_sorts_and_merges_overlaps() {
        let mut set = SelectionSet::from_selections(
            vec![
                Selection::range(20, 25),
                Selection::range(4, 10),
                Selection::range(8, 14),
            ],
            2,
        );
        assert_eq!(
            set.as_slice(),
            &[Selection::range(4, 14), Selection::range(20, 25)]
        );
        assert_eq!(set.primary(), Selection::range(4, 14));
        assert!(set.is_multi());

        set.push_and_make_primary(Selection::caret(30));
        assert_eq!(set.as_slice().len(), 3);
        assert_eq!(set.primary(), Selection::caret(30));

        set.collapse_to_primary();
        assert!(!set.is_multi());
        assert_eq!(set.primary(), Selection::caret(30));
    }
}
