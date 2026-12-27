//! Zero-full-string `Rope` Tree-sitter parser, highlight bucketer, fold & symbol extractor.

mod outline;
mod typescript;

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use ropey::Rope;
use rscode_core::{BufferId, TextPoint};
use streaming_iterator::StreamingIterator;
use tree_sitter::{InputEdit, Node, Parser, Point, QueryCursor, TextProvider, Tree};

use crate::languages::compiled_language;
use crate::{CaptureStyleId, HighlightSpan, LanguageId, SyntaxSnapshot};

/// Converts `rscode-core` [`TextPoint`] coordinates and byte offsets into a Tree-sitter [`InputEdit`].
#[must_use]
pub const fn input_edit_from_points(
    start_byte: usize,
    old_end_byte: usize,
    new_end_byte: usize,
    start_point: TextPoint,
    old_end_point: TextPoint,
    new_end_point: TextPoint,
) -> InputEdit {
    InputEdit {
        start_byte,
        old_end_byte,
        new_end_byte,
        start_position: Point::new(start_point.line as usize, start_point.col_utf8 as usize),
        old_end_position: Point::new(old_end_point.line as usize, old_end_point.col_utf8 as usize),
        new_end_position: Point::new(new_end_point.line as usize, new_end_point.col_utf8 as usize),
    }
}

struct BufferParseState {
    language: LanguageId,
    tree: Option<Tree>,
}

/// Synchronous pure-CPU Tree-sitter syntax engine maintaining per-buffer parse trees.
pub struct SyntaxEngine {
    parser: Parser,
    cursor: QueryCursor,
    buffers: HashMap<BufferId, BufferParseState>,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    /// Creates a new empty [`SyntaxEngine`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            parser: Parser::new(),
            cursor: QueryCursor::new(),
            buffers: HashMap::new(),
        }
    }

    /// Performs a full parse of `rope` for `buffer_id` directly from rope chunks
    /// (zero full-file `String` allocation) and returns the resulting [`SyntaxSnapshot`].
    pub fn parse_full(
        &mut self,
        buffer_id: BufferId,
        version: u64,
        language: LanguageId,
        rope: &Rope,
    ) -> Arc<SyntaxSnapshot> {
        let Some(compiled) = compiled_language(language) else {
            self.buffers.insert(
                buffer_id,
                BufferParseState {
                    language,
                    tree: None,
                },
            );
            return Arc::new(empty_snapshot(buffer_id, version, language, rope.len_lines()));
        };

        self.parser
            .set_language(&compiled.language)
            .expect("built-in grammar ABI compatible with tree-sitter");
        let tree = parse_rope(&mut self.parser, rope, None);
        let snapshot = build_snapshot(
            &mut self.cursor,
            buffer_id,
            version,
            language,
            rope,
            tree.as_ref(),
            compiled,
        );
        self.buffers.insert(
            buffer_id,
            BufferParseState { language, tree },
        );
        Arc::new(snapshot)
    }

    /// Incrementally updates `buffer_id`'s cached parse tree with a single [`InputEdit`]
    /// and re-parses directly from `rope` chunks.
    ///
    /// Returns `None` if `buffer_id` has not been parsed with [`Self::parse_full`] yet
    /// (or is `PlainText`).
    pub fn apply_incremental(
        &mut self,
        buffer_id: BufferId,
        version: u64,
        rope: &Rope,
        edit: InputEdit,
    ) -> Option<Arc<SyntaxSnapshot>> {
        self.apply_incremental_batch(buffer_id, version, rope, &[edit])
    }

    /// Incrementally updates `buffer_id`'s cached parse tree with an ordered batch of
    /// [`InputEdit`]s and re-parses directly from `rope` chunks.
    ///
    /// Returns `None` if `buffer_id` is not registered.
    pub fn apply_incremental_batch(
        &mut self,
        buffer_id: BufferId,
        version: u64,
        rope: &Rope,
        edits: &[InputEdit],
    ) -> Option<Arc<SyntaxSnapshot>> {
        let state = self.buffers.get_mut(&buffer_id)?;
        let language = state.language;
        let Some(compiled) = compiled_language(language) else {
            return Some(Arc::new(empty_snapshot(
                buffer_id,
                version,
                language,
                rope.len_lines(),
            )));
        };

        if let Some(tree) = state.tree.as_mut() {
            for edit in edits {
                tree.edit(edit);
            }
        }

        self.parser
            .set_language(&compiled.language)
            .expect("built-in grammar ABI compatible with tree-sitter");
        let new_tree = parse_rope(&mut self.parser, rope, state.tree.as_ref());
        let snapshot = build_snapshot(
            &mut self.cursor,
            buffer_id,
            version,
            language,
            rope,
            new_tree.as_ref(),
            compiled,
        );
        state.tree = new_tree;
        Some(Arc::new(snapshot))
    }

    /// Drops cached parse state for `buffer_id`.
    pub fn close_buffer(&mut self, buffer_id: BufferId) {
        self.buffers.remove(&buffer_id);
    }

    /// Returns the number of buffers currently tracked by this engine.
    #[must_use]
    pub fn buffer_count(&self) -> usize {
        self.buffers.len()
    }
}

