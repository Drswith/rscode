//! Offline import for scripts/rokartur. Parse the pinned workbench tests without
//! compiling them. Emit only literal identifiers, never code or fixture contents.
#![forbid(unsafe_code)]

use std::{collections::BTreeSet, error::Error, fs, path::PathBuf};
use tree_sitter::{Node, Parser};

const INDEX: &str = include_str!("../../../scripts/rokartur/behavior-index.tsv");

fn identifiers(node: Node<'_>, src: &str, found: &mut BTreeSet<String>) {
    match node.kind() {
        "string_literal" | "raw_string_literal" => {
            let text = &src[node.byte_range()];
            // Strip Rust delimiters before reading quoted keys inside JSON/JSONC.
            let inner = &text[text.find('"').unwrap() + 1..text.rfind('"').unwrap()];
            let unescaped = serde_json::from_str::<String>(text).ok();
            let content = unescaped.as_deref().unwrap_or(inner);
            for key in std::iter::once(content).chain(content.split('"').skip(1).step_by(2)) {
                if key.contains('.')
                    && key.len() < 128
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    found.insert(key.to_owned());
                }
            }
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                identifiers(child, src, found);
            }
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("missing source checkout")?,
    )
    .join("native/crates/app/src/workbench");
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_rust::LANGUAGE.into())?;
    let mut current = "";
    let mut tree = None;
    let mut src = String::new();
    let mut inputs = Vec::new();
    for row in INDEX.lines() {
        let [path, line, _, name]: [&str; 4] = row
            .split('\t')
            .collect::<Vec<_>>()
            .try_into()
            .expect("index row");
        if current != path {
            src = fs::read_to_string(root.join(path))?;
            tree = parser.parse(&src, None);
            current = path;
        }
        let start = line.parse::<usize>()? - 1;
        let offset = src.lines().take(start).map(|s| s.len() + 1).sum::<usize>();
        let attr = offset + src[offset..].find("#[").ok_or("missing attribute")?;
        let mut node = tree
            .as_ref()
            .unwrap()
            .root_node()
            .named_descendant_for_byte_range(attr, attr + 1)
            .ok_or_else(|| format!("missing syntax at {row}"))?;
        while node.kind() != "attribute_item" {
            node = node
                .parent()
                .ok_or_else(|| format!("missing attribute at {row}"))?;
        }
        while node.kind() != "function_item" {
            node = node
                .next_named_sibling()
                .ok_or_else(|| format!("missing function at {row}"))?;
        }
        assert_eq!(
            &src[node.child_by_field_name("name").unwrap().byte_range()],
            name,
            "{row}"
        );
        let mut found = BTreeSet::new();
        identifiers(node.child_by_field_name("body").unwrap(), &src, &mut found);
        inputs.push(serde_json::to_string(&found)?);
    }
    assert_eq!(inputs.len(), 2737);
    println!("[\n{}\n]", inputs.join(",\n"));
    Ok(())
}

#[test]
fn strings_exclude_comments_and_non_identifier_text() {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    let src = r##"fn case(){ run("editor.action.a"); // "comment.only"
        let o = r#"{"editor.tabSize": 2}"#; desc("x. y");
        let settings = "{\"window.title\": \"X\"}"; }"##;
    let mut found = BTreeSet::new();
    identifiers(
        parser.parse(src, None).unwrap().root_node(),
        src,
        &mut found,
    );
    assert_eq!(
        found,
        BTreeSet::from([
            "editor.action.a".into(),
            "editor.tabSize".into(),
            "window.title".into()
        ])
    );
}
