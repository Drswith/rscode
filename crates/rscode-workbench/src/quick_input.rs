//! Floating Quick Input overlay routing (`""`, `>`, `@`, `:`, and `ThemePicker`).

use std::path::PathBuf;

use rscode_workspace::CommandId;

/// Active Quick Input mode selected by shortcut or typed prefix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuickInputMode {
    /// File Quick Open (no prefix, `Cmd/Ctrl+P`).
    #[default]
    Files,
    /// Command Palette (`>` prefix, `Cmd/Ctrl+Shift+P` / `F1`).
    Commands,
    /// Document Symbol Outline (`@` prefix).
    Symbols,
    /// Go to Line/Column (`:` prefix, `Ctrl+G`).
    GotoLine,
    /// Color Theme live-preview picker (`Cmd/Ctrl+K Cmd/Ctrl+T`).
    ThemePicker,
}

/// Action yielded when selecting a candidate row inside Quick Input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickInputAction {
    /// Open or focus a workspace file by relative path (preview by default).
    OpenFile(PathBuf),
    /// Dispatch a registered workbench command ID.
    RunCommand(CommandId),
    /// Jump to a 1-based line (and optional 1-based column) in the active tab.
    GotoLine {
        /// Target 1-based line number.
        line: u32,
        /// Optional target 1-based column number.
        col: Option<u32>,
    },
    /// Commit the chosen theme ID and persist `settings.json`.
    SelectTheme(String),
}

/// One rendered row in the floating Quick Input dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickInputItem {
    /// Primary display label.
    pub label: String,
    /// Secondary path/category/description text.
    pub detail: String,
    /// Right-aligned hint (such as formatted keybinding or line number).
    pub hint: String,
    /// Associated execution payload.
    pub action: QuickInputAction,
}

/// Derives the active Quick Input mode from query prefix while preserving `ThemePicker`
/// unless the user explicitly types a routing prefix (`>`, `@`, or `:`).
#[must_use]
pub fn mode_for_query(current: QuickInputMode, query: &str) -> QuickInputMode {
    if let Some(first) = query.chars().next() {
        match first {
            '>' => return QuickInputMode::Commands,
            '@' => return QuickInputMode::Symbols,
            ':' => return QuickInputMode::GotoLine,
            _ => {}
        }
    }
    if current == QuickInputMode::ThemePicker {
        QuickInputMode::ThemePicker
    } else {
        QuickInputMode::Files
    }
}

/// Strips the active routing prefix (`>`, `@`, `:`) for filter matching.
#[must_use]
pub fn strip_mode_prefix(query: &str) -> &str {
    query
        .strip_prefix('>')
        .or_else(|| query.strip_prefix('@'))
        .or_else(|| query.strip_prefix(':'))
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
        Some(col_str) if !col_str.trim().is_empty() => Some(col_str.trim().parse::<u32>().ok()?.max(1)),
        _ => None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((line, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_four_prefixes_and_preserves_theme_picker_mode() {
        assert_eq!(
            mode_for_query(QuickInputMode::Files, "lib.rs"),
            QuickInputMode::Files
        );
        assert_eq!(
            mode_for_query(QuickInputMode::Files, ">theme"),
            QuickInputMode::Commands
        );
        assert_eq!(
            mode_for_query(QuickInputMode::Commands, "@Workbench"),
            QuickInputMode::Symbols
        );
        assert_eq!(
            mode_for_query(QuickInputMode::Symbols, ":14:7"),
            QuickInputMode::GotoLine
        );
        assert_eq!(
            mode_for_query(QuickInputMode::GotoLine, ""),
            QuickInputMode::Files
        );
        assert_eq!(
            mode_for_query(QuickInputMode::ThemePicker, "light"),
            QuickInputMode::ThemePicker
        );
        assert_eq!(
            mode_for_query(QuickInputMode::ThemePicker, ">zen"),
            QuickInputMode::Commands
        );
    }

    #[test]
    fn parses_goto_line_and_optional_column() {
        assert_eq!(parse_goto_line(":42"), Some((42, None)));
        assert_eq!(parse_goto_line(":14:7"), Some((14, Some(7))));
        assert_eq!(parse_goto_line("0:0"), Some((1, Some(1))));
        assert_eq!(parse_goto_line(":abc"), None);
        assert_eq!(parse_goto_line(":1:2:3"), None);
    }
}
