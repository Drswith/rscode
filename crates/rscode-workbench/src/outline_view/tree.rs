//! Hierarchical symbol tree construction fusing LSP `documentSymbol`, `tree-sitter`
//! breadcrumbs, and seeded outline symbols (`ADR-0005` Decision F, `DRS-328`).

use std::collections::HashSet;

use lsp_types::{DocumentSymbol, SymbolKind};
use rscode_syntax::SymbolBreadcrumb;

use crate::editor_groups::OutlineSymbol;

/// Nested symbol node backing the enhanced `Outline` tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineNode {
    /// Stable per-document symbol key derived from `(parent_key, name, start_line, kind_codicon)`.
    pub id: u64,
    /// Display symbol identifier.
    pub name: String,
    /// Codicon name (e.g. `"symbol-struct"`, `"symbol-function"`).
    pub kind_codicon: &'static str,
    /// 1-based starting line in the document.
    pub start_line: u32,
    /// 1-based inclusive ending line in the document.
    pub end_line: u32,
    /// Optional detail snippet (signature / type).
    pub detail: Option<String>,
    /// Nested child symbols (e.g. methods inside `impl` / `class`, fields inside `struct`).
    pub children: Vec<OutlineNode>,
}

/// Flattened display row cached inside `OutlineViewState` for zero-alloc steady frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineDisplayRow {
    /// Stable symbol node ID (used for collapse/expand toggles).
    pub id: u64,
    /// Nesting depth (`0` = top level).
    pub depth: u16,
    /// Whether this symbol has at least one child node.
    pub has_children: bool,
    /// Whether this symbol is currently expanded.
    pub is_expanded: bool,
    /// Symbol display name.
    pub name: String,
    /// Codicon name.
    pub kind_codicon: &'static str,
    /// 1-based starting line.
    pub start_line: u32,
    /// 1-based inclusive ending line.
    pub end_line: u32,
}

/// Maps an LSP `SymbolKind` to a VS Code Codicon name.
#[must_use]
pub fn lsp_symbol_kind_codicon(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::MODULE | SymbolKind::NAMESPACE | SymbolKind::PACKAGE => "symbol-namespace",
        SymbolKind::CLASS => "symbol-class",
        SymbolKind::METHOD => "symbol-method",
        SymbolKind::PROPERTY => "symbol-property",
        SymbolKind::FIELD => "symbol-field",
        SymbolKind::CONSTRUCTOR => "symbol-constructor",
        SymbolKind::ENUM => "symbol-enum",
        SymbolKind::INTERFACE => "symbol-interface",
        SymbolKind::FUNCTION => "symbol-function",
        SymbolKind::VARIABLE => "symbol-variable",
        SymbolKind::CONSTANT => "symbol-constant",
        SymbolKind::STRUCT => "symbol-struct",
        SymbolKind::ENUM_MEMBER => "symbol-enum-member",
        SymbolKind::TYPE_PARAMETER => "symbol-type-parameter",
        _ => "symbol-misc",
    }
}

