//! Canonical capture name to [`CaptureStyleId`] bijection (`0..=33`).

use std::ops::Range;

use crate::CaptureStyleId;

impl CaptureStyleId {
    /// Punctuation inheriting the surrounding TextMate `meta.block` foreground.
    pub const BLOCK_PUNCTUATION: Self = Self(34);
    /// Punctuation inheriting `meta.embedded` inside a template substitution.
    pub const EMBEDDED_PUNCTUATION: Self = Self(35);
}

/// Byte span within a line associated with a resolved syntax capture style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    /// UTF-8 byte range relative to the line start.
    pub byte_range: Range<usize>,
    /// Pre-mapped capture style index.
    pub style_id: CaptureStyleId,
    /// Bracket pair color class (nesting level modulo 30), independent of the active theme.
    pub bracket_class: Option<u8>,
}

/// Maps a Tree-sitter capture name (with optional leading `@`) to its dense
/// [`CaptureStyleId`] (`0..=33`), matching `rscode-theme::SyntaxCapture` bijectively.
///
/// Unknown sub-captures fall back along dot-separated prefixes (for example,
/// `"keyword.control.conditional"` falls back to `"keyword.control"` -> `3`,
/// `"markup.heading.1"` falls back to `"markup.heading"` -> `27`).
#[must_use]
pub fn capture_style_id_for_name(name: &str) -> CaptureStyleId {
    let name = name.trim().trim_start_matches('@');
    if let Some(id) = exact_capture_style_id(name) {
        return id;
    }
    let mut prefix = name;
    while let Some((head, _)) = prefix.rsplit_once('.') {
        if let Some(id) = exact_capture_style_id(head) {
            return id;
        }
        prefix = head;
    }
    CaptureStyleId(0)
}

const fn exact_capture_style_id(name: &str) -> Option<CaptureStyleId> {
    let raw = match name.as_bytes() {
        b"comment" => 1,
        b"keyword.control"
        | b"keyword.conditional"
        | b"keyword.repeat"
        | b"keyword.return"
        | b"keyword.exception" => 3,
        b"keyword.operator" | b"operator" => 4,
        b"keyword"
        | b"keyword.function"
        | b"keyword.import"
        | b"keyword.storage"
        | b"keyword.modifier" => 2,
        b"string.escape" | b"string.special.escape" | b"escape" => 6,
        b"string.regexp" | b"string.regex" | b"regex" | b"regexp" => 7,
        b"string" | b"character" => 5,
        b"number" | b"float" => 8,
        b"boolean" => 9,
        b"constant.builtin" | b"constant" => 10,
        b"function.method" | b"method" => 12,
        b"function.macro" | b"macro" => 13,
        b"function" | b"function.builtin" | b"function.call" | b"constructor" => 11,
        b"type.builtin" => 15,
        b"type.interface" | b"interface" | b"trait" => 16,
        b"namespace" | b"module" => 17,
        b"type.struct" | b"struct" | b"class" => 18,
        b"type.enum" | b"enum" => 19,
        b"enum.member" | b"enumMember" | b"constant.enum" => 20,
        b"type" => 14,
        b"variable.parameter" | b"parameter" => 22,
        b"property" | b"field" | b"variable.member" | b"variable.other.member" => 23,
        b"variable" | b"variable.builtin" => 21,
        b"tag" => 24,
        b"attribute" => 25,
        b"punctuation.definition.template-expression" => 33,
        b"punctuation"
        | b"punctuation.bracket"
        | b"punctuation.delimiter"
        | b"punctuation.special" => 26,
        b"markup.heading" | b"heading" | b"text.title" => 27,
        b"markup.italic" | b"emphasis" | b"text.emphasis" => 28,
        b"markup.bold" | b"markup.strong" | b"strong" | b"text.strong" => 29,
        b"markup.link" | b"markup.underline" | b"link" | b"text.uri" => 30,
        b"markup.raw" | b"markup.inline.raw" | b"markup.raw.inline" | b"text.literal" => 31,
        b"invalid" | b"error" => 32,
        _ => return None,
    };
    Some(CaptureStyleId(raw))
}

// Resolve nesting on the syntax worker so a viewport can start mid-pair, even after folds.
pub(crate) fn classify_brackets(rope: &ropey::Rope, lines: &mut [Vec<HighlightSpan>]) {
    let mut stack = Vec::new();
    let mut split = Vec::new();
    for (line, spans) in rope.lines().zip(lines) {
        let mut rest = spans.iter().cloned().peekable();
        for (byte, ch) in line.bytes().enumerate() {
            if !matches!(ch, b'(' | b')' | b'[' | b']' | b'{' | b'}') {
                continue;
            }
            while rest.peek().is_some_and(|s| s.byte_range.end <= byte) {
                split.push(rest.next().unwrap());
            }
            let token = rest.peek_mut().filter(|s| s.byte_range.contains(&byte));
            let style_id = token.as_ref().map_or(CaptureStyleId::default(), |s| s.style_id);
            // Ignore comments, strings, escapes, regular expressions and template delimiters.
            if matches!(style_id.0, 1 | 5..=7 | 33) {
                continue;
            }
            let depth = stack.len();
            let level = match ch {
                b'(' | b'[' | b'{' => {
                    stack.push(match ch {
                        b'(' => b')',
                        b'[' => b']',
                        _ => b'}',
                    });
                    depth
                }
                _ if stack.last() == Some(&ch) => {
                    stack.pop();
                    stack.len()
                }
                _ => continue,
            };
            if let Some(s) = token {
                if s.byte_range.start < byte {
                    split.push(HighlightSpan {
                        byte_range: s.byte_range.start..byte,
                        style_id,
                        bracket_class: None,
                    });
                }
                s.byte_range.start = byte + 1;
                if s.byte_range.is_empty() {
                    rest.next();
                }
            }
            split.push(HighlightSpan {
                byte_range: byte..byte + 1,
                style_id,
                // colorizedBracketPairsDecorationProvider.ts: getInlineClassNameOfLevel.
                bracket_class: Some((level % 30) as u8),
            });
        }
        if !split.is_empty() {
            split.extend(rest);
            std::mem::swap(spans, &mut split);
            split.clear();
        }
    }
}

#[test]
fn nested_bracket_classes_cross_lines_and_skip_strings_and_comments() {
    let source = ropey::Rope::from_str("function f() {\n  // }\n  const π = ['{', `${g()}`];\n}");
    let snap = crate::SyntaxEngine::new().parse_full(
        rscode_core::BufferId(1), 1, crate::LanguageId::TypeScript, &source,
    );
    let classes: Vec<_> = snap.line_highlights.iter().flatten().filter_map(|s| s.bracket_class).collect();
    assert_eq!(classes, [0, 0, 0, 1, 2, 2, 1, 0]);
    assert_eq!(snap.line_highlights[2].iter().filter(|s| s.style_id == CaptureStyleId(33)).count(), 2);
}
