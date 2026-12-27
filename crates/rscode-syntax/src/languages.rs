//! Built-in native Tree-sitter grammar registry and validated highlight queries.

use std::sync::OnceLock;

use tree_sitter::{Language, Query};

use crate::LanguageId;
use crate::captures::capture_style_id_for_name;
use crate::CaptureStyleId;

/// Compiled Tree-sitter language grammar, highlight query, and pre-mapped capture IDs.
pub(crate) struct CompiledLanguage {
    pub language: Language,
    pub highlight_query: Query,
    pub capture_styles: Vec<CaptureStyleId>,
}

const RUST_EXTRA_HIGHLIGHTS: &str = r#"
[
  "if"
  "else"
  "match"
  "for"
  "while"
  "loop"
  "return"
  "break"
  "continue"
  "await"
  "async"
  "in"
  "as"
  "use"
] @keyword.control

(struct_item name: (type_identifier) @type.struct)
(enum_item name: (type_identifier) @type.enum)
(trait_item name: (type_identifier) @type.interface)
(mod_item name: (identifier) @namespace)
"#;

const JS_EXTRA_HIGHLIGHTS: &str = r#"
[
  "if"
  "else"
  "switch"
  "case"
  "default"
  "for"
  "while"
  "do"
  "return"
  "break"
  "continue"
  "try"
  "catch"
  "finally"
  "throw"
  "await"
  "async"
  "yield"
  "import"
  "export"
  "from"
] @keyword.control

(class_declaration name: (identifier) @type.struct)
"#;

const TS_EXTRA_HIGHLIGHTS: &str = r#"
[
  "if"
  "else"
  "switch"
  "case"
  "default"
  "for"
  "while"
  "do"
  "return"
  "break"
  "continue"
  "try"
  "catch"
  "finally"
  "throw"
  "await"
  "async"
  "yield"
  "import"
  "export"
  "from"
] @keyword.control

; typescript-basics/syntaxes/TypeScript.tmLanguage.json
(type_annotation ":" @keyword.operator.type.annotation)
; storage.type.function.arrow.ts covers both expressions and type signatures.
"=>" @keyword.storage
(interface_declaration name: (type_identifier) @type.interface)
(enum_declaration name: (identifier) @type.enum)
(class_declaration name: (type_identifier) @type.struct)
"#;

const PYTHON_EXTRA_HIGHLIGHTS: &str = r#"
[
  "if"
  "elif"
  "else"
  "for"
  "while"
  "return"
  "break"
  "continue"
  "try"
  "except"
  "finally"
  "raise"
  "with"
  "yield"
  "await"
  "async"
  "import"
  "from"
  "pass"
] @keyword.control

(class_definition name: (identifier) @type.struct)
"#;

const BASH_EXTRA_HIGHLIGHTS: &str = r#"
[
  "if"
  "then"
  "elif"
  "else"
  "fi"
  "for"
  "while"
  "until"
  "do"
  "done"
  "case"
  "esac"
  "in"
] @keyword.control
"#;