fn empty_snapshot(
    buffer_id: BufferId,
    version: u64,
    language: LanguageId,
    line_count: usize,
) -> SyntaxSnapshot {
    SyntaxSnapshot {
        buffer_id,
        version,
        language,
        line_highlights: vec![Vec::new(); line_count.max(1)],
        folds: Vec::new(),
        symbols: Vec::new(),
    }
}

fn parse_rope(parser: &mut Parser, rope: &Rope, old_tree: Option<&Tree>) -> Option<Tree> {
    let total_bytes = rope.len_bytes();
    parser.parse_with_options(
        &mut |byte_offset, _position| {
            if byte_offset >= total_bytes {
                return &[][..];
            }
            let (chunk, chunk_byte_idx, _, _) = rope.chunk_at_byte(byte_offset);
            &chunk.as_bytes()[byte_offset - chunk_byte_idx..]
        },
        old_tree,
        None,
    )
}

/// Zero-allocation `tree_sitter::TextProvider` streaming bytes straight out of a `ropey::Rope`.
struct RopeTextProvider<'a> {
    rope: &'a Rope,
}

struct RopeByteChunks<'a> {
    rope: &'a Rope,
    cursor: usize,
    end: usize,
}

impl<'a> Iterator for RopeByteChunks<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<Self::Item> {
        if self.cursor >= self.end {
            return None;
        }
        let (chunk, chunk_byte_idx, _, _) = self.rope.chunk_at_byte(self.cursor);
        let bytes = chunk.as_bytes();
        let rel_start = self.cursor - chunk_byte_idx;
        let available = bytes.len() - rel_start;
        let take = available.min(self.end - self.cursor);
        self.cursor += take;
        Some(&bytes[rel_start..rel_start + take])
    }
}

