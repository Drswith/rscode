//! Dual-track pure-Rust `syntect` (`default-fancy`) TextMate grammar engine (M7, `ADR-0002`).
//!
//! Uses `syntect`'s pure-Rust `fancy-regex` backend — zero C Oniguruma FFI.

mod tm_converter;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use ropey::Rope;
use rscode_core::BufferId;
use syntect::parsing::{
    ParseState, ScopeStack, SyntaxDefinition, SyntaxSet, SyntaxSetBuilder,
};

use crate::{CaptureStyleId, HighlightSpan, LanguageId, SyntaxSnapshot};
use tm_converter::{convert_tm_value_to_sublime_yaml, parse_xml_plist_to_json};

/// Selects which highlighting engine handles a given document (`ADR-0002`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SyntaxEngineTrack {
    /// Built-in incremental Tree-sitter AST engine.
    TreeSitterNative,
    /// Pure-Rust `syntect` (`default-fancy`) TextMate grammar engine.
    SyntectFancyRegex {
        /// Root TextMate scope name (e.g. `"source.prisma"`, `"text.html.vue"`).
        scope_name: String,
    },
}

/// Errors produced when loading or executing TextMate grammars on the `syntect` track.
#[derive(Debug, PartialEq, Eq)]
pub enum TextMateError {
    /// Filesystem I/O failure while reading a grammar file.
    Io(String),
    /// Invalid or unsupported `.tmLanguage.json` / `.tmLanguage` payload.
    InvalidGrammar(String),
    /// `syntect` rejected the converted `.sublime-syntax` definition.
    Compile(String),
    /// Requested root scope is not registered in the [`TextMateGrammarRegistry`].
    UnknownScope(String),
}

impl std::fmt::Display for TextMateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "TextMate I/O error: {msg}"),
            Self::InvalidGrammar(msg) => write!(f, "invalid TextMate grammar: {msg}"),
            Self::Compile(msg) => write!(f, "syntect compile error: {msg}"),
            Self::UnknownScope(scope) => write!(f, "unknown TextMate scope: {scope}"),
        }
    }
}

impl std::error::Error for TextMateError {}

/// Registry of dynamically loaded TextMate grammars executed via pure-Rust `syntect` (`default-fancy`).
#[derive(Clone, Default)]
pub struct TextMateGrammarRegistry {
    definitions: Vec<SyntaxDefinition>,
    scope_to_index: HashMap<String, usize>,
    ext_to_scope: HashMap<String, String>,
    filename_to_scope: HashMap<String, String>,
    syntax_set: Option<SyntaxSet>,
    skipped_patterns: usize,
}

impl std::fmt::Debug for TextMateGrammarRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextMateGrammarRegistry")
            .field("scopes", &self.scope_to_index.len())
            .field("compiled", &self.syntax_set.is_some())
            .finish()
    }
}