/// Returns the raw Tree-sitter `Language` and combined highlight query source for a language.
pub(crate) fn raw_language_and_query(lang: LanguageId) -> Option<(Language, String)> {
    let pair = match lang {
        LanguageId::PlainText => return None,
        LanguageId::Rust => {
            let mut q = String::with_capacity(
                tree_sitter_rust::HIGHLIGHTS_QUERY.len() + RUST_EXTRA_HIGHLIGHTS.len() + 1,
            );
            q.push_str(tree_sitter_rust::HIGHLIGHTS_QUERY);
            q.push('\n');
            q.push_str(RUST_EXTRA_HIGHLIGHTS);
            (tree_sitter_rust::LANGUAGE.into(), q)
        }
        LanguageId::JavaScript => {
            let mut q = String::with_capacity(
                tree_sitter_javascript::HIGHLIGHT_QUERY.len()
                    + tree_sitter_javascript::JSX_HIGHLIGHT_QUERY.len()
                    + JS_EXTRA_HIGHLIGHTS.len()
                    + 2,
            );
            q.push_str(tree_sitter_javascript::HIGHLIGHT_QUERY);
            q.push('\n');
            q.push_str(tree_sitter_javascript::JSX_HIGHLIGHT_QUERY);
            q.push('\n');
            q.push_str(JS_EXTRA_HIGHLIGHTS);
            (tree_sitter_javascript::LANGUAGE.into(), q)
        }
        LanguageId::TypeScript => {
            let mut q = String::with_capacity(
                tree_sitter_javascript::HIGHLIGHT_QUERY.len()
                    + tree_sitter_typescript::HIGHLIGHTS_QUERY.len()
                    + TS_EXTRA_HIGHLIGHTS.len()
                    + 2,
            );
            q.push_str(tree_sitter_javascript::HIGHLIGHT_QUERY);
            q.push('\n');
            q.push_str(tree_sitter_typescript::HIGHLIGHTS_QUERY);
            q.push('\n');
            q.push_str(TS_EXTRA_HIGHLIGHTS);
            (tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), q)
        }
        LanguageId::Tsx => {
            let mut q = String::with_capacity(
                tree_sitter_javascript::HIGHLIGHT_QUERY.len()
                    + tree_sitter_javascript::JSX_HIGHLIGHT_QUERY.len()
                    + tree_sitter_typescript::HIGHLIGHTS_QUERY.len()
                    + TS_EXTRA_HIGHLIGHTS.len()
                    + 3,
            );
            q.push_str(tree_sitter_javascript::HIGHLIGHT_QUERY);
            q.push('\n');
            q.push_str(tree_sitter_javascript::JSX_HIGHLIGHT_QUERY);
            q.push('\n');
            q.push_str(tree_sitter_typescript::HIGHLIGHTS_QUERY);
            q.push('\n');
            q.push_str(TS_EXTRA_HIGHLIGHTS);
            (tree_sitter_typescript::LANGUAGE_TSX.into(), q)
        }
        LanguageId::Json => (
            tree_sitter_json::LANGUAGE.into(),
            tree_sitter_json::HIGHLIGHTS_QUERY.to_owned(),
        ),
        LanguageId::Toml => (
            tree_sitter_toml_ng::LANGUAGE.into(),
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY.to_owned(),
        ),
        LanguageId::Markdown => (
            tree_sitter_md::LANGUAGE.into(),
            tree_sitter_md::HIGHLIGHT_QUERY_BLOCK.to_owned(),
        ),
        LanguageId::Python => {
            let mut q = String::with_capacity(
                tree_sitter_python::HIGHLIGHTS_QUERY.len() + PYTHON_EXTRA_HIGHLIGHTS.len() + 1,
            );
            q.push_str(tree_sitter_python::HIGHLIGHTS_QUERY);
            q.push('\n');
            q.push_str(PYTHON_EXTRA_HIGHLIGHTS);
            (tree_sitter_python::LANGUAGE.into(), q)
        }
        LanguageId::Bash => {
            let mut q = String::with_capacity(
                tree_sitter_bash::HIGHLIGHT_QUERY.len() + BASH_EXTRA_HIGHLIGHTS.len() + 1,
            );
            q.push_str(tree_sitter_bash::HIGHLIGHT_QUERY);
            q.push('\n');
            q.push_str(BASH_EXTRA_HIGHLIGHTS);
            (tree_sitter_bash::LANGUAGE.into(), q)
        }
        LanguageId::Css => (
            tree_sitter_css::LANGUAGE.into(),
            tree_sitter_css::HIGHLIGHTS_QUERY.to_owned(),
        ),
        LanguageId::Html => (
            tree_sitter_html::LANGUAGE.into(),
            tree_sitter_html::HIGHLIGHTS_QUERY.to_owned(),
        ),
    };
    Some(pair)
}

fn compile(lang: LanguageId) -> Result<CompiledLanguage, tree_sitter::QueryError> {
    let (language, query_src) =
        raw_language_and_query(lang).expect("compile called only for non-plain languages");
    let highlight_query = Query::new(&language, &query_src)?;
    let capture_styles = highlight_query
        .capture_names()
        .iter()
        .map(|name| {
            // JS/TS use punctuation.special for the two template_substitution delimiters.
            if *name == "punctuation.special"
                && matches!(lang, LanguageId::JavaScript | LanguageId::TypeScript | LanguageId::Tsx)
            {
                capture_style_id_for_name("punctuation.definition.template-expression")
            } else {
                capture_style_id_for_name(name)
            }
        })
        .collect();
    Ok(CompiledLanguage {
        language,
        highlight_query,
        capture_styles,
    })
}

/// Returns the cached compiled grammar and highlight query for `lang`, or `None` for `PlainText`.
pub(crate) fn compiled_language(lang: LanguageId) -> Option<&'static CompiledLanguage> {
    static RUST: OnceLock<CompiledLanguage> = OnceLock::new();
    static TYPESCRIPT: OnceLock<CompiledLanguage> = OnceLock::new();
    static TSX: OnceLock<CompiledLanguage> = OnceLock::new();
    static JAVASCRIPT: OnceLock<CompiledLanguage> = OnceLock::new();
    static JSON: OnceLock<CompiledLanguage> = OnceLock::new();
    static TOML: OnceLock<CompiledLanguage> = OnceLock::new();
    static MARKDOWN: OnceLock<CompiledLanguage> = OnceLock::new();
    static PYTHON: OnceLock<CompiledLanguage> = OnceLock::new();
    static BASH: OnceLock<CompiledLanguage> = OnceLock::new();
    static CSS: OnceLock<CompiledLanguage> = OnceLock::new();
    static HTML: OnceLock<CompiledLanguage> = OnceLock::new();

    let slot = match lang {
        LanguageId::PlainText => return None,
        LanguageId::Rust => &RUST,
        LanguageId::TypeScript => &TYPESCRIPT,
        LanguageId::Tsx => &TSX,
        LanguageId::JavaScript => &JAVASCRIPT,
        LanguageId::Json => &JSON,
        LanguageId::Toml => &TOML,
        LanguageId::Markdown => &MARKDOWN,
        LanguageId::Python => &PYTHON,
        LanguageId::Bash => &BASH,
        LanguageId::Css => &CSS,
        LanguageId::Html => &HTML,
    };

    Some(slot.get_or_init(|| {
        compile(lang).unwrap_or_else(|err| {
            panic!("built-in highlight query for {lang:?} failed to compile: {err}")
        })
    }))
}

#[cfg(test)]
pub(crate) fn compile_for_test(lang: LanguageId) -> Result<CompiledLanguage, tree_sitter::QueryError> {
    compile(lang)
}
