//! Rope-backed text buffer with encoding detection, atomic save, viewport accessors, and cursor motion.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use ropey::{Rope, RopeSlice};

use crate::undo::UndoStack;
use crate::{BufferId, EditDelta, LineEnding, Selection, SelectionSet, TextPoint};

const MAX_BRACKET_SCAN_CHARS: usize = 20_000;
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Outcome returned by [`TextBuffer::reconcile_external_disk_change`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalChangeAction {
    /// Clean buffer was silently reloaded from the new disk bytes.
    SilentReloaded,
    /// Dirty buffer was left untouched because disk contents diverged from the buffer.
    ConflictDetected {
        /// Raw bytes observed on disk.
        disk_bytes: Vec<u8>,
        /// Disk file modification timestamp, if available.
        disk_mtime: Option<SystemTime>,
    },
}

/// Discrete cursor navigation commands applied across every active selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorMotion {
    /// Move one character left (or collapse selection to its start).
    Left,
    /// Move one character right (or collapse selection to its end).
    Right,
    /// Move one line up, retaining `preferred_visual_col`.
    Up,
    /// Move one line down, retaining `preferred_visual_col`.
    Down,
    /// Move to the start of the previous word/segment.
    WordLeft,
    /// Move to the end of the next word/segment.
    WordRight,
    /// Smart home toggle between first non-whitespace char and column 0.
    LineHome,
    /// Move to the end of the current line (before any line break).
    LineEnd,
    /// Move to offset 0 of the document.
    DocumentStart,
    /// Move to the end of the document.
    DocumentEnd,
    /// Move up by the given number of viewport lines.
    PageUp(u32),
    /// Move down by the given number of viewport lines.
    PageDown(u32),
}

/// Rope-backed editable document preserving encoding, BOM, line endings, selections, and undo history.
pub struct TextBuffer {
    pub(crate) id: BufferId,
    path: Option<PathBuf>,
    pub(crate) rope: Rope,
    pub(crate) saved_baseline: Rope,
    encoding: &'static Encoding,
    has_bom: bool,
    line_ending: LineEnding,
    pub(crate) version: u64,
    saved_version: u64,
    pub(crate) next_version: u64,
    pub(crate) selections: SelectionSet,
    pub(crate) undo_stack: UndoStack,
}

impl TextBuffer {
    /// Constructs a buffer from raw bytes with BOM/encoding auto-detection and line-ending sniffing.
    #[must_use]
    pub fn from_bytes_auto_detect(id: BufferId, path: Option<PathBuf>, bytes: &[u8]) -> Self {
        let (encoding, has_bom, decoded) = decode_bytes_auto(bytes);
        let line_ending = detect_line_ending(&decoded);
        let normalized = normalize_crlf_to_lf(&decoded);
        let rope = Rope::from_str(&normalized);
        let saved_baseline = rope.clone();
        Self {
            id,
            path,
            rope,
            saved_baseline,
            encoding,
            has_bom,
            line_ending,
            version: 0,
            saved_version: 0,
            next_version: 1,
            selections: SelectionSet::default(),
            undo_stack: UndoStack::new(),
        }
    }

    /// Constructs a UTF-8 buffer directly from an in-memory string slice.
    #[must_use]
    pub fn from_str(id: BufferId, text: &str) -> Self {
        let line_ending = detect_line_ending(text);
        let normalized = normalize_crlf_to_lf(text);
        let rope = Rope::from_str(&normalized);
        let saved_baseline = rope.clone();
        Self {
            id,
            path: None,
            rope,
            saved_baseline,
            encoding: UTF_8,
            has_bom: false,
            line_ending,
            version: 0,
            saved_version: 0,
            next_version: 1,
            selections: SelectionSet::default(),
            undo_stack: UndoStack::new(),
        }
    }

    /// Returns the buffer's unique identifier.
    #[must_use]
    pub const fn id(&self) -> BufferId {
        self.id
    }

