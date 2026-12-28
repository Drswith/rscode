//! In-buffer literal and regex find/replace returning char-offset ranges.

use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::EditDelta;
use crate::buffer::TextBuffer;
use crate::undo::EditCommand;

/// Options controlling in-buffer search and replace matching semantics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferFindOptions {
    /// When `true`, matches respect ASCII/Unicode case distinctions.
    pub case_sensitive: bool,
    /// When `true`, matches must start and end on regex word boundaries (`\b`).
    pub whole_word: bool,
    /// When `true`, interprets `pattern` as a regular expression and expands capture groups in replacements.
    pub is_regex: bool,
}

impl TextBuffer {
    /// Finds all non-overlapping matches of `pattern` in char-offset ranges.
    pub fn find_all(
        &self,
        pattern: &str,
        opts: BufferFindOptions,
    ) -> Result<Vec<Range<usize>>, String> {
        if pattern.is_empty() {
            return Ok(Vec::new());
        }
        let re = compile_find_regex(pattern, opts)?;
        let text = self.text();
        let mut matches = Vec::new();
        for m in re.find_iter(&text) {
            if m.start() == m.end() {
                continue;
            }
            let start_char = self.rope.byte_to_char(m.start());
            let end_char = self.rope.byte_to_char(m.end());
            matches.push(start_char..end_char);
        }
        Ok(matches)
    }

    /// Replaces a single char-offset match range, expanding regex captures when `opts.is_regex` is set.
    pub fn replace_match(
        &mut self,
        range: Range<usize>,
        pattern: &str,
        replacement: &str,
        opts: BufferFindOptions,
    ) -> Result<EditDelta, String> {
        let len = self.rope.len_chars();
        let start = range.start.min(len);
        let end = range.end.min(len).max(start);

        let replaced = if opts.is_regex {
            let re = compile_find_regex(pattern, opts)?;
            let slice_text = self.rope.slice(start..end).to_string();
            re.replace(&slice_text, replacement).into_owned()
        } else {
            replacement.to_owned()
        };

        Ok(self.apply_edit(EditCommand::ReplaceRanges {
            edits: vec![(start..end, replaced)],
        }))
    }

    /// Replaces all matches of `pattern` in one atomic undoable transaction, returning `(count, delta)`.
    pub fn replace_all(
        &mut self,
        pattern: &str,
        replacement: &str,
        opts: BufferFindOptions,
    ) -> Result<(usize, EditDelta), String> {
        let edits = self.replacement_edits(pattern, replacement, opts)?;
        let count = edits.len();
        if count == 0 {
            return Ok((0, self.noop_delta()));
        }
        let delta = self.apply_edit(EditCommand::ReplaceRanges { edits });
        Ok((count, delta))
    }

    /// Builds replacement edits without changing the buffer. Regex captures use the full
    /// document so anchors, boundaries and capture groups match the search results.
    pub fn replacement_edits(
        &self,
        pattern: &str,
        replacement: &str,
        opts: BufferFindOptions,
    ) -> Result<Vec<(Range<usize>, String)>, String> {
        if pattern.is_empty() {
            return Ok(Vec::new());
        }
        let re = compile_find_regex(pattern, opts)?;
        let text = self.text();
        let mut edits = Vec::new();

        if opts.is_regex {
            for caps in re.captures_iter(&text) {
                let Some(m) = caps.get(0) else {
                    continue;
                };
                if m.start() == m.end() {
                    continue;
                }
                let start_char = self.rope.byte_to_char(m.start());
                let end_char = self.rope.byte_to_char(m.end());
                let mut expanded = String::new();
                caps.expand(replacement, &mut expanded);
                edits.push((start_char..end_char, expanded));
            }
        } else {
            for m in re.find_iter(&text) {
                if m.start() == m.end() {
                    continue;
                }
                let start_char = self.rope.byte_to_char(m.start());
                let end_char = self.rope.byte_to_char(m.end());
                edits.push((start_char..end_char, replacement.to_owned()));
            }
        }

        Ok(edits)
    }
}

fn compile_find_regex(pattern: &str, opts: BufferFindOptions) -> Result<Regex, String> {
    let base = if opts.is_regex {
        pattern.to_owned()
    } else {
        regex::escape(pattern)
    };
    let full = if opts.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    };
    RegexBuilder::new(&full)
        .case_insensitive(!opts.case_sensitive)
        .build()
        .map_err(|err| err.to_string())
}