impl TextMateGrammarRegistry {
    /// Creates an empty [`TextMateGrammarRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads a `.tmLanguage.json` grammar string and registers its root scope.
    pub fn load_tm_language_json(&mut self, json: &str) -> Result<String, TextMateError> {
        let value: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| TextMateError::InvalidGrammar(e.to_string()))?;
        self.register_value(&value, &[])
    }

    /// Loads a `.tmLanguage.json` grammar with explicit VS Code `contributes.languages` extensions
    /// and exact filenames (e.g. `["Dockerfile"]`).
    pub fn load_tm_language_json_with_bindings(
        &mut self,
        json: &str,
        extensions: &[String],
        filenames: &[String],
    ) -> Result<String, TextMateError> {
        let value: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| TextMateError::InvalidGrammar(e.to_string()))?;
        let scope = self.register_value(&value, extensions)?;
        for name in filenames {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                self.filename_to_scope
                    .insert(trimmed.to_ascii_lowercase(), scope.clone());
            }
        }
        Ok(scope)
    }

    /// Loads a legacy XML plist `.tmLanguage` grammar string and registers its root scope.
    pub fn load_tm_language_xml(&mut self, xml: &str) -> Result<String, TextMateError> {
        let value = parse_xml_plist_to_json(xml)?;
        self.register_value(&value, &[])
    }

    /// Loads a legacy XML plist `.tmLanguage` grammar with explicit VS Code `contributes.languages`
    /// extensions and exact filenames (e.g. `["Dockerfile"]`).
    pub fn load_tm_language_xml_with_bindings(
        &mut self,
        xml: &str,
        extensions: &[String],
        filenames: &[String],
    ) -> Result<String, TextMateError> {
        let value = parse_xml_plist_to_json(xml)?;
        let scope = self.register_value(&value, extensions)?;
        for name in filenames {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                self.filename_to_scope
                    .insert(trimmed.to_ascii_lowercase(), scope.clone());
            }
        }
        Ok(scope)
    }

    /// Pre-compiles the internal `SyntaxSet` so immutable [`Arc`] snapshots can be shared across threads.
    pub fn compile(&mut self) {
        let _ = self.ensure_syntax_set();
    }

    /// Loads a `.tmLanguage.json` or XML plist `.tmLanguage` file from disk.
    pub fn load_from_path(&mut self, path: &Path) -> Result<String, TextMateError> {
        let raw = fs::read_to_string(path).map_err(|e| TextMateError::Io(e.to_string()))?;
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            || raw.trim_start().starts_with('{');
        if is_json {
            self.load_tm_language_json(&raw)
        } else {
            self.load_tm_language_xml(&raw)
        }
    }

    fn register_value(
        &mut self,
        value: &serde_json::Value,
        extra_extensions: &[String],
    ) -> Result<String, TextMateError> {
        let converted = convert_tm_value_to_sublime_yaml(value, &self.scope_to_index_strings())?;
        let def = SyntaxDefinition::load_from_str(
            &converted.sublime_yaml,
            false,
            Some(&converted.display_name),
        )
        .map_err(|e| TextMateError::Compile(e.to_string()))?;

        let scope = converted.scope_name;
        self.skipped_patterns += converted.skipped_patterns;

        for ext in converted
            .file_extensions
            .iter()
            .chain(extra_extensions.iter())
        {
            let norm = ext.trim().trim_start_matches('.').to_ascii_lowercase();
            if !norm.is_empty() {
                self.ext_to_scope.insert(norm, scope.clone());
            }
        }

        if let Some(&idx) = self.scope_to_index.get(&scope) {
            self.definitions[idx] = def;
        } else {
            let idx = self.definitions.len();
            self.definitions.push(def);
            self.scope_to_index.insert(scope.clone(), idx);
        }
        self.syntax_set = None;
        Ok(scope)
    }

    fn scope_to_index_strings(&self) -> HashMap<String, String> {
        self.scope_to_index
            .keys()
            .map(|k| (k.clone(), k.clone()))
            .collect()
    }

    fn ensure_syntax_set(&mut self) -> &SyntaxSet {
        if self.syntax_set.is_none() {
            let mut builder = SyntaxSetBuilder::new();
            builder.add_plain_text_syntax();
            for def in &self.definitions {
                builder.add(def.clone());
            }
            self.syntax_set = Some(builder.build());
        }
        self.syntax_set.as_ref().expect("syntax set built")
    }

    /// Resolves a registered TextMate scope name matching `path` by filename or extension.
    #[must_use]
    pub fn find_scope_for_path(&self, path: &Path) -> Option<String> {
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && let Some(scope) = self.filename_to_scope.get(&name.to_ascii_lowercase())
        {
            return Some(scope.clone());
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && let Some(scope) = self.ext_to_scope.get(&ext.to_ascii_lowercase())
        {
            return Some(scope.clone());
        }
        None
    }

    /// Selects the optimal highlighting track for `path`.
    ///
    /// Built-in Tree-sitter languages always stay on [`SyntaxEngineTrack::TreeSitterNative`];
    /// long-tail languages fall through to [`SyntaxEngineTrack::SyntectFancyRegex`] when a
    /// matching TextMate grammar is registered.
    #[must_use]
    pub fn select_track_for_path(&self, path: &Path) -> SyntaxEngineTrack {
        if LanguageId::from_path(path) != LanguageId::PlainText {
            return SyntaxEngineTrack::TreeSitterNative;
        }
        if let Some(scope_name) = self.find_scope_for_path(path) {
            return SyntaxEngineTrack::SyntectFancyRegex { scope_name };
        }
        SyntaxEngineTrack::TreeSitterNative
    }

    /// Highlights a single line under `scope_name`, returning strictly sorted, non-overlapping spans.
    pub fn highlight_line(
        &mut self,
        scope_name: &str,
        line: &str,
    ) -> Result<Vec<HighlightSpan>, TextMateError> {
        let ss = self.ensure_syntax_set();
        let syntax = ss
            .find_syntax_by_scope(
                scope_name
                    .parse()
                    .map_err(|_| TextMateError::UnknownScope(scope_name.to_owned()))?,
            )
            .ok_or_else(|| TextMateError::UnknownScope(scope_name.to_owned()))?;
        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        Ok(highlight_single_line(ss, &mut state, &mut stack, line))
    }

    /// Highlights an entire `rope` under `scope_name`, returning a standard [`SyntaxSnapshot`].
    pub fn highlight_rope(
        &mut self,
        buffer_id: BufferId,
        version: u64,
        scope_name: &str,
        rope: &Rope,
    ) -> Result<Arc<SyntaxSnapshot>, TextMateError> {
        self.compile();
        self.highlight_rope_compiled(buffer_id, version, scope_name, rope)
    }

    /// Highlights an entire `rope` using a pre-compiled registry (`&self`, lock-free for worker threads).
    pub fn highlight_rope_compiled(
        &self,
        buffer_id: BufferId,
        version: u64,
        scope_name: &str,
        rope: &Rope,
    ) -> Result<Arc<SyntaxSnapshot>, TextMateError> {
        let Some(ss) = self.syntax_set.as_ref() else {
            return Err(TextMateError::Compile(
                "TextMateGrammarRegistry not compiled".to_owned(),
            ));
        };
        let syntax = ss
            .find_syntax_by_scope(
                scope_name
                    .parse()
                    .map_err(|_| TextMateError::UnknownScope(scope_name.to_owned()))?,
            )
            .ok_or_else(|| TextMateError::UnknownScope(scope_name.to_owned()))?;

        let mut state = ParseState::new(syntax);
        let mut stack = ScopeStack::new();
        let line_count = rope.len_lines().max(1);
        let mut line_highlights = Vec::with_capacity(line_count);
        for line_idx in 0..line_count {
            let line_owned = rope.line(line_idx).to_string();
            let trimmed = line_owned.trim_end_matches(['\r', '\n']);
            line_highlights.push(highlight_single_line(ss, &mut state, &mut stack, trimmed));
        }

        crate::captures::classify_brackets(rope, &mut line_highlights);
        Ok(Arc::new(SyntaxSnapshot {
            buffer_id,
            version,
            language: LanguageId::PlainText,
            line_highlights,
            folds: Vec::new(),
            symbols: Vec::new(),
        }))
    }

    /// Returns all registered root TextMate scope names.
    #[must_use]
    pub fn loaded_scopes(&self) -> Vec<String> {
        let mut scopes: Vec<String> = self.scope_to_index.keys().cloned().collect();
        scopes.sort();
        scopes
    }

    /// Number of individual regex rules skipped gracefully due to `fancy-regex` incompatibility.
    #[must_use]
    pub const fn skipped_patterns(&self) -> usize {
        self.skipped_patterns
    }
}

