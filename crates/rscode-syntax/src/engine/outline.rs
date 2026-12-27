use ropey::Rope;
use tree_sitter::Node;

use crate::{FoldRange, LanguageId, SymbolBreadcrumb};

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

pub(super) fn extract_folds_and_symbols(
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
