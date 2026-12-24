//! Pure-Rust VS Code snippet parser and multi-cursor expander.
//!
//! Supports:
//! - Literal text and backslash escapes (`\$`, `\}`, `\\`)
//! - Tabstops (`$0`, `$1`, `$2`, ...)
//! - Placeholders with defaults (`${1:default}`)
//! - Choices (`${1|alpha,beta|}` — defaults to the first choice)
//! - Variables (`$TM_FILENAME`, `${TM_FILENAME}`, `${TM_FILENAME:fallback}`,
//!   `TM_FILENAME_BASE`, `TM_DIRECTORY`, `TM_FILEPATH`, `TM_SELECTED_TEXT`,
//!   `TM_CURRENT_LINE`, `CURRENT_YEAR`)
//! - Linked tabstops (repeated `$1` sites stay synchronized in the same [`SnippetTabstop`])
//! - Multi-cursor expansion via [`apply_snippet_to_buffer`]

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use crate::{EditCommand, EditDelta, Selection, SelectionSet, TextBuffer};

/// Variable environment supplied while expanding a VS Code snippet template.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnippetContext {
    /// `TM_FILENAME` — basename including extension (e.g. `"main.rs"`).
    pub file_name: String,
    /// `TM_FILENAME_BASE` — basename without extension (e.g. `"main"`).
    pub file_name_base: String,
    /// `TM_DIRECTORY` — parent directory path.
    pub directory: String,
    /// `TM_FILEPATH` — full file path.
    pub file_path: String,
    /// `TM_SELECTED_TEXT` — currently selected text replaced by this snippet instance.
    pub selected_text: String,
    /// `TM_CURRENT_LINE` — current line contents.
    pub current_line: String,
    /// `CURRENT_YEAR` — four-digit year string.
    pub current_year: String,
}

impl SnippetContext {
    /// Builds a [`SnippetContext`] populated from a document file path.
    #[must_use]
    pub fn from_path(path: &Path) -> Self {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let file_name_base = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let directory = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file_path = path.to_string_lossy().into_owned();
        Self {
            file_name,
            file_name_base,
            directory,
            file_path,
            ..Self::default()
        }
    }

    fn resolve(&self, name: &str) -> Option<&str> {
        let val = match name {
            "TM_FILENAME" => &self.file_name,
            "TM_FILENAME_BASE" => &self.file_name_base,
            "TM_DIRECTORY" => &self.directory,
            "TM_FILEPATH" => &self.file_path,
            "TM_SELECTED_TEXT" => &self.selected_text,
            "TM_CURRENT_LINE" => &self.current_line,
            "CURRENT_YEAR" => &self.current_year,
            _ => return None,
        };
        if val.is_empty() { None } else { Some(val) }
    }
}

/// One ordered tabstop step (`$1`, `$2`, ..., `$0`) and all linked char ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetTabstop {
    /// VS Code tabstop index (`1, 2, ...`, then `0` last).
    pub index: u32,
    /// Char-offset ranges relative to the expanded snippet start (or buffer start after apply).
    pub ranges: Vec<Range<usize>>,
}

/// Result of expanding a single snippet template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpandedSnippet {
    /// Fully expanded plain text with snippet syntax removed.
    pub text: String,
    /// Ordered tabstops: positive indices ascending (`1, 2, ...`), followed by `$0`.
    pub tabstops: Vec<SnippetTabstop>,
}

impl ExpandedSnippet {
    /// Builds a normalized [`SelectionSet`] for `step_idx` anchored at `base_char_offset`.
    #[must_use]
    pub fn selection_set_for_step(&self, step_idx: usize, base_char_offset: usize) -> Option<SelectionSet> {
        let stop = self.tabstops.get(step_idx)?;
        let sels = stop
            .ranges
            .iter()
            .map(|r| Selection::range(base_char_offset + r.start, base_char_offset + r.end))
            .collect();
        Some(SelectionSet::from_selections(sels, 0))
    }
}

/// Result of atomically expanding a snippet across every active cursor in a [`TextBuffer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiCursorSnippetResult {
    /// Edit delta recorded by [`TextBuffer::apply_edit`].
    pub delta: EditDelta,
    /// Merged tabstops in post-edit buffer char coordinates.
    pub tabstops: Vec<SnippetTabstop>,
    /// Pre-built multi-cursor [`SelectionSet`] for each tabstop step.
    pub step_selections: Vec<SelectionSet>,
}

