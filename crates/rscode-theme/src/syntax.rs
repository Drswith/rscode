//! Canonical Tree-sitter syntax capture IDs and TextMate/`semanticTokenColors` compiler.

use std::collections::HashMap;

use rscode_syntax::CaptureStyleId;
use serde::Deserialize;

use crate::{HighlightStyle, Rgba8};

/// Canonical syntax capture categories mapped bijectively to `CaptureStyleId(u16)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum SyntaxCapture {
    /// Fallback / unstyled token (`editor.foreground`).
    Default = 0,
    /// Line, block, and documentation comments.
    Comment = 1,
    /// General language keywords (`fn`, `let`, `struct`, `impl`, `pub`).
    Keyword = 2,
    /// Control-flow keywords (`if`, `else`, `match`, `for`, `while`, `return`, `await`).
    KeywordControl = 3,
    /// Arithmetic, logical, comparison, and assignment operators.
    Operator = 4,
    /// String and character literals.
    String = 5,
    /// Escape sequences inside strings.
    StringEscape = 6,
    /// Regular expression literals.
    Regex = 7,
    /// Numeric literals (integers and floats).
    Number = 8,
    /// Boolean literals (`true`, `false`).
    Boolean = 9,
    /// Named constants and static/const identifiers.
    Constant = 10,
    /// Function definitions and calls.
    Function = 11,
    /// Method definitions and calls.
    Method = 12,
    /// Macro invocations and definitions.
    Macro = 13,
    /// General type names.
    Type = 14,
    /// Built-in / primitive type names.
    BuiltinType = 15,
    /// Trait / interface names.
    Interface = 16,
    /// Module / namespace identifiers.
    Namespace = 17,
    /// Struct / class names.
    Struct = 18,
    /// Enum type names.
    Enum = 19,
    /// Enum variant / member identifiers.
    EnumMember = 20,
    /// Local variables and general identifiers.
    Variable = 21,
    /// Function / closure parameters.
    Parameter = 22,
    /// Object / struct fields and properties.
    Property = 23,
    /// Markup / JSX tag names.
    Tag = 24,
    /// Markup / JSX attribute names.
    Attribute = 25,
    /// Delimiters and punctuation characters.
    Punctuation = 26,
    /// Markdown headings.
    Heading = 27,
    /// Italic / emphasized text.
    Emphasis = 28,
    /// Bold / strong text.
    Strong = 29,
    /// Hyperlinks and URI references.
    Link = 30,
    /// Inline code spans.
    RawInline = 31,
    /// Invalid or error tokens.
    Invalid = 32,
    /// JavaScript/TypeScript string interpolation delimiters.
    TemplateExpression = 33,
}

impl SyntaxCapture {
    /// Number of canonical captures (IDs 0–33), including `Default`.
    /// The compiled table has 36 slots. IDs 34 and 35 preserve the surrounding
    /// `meta.block` and `meta.embedded` scopes for punctuation without adding
    /// enum variants. Use `ThemePackage::style_for` for arbitrary span IDs.
    pub const COUNT: usize = 34;

    /// Ordered slice of all canonical `SyntaxCapture` variants (`0..COUNT`).
    pub const ALL: [Self; Self::COUNT] = [
        Self::Default,
        Self::Comment,
        Self::Keyword,
        Self::KeywordControl,
        Self::Operator,
        Self::String,
        Self::StringEscape,
        Self::Regex,
        Self::Number,
        Self::Boolean,
        Self::Constant,
        Self::Function,
        Self::Method,
        Self::Macro,
        Self::Type,
        Self::BuiltinType,
        Self::Interface,
        Self::Namespace,
        Self::Struct,
        Self::Enum,
        Self::EnumMember,
        Self::Variable,
        Self::Parameter,
        Self::Property,
        Self::Tag,
        Self::Attribute,
        Self::Punctuation,
        Self::Heading,
        Self::Emphasis,
        Self::Strong,
        Self::Link,
        Self::RawInline,
        Self::Invalid,
        Self::TemplateExpression,
    ];

    /// Converts this capture into its dense `CaptureStyleId`.
    #[must_use]
    pub const fn style_id(self) -> CaptureStyleId {
        CaptureStyleId(self as u16)
    }

