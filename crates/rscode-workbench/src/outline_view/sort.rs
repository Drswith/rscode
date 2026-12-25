//! Sorting (`Position` | `Name` | `Category`) and recursive filtering for `Outline` symbols
//! (`ADR-0005` Decision F, `DRS-328`).

use std::cmp::Ordering;

use super::tree::OutlineNode;

/// Ordering mode for the `Outline` pane `Sort By` toolbar menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutlineSortMode {
    /// Document source position (default).
    #[default]
    Position,
    /// Case-insensitive alphabetical order.
    Name,
    /// Grouped by symbol category (modules, types, traits, methods, fields, constants, vars).
    Category,
}

impl OutlineSortMode {
    /// Display label in the `Sort By` dropdown menu.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Position => "Position",
            Self::Name => "Name",
            Self::Category => "Category",
        }
    }
}

/// Deterministic category rank used by [`OutlineSortMode::Category`].
#[must_use]
pub fn symbol_category_rank(kind_codicon: &str) -> u8 {
    match kind_codicon {
        "symbol-namespace" | "symbol-module" => 0,
        "symbol-class" => 1,
        "symbol-struct" => 2,
        "symbol-interface" => 3,
        "symbol-enum" => 4,
        "symbol-type-parameter" => 5,
        "symbol-constructor" => 6,
        "symbol-method" => 7,
        "symbol-function" => 8,
        "symbol-property" => 9,
        "symbol-field" => 10,
        "symbol-enum-member" => 11,
        "symbol-constant" => 12,
        "symbol-variable" => 13,
        _ => 14,
    }
}

fn cmp_name_ci(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().flat_map(char::to_lowercase);
    let mut bi = b.chars().flat_map(char::to_lowercase);
    loop {
        match (ai.next(), bi.next()) {
            (Some(ca), Some(cb)) => match ca.cmp(&cb) {
                Ordering::Equal => continue,
                ord => return ord,
            },
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (None, None) => return a.cmp(b),
        }
    }
}

/// Recursively sorts every sibling slice in `nodes` according to `mode`.
pub fn sort_outline_nodes(nodes: &mut [OutlineNode], mode: OutlineSortMode) {
    for node in nodes.iter_mut() {
        if !node.children.is_empty() {
            sort_outline_nodes(&mut node.children, mode);
        }
    }
    nodes.sort_by(|a, b| match mode {
        OutlineSortMode::Position => a
            .start_line
            .cmp(&b.start_line)
            .then_with(|| cmp_name_ci(&a.name, &b.name)),
        OutlineSortMode::Name => cmp_name_ci(&a.name, &b.name)
            .then_with(|| a.start_line.cmp(&b.start_line)),
        OutlineSortMode::Category => symbol_category_rank(a.kind_codicon)
            .cmp(&symbol_category_rank(b.kind_codicon))
            .then_with(|| cmp_name_ci(&a.name, &b.name))
            .then_with(|| a.start_line.cmp(&b.start_line)),
    });
}

/// Recursively filters `nodes` by case-insensitive substring `query`.
///
/// Parent nodes are kept if their own name matches OR any descendant matches.
#[must_use]
pub fn filter_outline_nodes(nodes: &[OutlineNode], query: &str) -> Vec<OutlineNode> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return nodes.to_vec();
    }
    let needle = trimmed.to_lowercase();
    filter_inner(nodes, &needle)
}

fn filter_inner(nodes: &[OutlineNode], needle: &str) -> Vec<OutlineNode> {
    let mut out = Vec::new();
    for node in nodes {
        let name_matches = node.name.to_lowercase().contains(needle);
        let filtered_children = if name_matches {
            node.children.clone()
        } else {
            filter_inner(&node.children, needle)
        };
        if name_matches || !filtered_children.is_empty() {
            let mut copy = node.clone();
            copy.children = filtered_children;
            out.push(copy);
        }
    }
    out
}