#[derive(Clone, Debug)]
enum Segment {
    Literal(String),
    Tabstop {
        index: u32,
        default: Option<Vec<Segment>>,
    },
    Variable {
        name: String,
        default: Option<Vec<Segment>>,
    },
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn parse_segments(&mut self, stop_at_brace: bool) -> Vec<Segment> {
        let mut out = Vec::new();
        let mut lit = String::new();

        while let Some(ch) = self.peek() {
            if stop_at_brace && ch == '}' {
                self.bump();
                break;
            }
            if ch == '\\' {
                self.bump();
                if let Some(escaped) = self.peek() {
                    if matches!(escaped, '$' | '}' | '\\') {
                        lit.push(escaped);
                        self.bump();
                    } else {
                        lit.push('\\');
                    }
                } else {
                    lit.push('\\');
                }
                continue;
            }
            if ch == '$' {
                let saved = self.pos;
                self.bump();
                if let Some(seg) = self.parse_dollar_expr() {
                    if !lit.is_empty() {
                        out.push(Segment::Literal(std::mem::take(&mut lit)));
                    }
                    out.push(seg);
                    continue;
                }
                self.pos = saved + 1;
                lit.push('$');
                continue;
            }
            lit.push(ch);
            self.bump();
        }

        if !lit.is_empty() {
            out.push(Segment::Literal(lit));
        }
        out
    }

    fn parse_dollar_expr(&mut self) -> Option<Segment> {
        match self.peek()? {
            '0'..='9' => {
                let idx = self.parse_digits()?;
                Some(Segment::Tabstop {
                    index: idx,
                    default: None,
                })
            }
            'A'..='Z' | 'a'..='z' | '_' => {
                let name = self.parse_ident()?;
                Some(Segment::Variable {
                    name,
                    default: None,
                })
            }
            '{' => {
                self.bump();
                let start = self.pos;
                if let Some(ch) = self.peek()
                    && ch.is_ascii_digit()
                {
                    let idx = self.parse_digits()?;
                    match self.peek() {
                        Some('}') => {
                            self.bump();
                            return Some(Segment::Tabstop {
                                index: idx,
                                default: None,
                            });
                        }
                        Some(':') => {
                            self.bump();
                            let default = self.parse_segments(true);
                            return Some(Segment::Tabstop {
                                index: idx,
                                default: Some(default),
                            });
                        }
                        Some('|') => {
                            self.bump();
                            let first_choice = self.parse_first_choice();
                            return Some(Segment::Tabstop {
                                index: idx,
                                default: Some(vec![Segment::Literal(first_choice)]),
                            });
                        }
                        _ => {
                            self.pos = start;
                            return None;
                        }
                    }
                }
                let name = self.parse_ident()?;
                match self.peek() {
                    Some('}') => {
                        self.bump();
                        Some(Segment::Variable {
                            name,
                            default: None,
                        })
                    }
                    Some(':') => {
                        self.bump();
                        let default = self.parse_segments(true);
                        Some(Segment::Variable {
                            name,
                            default: Some(default),
                        })
                    }
                    _ => {
                        self.pos = start;
                        None
                    }
                }
            }
            _ => None,
        }
    }

    fn parse_digits(&mut self) -> Option<u32> {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                self.bump();
            } else {
                break;
            }
        }
        self.input[start..self.pos].parse::<u32>().ok()
    }

    fn parse_ident(&mut self) -> Option<String> {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            None
        } else {
            Some(self.input[start..self.pos].to_owned())
        }
    }

    fn parse_first_choice(&mut self) -> String {
        let mut first = String::new();
        let mut in_first = true;
        while let Some(ch) = self.bump() {
            if ch == '\\'
                && let Some(esc) = self.bump()
            {
                if in_first {
                    first.push(esc);
                }
                continue;
            }
            if ch == ',' {
                in_first = false;
                continue;
            }
            if ch == '|' && self.peek() == Some('}') {
                self.bump();
                break;
            }
            if in_first {
                first.push(ch);
            }
        }
        first
    }
}