    /// Maps a Tree-sitter capture name (e.g. `"keyword.control"`, `"function.method"`)
    /// to its canonical `CaptureStyleId`.
    #[must_use]
    pub fn from_capture_name(name: &str) -> CaptureStyleId {
        let name = name.trim().trim_start_matches('@');
        let capture = match name {
            "comment" => Self::Comment,
            "keyword.control" | "keyword.conditional" | "keyword.repeat" | "keyword.return"
            | "keyword.exception" => Self::KeywordControl,
            "keyword.operator" | "operator" => Self::Operator,
            "keyword" | "keyword.function" | "keyword.import" | "keyword.storage"
            | "keyword.modifier" => Self::Keyword,
            "string.escape" | "string.special.escape" | "escape" => Self::StringEscape,
            "string.regexp" | "string.regex" | "regex" | "regexp" => Self::Regex,
            "string" | "character" => Self::String,
            "number" | "float" => Self::Number,
            "boolean" => Self::Boolean,
            "constant.builtin" | "constant" => Self::Constant,
            "function.method" | "method" => Self::Method,
            "function.macro" | "macro" => Self::Macro,
            "function" | "function.builtin" | "function.call" | "constructor" => Self::Function,
            "type.builtin" => Self::BuiltinType,
            "type.interface" | "interface" | "trait" => Self::Interface,
            "type.struct" | "struct" | "class" => Self::Struct,
            "type.enum" | "enum" => Self::Enum,
            "enum.member" | "enumMember" | "constant.enum" => Self::EnumMember,
            "namespace" | "module" => Self::Namespace,
            "type" => Self::Type,
            "variable.parameter" | "parameter" => Self::Parameter,
            "property" | "field" | "variable.member" | "variable.other.member" => Self::Property,
            "variable" | "variable.builtin" => Self::Variable,
            "tag" => Self::Tag,
            "attribute" => Self::Attribute,
            "punctuation.definition.template-expression" => Self::TemplateExpression,
            "punctuation" | "punctuation.bracket" | "punctuation.delimiter"
            | "punctuation.special" => Self::Punctuation,
            "markup.heading" | "heading" | "text.title" => Self::Heading,
            "markup.italic" | "emphasis" | "text.emphasis" => Self::Emphasis,
            "markup.bold" | "markup.strong" | "strong" | "text.strong" => Self::Strong,
            "markup.link" | "markup.underline" | "link" | "text.uri" => Self::Link,
            "markup.raw" | "markup.inline.raw" | "markup.raw.inline" | "text.literal" => {
                Self::RawInline
            }
            "invalid" | "error" => Self::Invalid,
            _ => Self::from_prefix_fallback(name),
        };
        capture.style_id()
    }

    fn from_prefix_fallback(name: &str) -> Self {
        let mut prefix = name;
        while let Some((head, _)) = prefix.rsplit_once('.') {
            let candidate = Self::from_capture_name(head);
            if candidate != Self::Default.style_id() {
                return Self::ALL[usize::from(candidate.0)];
            }
            prefix = head;
        }
        Self::Default
    }