    /// Returns the backing file path, if associated with one on disk.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Associates or clears the backing file path.
    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    /// Borrows the underlying rope (line endings normalized internally to `\n`).
    #[must_use]
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    /// Materializes the entire internal buffer text as a UTF-8 `String`.
    #[must_use]
    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Returns the detected or configured character encoding.
    #[must_use]
    pub const fn encoding(&self) -> &'static Encoding {
        self.encoding
    }

    /// Returns `true` if a byte order mark (BOM) should be preserved when saving.
    #[must_use]
    pub const fn has_bom(&self) -> bool {
        self.has_bom
    }

    /// Returns the line-ending convention emitted on save.
    #[must_use]
    pub const fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Updates the line-ending convention; marks the buffer dirty if it changed.
    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        if self.line_ending != line_ending {
            self.line_ending = line_ending;
            self.version = self.next_version;
            self.next_version = self.next_version.saturating_add(1);
        }
    }

    /// Updates the character encoding by WHATWG label (e.g. `"UTF-8"`, `"GBK"`, `"Shift_JIS"`).
    /// Returns `true` if the label resolved and changed the buffer encoding.
    pub fn set_encoding_by_label(&mut self, label: &str) -> bool {
        let Some(enc) = Encoding::for_label(label.as_bytes()) else {
            return false;
        };
        if self.encoding != enc {
            self.encoding = enc;
            self.version = self.next_version;
            self.next_version = self.next_version.saturating_add(1);
        }
        true
    }

    /// Returns `true` when the buffer differs from its last saved version.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.version != self.saved_version
    }

    /// Returns the current buffer revision version.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// Records the current contents and version as saved/clean.
    pub fn mark_saved(&mut self) {
        self.saved_version = self.version;
        self.saved_baseline = self.rope.clone();
    }

    /// Reconciles an external on-disk modification against the current buffer state.
    ///
    /// - Returns `None` when `disk_bytes` already matches the buffer's encoded bytes.
    /// - Silently reloads clean buffers, preserving cursor `(line, visual_col)` clamped to the
    ///   new document bounds, advancing the revision version, and clearing stale undo history.
    /// - Leaves dirty buffers untouched and returns [`ExternalChangeAction::ConflictDetected`].
    pub fn reconcile_external_disk_change(
        &mut self,
        disk_bytes: Vec<u8>,
        disk_mtime: Option<SystemTime>,
    ) -> Option<ExternalChangeAction> {
        if disk_bytes == self.encode_bytes() {
            return None;
        }
        if !self.is_dirty() {
            self.accept_external_disk_bytes(&disk_bytes);
            Some(ExternalChangeAction::SilentReloaded)
        } else {
            Some(ExternalChangeAction::ConflictDetected {
                disk_bytes,
                disk_mtime,
            })
        }
    }

    /// Explicitly replaces the buffer content and saved baseline with `disk_bytes`.
    ///
    /// Preserves the primary cursor's `(line, visual_col)` clamped to the new bounds, resets
    /// dirty state, advances the revision version, and clears stale undo history.
    pub fn accept_external_disk_bytes(&mut self, disk_bytes: &[u8]) {
        const DEFAULT_TAB_WIDTH: u32 = 4;
        let primary = self.selections.primary();
        let (prev_line, prev_visual_col) =
            self.visual_col_of_char(primary.head, DEFAULT_TAB_WIDTH);
        let prev_preferred = primary.preferred_visual_col;

        let (encoding, has_bom, decoded) = decode_bytes_auto(disk_bytes);
        let line_ending = detect_line_ending(&decoded);
        let normalized = normalize_crlf_to_lf(&decoded);
        let rope = Rope::from_str(&normalized);

        self.rope = rope.clone();
        self.saved_baseline = rope;
        self.encoding = encoding;
        self.has_bom = has_bom;
        self.line_ending = line_ending;
        self.version = self.next_version;
        self.next_version = self.next_version.saturating_add(1);
        self.saved_version = self.version;
        self.undo_stack = UndoStack::new();

        let clamped_line = prev_line.min(self.line_count().saturating_sub(1));
        let target_char =
            self.char_index_at_visual_col(clamped_line, prev_visual_col, DEFAULT_TAB_WIDTH);
        self.selections = SelectionSet::single(Selection {
            anchor: target_char,
            head: target_char,
            preferred_visual_col: prev_preferred,
        });
    }

    /// Borrows the active normalized selection set.
    #[must_use]
    pub fn selections(&self) -> &SelectionSet {
        &self.selections
    }

    /// Replaces the active selection set, clamping offsets to the rope length.
    pub fn set_selections(&mut self, selections: SelectionSet) {
        let max_len = self.rope.len_chars();
        let primary_idx = selections.primary_index();
        let clamped: Vec<Selection> = selections
            .as_slice()
            .iter()
            .map(|&s| Selection {
                anchor: s.anchor.min(max_len),
                head: s.head.min(max_len),
                preferred_visual_col: s.preferred_visual_col,
            })
            .collect();
        self.selections = SelectionSet::from_selections(clamped, primary_idx);
    }

    /// Encodes the buffer into raw bytes using its stored encoding, BOM flag, and line ending.
    #[must_use]
    pub fn encode_bytes(&self) -> Vec<u8> {
        let raw = self.rope.to_string();
        let converted: Cow<'_, str> = match self.line_ending {
            LineEnding::Lf => Cow::Borrowed(&raw),
            LineEnding::CrLf => Cow::Owned(raw.replace('\n', "\r\n")),
        };

        if self.encoding == UTF_8 {
            let mut out = Vec::with_capacity(converted.len() + if self.has_bom { 3 } else { 0 });
            if self.has_bom {
                out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            out.extend_from_slice(converted.as_bytes());
            out
        } else if self.encoding == UTF_16LE {
            let mut out =
                Vec::with_capacity(converted.len() * 2 + if self.has_bom { 2 } else { 0 });
            if self.has_bom {
                out.extend_from_slice(&[0xFF, 0xFE]);
            }
            for unit in converted.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out
        } else if self.encoding == UTF_16BE {
            let mut out =
                Vec::with_capacity(converted.len() * 2 + if self.has_bom { 2 } else { 0 });
            if self.has_bom {
                out.extend_from_slice(&[0xFE, 0xFF]);
            }
            for unit in converted.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            out
        } else {
            let (encoded, _, _) = self.encoding.encode(&converted);
            encoded.into_owned()
        }
    }

    /// Atomically saves the buffer to `override_path` (or `self.path()`) via a sibling temp file and rename.
    pub fn save_atomic(&mut self, override_path: Option<&Path>) -> io::Result<()> {
        let target_path = override_path
            .map(Path::to_path_buf)
            .or_else(|| self.path.clone())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "buffer has no file path"))?;

        let parent = target_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let file_name = target_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("buffer");
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let tmp_path = parent.join(format!(".rscode-tmp-{pid}-{seq}-{file_name}"));

        let bytes = self.encode_bytes();
        let write_result = (|| -> io::Result<()> {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &target_path)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if override_path.is_some() {
            self.path = Some(target_path);
        }
        self.mark_saved();
        Ok(())
    }

    /// Returns the total number of lines in the buffer (at least `1`).
    #[must_use]
    pub fn line_count(&self) -> u32 {
        self.rope.len_lines() as u32
    }

    /// Yields `RopeSlice` views for the visible viewport starting at `start_line`.
    pub fn visible_lines(
        &self,
        start_line: u32,
        count: u32,
    ) -> impl Iterator<Item = RopeSlice<'_>> {
        let total = self.rope.len_lines();
        let start = (start_line as usize).min(total);
        let take = (count as usize).min(total.saturating_sub(start));
        self.rope.lines_at(start).take(take)
    }

    /// Returns a line without its trailing line break, borrowing directly when contiguous in the rope.
    #[must_use]
    pub fn line_cow_without_newline(&self, line: u32) -> Cow<'_, str> {
        let idx = line as usize;
        if idx >= self.rope.len_lines() {
            return Cow::Borrowed("");
        }
        let slice = strip_trailing_line_break(self.rope.line(idx));
        match slice.as_str() {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(slice.to_string()),
        }
    }

    /// Converts a char index to a zero-based `(line, utf8_column)` [`TextPoint`].
    #[must_use]
    pub fn char_to_point(&self, char_idx: usize) -> TextPoint {
        char_to_point_on(&self.rope, char_idx)
    }

    /// Converts a zero-based `(line, utf8_column)` [`TextPoint`] to a clamped char index on a UTF-8 boundary.
    #[must_use]
    pub fn point_to_char(&self, point: TextPoint) -> usize {
        let last_line = self.rope.len_lines().saturating_sub(1);
        let line = (point.line as usize).min(last_line);
        let line_slice = strip_trailing_line_break(self.rope.line(line));
        let line_byte_len = line_slice.len_bytes();
        let target_byte = (point.col_utf8 as usize).min(line_byte_len);

        let mut col_byte = target_byte;
        while col_byte > 0 && !is_char_boundary_in_slice(line_slice, col_byte) {
            col_byte -= 1;
        }
        let line_start_char = self.rope.line_to_char(line);
        line_start_char + line_slice.byte_to_char(col_byte)
    }

    /// Returns the 1-based `(line, visual_col)` coordinate of the primary cursor's head.
    #[must_use]
    pub fn primary_cursor_line_col_1based(&self, tab_width: u32) -> (u32, u32) {
        let (line, col) = self.visual_col_of_char(self.selections.primary().head, tab_width);
        (line + 1, col + 1)
    }

    /// Moves every active cursor according to `motion`, optionally extending selections.
    pub fn move_cursors(&mut self, motion: CursorMotion, extend_selection: bool, tab_width: u32) {
        let max_chars = self.rope.len_chars();
        let max_line = self.line_count().saturating_sub(1);
        let primary_idx = self.selections.primary_index();
        let mut next = Vec::with_capacity(self.selections.as_slice().len());

        for &sel in self.selections.as_slice() {
            let (new_head, next_pref) = match motion {
                CursorMotion::Left => {
                    let h = if !extend_selection && !sel.is_caret() {
                        sel.start()
                    } else {
                        sel.head.saturating_sub(1)
                    };
                    (h, None)
                }
                CursorMotion::Right => {
                    let h = if !extend_selection && !sel.is_caret() {
                        sel.end()
                    } else {
                        (sel.head + 1).min(max_chars)
                    };
                    (h, None)
                }
                CursorMotion::Up => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    if line == 0 {
                        (0, Some(pref))
                    } else {
                        let target = self.char_index_at_visual_col(line - 1, pref, tab_width);
                        (target, Some(pref))
                    }
                }
                CursorMotion::Down => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    if line >= max_line {
                        (max_chars, Some(pref))
                    } else {
                        let target = self.char_index_at_visual_col(line + 1, pref, tab_width);
                        (target, Some(pref))
                    }
                }
                CursorMotion::PageUp(lines) => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    let target_line = line.saturating_sub(lines);
                    let target = self.char_index_at_visual_col(target_line, pref, tab_width);
                    (target, Some(pref))
                }
                CursorMotion::PageDown(lines) => {
                    let (line, cur_col) = self.visual_col_of_char(sel.head, tab_width);
                    let pref = sel.preferred_visual_col.unwrap_or(cur_col);
                    let target_line = line.saturating_add(lines).min(max_line);
                    let target = self.char_index_at_visual_col(target_line, pref, tab_width);
                    (target, Some(pref))
                }
                CursorMotion::WordLeft => (self.word_boundary_left(sel.head), None),
                CursorMotion::WordRight => (self.word_boundary_right(sel.head), None),
                CursorMotion::LineHome => {
                    let line = self.rope.char_to_line(sel.head.min(max_chars));
                    let line_start = self.rope.line_to_char(line);
                    let content = strip_trailing_line_break(self.rope.line(line));
                    let first_non_ws_rel = content
                        .chars()
                        .position(|c| !matches!(c, ' ' | '\t'))
                        .unwrap_or_else(|| content.len_chars());
                    let first_non_ws = line_start + first_non_ws_rel;
                    let target = if sel.head == first_non_ws && first_non_ws != line_start {
                        line_start
                    } else {
                        first_non_ws
                    };
                    (target, None)
                }
                CursorMotion::LineEnd => {
                    let line = self.rope.char_to_line(sel.head.min(max_chars));
                    let line_start = self.rope.line_to_char(line);
                    let content = strip_trailing_line_break(self.rope.line(line));
                    (line_start + content.len_chars(), None)
                }
                CursorMotion::DocumentStart => (0, None),
                CursorMotion::DocumentEnd => (max_chars, None),
            };

            let updated = if extend_selection {
                Selection {
                    anchor: sel.anchor,
                    head: new_head,
                    preferred_visual_col: next_pref,
                }
            } else {
                Selection {
                    anchor: new_head,
                    head: new_head,
                    preferred_visual_col: next_pref,
                }
            };
            next.push(updated);
        }

        self.selections = SelectionSet::from_selections(next, primary_idx);
    }

    /// Selects the entire document from char `0` to `len_chars`.
    pub fn select_all(&mut self) {
        self.selections = SelectionSet::single(Selection::range(0, self.rope.len_chars()));
    }

    /// Expands the primary caret to its identifier word, or adds the next matching occurrence (wrapping around).
    pub fn add_next_match_selection(&mut self) -> bool {
        let primary = self.selections.primary();
        if primary.is_caret() {
            let range = self.word_range_at(primary.head);
            if range.start == range.end {
                return false;
            }
            let primary_idx = self.selections.primary_index();
            let mut next = self.selections.as_slice().to_vec();
            next[primary_idx] = Selection::range(range.start, range.end);
            self.selections = SelectionSet::from_selections(next, primary_idx);
            return true;
        }

        let needle = self.rope.slice(primary.start()..primary.end()).to_string();
        if needle.is_empty() {
            return false;
        }
        let search_from = self
            .selections
            .as_slice()
            .last()
            .map_or(primary.end(), |s| s.end());
        let search_from_byte = self.rope.char_to_byte(search_from.min(self.rope.len_chars()));
        let full_text = self.text();

        if let Some(found) = self.find_unselected_match(&full_text, &needle, search_from_byte, full_text.len())
            .or_else(|| self.find_unselected_match(&full_text, &needle, 0, search_from_byte))
        {
            self.selections
                .push_and_make_primary(Selection::range(found.start, found.end));
            true
        } else {
            false
        }
    }

    fn find_unselected_match(
        &self,
        haystack: &str,
        needle: &str,
        from_byte: usize,
        to_byte: usize,
    ) -> Option<Range<usize>> {
        let mut cursor = from_byte;
        while cursor <= to_byte && cursor <= haystack.len() {
            let slice = &haystack[cursor..haystack.len()];
            let rel = slice.find(needle)?;
            let abs_start = cursor + rel;
            if abs_start >= to_byte && from_byte == 0 {
                break;
            }
            let abs_end = abs_start + needle.len();
            let start_char = self.rope.byte_to_char(abs_start);
            let end_char = self.rope.byte_to_char(abs_end);
            let overlaps_existing = self
                .selections
                .as_slice()
                .iter()
                .any(|s| start_char < s.end() && s.start() < end_char);
            if !overlaps_existing {
                return Some(start_char..end_char);
            }
            cursor = abs_start + needle.chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    /// Returns the identifier word range (`alphanumeric` or `_`) surrounding `char_idx`.
    #[must_use]
    pub fn word_range_at(&self, char_idx: usize) -> Range<usize> {
        let len = self.rope.len_chars();
        let idx = char_idx.min(len);
        let pivot = if idx < len && is_word_char(self.rope.char(idx)) {
            idx
        } else if idx > 0 && is_word_char(self.rope.char(idx - 1)) {
            idx - 1
        } else {
            return idx..idx;
        };

        let mut start = pivot;
        while start > 0 && is_word_char(self.rope.char(start - 1)) {
            start -= 1;
        }
        let mut end = pivot + 1;
        while end < len && is_word_char(self.rope.char(end)) {
            end += 1;
        }
        start..end
    }

    /// Returns the char range of `line`'s content excluding its trailing line break.
    #[must_use]
    pub fn line_range_at(&self, line: u32) -> Range<usize> {
        let total = self.rope.len_lines();
        let idx = (line as usize).min(total.saturating_sub(1));
        let start = self.rope.line_to_char(idx);
        let content = strip_trailing_line_break(self.rope.line(idx));
        start..(start + content.len_chars())
    }

    /// Maps a zero-based `(line, visual_col)` coordinate to a char index, expanding tabs to `tab_width`.
    #[must_use]
    pub fn char_index_at_visual_col(&self, line: u32, visual_col: u32, tab_width: u32) -> usize {
        let total = self.rope.len_lines();
        let idx = (line as usize).min(total.saturating_sub(1));
        let tw = tab_width.max(1);
        let line_start = self.rope.line_to_char(idx);
        let content = strip_trailing_line_break(self.rope.line(idx));

        let mut col = 0_u32;
        for (char_rel, ch) in content.chars().enumerate() {
            if col >= visual_col {
                return line_start + char_rel;
            }
            let next_col = if ch == '\t' {
                col + (tw - (col % tw))
            } else {
                col + 1
            };
            if visual_col < next_col {
                return line_start + char_rel;
            }
            col = next_col;
        }
        line_start + content.len_chars()
    }

    /// Maps a char index to its zero-based `(line, visual_col)` coordinate, expanding tabs to `tab_width`.
    #[must_use]
    pub fn visual_col_of_char(&self, char_idx: usize, tab_width: u32) -> (u32, u32) {
        let idx = char_idx.min(self.rope.len_chars());
        let tw = tab_width.max(1);
        let line = self.rope.char_to_line(idx);
        let line_start = self.rope.line_to_char(line);
        let mut col = 0_u32;
        for ch in self.rope.slice(line_start..idx).chars() {
            if ch == '\t' {
                col += tw - (col % tw);
            } else {
                col += 1;
            }
        }
        (line as u32, col)
    }

    /// Finds the matching `()`, `[]`, or `{}` bracket pair within a bounded `20_000`-char scan.
    ///
    /// Returns `Some((open_char_idx, close_char_idx))` in ascending document order.
    #[must_use]
    pub fn matching_bracket_char(&self, char_idx: usize) -> Option<(usize, usize)> {
        let len = self.rope.len_chars();
        if len == 0 {
            return None;
        }

        let probe_positions = [
            Some(char_idx).filter(|&i| i < len),
            char_idx.checked_sub(1).filter(|&i| i < len),
        ];

        for pos in probe_positions.into_iter().flatten() {
            let ch = self.rope.char(pos);
            if let Some(close) = opening_bracket_partner(ch) {
                let mut depth = 0_usize;
                let start = pos + 1;
                let end = (start + MAX_BRACKET_SCAN_CHARS).min(len);
                for (offset, c) in self.rope.slice(start..end).chars().enumerate() {
                    if c == ch {
                        depth += 1;
                    } else if c == close {
                        if depth == 0 {
                            return Some((pos, start + offset));
                        }
                        depth -= 1;
                    }
                }
                return None;
            } else if let Some(open) = closing_bracket_partner(ch) {
                let mut depth = 0_usize;
                let start = pos.saturating_sub(MAX_BRACKET_SCAN_CHARS);
                let mut iter = self.rope.slice(start..pos).chars_at(pos - start);
                let mut i = pos;
                while let Some(c) = iter.prev() {
                    i -= 1;
                    if c == ch {
                        depth += 1;
                    } else if c == open {
                        if depth == 0 {
                            return Some((i, pos));
                        }
                        depth -= 1;
                    }
                }
                return None;
            }
        }
        None
    }

    pub(crate) fn noop_delta(&self) -> EditDelta {
        EditDelta {
            buffer_id: self.id,
            version: self.version,
            changed: false,
            ts_edits: Vec::new(),
        }
    }

    fn word_boundary_left(&self, char_idx: usize) -> usize {
        let len = self.rope.len_chars();
        let mut idx = char_idx.min(len);
        if idx == 0 {
            return 0;
        }
        // Skip whitespace going left.
        while idx > 0 && self.rope.char(idx - 1).is_whitespace() {
            idx -= 1;
        }
        if idx == 0 {
            return 0;
        }
        let target_is_word = is_word_char(self.rope.char(idx - 1));
        while idx > 0 {
            let c = self.rope.char(idx - 1);
            if c.is_whitespace() || is_word_char(c) != target_is_word {
                break;
            }
            idx -= 1;
        }
        idx
    }

    fn word_boundary_right(&self, char_idx: usize) -> usize {
        let len = self.rope.len_chars();
        let mut idx = char_idx.min(len);
        if idx >= len {
            return len;
        }
        // Skip whitespace going right.
        while idx < len && self.rope.char(idx).is_whitespace() {
            idx += 1;
        }
        if idx >= len {
            return len;
        }
        let target_is_word = is_word_char(self.rope.char(idx));
        while idx < len {
            let c = self.rope.char(idx);
            if c.is_whitespace() || is_word_char(c) != target_is_word {
                break;
            }
            idx += 1;
        }
        idx
    }
}

pub(crate) fn char_to_point_on(rope: &Rope, char_idx: usize) -> TextPoint {
    let idx = char_idx.min(rope.len_chars());
    let line = rope.char_to_line(idx);
    let line_start_byte = rope.line_to_byte(line);
    let byte = rope.char_to_byte(idx);
    TextPoint {
        line: line as u32,
        col_utf8: (byte - line_start_byte) as u32,
    }
}

pub(crate) fn strip_trailing_line_break(slice: RopeSlice<'_>) -> RopeSlice<'_> {
    let len = slice.len_chars();
    if len == 0 {
        return slice;
    }
    let last = slice.char(len - 1);
    if last == '\n' {
        if len >= 2 && slice.char(len - 2) == '\r' {
            slice.slice(..len - 2)
        } else {
            slice.slice(..len - 1)
        }
    } else if last == '\r' {
        slice.slice(..len - 1)
    } else {
        slice
    }
}

pub(crate) fn normalize_crlf_to_lf(text: &str) -> String {
    if !text.contains("\r\n") {
        return text.to_owned();
    }
    text.replace("\r\n", "\n")
}

fn detect_line_ending(text: &str) -> LineEnding {
    let bytes = text.as_bytes();
    let mut crlf = 0_usize;
    let mut lf_only = 0_usize;
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            crlf += 1;
            i += 2;
        } else if bytes[i] == b'\n' {
            lf_only += 1;
            i += 1;
        } else {
            i += 1;
        }
    }
    if crlf > 0 && crlf >= lf_only {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    }
}

fn decode_bytes_auto(bytes: &[u8]) -> (&'static Encoding, bool, String) {
    if let Some((enc, bom_len)) = Encoding::for_bom(bytes) {
        let (decoded, _) = enc.decode_without_bom_handling(&bytes[bom_len..]);
        return (enc, true, decoded.into_owned());
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return (UTF_8, false, utf8.to_owned());
    }
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let encoding = detector.guess(None, Utf8Detection::Allow);
    let (decoded, _, _) = encoding.decode(bytes);
    (encoding, false, decoded.into_owned())
}

fn is_char_boundary_in_slice(slice: RopeSlice<'_>, byte_idx: usize) -> bool {
    let mut offset = 0_usize;
    for chunk in slice.chunks() {
        if byte_idx < offset + chunk.len() {
            return chunk.is_char_boundary(byte_idx - offset);
        }
        offset += chunk.len();
    }
    byte_idx == offset
}

pub(crate) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

const fn opening_bracket_partner(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

const fn closing_bracket_partner(ch: char) -> Option<char> {
    match ch {
        ')' => Some('('),
        ']' => Some('['),
        '}' => Some('{'),
        _ => None,
    }
}