/// Parses and expands a VS Code snippet `template` against `ctx`.
#[must_use]
pub fn expand_snippet(template: &str, ctx: &SnippetContext) -> ExpandedSnippet {
    let mut parser = Parser::new(template);
    let segments = parser.parse_segments(false);

    // Pre-collect the first declared default text for each tabstop index so linked
    // tabstops (e.g. `const ${1:item} = $1;`) expand identically.
    let mut defaults: BTreeMap<u32, String> = BTreeMap::new();
    collect_tabstop_defaults(&segments, ctx, &mut defaults);

    let mut text = String::new();
    let mut char_len = 0_usize;
    let mut raw_stops: BTreeMap<u32, Vec<Range<usize>>> = BTreeMap::new();
    render_segments(&segments, ctx, &defaults, &mut text, &mut char_len, &mut raw_stops);

    let mut tabstops: Vec<SnippetTabstop> = Vec::new();
    let zero = raw_stops.remove(&0);
    for (index, ranges) in raw_stops {
        tabstops.push(SnippetTabstop { index, ranges });
    }
    if let Some(ranges) = zero {
        tabstops.push(SnippetTabstop { index: 0, ranges });
    } else {
        tabstops.push(SnippetTabstop {
            index: 0,
            ranges: vec![Range {
                start: char_len,
                end: char_len,
            }],
        });
    }

    ExpandedSnippet { text, tabstops }
}

fn collect_tabstop_defaults(
    segments: &[Segment],
    ctx: &SnippetContext,
    defaults: &mut BTreeMap<u32, String>,
) {
    for seg in segments {
        if let Segment::Tabstop {
            index,
            default: Some(children),
        } = seg
        {
            if !defaults.contains_key(index) {
                let mut tmp_text = String::new();
                let mut tmp_len = 0_usize;
                let mut tmp_stops = BTreeMap::new();
                let empty = BTreeMap::new();
                render_segments(children, ctx, &empty, &mut tmp_text, &mut tmp_len, &mut tmp_stops);
                defaults.insert(*index, tmp_text);
            }
            collect_tabstop_defaults(children, ctx, defaults);
        }
    }
}

fn render_segments(
    segments: &[Segment],
    ctx: &SnippetContext,
    defaults: &BTreeMap<u32, String>,
    text: &mut String,
    char_len: &mut usize,
    stops: &mut BTreeMap<u32, Vec<Range<usize>>>,
) {
    for seg in segments {
        match seg {
            Segment::Literal(lit) => {
                text.push_str(lit);
                *char_len += lit.chars().count();
            }
            Segment::Tabstop { index, default } => {
                let start = *char_len;
                match default {
                    Some(children) => {
                        render_segments(children, ctx, defaults, text, char_len, stops);
                    }
                    None => {
                        if let Some(shared) = defaults.get(index) {
                            text.push_str(shared);
                            *char_len += shared.chars().count();
                        }
                    }
                }
                let end = *char_len;
                stops.entry(*index).or_default().push(start..end);
            }
            Segment::Variable { name, default } => {
                if let Some(value) = ctx.resolve(name) {
                    text.push_str(value);
                    *char_len += value.chars().count();
                } else if let Some(children) = default {
                    render_segments(children, ctx, defaults, text, char_len, stops);
                }
            }
        }
    }
}

