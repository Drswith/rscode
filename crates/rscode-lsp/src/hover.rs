//! Pure-CPU LSP hover Markdown parser backed by `pulldown-cmark` and `rscode-syntax`.
//!
//! Produces structured paragraphs, syntax-highlighted fenced code blocks, and horizontal
//! rules with zero WebView dependency.

use lsp_types::{HoverContents, MarkedString, MarkupContent, MarkupKind};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ropey::Rope;
use rscode_core::BufferId;
use rscode_syntax::{HighlightSpan, LanguageId, SyntaxEngine};

/// Styled inline text fragment inside a hover paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyledTextRun {
    /// Literal UTF-8 text content.
    pub text: String,
    /// Rendered with bold font weight.
    pub bold: bool,
    /// Rendered with italic slant.
    pub italic: bool,
    /// Rendered in monospace inline-code style.
    pub code: bool,
}

/// Pure-CPU block element emitted by [`parse_hover_markdown`] and [`hover_contents_to_blocks`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PureCpuHoverBlock {
    /// Paragraph, heading, or list item composed of styled inline runs.
    Paragraph(Vec<StyledTextRun>),
    /// Syntax-highlighted fenced (or indented) code block.
    CodeFence {
        /// Resolved language used for Tree-sitter highlighting.
        language: LanguageId,
        /// Individual source lines without trailing newlines.
        lines: Vec<String>,
        /// Per-line highlight spans aligned 1:1 with `lines`.
        highlights: Vec<Vec<HighlightSpan>>,
    },
    /// Horizontal divider (`---`).
    Rule,
}

/// Converts an LSP [`HoverContents`] payload into pure-CPU renderable blocks.
pub fn hover_contents_to_blocks(
    contents: &HoverContents,
    default_lang: LanguageId,
    engine: &mut SyntaxEngine,
) -> Vec<PureCpuHoverBlock> {
    match contents {
        HoverContents::Scalar(ms) => marked_string_to_blocks(ms, default_lang, engine),
        HoverContents::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                out.extend(marked_string_to_blocks(item, default_lang, engine));
            }
            out
        }
        HoverContents::Markup(MarkupContent { kind, value }) => match kind {
            MarkupKind::Markdown => parse_hover_markdown(value, default_lang, engine),
            MarkupKind::PlainText => value
                .lines()
                .filter(|line| !line.is_empty())
                .map(|line| {
                    PureCpuHoverBlock::Paragraph(vec![StyledTextRun {
                        text: line.to_owned(),
                        bold: false,
                        italic: false,
                        code: false,
                    }])
                })
                .collect(),
        },
    }
}

fn marked_string_to_blocks(
    ms: &MarkedString,
    default_lang: LanguageId,
    engine: &mut SyntaxEngine,
) -> Vec<PureCpuHoverBlock> {
    match ms {
        MarkedString::String(s) => parse_hover_markdown(s, default_lang, engine),
        MarkedString::LanguageString(ls) => {
            let lang = resolve_fence_language(&ls.language, default_lang);
            vec![build_code_fence_block(&ls.value, lang, engine)]
        }
    }
}

/// Parses a Markdown hover string into [`PureCpuHoverBlock`] values using `pulldown-cmark`
/// and highlights code fences via `rscode-syntax`'s pure-CPU Tree-sitter engine.
pub fn parse_hover_markdown(
    markdown: &str,
    default_lang: LanguageId,
    engine: &mut SyntaxEngine,
) -> Vec<PureCpuHoverBlock> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    let parser = Parser::new_ext(markdown, opts);

    let mut blocks: Vec<PureCpuHoverBlock> = Vec::new();
    let mut runs: Vec<StyledTextRun> = Vec::new();
    let mut bold_depth = 0_usize;
    let mut italic_depth = 0_usize;
    let mut in_code_block = false;
    let mut code_lang = default_lang;
    let mut code_buf = String::new();

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Strong => bold_depth += 1,
                Tag::Emphasis => italic_depth += 1,
                Tag::Heading { .. } => {
                    flush_paragraph(&mut runs, &mut blocks);
                    bold_depth += 1;
                }
                Tag::Paragraph | Tag::Item => {
                    flush_paragraph(&mut runs, &mut blocks);
                }
                Tag::CodeBlock(kind) => {
                    flush_paragraph(&mut runs, &mut blocks);
                    in_code_block = true;
                    code_buf.clear();
                    code_lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            let token = info
                                .split(|c: char| c.is_whitespace() || c == ',')
                                .next()
                                .unwrap_or("");
                            resolve_fence_language(token, default_lang)
                        }
                        CodeBlockKind::Indented => default_lang,
                    };
                }
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Strong => bold_depth = bold_depth.saturating_sub(1),
                TagEnd::Emphasis => italic_depth = italic_depth.saturating_sub(1),
                TagEnd::Heading(_) => {
                    bold_depth = bold_depth.saturating_sub(1);
                    flush_paragraph(&mut runs, &mut blocks);
                }
                TagEnd::Paragraph | TagEnd::Item => {
                    flush_paragraph(&mut runs, &mut blocks);
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    blocks.push(build_code_fence_block(&code_buf, code_lang, engine));
                    code_buf.clear();
                }
                _ => {}
            },
            Event::Text(text) => {
                if in_code_block {
                    code_buf.push_str(&text);
                } else {
                    push_run(
                        &mut runs,
                        &text,
                        bold_depth > 0,
                        italic_depth > 0,
                        false,
                    );
                }
            }
            Event::Code(code) => {
                if in_code_block {
                    code_buf.push_str(&code);
                } else {
                    push_run(
                        &mut runs,
                        &code,
                        bold_depth > 0,
                        italic_depth > 0,
                        true,
                    );
                }
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    push_run(&mut runs, " ", bold_depth > 0, italic_depth > 0, false);
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    push_run(&mut runs, "\n", bold_depth > 0, italic_depth > 0, false);
                }
            }
            Event::Rule => {
                flush_paragraph(&mut runs, &mut blocks);
                blocks.push(PureCpuHoverBlock::Rule);
            }
            _ => {}
        }
    }

    flush_paragraph(&mut runs, &mut blocks);
    blocks
}

