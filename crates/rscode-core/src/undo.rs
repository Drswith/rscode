//! Multi-cursor edit commands and transactional undo/redo history.

use std::ops::Range;

use ropey::Rope;

use crate::buffer::{TextBuffer, char_to_point_on, normalize_crlf_to_lf, strip_trailing_line_break};
use crate::{EditDelta, Selection, SelectionSet, TreeSitterEditDelta};

/// Atomic editing operations applied across all active cursors/selections in a single transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditCommand {
    /// Replaces each selection with the provided text.
    InsertText(String),
    /// Inserts a newline preserving leading whitespace of the current line (clamped to cursor offset).
    InsertNewline,
    /// Deletes each non-empty selection, or one char backward for collapsed carets.
    Backspace,
    /// Deletes each non-empty selection, or one char forward for collapsed carets.
    DeleteForward,
    /// Indents every touched line by `spaces` space characters.
    Indent {
        /// Number of ASCII space characters to insert per line.
        spaces: u8,
    },
    /// Outdents every touched line by up to `spaces` leading spaces (or one leading tab).
    Outdent {
        /// Maximum number of leading ASCII spaces to remove per line.
        spaces: u8,
    },
    /// Moves every touched contiguous line block up by one line.
    MoveLinesUp,
    /// Moves every touched contiguous line block down by one line.
    MoveLinesDown,
    /// Toggles `prefix` line comments across every touched line.
    ToggleLineComment {
        /// Comment prefix string (for example `"// "` or `"# "`).
        prefix: &'static str,
    },
    /// Toggles a dynamically supplied `prefix` (e.g. from `language-configuration.json`).
    ToggleLineCommentDynamic {
        /// Comment prefix string (for example `"// "` or `"# "`).
        prefix: String,
    },
    /// Applies explicit char-offset range replacements as one atomic transaction.
    ReplaceRanges {
        /// List of `(char_range, replacement_text)` edits.
        edits: Vec<(Range<usize>, String)>,
    },
}

#[derive(Clone, Debug)]
struct TextChange {
    start_char: usize,
    old_text: String,
    new_text: String,
}

#[derive(Clone, Debug)]
struct UndoTransaction {
    changes: Vec<TextChange>,
    before_selections: SelectionSet,
    after_selections: SelectionSet,
    before_version: u64,
    after_version: u64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct UndoStack {
    undo: Vec<UndoTransaction>,
    redo: Vec<UndoTransaction>,
}

impl UndoStack {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

struct PreparedEdit {
    /// Non-overlapping char replacements sorted in ascending order.
    replacements: Vec<(Range<usize>, String)>,
    /// Resulting selection set after applying `replacements`.
    after_selections: SelectionSet,
}

impl TextBuffer {
    /// Applies a multi-cursor [`EditCommand`] as one atomic undoable transaction.
    pub fn apply_edit(&mut self, op: EditCommand) -> EditDelta {
        let before_selections = self.selections.clone();
        let before_version = self.version;
        let prepared = self.prepare_edit(op);

        // Apply replacements in descending char order so earlier offsets never shift pending ones.
        let mut descending = prepared.replacements;
        descending.sort_by_key(|(r, _)| std::cmp::Reverse((r.start, r.end)));

        let mut changes = Vec::with_capacity(descending.len());
        let mut ts_edits = Vec::with_capacity(descending.len());

        for (range, new_text) in descending {
            let old_text = self.rope.slice(range.start..range.end).to_string();
            if old_text == new_text {
                continue;
            }
            let ts_edit = apply_single_change(&mut self.rope, range.start, range.end, &new_text);
            changes.push(TextChange {
                start_char: range.start,
                old_text,
                new_text,
            });
            ts_edits.push(ts_edit);
        }

        if changes.is_empty() {
            self.selections = clamp_selection_set(&self.rope, prepared.after_selections);
            return self.noop_delta();
        }

        let after_selections = clamp_selection_set(&self.rope, prepared.after_selections);
        let after_version = self.next_version;
        self.next_version = self.next_version.saturating_add(1);
        self.version = after_version;
        self.selections = after_selections.clone();

        self.undo_stack.redo.clear();
        self.undo_stack.undo.push(UndoTransaction {
            changes,
            before_selections,
            after_selections,
            before_version,
            after_version,
        });

        EditDelta {
            buffer_id: self.id,
            version: after_version,
            changed: true,
            ts_edits,
        }
    }