/// Expands `template` atomically across all active cursors/selections in `buffer`.
///
/// Each selection supplies its own `TM_SELECTED_TEXT` and `TM_CURRENT_LINE` values,
/// all resulting tabstop ranges are translated into post-edit buffer char coordinates,
/// and `buffer`'s selections are updated to the first tabstop step (or `$0`).
pub fn apply_snippet_to_buffer(
    buffer: &mut TextBuffer,
    template: &str,
    base_ctx: &SnippetContext,
) -> MultiCursorSnippetResult {
    let selections: Vec<Selection> = buffer.selections().as_slice().to_vec();
    let mut edits: Vec<(Range<usize>, String)> = Vec::with_capacity(selections.len());
    let mut merged_stops: BTreeMap<u32, Vec<Range<usize>>> = BTreeMap::new();
    let mut char_shift: isize = 0;

    for sel in &selections {
        let range = sel.start()..sel.end();
        let mut ctx = base_ctx.clone();
        if ctx.file_path.is_empty()
            && let Some(path) = buffer.path()
        {
            let from_path = SnippetContext::from_path(path);
            ctx.file_name = from_path.file_name;
            ctx.file_name_base = from_path.file_name_base;
            ctx.directory = from_path.directory;
            ctx.file_path = from_path.file_path;
        }
        ctx.selected_text = buffer.rope().slice(range.clone()).to_string();
        let line_idx = buffer.char_to_point(range.start).line;
        ctx.current_line = buffer.line_cow_without_newline(line_idx).into_owned();

        let expanded = expand_snippet(template, &ctx);
        let inserted_base = (range.start as isize + char_shift).max(0) as usize;
        for stop in &expanded.tabstops {
            let entry = merged_stops.entry(stop.index).or_default();
            for r in &stop.ranges {
                entry.push((inserted_base + r.start)..(inserted_base + r.end));
            }
        }

        let old_len = range.end - range.start;
        let new_len = expanded.text.chars().count();
        char_shift += new_len as isize - old_len as isize;
        edits.push((range, expanded.text));
    }

    let delta = buffer.apply_edit(EditCommand::ReplaceRanges { edits });

    let mut tabstops: Vec<SnippetTabstop> = Vec::new();
    let zero = merged_stops.remove(&0);
    for (index, ranges) in merged_stops {
        tabstops.push(SnippetTabstop { index, ranges });
    }
    if let Some(ranges) = zero {
        tabstops.push(SnippetTabstop { index: 0, ranges });
    }

    let step_selections: Vec<SelectionSet> = tabstops
        .iter()
        .map(|stop| {
            let sels = stop
                .ranges
                .iter()
                .map(|r| Selection::range(r.start, r.end))
                .collect();
            SelectionSet::from_selections(sels, 0)
        })
        .collect();

    if let Some(first) = step_selections.first() {
        buffer.set_selections(first.clone());
    }

    MultiCursorSnippetResult {
        delta,
        tabstops,
        step_selections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BufferId;

    #[test]
    fn expands_tabstops_defaults_variables_choices_and_escapes() {
        let ctx = SnippetContext::from_path(Path::new("/tmp/project/widget.rs"));
        let expanded = expand_snippet(
            "fn ${1:run}(file: &str) -> ${2|Result,Option|} { /* ${TM_FILENAME} \\$raw */ $0 }",
            &ctx,
        );
        assert_eq!(
            expanded.text,
            "fn run(file: &str) -> Result { /* widget.rs $raw */  }"
        );
        assert_eq!(expanded.tabstops.len(), 3);
        assert_eq!(expanded.tabstops[0].index, 1);
        assert_eq!(expanded.tabstops[0].ranges, vec![3..6]);
        assert_eq!(expanded.tabstops[1].index, 2);
        assert_eq!(expanded.tabstops[1].ranges, vec![22..28]);
        assert_eq!(expanded.tabstops[2].index, 0);
        assert_eq!(expanded.tabstops[2].ranges, vec![52..52]);
    }

    #[test]
    fn links_repeated_tabstop_and_expands_across_multiple_cursors() {
        let mut buffer = TextBuffer::from_str(BufferId(1), "let a = 1;\nlet b = 2;\n");
        buffer.set_selections(SelectionSet::from_selections(
            vec![Selection::range(4, 5), Selection::range(15, 16)],
            0,
        ));
        let res = apply_snippet_to_buffer(
            &mut buffer,
            "${1:${TM_SELECTED_TEXT}} + $1$0",
            &SnippetContext::default(),
        );
        assert!(res.delta.changed);
        assert_eq!(buffer.text(), "let a + a = 1;\nlet b + b = 2;\n");
        assert_eq!(res.tabstops[0].index, 1);
        assert_eq!(res.tabstops[0].ranges.len(), 4);
        assert_eq!(
            res.step_selections[0].as_slice(),
            &[
                Selection::range(4, 5),
                Selection::range(8, 9),
                Selection::range(19, 20),
                Selection::range(23, 24),
            ]
        );
        assert_eq!(buffer.selections(), &res.step_selections[0]);
    }

    #[test]
    fn appends_implicit_final_tabstop_and_handles_variable_fallback() {
        let expanded = expand_snippet("${MISSING:fallback} -> ${1:val}", &SnippetContext::default());
        assert_eq!(expanded.text, "fallback -> val");
        assert_eq!(expanded.tabstops.len(), 2);
        assert_eq!(expanded.tabstops[0].index, 1);
        assert_eq!(expanded.tabstops[0].ranges, vec![12..15]);
        assert_eq!(expanded.tabstops[1].index, 0);
        assert_eq!(expanded.tabstops[1].ranges, vec![15..15]);
    }
}
