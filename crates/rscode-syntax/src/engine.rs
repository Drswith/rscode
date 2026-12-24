//! Zero-full-string `Rope` Tree-sitter parser, highlight bucketer, fold & symbol extractor.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use ropey::Rope;
use rscode_core::{BufferId, TextPoint};
use streaming_iterator::StreamingIterator;
use tree_sitter::{InputEdit, Node, Parser, Point, QueryCursor, TextProvider, Tree};

use crate::languages::compiled_language;
use crate::{CaptureStyleId, FoldRange, HighlightSpan, LanguageId, SymbolBreadcrumb, SyntaxSnapshot};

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
    let line_highlights = raw_per_line
        .into_iter()
        .map(resolve_line_spans)
        .collect();

    // 3. Extract multi-line fold ranges and document outline symbol breadcrumbs.
    let mut folds = Vec::new();
    let mut symbols = Vec::new();
    extract_folds_and_symbols(root, language, rope, &mut folds, &mut symbols);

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
            });
        }
    }

    out
}

fn slice_rope_text(rope: &Rope, start_byte: usize, end_byte: usize, max_bytes: usize) -> String {
    let total = rope.len_bytes();
    let start = start_byte.min(total);
    let end = end_byte.min(total).min(start.saturating_add(max_bytes));
    if start >= end {
        return String::new();
    }
    let start_char = rope.byte_to_char(start);
    let mut end_char = rope.byte_to_char(end);
    // Avoid splitting a multi-byte UTF-8 character that straddles `start + max_bytes`.
    if end < end_byte.min(total) && rope.char_to_byte(end_char) > end {
        end_char = end_char.saturating_sub(1);
    }
    if start_char >= end_char {
        return String::new();
    }
    rope.slice(start_char..end_char).to_string()
}

fn is_foldable_node(lang: LanguageId, kind: &str) -> bool {
    match lang {
        LanguageId::PlainText => false,
        LanguageId::Rust => matches!(
            kind,
            "block"
                | "declaration_list"
                | "field_declaration_list"
                | "enum_variant_list"
                | "match_block"
                | "use_list"
                | "token_tree"
                | "macro_definition"
        ),
        LanguageId::TypeScript | LanguageId::Tsx | LanguageId::JavaScript => matches!(
            kind,
            "statement_block"
                | "class_body"
                | "interface_body"
                | "enum_body"
                | "object"
                | "object_type"
                | "array"
                | "switch_body"
                | "jsx_element"
        ),
        LanguageId::Json => matches!(kind, "object" | "array"),
        LanguageId::Toml => matches!(kind, "table" | "table_array_element" | "array" | "inline_table"),
        LanguageId::Markdown => matches!(
            kind,
            "section" | "fenced_code_block" | "block_quote" | "list" | "indented_code_block"
        ),
        LanguageId::Python => matches!(
            kind,
            "block" | "dictionary" | "list" | "set" | "tuple" | "parenthesized_expression"
        ),
        LanguageId::Bash => matches!(
            kind,
            "compound_statement"
                | "subshell"
                | "do_group"
                | "if_statement"
                | "case_statement"
                | "function_definition"
        ),
        LanguageId::Css => matches!(kind, "block" | "declaration_list"),
        LanguageId::Html => matches!(kind, "element" | "script_element" | "style_element"),
    }
}