    /// Canonical TextMate scope selectors queried in priority order (fallback -> most specific).
    #[must_use]
    pub const fn textmate_scopes(self) -> &'static [&'static str] {
        match self {
            Self::Default => &[],
            Self::Comment => &["comment"],
            Self::Keyword => &["keyword"],
            Self::KeywordControl => &["keyword.control"],
            Self::Operator => &["keyword.operator"],
            Self::String => &["string"],
            Self::StringEscape => &["constant.character.escape"],
            Self::Regex => &["string.regexp"],
            Self::Number => &["constant.numeric"],
            Self::Boolean => &["constant.language.boolean", "constant.language"],
            Self::Constant => &["variable.other.constant"],
            Self::Function => &["entity.name.function"],
            Self::Method => &["entity.name.function.method", "entity.name.function"],
            Self::Macro => &["entity.name.function.macro", "entity.name.function"],
            Self::Type => &["entity.name.type"],
            Self::BuiltinType => &["support.type", "entity.name.type"],
            Self::Interface => &["entity.name.type.interface", "entity.name.type"],
            Self::Namespace => &["entity.name.namespace", "entity.name.type"],
            Self::Struct => &["entity.name.type.struct", "entity.name.type"],
            Self::Enum => &["entity.name.type.enum", "entity.name.type"],
            Self::EnumMember => &["variable.other.enummember"],
            Self::Variable => &["variable"],
            Self::Parameter => &["variable.parameter", "variable"],
            Self::Property => &["variable.other.property", "support.type.property-name"],
            Self::Tag => &["entity.name.tag"],
            Self::Attribute => &["entity.other.attribute-name"],
            Self::Punctuation => &["punctuation"],
            Self::TemplateExpression => &[
                "punctuation.definition.template-expression.begin",
                "punctuation.definition.template-expression.end",
            ],
            Self::Heading => &["markup.heading"],
            Self::Emphasis => &["emphasis"],
            Self::Strong => &["strong"],
            Self::Link => &["markup.underline.link", "markup.underline"],
            Self::RawInline => &["markup.inline.raw"],
            Self::Invalid => &["invalid"],
        }
    }

    // Contextual slots follow the stable public capture IDs without extending the enum.
    pub(crate) fn style_slots() -> impl Iterator<Item = (CaptureStyleId, Self, &'static [&'static str])> {
        const BLOCK: &[&str] = &["punctuation", "meta.block"];
        const EMBEDDED: &[&str] = &["punctuation", "meta.embedded"];
        Self::ALL.into_iter().skip(1)
            .map(|c| (c.style_id(), c, c.textmate_scopes()))
            .chain([
                (CaptureStyleId::BLOCK_PUNCTUATION, Self::Punctuation, BLOCK),
                (CaptureStyleId::EMBEDDED_PUNCTUATION, Self::Punctuation, EMBEDDED),
            ])
    }

    /// Semantic token selectors overlaid after `tokenColors` compilation.
    #[must_use]
    pub const fn semantic_token_keys(self) -> &'static [&'static str] {
        match self {
            Self::Comment => &["comment"],
            Self::Keyword => &["keyword"],
            Self::KeywordControl => &["keyword.control"],
            Self::Operator => &["operator"],
            Self::String => &["string"],
            Self::Regex => &["regexp"],
            Self::Number => &["number"],
            Self::Constant => &["variable.readonly", "variable.constant"],
            Self::Function => &["function"],
            Self::Method => &["method"],
            Self::Macro => &["macro"],
            Self::Type => &["type", "class"],
            Self::BuiltinType => &["type.defaultLibrary"],
            Self::Interface => &["interface"],
            Self::Namespace => &["namespace"],
            Self::Struct => &["struct"],
            Self::Enum => &["enum"],
            Self::EnumMember => &["enumMember"],
            Self::Variable => &["variable"],
            Self::Parameter => &["parameter"],
            Self::Property => &["property"],
            _ => &[],
        }
    }
}

/// Raw VS Code `tokenColors` entry deserialized from JSONC.
#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct RawTokenColorRule {
    #[serde(default)]
    pub scope: Option<RawScope>,
    #[serde(default)]
    pub settings: RawTokenSettings,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum RawScope {
    One(String),
    Many(Vec<String>),
}

