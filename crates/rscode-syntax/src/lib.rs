//! Pure-CPU Tree-sitter syntax engine, language registry, and background snapshot worker.

#![forbid(unsafe_code)]

mod captures;
mod engine;
mod languages;
pub mod syntect_track;
mod worker;

use std::ops::{Range, RangeInclusive};
use std::path::Path;

use rscode_core::BufferId;

pub use captures::capture_style_id_for_name;
pub use engine::{SyntaxEngine, input_edit_from_points};
pub use syntect_track::{
    SyntaxEngineTrack, TextMateError, TextMateGrammarRegistry, scope_stack_to_capture_style_id,
    textmate_scope_to_capture_style_id,
};
pub use tree_sitter::InputEdit;
pub use worker::{SyntaxRequest, SyntaxWorker};

/// Built-in language identifiers aligned with VS Code language IDs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LanguageId {
    /// Unstructured plain text.
    #[default]
    PlainText,
    /// Rust (`rust`).
    Rust,
    /// TypeScript (`typescript`).
    TypeScript,
    /// TypeScript React (`typescriptreact`).
    Tsx,
    /// JavaScript (`javascript`).
    JavaScript,
    /// JSON / JSON with Comments (`json` / `jsonc`).
    Json,
    /// TOML (`toml`).
    Toml,
    /// Markdown (`markdown`).
    Markdown,
    /// Python (`python`).
    Python,
    /// Shell script (`shellscript`).
    Bash,
    /// CSS (`css`).
    Css,
    /// HTML (`html`).
    Html,
}

impl LanguageId {
    /// All 11 non-plain languages with built-in Tree-sitter grammars.
    pub const ALL_GRAMMARS: [Self; 11] = [
        Self::Rust,
        Self::TypeScript,
        Self::Tsx,
        Self::JavaScript,
        Self::Json,
        Self::Toml,
        Self::Markdown,
        Self::Python,
        Self::Bash,
        Self::Css,
        Self::Html,
    ];

    /// Canonical VS Code `languageId` string used in icon themes and Status Bar display.
    #[must_use]
    pub const fn vscode_id(self) -> &'static str {
        match self {
            Self::PlainText => "plaintext",
            Self::Rust => "rust",
            Self::TypeScript => "typescript",
            Self::Tsx => "typescriptreact",
            Self::JavaScript => "javascript",
            Self::Json => "json",
            Self::Toml => "toml",
            Self::Markdown => "markdown",
            Self::Python => "python",
            Self::Bash => "shellscript",
            Self::Css => "css",
            Self::Html => "html",
        }
    }

    /// Human-readable display label shown on the right side of the Status Bar.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::PlainText => "Plain Text",
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript",
            Self::Tsx => "TypeScript JSX",
            Self::JavaScript => "JavaScript",
            Self::Json => "JSON",
            Self::Toml => "TOML",
            Self::Markdown => "Markdown",
            Self::Python => "Python",
            Self::Bash => "Shell Script",
            Self::Css => "CSS",
            Self::Html => "HTML",
        }
    }

    /// Resolves a `LanguageId` from a file path or filename without heap allocation.
    #[must_use]
    pub fn from_path(path: &Path) -> Self {
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.eq_ignore_ascii_case("Cargo.lock")
        {
            return Self::Toml;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return Self::PlainText;
        };
        if ext.eq_ignore_ascii_case("rs") {
            Self::Rust
        } else if ext.eq_ignore_ascii_case("ts")
            || ext.eq_ignore_ascii_case("mts")
            || ext.eq_ignore_ascii_case("cts")
        {
            Self::TypeScript
        } else if ext.eq_ignore_ascii_case("tsx") {
            Self::Tsx
        } else if ext.eq_ignore_ascii_case("js")
            || ext.eq_ignore_ascii_case("mjs")
            || ext.eq_ignore_ascii_case("cjs")
            || ext.eq_ignore_ascii_case("jsx")
        {
            Self::JavaScript
        } else if ext.eq_ignore_ascii_case("json") || ext.eq_ignore_ascii_case("jsonc") {
            Self::Json
        } else if ext.eq_ignore_ascii_case("toml") {
            Self::Toml
        } else if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown") {
            Self::Markdown
        } else if ext.eq_ignore_ascii_case("py") || ext.eq_ignore_ascii_case("pyi") {
            Self::Python
        } else if ext.eq_ignore_ascii_case("sh")
            || ext.eq_ignore_ascii_case("bash")
            || ext.eq_ignore_ascii_case("zsh")
        {
            Self::Bash
        } else if ext.eq_ignore_ascii_case("css") {
            Self::Css
        } else if ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm") {
            Self::Html
        } else {
            Self::PlainText
        }
    }
}

