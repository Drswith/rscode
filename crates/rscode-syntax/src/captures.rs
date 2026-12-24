//! Canonical capture name to [`CaptureStyleId`] bijection (`0..=32`).

use crate::CaptureStyleId;

/// Maps a Tree-sitter capture name (with optional leading `@`) to its dense
/// [`CaptureStyleId`] (`0..=32`), matching `rscode-theme::SyntaxCapture` bijectively.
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