fn extract_symbol(
    node: Node<'_>,
    lang: LanguageId,
    rope: &Rope,
    parent_kinds: &[&str],
) -> Option<SymbolBreadcrumb> {
    let kind = node.kind();
    let in_type_body = parent_kinds
        .iter()
        .any(|k| matches!(*k, "impl_item" | "trait_item" | "class_body" | "class_definition"));

    let (codicon, raw_name) = match lang {
        LanguageId::PlainText => return None,
        LanguageId::Rust => match kind {
            "function_item" | "function_signature_item" => {
                let name = node.child_by_field_name("name")?;
                let icon = if in_type_body {
                    "symbol-method"
                } else {
                    "symbol-function"
                };
                (icon, node_text(name, rope))
            }
            "struct_item" => ("symbol-struct", node_text(node.child_by_field_name("name")?, rope)),
            "enum_item" => ("symbol-enum", node_text(node.child_by_field_name("name")?, rope)),
            "trait_item" => (
                "symbol-interface",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "impl_item" => (
                "symbol-struct",
                format!("impl {}", node_text(node.child_by_field_name("type")?, rope)),
            ),
            "mod_item" => (
                "symbol-namespace",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "const_item" | "static_item" => (
                "symbol-constant",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            _ => return None,
        },
        LanguageId::TypeScript | LanguageId::Tsx | LanguageId::JavaScript => match kind {
            "function_declaration" | "generator_function_declaration" => (
                "symbol-function",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "method_definition" => (
                "symbol-method",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "class_declaration" => (
                "symbol-struct",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "interface_declaration" | "type_alias_declaration" => (
                "symbol-interface",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "enum_declaration" => (
                "symbol-enum",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            "lexical_declaration" | "variable_declaration" => {
                // Capture `const foo = () => {}` / `const foo = function() {}`
                let mut w = node.walk();
                let mut found = None;
                for child in node.children(&mut w) {
                    if child.kind() == "variable_declarator"
                        && let Some(val) = child.child_by_field_name("value")
                        && matches!(val.kind(), "arrow_function" | "function_expression")
                        && let Some(name) = child.child_by_field_name("name")
                    {
                        found = Some(("symbol-function", node_text(name, rope)));
                        break;
                    }
                }
                found?
            }
            _ => return None,
        },
        LanguageId::Json => match kind {
            "pair" => {
                let key = node.child_by_field_name("key")?;
                let text = node_text(key, rope);
                let trimmed = text.trim_matches('"').to_owned();
                if trimmed.is_empty() {
                    return None;
                }
                ("symbol-property", trimmed)
            }
            _ => return None,
        },
        LanguageId::Toml => match kind {
            "table" | "table_array_element" => {
                let mut w = node.walk();
                let header = node.children(&mut w).find(|c| {
                    matches!(c.kind(), "bare_key" | "quoted_key" | "dotted_key")
                })?;
                ("symbol-namespace", node_text(header, rope))
            }
            "pair" => {
                let mut w = node.walk();
                let key = node.children(&mut w).find(|c| {
                    matches!(c.kind(), "bare_key" | "quoted_key" | "dotted_key")
                })?;
                ("symbol-property", node_text(key, rope))
            }
            _ => return None,
        },
        LanguageId::Markdown => match kind {
            "atx_heading" | "setext_heading" => {
                let mut w = node.walk();
                let inline = node
                    .children(&mut w)
                    .find(|c| matches!(c.kind(), "inline" | "paragraph"))?;
                let text = node_text(inline, rope);
                let trimmed = text.trim().to_owned();
                if trimmed.is_empty() {
                    return None;
                }
                ("symbol-namespace", trimmed)
            }
            _ => return None,
        },
        LanguageId::Python => match kind {
            "function_definition" => {
                let icon = if in_type_body {
                    "symbol-method"
                } else {
                    "symbol-function"
                };
                (icon, node_text(node.child_by_field_name("name")?, rope))
            }
            "class_definition" => (
                "symbol-struct",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            _ => return None,
        },
        LanguageId::Bash => match kind {
            "function_definition" => (
                "symbol-function",
                node_text(node.child_by_field_name("name")?, rope),
            ),
            _ => return None,
        },
        LanguageId::Css => match kind {
            "rule_set" => {
                let mut w = node.walk();
                let selectors = node.children(&mut w).find(|c| c.kind() == "selectors")?;
                let text = first_line_trimmed(&node_text(selectors, rope));
                if text.is_empty() {
                    return None;
                }
                ("symbol-namespace", text)
            }
            "declaration" => {
                let mut w = node.walk();
                let prop = node
                    .children(&mut w)
                    .find(|c| c.kind() == "property_name")?;
                ("symbol-property", node_text(prop, rope))
            }
            _ => return None,
        },
        LanguageId::Html => match kind {
            "element" => {
                let mut w = node.walk();
                let start = node.children(&mut w).find(|c| c.kind() == "start_tag")?;
                let mut sw = start.walk();
                let tag = start.children(&mut sw).find(|c| c.kind() == "tag_name")?;
                ("symbol-namespace", node_text(tag, rope))
            }
            _ => return None,
        },
    };

    let name = first_line_trimmed(&raw_name);
    if name.is_empty() {
        return None;
    }
    let start_line = node.start_position().row as u32;
    let end_line = node.end_position().row.max(node.start_position().row) as u32;
    Some(SymbolBreadcrumb {
        name,
        kind_codicon: codicon,
        line_range: start_line..=end_line,
    })
}

fn node_text(node: Node<'_>, rope: &Rope) -> String {
    slice_rope_text(rope, node.start_byte(), node.end_byte(), 128)
}

fn first_line_trimmed(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_owned()
}

fn extract_folds_and_symbols(
    root: Node<'_>,
    lang: LanguageId,
    rope: &Rope,
    folds: &mut Vec<FoldRange>,
    symbols: &mut Vec<SymbolBreadcrumb>,
) {
    let mut cursor = root.walk();
    let mut parent_kinds: Vec<&str> = Vec::new();
    let mut visited_root = false;

    loop {
        let node = cursor.node();
        if !visited_root {
            visited_root = true;
        }
        let kind = node.kind();

        if is_foldable_node(lang, kind) {
            let start_line = node.start_position().row as u32;
            let end_line = node.end_position().row as u32;
            if end_line > start_line {
                folds.push(FoldRange {
                    start_line,
                    end_line,
                });
            }
        }

        if let Some(sym) = extract_symbol(node, lang, rope, &parent_kinds) {
            symbols.push(sym);
        }

        if cursor.goto_first_child() {
            parent_kinds.push(kind);
            continue;
        }

        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                folds.sort_by_key(|f| (f.start_line, f.end_line));
                folds.dedup();
                return;
            }
            parent_kinds.pop();
        }
    }
}