    /// Reverts the most recent edit transaction, restoring text, selections, and version/dirty state.
    pub fn undo(&mut self) -> Option<EditDelta> {
        let tx = self.undo_stack.undo.pop()?;
        let mut ts_edits = Vec::with_capacity(tx.changes.len());

        for change in tx.changes.iter().rev() {
            let cur_end = change.start_char + change.new_text.chars().count();
            let ts_edit =
                apply_single_change(&mut self.rope, change.start_char, cur_end, &change.old_text);
            ts_edits.push(ts_edit);
        }

        self.selections = tx.before_selections.clone();
        self.version = tx.before_version;
        let version = self.version;
        self.undo_stack.redo.push(tx);

        Some(EditDelta {
            buffer_id: self.id,
            version,
            changed: true,
            ts_edits,
        })
    }

    /// Re-applies the most recently undone transaction, restoring text, selections, and version/dirty state.
    pub fn redo(&mut self) -> Option<EditDelta> {
        let tx = self.undo_stack.redo.pop()?;
        let mut ts_edits = Vec::with_capacity(tx.changes.len());

        for change in &tx.changes {
            let cur_end = change.start_char + change.old_text.chars().count();
            let ts_edit =
                apply_single_change(&mut self.rope, change.start_char, cur_end, &change.new_text);
            ts_edits.push(ts_edit);
        }

        self.selections = tx.after_selections.clone();
        self.version = tx.after_version;
        let version = self.version;
        self.undo_stack.undo.push(tx);

        Some(EditDelta {
            buffer_id: self.id,
            version,
            changed: true,
            ts_edits,
        })
    }

    fn prepare_edit(&self, op: EditCommand) -> PreparedEdit {
        match op {
            EditCommand::InsertText(text) => {
                let normalized = normalize_crlf_to_lf(&text);
                self.prepare_replace_each_selection(|_| normalized.clone())
            }
            EditCommand::InsertNewline => self.prepare_replace_each_selection(|sel| {
                let line = self.rope.char_to_line(sel.start());
                let line_start = self.rope.line_to_char(line);
                let max_prefix = sel.start().saturating_sub(line_start);
                let mut indent = String::from("\n");
                for (i, ch) in self.rope.line(line).chars().enumerate() {
                    if i >= max_prefix || !matches!(ch, ' ' | '\t') {
                        break;
                    }
                    indent.push(ch);
                }
                indent
            }),
            EditCommand::Backspace => self.prepare_backspace(),
            EditCommand::DeleteForward => self.prepare_delete_forward(),
            EditCommand::Indent { spaces } => self.prepare_indent(spaces),
            EditCommand::Outdent { spaces } => self.prepare_outdent(spaces),
            EditCommand::MoveLinesUp => self.prepare_move_lines_up(),
            EditCommand::MoveLinesDown => self.prepare_move_lines_down(),
            EditCommand::ToggleLineComment { prefix } => self.prepare_toggle_comment(prefix),
            EditCommand::ToggleLineCommentDynamic { prefix } => {
                self.prepare_toggle_comment(&prefix)
            }
            EditCommand::ReplaceRanges { edits } => self.prepare_replace_ranges(edits),
        }
    }