/// Dense `O(1)` index into a theme's pre-resolved `syntax_table`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CaptureStyleId(pub u16);

/// Byte span within a line associated with a resolved syntax capture style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    /// UTF-8 byte range relative to the line start.
    pub byte_range: Range<usize>,
    /// Pre-mapped capture style index.
    pub style_id: CaptureStyleId,
}

/// Collapsible code region extracted from syntax tree nodes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldRange {
    /// Zero-based start line.
    pub start_line: u32,
    /// Zero-based end line.
    pub end_line: u32,
}

/// Document outline symbol feeding the editor Breadcrumbs bar and `@` Quick Outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolBreadcrumb {
    /// Symbol identifier name.
    pub name: String,
    /// Codicon name (e.g. `"symbol-function"`, `"symbol-struct"`).
    pub kind_codicon: &'static str,
    /// Inclusive zero-based line span covered by the symbol.
    pub line_range: RangeInclusive<u32>,
}

/// Immutable syntax analysis snapshot delivered from a background worker to the UI thread.
#[derive(Clone, Debug)]
pub struct SyntaxSnapshot {
    /// Target buffer identifier.
    pub buffer_id: BufferId,
    /// Buffer revision at parse time.
    pub version: u64,
    /// Resolved language.
    pub language: LanguageId,
    /// Per-line bucketed highlight spans for `O(1)` viewport slicing.
    pub line_highlights: Vec<Vec<HighlightSpan>>,
    /// Extracted fold ranges.
    pub folds: Vec<FoldRange>,
    /// Extracted outline symbols.
    pub symbols: Vec<SymbolBreadcrumb>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use ropey::Rope;
    use rscode_core::TextPoint;

