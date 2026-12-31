//! Rope-backed text buffer with encoding detection, atomic save, and viewport accessors.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use ropey::{Rope, RopeSlice};

use crate::undo::UndoStack;
use crate::{BufferId, EditDelta, LineEnding, Selection, SelectionSet, TextPoint};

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
    measured_width: Mutex<(u64, u32, u32)>,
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
            measured_width: Mutex::default(),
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
            measured_width: Mutex::default(),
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

    /// Returns whether `disk_bytes` still represent the last-loaded or last-saved contents.
    #[must_use]
    pub fn disk_bytes_match_saved_baseline(&self, disk_bytes: &[u8]) -> bool {
        let (encoding, has_bom, decoded) = decode_bytes_auto(disk_bytes);
        encoding == self.encoding
            && has_bom == self.has_bom
            && self.saved_baseline == normalize_crlf_to_lf(&decoded).as_ref()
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
        let (prev_line, prev_visual_col) = self.visual_col_of_char(primary.head, DEFAULT_TAB_WIDTH);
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
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "buffer has no file path")
            })?;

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

    /// Retains the widest measured line across viewports (viewLines.ts _ensureMaxLineWidth).
    /// An edit or tab stop change invalidates measurements in cell coordinates.
    pub fn record_line_width(&self, tab_width: u32, columns: u32) -> u32 {
        let Ok(mut cached) = self.measured_width.try_lock() else {
            return columns;
        };
        if (cached.0, cached.1) != (self.version, tab_width) {
            *cached = (self.version, tab_width, columns);
        } else {
            cached.2 = cached.2.max(columns);
        }
        cached.2
    }

    pub(crate) fn noop_delta(&self) -> EditDelta {
        EditDelta {
            buffer_id: self.id,
            version: self.version,
            changed: false,
            ts_edits: Vec::new(),
        }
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

#[test]
fn width_survives_scrolling_but_not_edits_or_tab_changes() {
    let mut buf = TextBuffer::from_str(BufferId(1), "a\tb\nx");
    assert_eq!(buf.record_line_width(4, 5), 5);
    assert_eq!(buf.record_line_width(4, 1), 5);
    assert_eq!(buf.record_line_width(2, 3), 3);
    buf.apply_edit(crate::EditCommand::InsertText("x".into()));
    assert_eq!(buf.record_line_width(2, 1), 1);
    buf.record_line_width(2, 6);
    buf.undo().unwrap();
    assert_eq!(buf.record_line_width(2, 3), 3);
}