    fn prepare_replace_each_selection(
        &self,
        make_text: impl Fn(Selection) -> String,
    ) -> PreparedEdit {
        let primary_idx = self.selections.primary_index();
        let mut replacements = Vec::with_capacity(self.selections.as_slice().len());
        let mut next_selections = Vec::with_capacity(self.selections.as_slice().len());
        let mut cum_delta = 0_isize;

        for &sel in self.selections.as_slice() {
            let text = make_text(sel);
            let old_len = sel.end() - sel.start();
            let new_len = text.chars().count();
            let caret = (sel.start() as isize + cum_delta + new_len as isize).max(0) as usize;
            replacements.push((sel.start()..sel.end(), text));
            next_selections.push(Selection::caret(caret));
            cum_delta += new_len as isize - old_len as isize;
        }

        PreparedEdit {
            replacements,
            after_selections: SelectionSet::from_selections(next_selections, primary_idx),
        }
    }

    fn prepare_backspace(&self) -> PreparedEdit {
        let primary_idx = self.selections.primary_index();
        let mut replacements = Vec::new();
        let mut next_selections = Vec::with_capacity(self.selections.as_slice().len());
        let mut cum_delta = 0_isize;

        for &sel in self.selections.as_slice() {
            let (start, end) = if !sel.is_caret() {
                (sel.start(), sel.end())
            } else if sel.start() > 0 {
                (sel.start() - 1, sel.start())
            } else {
                next_selections.push(Selection::caret(0));
                continue;
            };
            let old_len = end - start;
            let caret = (start as isize + cum_delta).max(0) as usize;
            replacements.push((start..end, String::new()));
            next_selections.push(Selection::caret(caret));
            cum_delta -= old_len as isize;
        }

        PreparedEdit {
            replacements,
            after_selections: SelectionSet::from_selections(next_selections, primary_idx),
        }
    }

    fn prepare_delete_forward(&self) -> PreparedEdit {
        let len = self.rope.len_chars();
        let primary_idx = self.selections.primary_index();
        let mut replacements = Vec::new();
        let mut next_selections = Vec::with_capacity(self.selections.as_slice().len());
        let mut cum_delta = 0_isize;

        for &sel in self.selections.as_slice() {
            let (start, end) = if !sel.is_caret() {
                (sel.start(), sel.end())
            } else if sel.end() < len {
                (sel.end(), sel.end() + 1)
            } else {
                let caret = (sel.start() as isize + cum_delta).max(0) as usize;
                next_selections.push(Selection::caret(caret));
                continue;
            };
            let old_len = end - start;
            let caret = (start as isize + cum_delta).max(0) as usize;
            replacements.push((start..end, String::new()));
            next_selections.push(Selection::caret(caret));
            cum_delta -= old_len as isize;
        }

        PreparedEdit {
            replacements,
            after_selections: SelectionSet::from_selections(next_selections, primary_idx),
        }
    }

    fn prepare_indent(&self, spaces: u8) -> PreparedEdit {
        let unit = " ".repeat(spaces as usize);
        if unit.is_empty() {
            return PreparedEdit {
                replacements: Vec::new(),
                after_selections: self.selections.clone(),
            };
        }
        let lines = touched_lines(&self.rope, &self.selections);
        let replacements: Vec<(Range<usize>, String)> = lines
            .into_iter()
            .map(|line| {
                let start = self.rope.line_to_char(line);
                (start..start, unit.clone())
            })
            .collect();
        let after_selections = shift_selections_for_insertions(&self.selections, &replacements);
        PreparedEdit {
            replacements,
            after_selections,
        }
    }

    fn prepare_outdent(&self, spaces: u8) -> PreparedEdit {
        if spaces == 0 {
            return PreparedEdit {
                replacements: Vec::new(),
                after_selections: self.selections.clone(),
            };
        }
        let lines = touched_lines(&self.rope, &self.selections);
        let mut replacements = Vec::new();
        for line in lines {
            let start = self.rope.line_to_char(line);
            let slice = strip_trailing_line_break(self.rope.line(line));
            if slice.len_chars() == 0 {
                continue;
            }
            let remove_count = if slice.char(0) == '\t' {
                1
            } else {
                slice
                    .chars()
                    .take(spaces as usize)
                    .take_while(|&c| c == ' ')
                    .count()
            };
            if remove_count > 0 {
                replacements.push((start..(start + remove_count), String::new()));
            }
        }
        let after_selections = shift_selections_for_edits(&self.selections, &replacements);
        PreparedEdit {
            replacements,
            after_selections,
        }
    }

