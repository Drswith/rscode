//! Prefix routing, `:line:col` parsing, compound `path:line:col` / `#Lline` parsing, and symbol categorization (`DRS-320`).

use crate::quick_input::QuickInputMode;

/// Parsed compound file location query (`path:line:col`, `path:line`, or `path#Lline`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedFileQuery<'a> {
    /// File path portion used for fuzzy matching.
    pub path_query: &'a str,
    /// Optional 1-based target line number.
    pub line_1: Option<u32>,
    /// Optional 1-based target column number.
    pub col_1: Option<u32>,
}

/// Derives the active Quick Input mode from query prefix while preserving modal pickers
/// (`ThemePicker`, `TaskPicker`, `InstallVsixPath`) unless the user types an explicit prefix.
#[must_use]
pub fn mode_for_query(current: QuickInputMode, query: &str) -> QuickInputMode {
    if matches!(
        current,
        QuickInputMode::EditorPicker | QuickInputMode::RemoveRootFolder
        | QuickInputMode::TerminalColor(_) | QuickInputMode::TerminalIcon(_)
        | QuickInputMode::Profiles | QuickInputMode::Snippets
        | QuickInputMode::MoveView | QuickInputMode::MoveViewDestination
    ) {
        return current;
    }
    if query.starts_with('?') {
        return QuickInputMode::Help;
    }
    if query.starts_with("@:") {
        return QuickInputMode::CategorizedSymbols;
    }
    if let Some(first) = query.chars().next() {
        match first {
            '>' => return QuickInputMode::Commands,
            '@' => return QuickInputMode::Symbols,
            ':' => return QuickInputMode::GotoLine,
            '#' => return QuickInputMode::WorkspaceSymbols,
            _ => {}
        }
    }
    if query.starts_with("view ") {
        return QuickInputMode::Views;
    }
    if query.starts_with("term ") {
        return QuickInputMode::Terminals;
    }
    if query.starts_with("task ") {
        return QuickInputMode::Tasks;
    }
    if query.starts_with("ext ") {
        return QuickInputMode::Extensions;
    }
    if matches!(
        current,
        QuickInputMode::ThemePicker
        | QuickInputMode::ConfigureLocale
        | QuickInputMode::LocalHistoryPicker
        | QuickInputMode::TaskPicker
        | QuickInputMode::InstallVsixPath
    ) {
        current
    } else {
        QuickInputMode::Files
    }
}

/// Strips the active routing prefix (`?`, `@:`, `>`, `@`, `:`, `#`, `view `, `term `, `task `, `ext `).
#[must_use]
pub fn strip_mode_prefix(query: &str) -> &str {
    query
        .strip_prefix("@:")
        .or_else(|| query.strip_prefix('?'))
        .or_else(|| query.strip_prefix('>'))
        .or_else(|| query.strip_prefix('@'))
        .or_else(|| query.strip_prefix(':'))
        .or_else(|| query.strip_prefix('#'))
        .or_else(|| query.strip_prefix("view "))
        .or_else(|| query.strip_prefix("term "))
        .or_else(|| query.strip_prefix("task "))
        .or_else(|| query.strip_prefix("ext "))
        .unwrap_or(query)
        .trim()
}

/// Parses `:line` or `:line:col` coordinates into 1-based `(line, Option<col>)`.
#[must_use]
pub fn parse_goto_line(query: &str) -> Option<(u32, Option<u32>)> {
    let trimmed = query.trim().strip_prefix(':').unwrap_or(query).trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.split(':');
    let line_str = parts.next()?.trim();
    let line = line_str.parse::<u32>().ok()?.max(1);
    let col = match parts.next() {
        Some(col_str) if !col_str.trim().is_empty() => {
            Some(col_str.trim().parse::<u32>().ok()?.max(1))
        }
        _ => None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((line, col))
}

/// Parses compound file queries such as `src/lib.rs:42:5`, `buffer.rs:42`, or `buffer.rs#L128`.
#[must_use]
pub fn parse_file_location_query(query: &str) -> ParsedFileQuery<'_> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return ParsedFileQuery {
            path_query: "",
            line_1: None,
            col_1: None,
        };
    }
    // Check `#L<line>` (and optional `C<col>` or `:<col>`), case-insensitive on L/C.
    if let Some(hash_idx) = trimmed.rfind('#') {
        let path_part = trimmed[..hash_idx].trim();
        let frag = trimmed[hash_idx + 1..].trim();
        if !path_part.is_empty()
            && let Some(rest) = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))
        {
            let sep_idx = rest.find(['C', 'c', ':']);
            let (line_str, col_str) = match sep_idx {
                Some(i) => (&rest[..i], Some(&rest[i + 1..])),
                None => (rest, None),
            };
            if let Ok(line_raw) = line_str.parse::<u32>() {
                let col_1 = col_str.and_then(|c| c.parse::<u32>().ok()).map(|c| c.max(1));
                return ParsedFileQuery {
                    path_query: path_part,
                    line_1: Some(line_raw.max(1)),
                    col_1,
                };
            }
        }
    }
    // Check trailing `:line:col` or `:line`, guarding Windows drive prefixes like `C:\foo`.
    let colon_positions: Vec<usize> = trimmed.match_indices(':').map(|(i, _)| i).collect();
    if colon_positions.len() >= 2 {
        let c2 = colon_positions[colon_positions.len() - 1];
        let c1 = colon_positions[colon_positions.len() - 2];
        let path_part = trimmed[..c1].trim();
        let line_str = trimmed[c1 + 1..c2].trim();
        let col_str = trimmed[c2 + 1..].trim();
        if !path_part.is_empty()
            && let (Ok(line_raw), Ok(col_raw)) = (line_str.parse::<u32>(), col_str.parse::<u32>())
        {
            return ParsedFileQuery {
                path_query: path_part,
                line_1: Some(line_raw.max(1)),
                col_1: Some(col_raw.max(1)),
            };
        }
    }
    if let Some(&c1) = colon_positions.last() {
        let path_part = trimmed[..c1].trim();
        let line_str = trimmed[c1 + 1..].trim();
        let is_drive_prefix = path_part.len() == 1
            && path_part
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic);
        if !path_part.is_empty()
            && !is_drive_prefix
            && let Ok(line_raw) = line_str.parse::<u32>()
        {
            return ParsedFileQuery {
                path_query: path_part,
                line_1: Some(line_raw.max(1)),
                col_1: None,
            };
        }
    }
    ParsedFileQuery {
        path_query: trimmed,
        line_1: None,
        col_1: None,
    }
}