impl RawScope {
    pub(crate) fn for_each_selector(&self, mut f: impl FnMut(&str)) {
        match self {
            Self::One(s) => {
                for part in s.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        f(trimmed);
                    }
                }
            }
            Self::Many(items) => {
                for item in items {
                    for part in item.split(',') {
                        let trimmed = part.trim();
                        if !trimmed.is_empty() {
                            f(trimmed);
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawTokenSettings {
    pub foreground: Option<String>,
    pub font_style: Option<String>,
}

/// Raw VS Code `semanticTokenColors` value (hex string or settings object).
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum RawSemanticTokenStyle {
    Color(String),
    Detailed {
        foreground: Option<String>,
        #[serde(rename = "fontStyle")]
        font_style: Option<String>,
        bold: Option<bool>,
        italic: Option<bool>,
        underline: Option<bool>,
    },
}

pub(crate) fn parse_font_style(font_style: &str) -> (bool, bool, bool) {
    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    for token in font_style.split_whitespace() {
        match token {
            "bold" => bold = true,
            "italic" => italic = true,
            "underline" => underline = true,
            _ => {}
        }
    }
    (bold, italic, underline)
}

pub(crate) fn apply_textmate_settings(style: &mut HighlightStyle, settings: &RawTokenSettings) {
    if let Some(fg_str) = &settings.foreground
        && let Some(color) = Rgba8::parse_vscode_hex(fg_str)
    {
        style.fg = Some(color);
    }
    if let Some(font_style) = &settings.font_style {
        if font_style.trim().is_empty() {
            style.bold = false;
            style.italic = false;
            style.underline = false;
        } else {
            let (bold, italic, underline) = parse_font_style(font_style);
            style.bold = bold;
            style.italic = italic;
            style.underline = underline;
        }
    }
}

fn apply_semantic_style(style: &mut HighlightStyle, raw: &RawSemanticTokenStyle) {
    match raw {
        RawSemanticTokenStyle::Color(fg_str) => {
            if let Some(color) = Rgba8::parse_vscode_hex(fg_str) {
                style.fg = Some(color);
            }
        }
        RawSemanticTokenStyle::Detailed {
            foreground,
            font_style,
            bold,
            italic,
            underline,
        } => {
            if let Some(fg_str) = foreground
                && let Some(color) = Rgba8::parse_vscode_hex(fg_str)
            {
                style.fg = Some(color);
            }
            if let Some(fs) = font_style {
                if fs.trim().is_empty() {
                    style.bold = false;
                    style.italic = false;
                    style.underline = false;
                } else {
                    let (b, i, u) = parse_font_style(fs);
                    style.bold = b;
                    style.italic = i;
                    style.underline = u;
                }
            }
            if let Some(b) = bold {
                style.bold = *b;
            }
            if let Some(i) = italic {
                style.italic = *i;
            }
            if let Some(u) = underline {
                style.underline = *u;
            }
        }
    }
}

/// Checks if a TextMate selector matches `target` on dot boundaries, returning selector length.
fn scope_match_len(selector: &str, target: &str) -> Option<usize> {
    if selector == target {
        return Some(selector.len());
    }
    if target.starts_with(selector) && target.as_bytes().get(selector.len()) == Some(&b'.') {
        return Some(selector.len());
    }
    None
}

/// Compiles merged TextMate `tokenColors` and `semanticTokenColors` into an `O(1)` lookup table.
pub(crate) fn compile_syntax_table(
    editor_fg: Rgba8,
    token_colors: &[RawTokenColorRule],
    semantic_token_colors: &HashMap<String, RawSemanticTokenStyle>,
) -> Vec<HighlightStyle> {
    let mut default_style = HighlightStyle {
        fg: Some(editor_fg),
        bold: false,
        italic: false,
        underline: false,
    };
    for rule in token_colors {
        if rule.scope.is_none() {
            apply_textmate_settings(&mut default_style, &rule.settings);
        }
    }
    let slots = SyntaxCapture::style_slots();
    let mut table = Vec::with_capacity(1 + slots.size_hint().0);
    table.push(default_style);
    for (id, capture, scopes) in slots {
        let mut style = default_style;

        // Collect all matching (scope_specificity, rule_index, &RawTokenSettings).
        let mut best_fg: Option<(usize, usize, Rgba8)> = None;
        let mut best_font: Option<(usize, usize, &str)> = None;

        for target in scopes {
            for (rule_idx, rule) in token_colors.iter().enumerate() {
                let Some(scope) = &rule.scope else {
                    continue;
                };
                let mut rule_best: Option<usize> = None;
                scope.for_each_selector(|sel| {
                    if let Some(len) = scope_match_len(sel, target) {
                        rule_best = Some(rule_best.map_or(len, |prev| prev.max(len)));
                    }
                });
                let Some(spec_len) = rule_best else {
                    continue;
                };
                let score = (spec_len, rule_idx);

                if let Some(fg_str) = &rule.settings.foreground
                    && let Some(color) = Rgba8::parse_vscode_hex(fg_str)
                    && best_fg
                        .is_none_or(|(prev_len, prev_idx, _)| score >= (prev_len, prev_idx))
                {
                    best_fg = Some((score.0, score.1, color));
                }
                if let Some(fs) = &rule.settings.font_style
                    && best_font
                        .is_none_or(|(prev_len, prev_idx, _)| score >= (prev_len, prev_idx))
                {
                    best_font = Some((score.0, score.1, fs.as_str()));
                }
            }
            if best_fg.is_some() || best_font.is_some() {
                break;
            }
        }

        if let Some((_, _, fg)) = best_fg {
            style.fg = Some(fg);
        }
        if let Some((_, _, fs)) = best_font {
            if fs.trim().is_empty() {
                style.bold = false;
                style.italic = false;
                style.underline = false;
            } else {
                let (b, i, u) = parse_font_style(fs);
                style.bold = b;
                style.italic = i;
                style.underline = u;
            }
        }

        // Overlay semanticTokenColors overrides.
        for key in capture.semantic_token_keys() {
            if let Some(sem_style) = semantic_token_colors.get(*key) {
                apply_semantic_style(&mut style, sem_style);
            }
        }

        debug_assert_eq!(table.len(), usize::from(id.0));
        table.push(style);
    }

    table
}