    fn prepare_move_lines_up(&self) -> PreparedEdit {
        let blocks = touched_line_blocks(&self.rope, &self.selections);
        let len_lines = self.rope.len_lines();
        let mut replacements = Vec::new();
        let mut shift_rules: Vec<(usize, usize, isize, bool)> = Vec::new();

        for (first, last) in blocks {
            if first == 0 {
                continue;
            }
            let above_line = first - 1;
            let swap_start = self.rope.line_to_char(above_line);
            let swap_end = if last + 1 < len_lines {
                self.rope.line_to_char(last + 1)
            } else {
                self.rope.len_chars()
            };
            let above_text = strip_trailing_line_break(self.rope.line(above_line)).to_string();
            let block_start = self.rope.line_to_char(first);
            let block_text = strip_trailing_line_break(self.rope.slice(block_start..swap_end)).to_string();
            let trailing_nl = if last + 1 < len_lines { "\n" } else { "" };

            let replacement = format!("{block_text}\n{above_text}{trailing_nl}");
            replacements.push((swap_start..swap_end, replacement));
            let delta = -(above_text.chars().count() as isize + 1);
            let inclusive_end = last + 1 == len_lines;
            shift_rules.push((block_start, swap_end, delta, inclusive_end));
        }

        let after_selections = if shift_rules.is_empty() {
            self.selections.clone()
        } else {
            let primary_idx = self.selections.primary_index();
            let next: Vec<Selection> = self
                .selections
                .as_slice()
                .iter()
                .map(|&s| {
                    let is_range = !s.is_caret();
                    let a = apply_move_shift(s.anchor, &shift_rules, is_range && s.anchor > s.head);
                    let h = apply_move_shift(s.head, &shift_rules, is_range && s.head > s.anchor);
                    Selection {
                        anchor: a,
                        head: h,
                        preferred_visual_col: s.preferred_visual_col,
                    }
                })
                .collect();
            SelectionSet::from_selections(next, primary_idx)
        };

        PreparedEdit {
            replacements,
            after_selections,
        }
    }

    fn prepare_move_lines_down(&self) -> PreparedEdit {
        let blocks = touched_line_blocks(&self.rope, &self.selections);
        let len_lines = self.rope.len_lines();
        let mut replacements = Vec::new();
        let mut shift_rules: Vec<(usize, usize, isize, bool)> = Vec::new();

        for (first, last) in blocks {
            let below_line = last + 1;
            if below_line >= len_lines {
                continue;
            }
            let swap_start = self.rope.line_to_char(first);
            let below_start = self.rope.line_to_char(below_line);
            let swap_end = if below_line + 1 < len_lines {
                self.rope.line_to_char(below_line + 1)
            } else {
                self.rope.len_chars()
            };

            let block_text = strip_trailing_line_break(self.rope.slice(swap_start..below_start)).to_string();
            let below_text = strip_trailing_line_break(self.rope.line(below_line)).to_string();
            let trailing_nl = if below_line + 1 < len_lines { "\n" } else { "" };

            let replacement = format!("{below_text}\n{block_text}{trailing_nl}");
            replacements.push((swap_start..swap_end, replacement));
            let delta = below_text.chars().count() as isize + 1;
            shift_rules.push((swap_start, below_start, delta, false));
        }

        let after_selections = if shift_rules.is_empty() {
            self.selections.clone()
        } else {
            let primary_idx = self.selections.primary_index();
            let next: Vec<Selection> = self
                .selections
                .as_slice()
                .iter()
                .map(|&s| {
                    let is_range = !s.is_caret();
                    let a = apply_move_shift(s.anchor, &shift_rules, is_range && s.anchor > s.head);
                    let h = apply_move_shift(s.head, &shift_rules, is_range && s.head > s.anchor);
                    Selection {
                        anchor: a,
                        head: h,
                        preferred_visual_col: s.preferred_visual_col,
                    }
                })
                .collect();
            SelectionSet::from_selections(next, primary_idx)
        };

        PreparedEdit {
            replacements,
            after_selections,
        }
    }