    fn sample_snippet(lang: LanguageId) -> &'static str {
        match lang {
            LanguageId::PlainText => "Hello plain world\nSecond line\n",
            LanguageId::Rust => {
                "//! Module doc\npub mod demo {\n    pub struct Widget {\n        pub count: usize,\n    }\n    pub enum Mode {\n        Fast,\n        Slow,\n    }\n    pub trait Runner {\n        fn run(&self);\n    }\n    impl Widget {\n        pub fn compute(&self, x: usize) -> usize {\n            if x > 0 {\n                let label = \"ok\\n\";\n                let _ = label;\n                x + self.count\n            } else {\n                0\n            }\n        }\n    }\n}\n"
            }
            LanguageId::TypeScript => {
                "// TypeScript sample\nexport interface Config {\n  readonly retries: number;\n}\nexport enum State {\n  Idle,\n  Active,\n}\nexport class Service {\n  public start(cfg: Config): string {\n    if (cfg.retries > 0) {\n      return \"started\";\n    }\n    return \"stopped\";\n  }\n}\n"
            }
            LanguageId::Tsx => {
                "// TSX sample\nexport interface Props {\n  title: string;\n}\nexport function App(props: Props) {\n  if (!props.title) {\n    return <div className=\"empty\">none</div>;\n  }\n  return (\n    <section data-id=\"main\">\n      <h1>{props.title}</h1>\n    </section>\n  );\n}\n"
            }
            LanguageId::JavaScript => {
                "// JavaScript sample\nclass Counter {\n  increment(value) {\n    if (value > 0) {\n      return value + 1;\n    }\n    return 0;\n  }\n}\nfunction greet(name) {\n  return `hello ${name}`;\n}\n"
            }
            LanguageId::Json => {
                "{\n  \"name\": \"rscode\",\n  \"version\": \"0.1.0\",\n  \"nested\": {\n    \"enabled\": true,\n    \"count\": 42\n  }\n}\n"
            }
            LanguageId::Toml => {
                "# Sample manifest\n[package]\nname = \"rscode\"\nversion = \"0.1.0\"\n[features]\ndefault = [\n  \"fast\",\n]\n"
            }
            LanguageId::Markdown => {
                "# Heading One\n\nA paragraph with [link](https://example.com).\n\n## Section Two\n\n```rust\nfn main() {}\n```\n"
            }
            LanguageId::Python => {
                "# Python sample\nclass Worker:\n    def run(self, items):\n        if items:\n            return len(items)\n        return 0\n\ndef helper(flag):\n    return True if flag else False\n"
            }
            LanguageId::Bash => {
                "#!/usr/bin/env bash\n# Build helper\nbuild_all() {\n  if [ \"$1\" = \"release\" ]; then\n    echo \"building release\"\n  else\n    echo \"building debug\"\n  fi\n}\n"
            }
            LanguageId::Css => {
                "/* Theme styles */\n.editor {\n  color: #cccccc;\n  background-color: #1f1f1f;\n  font-size: 13px;\n}\n"
            }
            LanguageId::Html => {
                "<!-- Root template -->\n<!DOCTYPE html>\n<html>\n  <body>\n    <div class=\"app\">\n      <h1>Hello</h1>\n    </div>\n  </body>\n</html>\n"
            }
        }
    }

    fn assert_strictly_sorted_non_overlapping(snapshot: &SyntaxSnapshot) {
        for (line_idx, spans) in snapshot.line_highlights.iter().enumerate() {
            let mut prev_end = 0_usize;
            for span in spans {
                assert!(
                    span.byte_range.start < span.byte_range.end,
                    "{:?} line {line_idx} has empty span {:?}",
                    snapshot.language,
                    span
                );
                assert!(
                    span.byte_range.start >= prev_end,
                    "{:?} line {line_idx} has overlapping/unsorted span {:?} after {prev_end}",
                    snapshot.language,
                    span
                );
                prev_end = span.byte_range.end;
            }
        }
    }

    #[test]
    fn detects_common_project_languages() {
        assert_eq!(LanguageId::from_path(Path::new("src/main.rs")), LanguageId::Rust);
        assert_eq!(LanguageId::from_path(Path::new("Cargo.toml")), LanguageId::Toml);
        assert_eq!(LanguageId::from_path(Path::new("keybindings.jsonc")), LanguageId::Json);
        assert_eq!(LanguageId::from_path(Path::new("App.tsx")), LanguageId::Tsx);
        assert_eq!(LanguageId::from_path(Path::new("README.md")), LanguageId::Markdown);
        assert_eq!(LanguageId::from_path(Path::new("LICENSE")), LanguageId::PlainText);
    }

    #[test]
    fn capture_style_id_matches_syntax_capture_bijection() {
        let exact_cases = [
            ("default", 0),
            ("comment", 1),
            ("comment.documentation", 1),
            ("keyword", 2),
            ("keyword.function", 2),
            ("keyword.control", 3),
            ("keyword.control.conditional", 3),
            ("keyword.operator", 4),
            ("operator", 4),
            ("string", 5),
            ("string.special", 5),
            ("string.escape", 6),
            ("escape", 6),
            ("string.regexp", 7),
            ("regex", 7),
            ("number", 8),
            ("float", 8),
            ("boolean", 9),
            ("constant", 10),
            ("constant.builtin", 10),
            ("function", 11),
            ("function.call", 11),
            ("function.method", 12),
            ("method", 12),
            ("function.macro", 13),
            ("macro", 13),
            ("type", 14),
            ("type.builtin", 15),
            ("type.interface", 16),
            ("trait", 16),
            ("namespace", 17),
            ("module", 17),
            ("type.struct", 18),
            ("class", 18),
            ("type.enum", 19),
            ("enum.member", 20),
            ("enumMember", 20),
            ("variable", 21),
            ("variable.builtin", 21),
            ("variable.parameter", 22),
            ("parameter", 22),
            ("property", 23),
            ("field", 23),
            ("tag", 24),
            ("attribute", 25),
            ("punctuation", 26),
            ("punctuation.bracket", 26),
            ("markup.heading", 27),
            ("markup.heading.1", 27),
            ("text.title", 27),
            ("markup.italic", 28),
            ("emphasis", 28),
            ("markup.bold", 29),
            ("strong", 29),
            ("markup.link", 30),
            ("text.uri", 30),
            ("markup.raw", 31),
            ("text.literal", 31),
            ("invalid", 32),
            ("error", 32),
            ("@comment", 1),
            ("unknown.custom", 0),
        ];
        for (name, expected) in exact_cases {
            assert_eq!(
                capture_style_id_for_name(name),
                CaptureStyleId(expected),
                "mismatch for capture name `{name}`"
            );
        }
    }

    #[test]
    fn all_eleven_grammars_compile_and_extract_highlights_folds_and_symbols() {
        let mut engine = SyntaxEngine::new();
        for (idx, lang) in LanguageId::ALL_GRAMMARS.iter().copied().enumerate() {
            let compiled = languages::compile_for_test(lang)
                .unwrap_or_else(|e| panic!("query failed to compile for {lang:?}: {e}"));
            assert!(!compiled.capture_styles.is_empty(), "{lang:?} has no captures");

            let rope = Rope::from_str(sample_snippet(lang));
            let snapshot = engine.parse_full(BufferId(idx as u64 + 1), 1, lang, &rope);
            assert_eq!(snapshot.language, lang);
            assert_eq!(snapshot.line_highlights.len(), rope.len_lines().max(1));
            assert_strictly_sorted_non_overlapping(&snapshot);

            let total_spans: usize = snapshot.line_highlights.iter().map(Vec::len).sum();
            assert!(
                total_spans > 0,
                "{lang:?} produced zero highlight spans"
            );
            assert!(
                !snapshot.folds.is_empty(),
                "{lang:?} produced zero fold ranges"
            );
            assert!(
                !snapshot.symbols.is_empty(),
                "{lang:?} produced zero symbol breadcrumbs"
            );
        }
    }

    #[test]
    fn incremental_edit_matches_full_parse_exactly() {
        let initial = "pub fn alpha(value: i32) -> i32 {\n    let msg = \"hi\";\n    if value > 0 {\n        value + 1\n    } else {\n        0\n    }\n}\n";
        let old_ident = "alpha";
        let new_ident = "omega_fn";
        let start_byte = initial.find(old_ident).expect("find alpha");
        let old_end_byte = start_byte + old_ident.len();
        let new_end_byte = start_byte + new_ident.len();

        let mut updated = initial.to_owned();
        updated.replace_range(start_byte..old_end_byte, new_ident);

        let edit = input_edit_from_points(
            start_byte,
            old_end_byte,
            new_end_byte,
            TextPoint {
                line: 0,
                col_utf8: start_byte as u32,
            },
            TextPoint {
                line: 0,
                col_utf8: old_end_byte as u32,
            },
            TextPoint {
                line: 0,
                col_utf8: new_end_byte as u32,
            },
        );

        let rope_v1 = Rope::from_str(initial);
        let rope_v2 = Rope::from_str(&updated);

        let mut inc_engine = SyntaxEngine::new();
        let _ = inc_engine.parse_full(BufferId(1), 1, LanguageId::Rust, &rope_v1);
        let inc_snap = inc_engine
            .apply_incremental(BufferId(1), 2, &rope_v2, edit)
            .expect("incremental snapshot");

        let mut full_engine = SyntaxEngine::new();
        let full_snap = full_engine.parse_full(BufferId(1), 2, LanguageId::Rust, &rope_v2);

        assert_eq!(inc_snap.line_highlights, full_snap.line_highlights);
        assert_eq!(inc_snap.folds, full_snap.folds);
        assert_eq!(inc_snap.symbols, full_snap.symbols);
        assert_eq!(inc_snap.symbols[0].name, "omega_fn");
    }

    #[test]
    fn worker_send_is_non_blocking_coalesces_and_wakes_caller() {
        let wake_count = Arc::new(AtomicUsize::new(0));
        let wake_flag = Arc::clone(&wake_count);
        let worker = SyntaxWorker::spawn(Box::new(move || {
            wake_flag.fetch_add(1, Ordering::Release);
        }));

        let buf = BufferId(99);
        let rope_v1 = Rope::from_str(sample_snippet(LanguageId::Rust));
        let rope_v2 = Rope::from_str(&format!(
            "{}\npub fn added_later() -> bool {{ true }}\n",
            sample_snippet(LanguageId::Rust)
        ));

        let t0 = Instant::now();
        worker.send(SyntaxRequest::ParseFull {
            buffer_id: buf,
            version: 1,
            language: LanguageId::Rust,
            rope: rope_v1,
        });
        let send_elapsed = t0.elapsed();
        eprintln!(
            "BENCHMARK syntax_worker_send_ms={:.3}",
            send_elapsed.as_secs_f64() * 1000.0
        );
        let strict_bench = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
        if strict_bench {
            assert!(
                send_elapsed < Duration::from_millis(1),
                "worker.send took {send_elapsed:?} (strict SLA < 1 ms)"
            );
        } else {
            assert!(
                send_elapsed < Duration::from_millis(500),
                "worker.send blocked for {send_elapsed:?} (anti-hang cap < 500 ms)"
            );
        }

        worker.send(SyntaxRequest::ParseFull {
            buffer_id: buf,
            version: 2,
            language: LanguageId::Rust,
            rope: rope_v2,
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut latest = None;
        while Instant::now() < deadline {
            if wake_count.load(Ordering::Acquire) > 0 {
                let drained = worker.drain_snapshots();
                if let Some(last) = drained.into_iter().last()
                    && last.version == 2
                {
                    latest = Some(last);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let snap = latest.expect("worker must deliver version 2 snapshot");
        assert_eq!(snap.buffer_id, buf);
        assert_eq!(snap.version, 2);
        assert!(snap.symbols.iter().any(|s| s.name == "added_later"));
        assert!(wake_count.load(Ordering::Acquire) >= 1);

        worker.send(SyntaxRequest::CloseBuffer { buffer_id: buf });
    }

    #[test]
    fn plaintext_returns_empty_snapshot_cleanly() {
        let mut engine = SyntaxEngine::new();
        let rope = Rope::from_str("just some text\nsecond line\n");
        let snap = engine.parse_full(BufferId(7), 3, LanguageId::PlainText, &rope);
        assert_eq!(snap.buffer_id, BufferId(7));
        assert_eq!(snap.version, 3);
        assert_eq!(snap.language, LanguageId::PlainText);
        assert_eq!(snap.line_highlights.len(), rope.len_lines().max(1));
        assert!(snap.line_highlights.iter().all(Vec::is_empty));
        assert!(snap.folds.is_empty());
        assert!(snap.symbols.is_empty());
    }

    #[test]
    fn rust_captures_distinguish_keywords_control_strings_escapes_and_types() {
        let mut engine = SyntaxEngine::new();
        let src = sample_snippet(LanguageId::Rust);
        let rope = Rope::from_str(src);
        let snap = engine.parse_full(BufferId(42), 1, LanguageId::Rust, &rope);
        let seen_styles: std::collections::HashSet<u16> = snap
            .line_highlights
            .iter()
            .flat_map(|line| line.iter().map(|s| s.style_id.0))
            .collect();
        for (expected, label) in [
            (1, "Comment"),
            (2, "Keyword"),
            (3, "KeywordControl"),
            (5, "String"),
            (6, "StringEscape"),
            (11, "Function"),
            (16, "Interface"),
            (18, "Struct"),
            (19, "Enum"),
        ] {
            assert!(
                seen_styles.contains(&expected),
                "missing expected capture {label} ({expected}) in {seen_styles:?}"
            );
        }
    }

    #[test]
    fn handles_long_utf8_cjk_markdown_heading_and_batch_edits() {
        let mut engine = SyntaxEngine::new();
        let heading = format!("# {}\n", "中文标题测试".repeat(30));
        let rope = Rope::from_str(&heading);
        let snap = engine.parse_full(BufferId(88), 1, LanguageId::Markdown, &rope);
        assert_strictly_sorted_non_overlapping(&snap);
        assert!(!snap.symbols.is_empty());
        assert!(snap.symbols[0].name.is_char_boundary(snap.symbols[0].name.len()));

        let v1 = "fn a() { let x = 1; }\n";
        let v2 = "fn ab() { let x = 2; }\n";
        let edit1 = input_edit_from_points(
            4,
            4,
            5,
            TextPoint { line: 0, col_utf8: 4 },
            TextPoint { line: 0, col_utf8: 4 },
            TextPoint { line: 0, col_utf8: 5 },
        );
        let edit2 = input_edit_from_points(
            19,
            20,
            20,
            TextPoint { line: 0, col_utf8: 19 },
            TextPoint { line: 0, col_utf8: 20 },
            TextPoint { line: 0, col_utf8: 20 },
        );

        let r1 = Rope::from_str(v1);
        let r2 = Rope::from_str(v2);
        let _ = engine.parse_full(BufferId(50), 1, LanguageId::Rust, &r1);
        let batch_snap = engine
            .apply_incremental_batch(BufferId(50), 2, &r2, &[edit1, edit2])
            .expect("batch snapshot");

        let mut full_engine = SyntaxEngine::new();
        let full_snap = full_engine.parse_full(BufferId(50), 2, LanguageId::Rust, &r2);
        assert_eq!(batch_snap.line_highlights, full_snap.line_highlights);
        assert_eq!(batch_snap.symbols, full_snap.symbols);
    }

    #[test]
    fn maps_cargo_lock_to_toml() {
        assert_eq!(LanguageId::from_path(Path::new("Cargo.lock")), LanguageId::Toml);
        assert_eq!(
            LanguageId::from_path(Path::new("/tmp/workspace/cargo.lock")),
            LanguageId::Toml
        );
    }
}