fn stable_symbol_id(parent_id: u64, name: &str, start_line: u32, kind_codicon: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325 ^ parent_id.rotate_left(17);
    for b in name.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash ^= u64::from(start_line);
    hash = hash.wrapping_mul(0x0100_0000_01b3);
    for b in kind_codicon.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Converts hierarchical LSP `DocumentSymbol` entries into [`OutlineNode`] trees.
#[must_use]
pub fn nodes_from_lsp(symbols: &[DocumentSymbol]) -> Vec<OutlineNode> {
    fn convert(sym: &DocumentSymbol, parent_id: u64) -> OutlineNode {
        let kind_codicon = lsp_symbol_kind_codicon(sym.kind);
        let start_line = sym.range.start.line.saturating_add(1);
        let end_line = sym.range.end.line.saturating_add(1).max(start_line);
        let id = stable_symbol_id(parent_id, &sym.name, start_line, kind_codicon);
        let children = sym
            .children
            .as_deref()
            .map(|kids| kids.iter().map(|c| convert(c, id)).collect())
            .unwrap_or_default();
        OutlineNode {
            id,
            name: sym.name.clone(),
            kind_codicon,
            start_line,
            end_line,
            detail: sym.detail.clone(),
            children,
        }
    }
    symbols.iter().map(|s| convert(s, 0)).collect()
}

/// Builds a nested [`OutlineNode`] forest from `tree-sitter` `SymbolBreadcrumb` spans.
///
/// Any symbol whose inclusive line span is contained inside a preceding symbol's span
/// (and either starts strictly later or has a strictly shorter span) becomes its child.
#[must_use]
pub fn nodes_from_syntax(symbols: &[SymbolBreadcrumb]) -> Vec<OutlineNode> {
    let mut sorted: Vec<&SymbolBreadcrumb> = symbols.iter().collect();
    sorted.sort_by_key(|s| {
        let start = *s.line_range.start();
        let end = *s.line_range.end();
        // Outer spans come before inner spans at the same start line.
        (start, std::cmp::Reverse(end), s.name.as_str())
    });

    let mut roots: Vec<OutlineNode> = Vec::new();
    for sym in sorted {
        let start_line = sym.line_range.start().saturating_add(1);
        let end_line = sym.line_range.end().saturating_add(1).max(start_line);
        insert_nested(&mut roots, 0, sym.name.as_str(), sym.kind_codicon, start_line, end_line);
    }
    roots
}

fn insert_nested(
    siblings: &mut Vec<OutlineNode>,
    parent_id: u64,
    name: &str,
    kind_codicon: &'static str,
    start_line: u32,
    end_line: u32,
) {
    if let Some(last) = siblings.last_mut()
        && start_line >= last.start_line
        && end_line <= last.end_line
        && (start_line > last.start_line || end_line < last.end_line || last.name != name)
        && last.end_line > last.start_line
    {
        insert_nested(&mut last.children, last.id, name, kind_codicon, start_line, end_line);
        return;
    }
    let id = stable_symbol_id(parent_id, name, start_line, kind_codicon);
    siblings.push(OutlineNode {
        id,
        name: name.to_owned(),
        kind_codicon,
        start_line,
        end_line,
        detail: None,
        children: Vec::new(),
    });
}

/// Converts flat seeded [`OutlineSymbol`] entries into top-level [`OutlineNode`] entries.
#[must_use]
pub fn nodes_from_seeded(symbols: &[OutlineSymbol]) -> Vec<OutlineNode> {
    symbols
        .iter()
        .map(|s| {
            let line = s.line.max(1);
            OutlineNode {
                id: stable_symbol_id(0, &s.name, line, s.kind_codicon),
                name: s.name.clone(),
                kind_codicon: s.kind_codicon,
                start_line: line,
                end_line: line,
                detail: None,
                children: Vec::new(),
            }
        })
        .collect()
}

/// Fuses hierarchical LSP `documentSymbol` results with `tree-sitter` breadcrumbs
/// (and falls back to seeded outline symbols when both live sources are empty).
///
/// LSP symbols take precedence because they provide full semantic nesting and types;
/// any `tree-sitter` symbol not already covered at the same `(name, start_line)` is merged in.
#[must_use]
pub fn fuse_outline_sources(
    lsp_symbols: Option<&[DocumentSymbol]>,
    syntax_symbols: &[SymbolBreadcrumb],
    seeded_symbols: &[OutlineSymbol],
) -> Vec<OutlineNode> {
    if let Some(lsp) = lsp_symbols
        && !lsp.is_empty()
    {
        let mut nodes = nodes_from_lsp(lsp);
        if !syntax_symbols.is_empty() {
            let mut seen = HashSet::new();
            collect_seen(&nodes, &mut seen);
            for extra in nodes_from_syntax(syntax_symbols) {
                if !seen.contains(&(extra.name.clone(), extra.start_line)) {
                    nodes.push(extra);
                }
            }
        }
        return nodes;
    }
    if !syntax_symbols.is_empty() {
        return nodes_from_syntax(syntax_symbols);
    }
    nodes_from_seeded(seeded_symbols)
}

fn collect_seen(nodes: &[OutlineNode], seen: &mut HashSet<(String, u32)>) {
    for n in nodes {
        seen.insert((n.name.clone(), n.start_line));
        collect_seen(&n.children, seen);
    }
}

/// Flattens a nested [`OutlineNode`] forest into visible [`OutlineDisplayRow`] items,
/// respecting `collapsed` node IDs. When `force_expand` is `true` (active filter), all
/// matching ancestor branches stay expanded.
pub fn flatten_outline_tree(
    nodes: &[OutlineNode],
    collapsed: &HashSet<u64>,
    force_expand: bool,
    out: &mut Vec<OutlineDisplayRow>,
) {
    fn walk(
        nodes: &[OutlineNode],
        depth: u16,
        collapsed: &HashSet<u64>,
        force_expand: bool,
        out: &mut Vec<OutlineDisplayRow>,
    ) {
        for node in nodes {
            let has_children = !node.children.is_empty();
            let is_expanded = force_expand || !collapsed.contains(&node.id);
            out.push(OutlineDisplayRow {
                id: node.id,
                depth,
                has_children,
                is_expanded,
                name: node.name.clone(),
                kind_codicon: node.kind_codicon,
                start_line: node.start_line,
                end_line: node.end_line,
            });
            if has_children && is_expanded {
                walk(&node.children, depth.saturating_add(1), collapsed, force_expand, out);
            }
        }
    }
    out.clear();
    walk(nodes, 0, collapsed, force_expand, out);
}

/// Returns the index inside `rows` of the deepest visible symbol covering 1-based `cursor_line`.
#[must_use]
pub fn find_follow_cursor_row(rows: &[OutlineDisplayRow], cursor_line: u32) -> Option<usize> {
    let mut best: Option<(usize, u32, u16)> = None;
    for (idx, row) in rows.iter().enumerate() {
        if cursor_line >= row.start_line && cursor_line <= row.end_line {
            let span = row.end_line.saturating_sub(row.start_line);
            let is_better = match best {
                None => true,
                Some((_, best_span, best_depth)) => {
                    span < best_span || (span == best_span && row.depth >= best_depth)
                }
            };
            if is_better {
                best = Some((idx, span, row.depth));
            }
        }
    }
    best.map(|(idx, _, _)| idx)
}