    fn prepare_toggle_comment(&self, prefix: &str) -> PreparedEdit {
        if prefix.is_empty() {
            return PreparedEdit {
                replacements: Vec::new(),
                after_selections: self.selections.clone(),
            };
        }
        let prefix_chars = prefix.chars().count();
        let lines = touched_lines(&self.rope, &self.selections);

        let mut non_empty_count = 0_usize;
        let mut all_commented = true;
        let mut min_indent = usize::MAX;

        for &line in &lines {
            let content = strip_trailing_line_break(self.rope.line(line));
            let indent = content
                .chars()
                .take_while(|c| matches!(c, ' ' | '\t'))
                .count();
            if indent < content.len_chars() {
                non_empty_count += 1;
                min_indent = min_indent.min(indent);
                let after_indent = content.slice(indent..).to_string();
                if !after_indent.starts_with(prefix) {
                    all_commented = false;
                }
            }
        }

        let should_uncomment = non_empty_count > 0 && all_commented;
        let insert_col = if min_indent == usize::MAX { 0 } else { min_indent };
        let mut replacements = Vec::new();

        for line in lines {
            let line_start = self.rope.line_to_char(line);
            let content = strip_trailing_line_break(self.rope.line(line));
            if should_uncomment {
                let indent = content
                    .chars()
                    .take_while(|c| matches!(c, ' ' | '\t'))
                    .count();
                if indent < content.len_chars() {
                    let start = line_start + indent;
                    replacements.push((start..(start + prefix_chars), String::new()));
                }
            } else {
                let col = insert_col.min(content.len_chars());
                let start = line_start + col;
                replacements.push((start..start, prefix.to_owned()));
            }
        }

        let after_selections = if should_uncomment {
            shift_selections_for_edits(&self.selections, &replacements)
        } else {
            shift_selections_for_insertions(&self.selections, &replacements)
        };

        PreparedEdit {
            replacements,
            after_selections,
        }
    }

