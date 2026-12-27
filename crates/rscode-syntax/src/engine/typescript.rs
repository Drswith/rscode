//! TypeScript.tmLanguage.json scope inheritance and simple lexical bindings.
//! tokenClassificationRegistry.ts maps readonly variables to variable.other.constant.

use std::collections::HashMap;

use ropey::{Rope, RopeSlice};
use tree_sitter::Node;

use crate::CaptureStyleId;

#[derive(Default)]
pub(super) struct Bindings<'a>(HashMap<(usize, RopeSlice<'a>), CaptureStyleId>);

impl<'a> Bindings<'a> {
    // The generic (identifier) capture visits declarations before their later uses.
    // More specific captures (e.g. a function assigned to a const) still win the sweep.
    pub(super) fn resolve(
        &mut self,
        node: Node<'_>,
        rope: &'a Rope,
        style: CaptureStyleId,
    ) -> CaptureStyleId {
        let Some(parent) = node.parent() else {
            return style;
        };
        let ancestors = std::iter::successors(Some(parent), |n| n.parent());
        if style == CaptureStyleId(26) {
            for parent in ancestors {
                match parent.kind() {
                    "template_substitution" => return CaptureStyleId::EMBEDDED_PUNCTUATION,
                    "statement_block" => return CaptureStyleId::BLOCK_PUNCTUATION,
                    _ => {}
                }
            }
            return style;
        }
        if node.kind() != "identifier" {
            return style;
        }
        // shortcut: resolve direct names in source order until semantic tokens supply full bindings.
        let name = rope.byte_slice(node.byte_range());
        let binding = match parent.kind() {
            "variable_declarator" if parent.child_by_field_name("name") == Some(node) => {
                let is_const = parent
                    .parent()
                    .and_then(|d| d.child_by_field_name("kind"))
                    .is_some_and(|kind| kind.kind() == "const");
                let scope = ancestors.clone().find(|n| {
                    matches!(
                        n.kind(),
                        "program" | "statement_block" | "for_statement" | "switch_body"
                    )
                });
                scope.map(|n| (n, if is_const { CaptureStyleId(10) } else { style }))
            }
            "required_parameter" | "optional_parameter"
                if parent.child_by_field_name("pattern") == Some(node) =>
            {
                // Bind to the owner of formal_parameters, including type-only signatures.
                parent
                    .parent()
                    .and_then(|params| params.parent())
                    .map(|n| (n, CaptureStyleId(22)))
            }
            "arrow_function" if parent.child_by_field_name("parameter") == Some(node) => {
                Some((parent, CaptureStyleId(22)))
            }
            "catch_clause" if parent.child_by_field_name("parameter") == Some(node) => {
                Some((parent, style))
            }
            _ => None,
        };
        if let Some((scope, id)) = binding {
            self.0.insert((scope.id(), name), id);
            return id;
        }
        for scope in ancestors {
            if let Some(&id) = self.0.get(&(scope.id(), name)) {
                return id;
            }
        }
        style
    }
}

#[test]
fn arrows_in_expressions_and_type_signatures_share_the_textmate_storage_scope() {
    use crate::{LanguageId, SyntaxEngine, textmate_scope_to_capture_style_id};
    use rscode_core::BufferId;

    let source = Rope::from_str(
        "const f = (x: number) => x;\ntype F = (x: number) => number;\ntype C = new () => F;",
    );
    let storage = textmate_scope_to_capture_style_id("storage.type.function.arrow.ts");
    assert_eq!(storage, CaptureStyleId(2));
    for language in [LanguageId::TypeScript, LanguageId::Tsx] {
        let snap = SyntaxEngine::new().parse_full(BufferId(1), 1, language, &source);
        for (i, line) in source.lines().enumerate() {
            let arrow = snap.line_highlights[i]
                .iter()
                .find(|s| line.byte_slice(s.byte_range.clone()) == "=>");
            assert_eq!(
                arrow.map(|s| s.style_id),
                Some(storage),
                "{language:?}: {line}"
            );
        }
    }
}

#[test]
fn annotation_and_template_tokens_keep_their_own_scopes() {
    use crate::{LanguageId, SyntaxEngine};
    use rscode_core::BufferId;

    let source = "export interface Entry { title: string; count: number; }\n\
        function format(x: Entry): string {\n\
        const msg = `Hi, ${x.title}!`;\n\
        { let msg = 1; use(msg); }\n\
        return msg;\n}";
    for language in [LanguageId::TypeScript, LanguageId::Tsx] {
        let snap =
            SyntaxEngine::new().parse_full(BufferId(1), 1, language, &Rope::from_str(source));
        let tokens = |i: usize| {
            let line = source.lines().nth(i).unwrap();
            snap.line_highlights[i]
                .iter()
                .map(|s| (&line[s.byte_range.clone()], s.style_id.0))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tokens(0),
            [
                ("export", 3),
                ("interface", 2),
                ("Entry", 16),
                ("{", 26),
                ("title", 23),
                (":", 4),
                ("string", 15),
                (";", 26),
                ("count", 23),
                (":", 4),
                ("number", 15),
                (";", 26),
                ("}", 26),
            ]
        );
        assert_eq!(
            tokens(1),
            [
                ("function", 2),
                ("format", 11),
                ("(", 26),
                ("x", 22),
                (":", 4),
                ("Entry", 14),
                (")", 26),
                (":", 4),
                ("string", 15),
                ("{", 34),
            ]
        );
        assert_eq!(
            tokens(2),
            [
                ("const", 2),
                ("msg", 10),
                ("=", 4),
                ("`Hi, ", 5),
                ("${", 33),
                ("x", 22),
                (".", 35),
                ("title", 23),
                ("}", 33),
                ("!`", 5),
                (";", 34),
            ]
        );
        assert_eq!(tokens(3).iter().filter(|t| **t == ("msg", 21)).count(), 2);
        assert_eq!(tokens(4), [("return", 3), ("msg", 10), (";", 34)]);
    }
}