fn push_run(runs: &mut Vec<StyledTextRun>, text: &str, bold: bool, italic: bool, code: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut()
        && last.bold == bold
        && last.italic == italic
        && last.code == code
    {
        last.text.push_str(text);
        return;
    }
    runs.push(StyledTextRun {
        text: text.to_owned(),
        bold,
        italic,
        code,
    });
}

fn flush_paragraph(runs: &mut Vec<StyledTextRun>, blocks: &mut Vec<PureCpuHoverBlock>) {
    if !runs.is_empty() {
        blocks.push(PureCpuHoverBlock::Paragraph(std::mem::take(runs)));
    }
}

fn build_code_fence_block(
    raw_code: &str,
    language: LanguageId,
    engine: &mut SyntaxEngine,
) -> PureCpuHoverBlock {
    let trimmed = raw_code.strip_suffix('\n').unwrap_or(raw_code);
    let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
    let normalized = trimmed.replace("\r\n", "\n");
    let lines: Vec<String> = normalized.split('\n').map(ToOwned::to_owned).collect();

    let rope = Rope::from_str(&normalized);
    let snapshot = engine.parse_full(BufferId(u64::MAX), 1, language, &rope);
    let mut highlights = snapshot.line_highlights.clone();
    highlights.resize_with(lines.len(), Vec::new);

    PureCpuHoverBlock::CodeFence {
        language,
        lines,
        highlights,
    }
}

fn resolve_fence_language(info: &str, default_lang: LanguageId) -> LanguageId {
    let lower = info.trim().to_ascii_lowercase();
    match lower.as_str() {
        "" => default_lang,
        "rust" | "rs" => LanguageId::Rust,
        "typescript" | "ts" | "mts" | "cts" => LanguageId::TypeScript,
        "tsx" | "typescriptreact" => LanguageId::Tsx,
        "javascript" | "js" | "mjs" | "cjs" | "jsx" | "javascriptreact" => LanguageId::JavaScript,
        "json" | "jsonc" => LanguageId::Json,
        "toml" => LanguageId::Toml,
        "markdown" | "md" => LanguageId::Markdown,
        "python" | "py" | "pyi" => LanguageId::Python,
        "bash" | "sh" | "zsh" | "shell" | "shellscript" => LanguageId::Bash,
        "css" => LanguageId::Css,
        "html" | "htm" => LanguageId::Html,
        _ => LanguageId::PlainText,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hover_markdown_with_styled_runs_code_fence_and_rule() {
        let md = "\
```rust,no_run
pub fn answer() -> i32 { 42 }
```

---

Returns **the** *ultimate* `value` for computation.
";
        let mut engine = SyntaxEngine::new();
        let blocks = parse_hover_markdown(md, LanguageId::PlainText, &mut engine);
        assert_eq!(blocks.len(), 3, "got {blocks:?}");

        match &blocks[0] {
            PureCpuHoverBlock::CodeFence {
                language,
                lines,
                highlights,
            } => {
                assert_eq!(*language, LanguageId::Rust);
                assert_eq!(lines, &vec!["pub fn answer() -> i32 { 42 }".to_owned()]);
                assert_eq!(highlights.len(), 1);
                assert!(!highlights[0].is_empty(), "expected Rust highlight spans");
            }
            other => panic!("expected CodeFence, got {other:?}"),
        }

        assert_eq!(blocks[1], PureCpuHoverBlock::Rule);

        match &blocks[2] {
            PureCpuHoverBlock::Paragraph(runs) => {
                assert!(runs.iter().any(|r| r.text == "the" && r.bold));
                assert!(runs.iter().any(|r| r.text == "ultimate" && r.italic));
                assert!(runs.iter().any(|r| r.text == "value" && r.code));
            }
            other => panic!("expected Paragraph, got {other:?}"),
        }
    }

    #[test]
    fn converts_marked_string_and_plaintext_hover_contents() {
        let mut engine = SyntaxEngine::new();
        let arr = HoverContents::Array(vec![
            MarkedString::LanguageString(lsp_types::LanguageString {
                language: "py".into(),
                value: "def greet(name: str) -> str:\n    return name".into(),
            }),
            MarkedString::String("Simple **doc**".into()),
        ]);
        let blocks = hover_contents_to_blocks(&arr, LanguageId::PlainText, &mut engine);
        assert_eq!(blocks.len(), 2);
        assert!(matches!(
            &blocks[0],
            PureCpuHoverBlock::CodeFence {
                language: LanguageId::Python,
                lines,
                ..
            } if lines.len() == 2
        ));

        let plain = HoverContents::Markup(MarkupContent {
            kind: MarkupKind::PlainText,
            value: "**literal**\nsecond line".into(),
        });
        let plain_blocks = hover_contents_to_blocks(&plain, LanguageId::Rust, &mut engine);
        assert_eq!(plain_blocks.len(), 2);
        assert_eq!(
            plain_blocks[0],
            PureCpuHoverBlock::Paragraph(vec![StyledTextRun {
                text: "**literal**".into(),
                bold: false,
                italic: false,
                code: false,
            }])
        );
    }
}