    fn prepare_replace_ranges(&self, edits: Vec<(Range<usize>, String)>) -> PreparedEdit {
        let len = self.rope.len_chars();
        let mut cleaned: Vec<(Range<usize>, String)> = edits
            .into_iter()
            .map(|(r, t)| {
                let s = r.start.min(len);
                let e = r.end.min(len).max(s);
                (s..e, normalize_crlf_to_lf(&t))
            })
            .collect();
        cleaned.sort_by_key(|(r, _)| (r.start, r.end));

        // Filter out overlapping trailing ranges to preserve deterministic edit application.
        let mut non_overlapping: Vec<(Range<usize>, String)> = Vec::with_capacity(cleaned.len());
        let mut last_end = 0_usize;
        for (range, text) in cleaned {
            if !non_overlapping.is_empty() && range.start < last_end {
                continue;
            }
            last_end = range.end;
            non_overlapping.push((range, text));
        }

        let after_selections = shift_selections_for_edits(&self.selections, &non_overlapping);
        PreparedEdit {
            replacements: non_overlapping,
            after_selections,
        }
    }
}

fn apply_single_change(
    rope: &mut Rope,
    start_char: usize,
    old_end_char: usize,
    new_text: &str,
) -> TreeSitterEditDelta {
    let start_byte = rope.char_to_byte(start_char);
    let old_end_byte = rope.char_to_byte(old_end_char);
    let start_point = char_to_point_on(rope, start_char);
    let old_end_point = char_to_point_on(rope, old_end_char);

    if start_char < old_end_char {
        rope.remove(start_char..old_end_char);
    }
    if !new_text.is_empty() {
        rope.insert(start_char, new_text);
    }

    let new_end_char = start_char + new_text.chars().count();
    let new_end_byte = start_byte + new_text.len();
    let new_end_point = char_to_point_on(rope, new_end_char);

    TreeSitterEditDelta {
        start_byte,
        old_end_byte,
        new_end_byte,
        start_point,
        old_end_point,
        new_end_point,
    }
}

fn clamp_selection_set(rope: &Rope, selections: SelectionSet) -> SelectionSet {
    let max_len = rope.len_chars();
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
    SelectionSet::from_selections(clamped, primary_idx)
}

fn touched_lines(rope: &Rope, selections: &SelectionSet) -> Vec<usize> {
    let mut lines = Vec::new();
    for &sel in selections.as_slice() {
        let start_line = rope.char_to_line(sel.start());
        let mut end_line = rope.char_to_line(sel.end());
        if !sel.is_caret() && sel.end() == rope.line_to_char(end_line) && end_line > start_line {
            end_line -= 1;
        }
        for line in start_line..=end_line {
            if lines.last().copied() != Some(line) {
                lines.push(line);
            }
        }
    }
    lines
}

fn touched_line_blocks(rope: &Rope, selections: &SelectionSet) -> Vec<(usize, usize)> {
    let lines = touched_lines(rope, selections);
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    for line in lines {
        if let Some(last) = blocks.last_mut()
            && line == last.1 + 1
        {
            last.1 = line;
            continue;
        }
        blocks.push((line, line));
    }
    blocks
}

fn apply_move_shift(
    offset: usize,
    rules: &[(usize, usize, isize, bool)],
    is_selection_end: bool,
) -> usize {
    for &(start, end, delta, inclusive_end) in rules {
        if offset >= start && (offset < end || ((inclusive_end || is_selection_end) && offset == end)) {
            return (offset as isize + delta).max(0) as usize;
        }
    }
    offset
}

fn shift_selections_for_insertions(
    selections: &SelectionSet,
    replacements: &[(Range<usize>, String)],
) -> SelectionSet {
    let primary_idx = selections.primary_index();
    let shift_pos = |pos: usize| -> usize {
        let mut delta = 0_usize;
        for (range, text) in replacements {
            if range.start <= pos {
                delta += text.chars().count();
            } else {
                break;
            }
        }
        pos + delta
    };
    let next = selections
        .as_slice()
        .iter()
        .map(|&s| Selection {
            anchor: shift_pos(s.anchor),
            head: shift_pos(s.head),
            preferred_visual_col: s.preferred_visual_col,
        })
        .collect();
    SelectionSet::from_selections(next, primary_idx)
}

fn shift_selections_for_edits(
    selections: &SelectionSet,
    replacements: &[(Range<usize>, String)],
) -> SelectionSet {
    let primary_idx = selections.primary_index();
    let shift_pos = |pos: usize| -> usize {
        let mut delta = 0_isize;
        for (range, text) in replacements {
            let new_len = text.chars().count() as isize;
            let old_len = (range.end - range.start) as isize;
            if range.end <= pos {
                delta += new_len - old_len;
            } else if range.start < pos {
                return (range.start as isize + delta + new_len).max(0) as usize;
            } else {
                break;
            }
        }
        (pos as isize + delta).max(0) as usize
    };
    let next = selections
        .as_slice()
        .iter()
        .map(|&s| Selection {
            anchor: shift_pos(s.anchor),
            head: shift_pos(s.head),
            preferred_visual_col: s.preferred_visual_col,
        })
        .collect();
    SelectionSet::from_selections(next, primary_idx)
}
