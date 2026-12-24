//! Language identification and immutable syntax highlight/fold/breadcrumb snapshot contracts.

#![forbid(unsafe_code)]

use std::ops::{Range, RangeInclusive};
use std::path::Path;

use rscode_core::BufferId;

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

    /// Resolves a `LanguageId` from a file path or filename.
    #[must_use]
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("rs") => Self::Rust,
            Some("ts" | "mts" | "cts") => Self::TypeScript,
            Some("tsx") => Self::Tsx,
            Some("js" | "mjs" | "cjs" | "jsx") => Self::JavaScript,
            Some("json" | "jsonc") => Self::Json,
            Some("toml") => Self::Toml,
            Some("md" | "markdown") => Self::Markdown,
            Some("py" | "pyi") => Self::Python,
            Some("sh" | "bash" | "zsh") => Self::Bash,
            Some("css") => Self::Css,
            Some("html" | "htm") => Self::Html,
            _ => Self::PlainText,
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

    #[test]
    fn detects_common_project_languages() {
        assert_eq!(LanguageId::from_path(Path::new("src/main.rs")), LanguageId::Rust);
        assert_eq!(LanguageId::from_path(Path::new("Cargo.toml")), LanguageId::Toml);
        assert_eq!(LanguageId::from_path(Path::new("keybindings.jsonc")), LanguageId::Json);
        assert_eq!(LanguageId::from_path(Path::new("App.tsx")), LanguageId::Tsx);
        assert_eq!(LanguageId::from_path(Path::new("README.md")), LanguageId::Markdown);
        assert_eq!(LanguageId::from_path(Path::new("LICENSE")), LanguageId::PlainText);
    }
}