impl<'a> TextProvider<&'a [u8]> for RopeTextProvider<'a> {
    type I = RopeByteChunks<'a>;

    fn text(&mut self, node: Node<'_>) -> Self::I {
        let total = self.rope.len_bytes();
        let start = node.start_byte().min(total);
        let end = node.end_byte().min(total);
        RopeByteChunks {
            rope: self.rope,
            cursor: start,
            end,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RawLineSpan {
    start: usize,
    end: usize,
    node_len: usize,
    pattern_index: usize,
    order: usize,
    style_id: CaptureStyleId,
}

fn line_content_byte_len(rope: &Rope, line_idx: usize) -> usize {
    let slice = rope.line(line_idx);
    let mut len = slice.len_bytes();
    let chars_len = slice.len_chars();
    if chars_len > 0 && slice.char(chars_len - 1) == '\n' {
        len -= 1;
        if chars_len > 1 && slice.char(chars_len - 2) == '\r' {
            len -= 1;
        }
    } else if chars_len > 0 && slice.char(chars_len - 1) == '\r' {
        len -= 1;
    }
    len
}

fn build_snapshot(
    cursor: &mut QueryCursor,
    buffer_id: BufferId,
    version: u64,
    language: LanguageId,
    rope: &Rope,
    tree: Option<&Tree>,
    compiled: &crate::languages::CompiledLanguage,
) -> SyntaxSnapshot {
    let line_count = rope.len_lines().max(1);
    let Some(tree) = tree else {
        return empty_snapshot(buffer_id, version, language, line_count);
    };
    let root = tree.root_node();
    let total_bytes = rope.len_bytes();

    // 1. Collect per-line raw highlight intervals from query matches.
    let mut raw_per_line: Vec<Vec<RawLineSpan>> = vec![Vec::new(); line_count];
    let mut order = 0_usize;
    let mut bindings = typescript::Bindings::default();
    let mut matches = cursor.matches(&compiled.highlight_query, root, RopeTextProvider { rope });
    while let Some(m) = matches.next() {
        for capture in m.captures() {
            let style_id = compiled
                .capture_styles
                .get(capture.index as usize)
                .copied()
                .unwrap_or(CaptureStyleId(0));
            let node = capture.node;
            let start_byte = node.start_byte().min(total_bytes);
            let end_byte = node.end_byte().min(total_bytes);
            if start_byte >= end_byte {
                continue;
            }
            let style_id = if matches!(language, LanguageId::TypeScript | LanguageId::Tsx)
                && matches!(style_id.0, 21 | 26)
            {
                bindings.resolve(node, rope, style_id)
            } else {
                style_id
            };
            let node_len = end_byte - start_byte;
            let start_line = rope.byte_to_line(start_byte).min(line_count - 1);
            let end_line = rope.byte_to_line(end_byte - 1).min(line_count - 1);

            for (line_idx, bucket) in raw_per_line
                .iter_mut()
                .enumerate()
                .take(end_line + 1)
                .skip(start_line)
            {
                let line_start = rope.line_to_byte(line_idx);
                let line_len = line_content_byte_len(rope, line_idx);
                let rel_start = start_byte.saturating_sub(line_start);
                let rel_end = end_byte.saturating_sub(line_start).min(line_len);
                if rel_start < rel_end {
                    bucket.push(RawLineSpan {
                        start: rel_start,
                        end: rel_end,
                        node_len,
                        pattern_index: m.pattern_index,
                        order,
                        style_id,
                    });
                }
            }
            order = order.saturating_add(1);
        }
    }

    // 2. Flatten each line into strictly sorted, non-overlapping spans via sweep-line heap.
    let mut line_highlights: Vec<_> = raw_per_line
        .into_iter()
        .map(resolve_line_spans)
        .collect();

    crate::captures::classify_brackets(rope, &mut line_highlights);

    // 3. Extract multi-line fold ranges and document outline symbol breadcrumbs.
    let mut folds = Vec::new();
    let mut symbols = Vec::new();
    outline::extract_folds_and_symbols(root, language, rope, &mut folds, &mut symbols);

    SyntaxSnapshot {
        buffer_id,
        version,
        language,
        line_highlights,
        folds,
        symbols,
    }
}

/// Resolves arbitrary overlapping intervals on a single line in `O(K log K)` time.
///
/// Precedence: narrower AST node wins (e.g. escape inside string, `@none` inside code fence);
/// on identical width, later query pattern wins (e.g. `@function` / `@keyword.control` over
/// generic `@variable` / `@keyword`).
fn resolve_line_spans(mut raw: Vec<RawLineSpan>) -> Vec<HighlightSpan> {
    if raw.is_empty() {
        return Vec::new();
    }
    raw.sort_by_key(|s| (s.start, s.end, s.order));

    let mut events: Vec<usize> = Vec::with_capacity(raw.len() * 2);
    for span in &raw {
        events.push(span.start);
        events.push(span.end);
    }
    events.sort_unstable();
    events.dedup();

    // Max-heap key: (Reverse(node_len), pattern_index, order, end, style_id_raw)
    let mut active: BinaryHeap<(Reverse<usize>, usize, usize, usize, u16)> = BinaryHeap::new();
    let mut out: Vec<HighlightSpan> = Vec::new();
    let mut raw_idx = 0_usize;

    for pair in events.windows(2) {
        let seg_start = pair[0];
        let seg_end = pair[1];
        if seg_start >= seg_end {
            continue;
        }
        while raw_idx < raw.len() && raw[raw_idx].start <= seg_start {
            let s = raw[raw_idx];
            if s.end > seg_start {
                active.push((
                    Reverse(s.node_len),
                    s.pattern_index,
                    s.order,
                    s.end,
                    s.style_id.0,
                ));
            }
            raw_idx += 1;
        }
        while let Some(&(_, _, _, end, _)) = active.peek() {
            if end <= seg_start {
                active.pop();
            } else {
                break;
            }
        }
        let Some(&(_, _, _, _, style_raw)) = active.peek() else {
            continue;
        };
        if style_raw == 0 {
            continue;
        }
        let style_id = CaptureStyleId(style_raw);
        if let Some(last) = out.last_mut()
            && last.byte_range.end == seg_start
            && last.style_id == style_id
        {
            last.byte_range.end = seg_end;
        } else {
            out.push(HighlightSpan {
                byte_range: seg_start..seg_end,
                style_id,
                bracket_class: None,
            });
        }
    }

    out
}