/// Maps a symbol codicon string to a categorized outline heading (`@:` mode).
#[must_use]
pub fn symbol_category(kind_codicon: &str) -> &'static str {
    match kind_codicon {
        "symbol-function" | "symbol-method" | "symbol-constructor" => "Functions",
        "symbol-struct" | "symbol-class" => "Structs",
        "symbol-interface" => "Traits",
        "symbol-enum" | "symbol-enum-member" => "Enums",
        "symbol-constant" => "Constants",
        "symbol-module" | "symbol-namespace" | "symbol-package" => "Modules",
        "symbol-variable" | "symbol-field" | "symbol-property" => "Variables",
        _ => "Symbols",
    }
}

/// Canonical display order for categorized symbol groups (`@:` mode).
pub(crate) const SYMBOL_CATEGORY_ORDER: &[&str] = &[
    "Functions",
    "Structs",
    "Traits",
    "Enums",
    "Constants",
    "Modules",
    "Variables",
    "Symbols",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_all_prefixes_and_preserves_modal_pickers() {
        assert_eq!(mode_for_query(QuickInputMode::Files, "lib.rs"), QuickInputMode::Files);
        assert_eq!(mode_for_query(QuickInputMode::Files, ">theme"), QuickInputMode::Commands);
        assert_eq!(mode_for_query(QuickInputMode::Commands, "@Workbench"), QuickInputMode::Symbols);
        assert_eq!(mode_for_query(QuickInputMode::Files, "@:fn"), QuickInputMode::CategorizedSymbols);
        assert_eq!(mode_for_query(QuickInputMode::Symbols, ":14:7"), QuickInputMode::GotoLine);
        assert_eq!(mode_for_query(QuickInputMode::Files, "?"), QuickInputMode::Help);
        assert_eq!(mode_for_query(QuickInputMode::Files, "view term"), QuickInputMode::Views);
        assert_eq!(mode_for_query(QuickInputMode::Files, "term "), QuickInputMode::Terminals);
        assert_eq!(mode_for_query(QuickInputMode::Files, "task build"), QuickInputMode::Tasks);
        assert_eq!(mode_for_query(QuickInputMode::Files, "ext rust"), QuickInputMode::Extensions);
        assert_eq!(mode_for_query(QuickInputMode::GotoLine, ""), QuickInputMode::Files);
        assert_eq!(mode_for_query(QuickInputMode::ThemePicker, "light"), QuickInputMode::ThemePicker);
        assert_eq!(mode_for_query(QuickInputMode::ThemePicker, ">zen"), QuickInputMode::Commands);
    }

    #[test]
    fn parses_goto_line_and_compound_file_locations() {
        assert_eq!(parse_goto_line(":42"), Some((42, None)));
        assert_eq!(parse_goto_line(":14:7"), Some((14, Some(7))));
        assert_eq!(parse_goto_line("0:0"), Some((1, Some(1))));
        assert_eq!(parse_goto_line(":abc"), None);
        assert_eq!(parse_goto_line(":1:2:3"), None);

        assert_eq!(
            parse_file_location_query("crates/rscode-core/src/buffer.rs:128:12"),
            ParsedFileQuery {
                path_query: "crates/rscode-core/src/buffer.rs",
                line_1: Some(128),
                col_1: Some(12),
            }
        );
        assert_eq!(
            parse_file_location_query("buffer.rs:42"),
            ParsedFileQuery {
                path_query: "buffer.rs",
                line_1: Some(42),
                col_1: None,
            }
        );
        assert_eq!(
            parse_file_location_query("buffer.rs#L128"),
            ParsedFileQuery {
                path_query: "buffer.rs",
                line_1: Some(128),
                col_1: None,
            }
        );
        assert_eq!(
            parse_file_location_query("C:\\src\\main.rs:10:2"),
            ParsedFileQuery {
                path_query: "C:\\src\\main.rs",
                line_1: Some(10),
                col_1: Some(2),
            }
        );
        assert_eq!(
            parse_file_location_query("buffer.rs"),
            ParsedFileQuery {
                path_query: "buffer.rs",
                line_1: None,
                col_1: None,
            }
        );
        assert_eq!(symbol_category("symbol-function"), "Functions");
        assert_eq!(symbol_category("symbol-struct"), "Structs");
        assert_eq!(symbol_category("symbol-interface"), "Traits");
    }
}