fn highlight_single_line(
    ss: &SyntaxSet,
    state: &mut ParseState,
    stack: &mut ScopeStack,
    line: &str,
) -> Vec<HighlightSpan> {
    let Ok(ops) = state.parse_line(line, ss) else {
        return Vec::new();
    };
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut cursor = 0_usize;
    let line_len = line.len();

    for (pos, op) in ops {
        let next = pos.min(line_len);
        if next > cursor {
            let style_id = scope_stack_to_capture_style_id(stack);
            if style_id != CaptureStyleId(0) {
                if let Some(last) = spans.last_mut()
                    && last.byte_range.end == cursor
                    && last.style_id == style_id
                {
                    last.byte_range.end = next;
                } else {
                    spans.push(HighlightSpan {
                        byte_range: cursor..next,
                        bracket_class: None,
                        style_id,
                    });
                }
            }
            cursor = next;
        }
        let _ = stack.apply(&op);
    }

    if line_len > cursor {
        let style_id = scope_stack_to_capture_style_id(stack);
        if style_id != CaptureStyleId(0) {
            if let Some(last) = spans.last_mut()
                && last.byte_range.end == cursor
                && last.style_id == style_id
            {
                last.byte_range.end = line_len;
            } else {
                spans.push(HighlightSpan {
                    byte_range: cursor..line_len,
                    bracket_class: None,
                    style_id,
                });
            }
        }
    }

    spans
}

/// Maps the innermost matching TextMate scope in `stack` to a canonical [`CaptureStyleId`]
/// (`0..=33`) matching `rscode-theme::SyntaxCapture`.
#[must_use]
pub fn scope_stack_to_capture_style_id(stack: &ScopeStack) -> CaptureStyleId {
    for scope in stack.as_slice().iter().rev() {
        let text = scope.build_string();
        let id = textmate_scope_to_capture_style_id(&text);
        if id != CaptureStyleId(0) {
            return id;
        }
    }
    CaptureStyleId(0)
}

/// Maps a single TextMate scope string (e.g. `"keyword.control.dockerfile"`) to a
/// canonical [`CaptureStyleId`] (`0..=33`).
#[must_use]
pub fn textmate_scope_to_capture_style_id(scope: &str) -> CaptureStyleId {
    let mut prefix = scope.trim();
    loop {
        if let Some(id) = exact_tm_scope_style(prefix) {
            return id;
        }
        match prefix.rsplit_once('.') {
            Some((head, _)) => prefix = head,
            None => return CaptureStyleId(0),
        }
    }
}

const fn exact_tm_scope_style(scope: &str) -> Option<CaptureStyleId> {
    let raw = match scope.as_bytes() {
        b"comment" => 1,
        b"keyword.control" => 3,
        b"keyword.operator" => 4,
        b"keyword" | b"storage.type" | b"storage.modifier" => 2,
        b"constant.character.escape" => 6,
        b"string.regexp" => 7,
        b"string" => 5,
        b"constant.numeric" => 8,
        b"constant.language.boolean" => 9,
        b"constant.language" | b"variable.other.constant" | b"support.constant" => 10,
        b"entity.name.function.method" => 12,
        b"entity.name.function.macro" => 13,
        b"entity.name.function" | b"support.function" => 11,
        b"support.type" => 15,
        b"entity.name.type.interface" => 16,
        b"entity.name.namespace" => 17,
        b"entity.name.type.struct" | b"entity.name.type.class" => 18,
        b"entity.name.type.enum" => 19,
        b"variable.other.enummember" => 20,
        b"entity.name.type" => 14,
        b"variable.parameter" => 22,
        b"variable.other.property" | b"support.type.property-name" => 23,
        b"variable" => 21,
        b"entity.name.tag" => 24,
        b"entity.other.attribute-name" => 25,
        b"punctuation.definition.template-expression" => 33,
        b"punctuation" => 26,
        b"markup.heading" => 27,
        b"markup.italic" | b"emphasis" => 28,
        b"markup.bold" | b"strong" => 29,
        b"markup.underline.link" | b"markup.underline" => 30,
        b"markup.inline.raw" => 31,
        b"invalid" => 32,
        _ => return None,
    };
    Some(CaptureStyleId(raw))
}
