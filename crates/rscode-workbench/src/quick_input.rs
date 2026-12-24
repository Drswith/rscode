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
    /// Workspace Symbol Search (`#` prefix, `Cmd/Ctrl+T`, V1.3 M6).
    WorkspaceSymbols,
    /// Workspace Task Picker (`workbench.action.tasks.runTask`, V1.3 M6).
    TaskPicker,
    /// Color Theme live-preview picker (`Cmd/Ctrl+K Cmd/Ctrl+T`).
    ThemePicker,
}

/// Action yielded when selecting a candidate row inside Quick Input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickInputAction {
    /// Open or focus a workspace file by relative path (preview by default).
    OpenFile(PathBuf),
    /// Open a file and jump to a 0-based `(line_0, col_utf16)` location.
    OpenLocation {
        /// Workspace-relative or absolute path to open.
        path: PathBuf,
        /// 0-based line number.
        line_0: u32,
        /// 0-based UTF-16 column.
        col_utf16: u32,
    },
    /// Dispatch a registered workbench command ID.
    RunCommand(CommandId),
    /// Run the detected task at `index` inside `TasksUiState::tasks`.
    RunTask(usize),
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
            '#' => return QuickInputMode::WorkspaceSymbols,
            _ => {}
        }
    }
    if current == QuickInputMode::ThemePicker || current == QuickInputMode::TaskPicker {
        current
    } else {
        QuickInputMode::Files
    }
}

/// Strips the active routing prefix (`>`, `@`, `:`, `#`) for filter matching.
#[must_use]
pub fn strip_mode_prefix(query: &str) -> &str {
    query
        .strip_prefix('>')
        .or_else(|| query.strip_prefix('@'))
        .or_else(|| query.strip_prefix(':'))
        .or_else(|| query.strip_prefix('#'))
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

impl crate::WorkbenchApp {
    /// Computes candidate items matching the current Quick Input mode and query.
    #[must_use]
    pub fn quick_input_items(&self) -> Vec<QuickInputItem> {
        let needle = strip_mode_prefix(&self.quick_input_query);
        let needle_lower = needle.to_ascii_lowercase();
        match self.quick_input_mode {
            QuickInputMode::Files => {
                if let Some(index) = &self.workspace_index {
                    index
                        .fuzzy_match_files(needle, 100)
                        .into_iter()
                        .map(|cand| QuickInputItem {
                            label: cand.name,
                            detail: cand.rel_path.to_string_lossy().into_owned(),
                            hint: cand.language.display_name().to_owned(),
                            action: QuickInputAction::OpenFile(cand.rel_path),
                        })
                        .collect()
                } else {
                    self.workspace_files
                        .iter()
                        .filter(|f| {
                            needle_lower.is_empty()
                                || f.name.to_ascii_lowercase().contains(&needle_lower)
                                || f.rel_path
                                    .to_string_lossy()
                                    .to_ascii_lowercase()
                                    .contains(&needle_lower)
                        })
                        .map(|f| QuickInputItem {
                            label: f.name.clone(),
                            detail: f.rel_path.to_string_lossy().into_owned(),
                            hint: f.language.display_name().to_owned(),
                            action: QuickInputAction::OpenFile(f.rel_path.clone()),
                        })
                        .collect()
                }
            }
            QuickInputMode::Commands => self
                .commands
                .search(&needle_lower)
                .into_iter()
                .map(|desc| QuickInputItem {
                    label: desc.palette_label(),
                    detail: desc.id.0.to_owned(),
                    hint: self.keymap.display_binding_for(desc.id).unwrap_or_default(),
                    action: QuickInputAction::RunCommand(desc.id),
                })
                .collect(),
            QuickInputMode::Symbols => {
                let active_tab = self
                    .editor_groups
                    .active_group()
                    .and_then(crate::EditorGroup::active_tab_ref);
                if let Some(entry) = self.active_buffer_entry()
                    && !entry.syntax.symbols.is_empty()
                {
                    let file_name = active_tab
                        .map(|t| t.title.clone())
                        .unwrap_or_else(|| "buffer".to_owned());
                    return entry
                        .syntax
                        .symbols
                        .iter()
                        .filter(|s| {
                            needle_lower.is_empty()
                                || s.name.to_ascii_lowercase().contains(&needle_lower)
                        })
                        .map(|s| QuickInputItem {
                            label: s.name.clone(),
                            detail: file_name.clone(),
                            hint: format!("Ln {}", s.line_range.start() + 1),
                            action: QuickInputAction::GotoLine {
                                line: s.line_range.start() + 1,
                                col: Some(1),
                            },
                        })
                        .collect();
                }
                let active_path = active_tab.map(|t| t.rel_path.as_path());
                let file = active_path
                    .and_then(|p| self.workspace_files.iter().find(|f| f.rel_path == p))
                    .or_else(|| self.workspace_files.first());
                file.map(|f| {
                    f.symbols
                        .iter()
                        .filter(|s| {
                            needle_lower.is_empty()
                                || s.name.to_ascii_lowercase().contains(&needle_lower)
                        })
                        .map(|s| QuickInputItem {
                            label: s.name.clone(),
                            detail: f.name.clone(),
                            hint: format!("Ln {}", s.line),
                            action: QuickInputAction::GotoLine {
                                line: s.line,
                                col: Some(1),
                            },
                        })
                        .collect()
                })
                .unwrap_or_default()
            }
            QuickInputMode::GotoLine => {
                if let Some((line, col)) = parse_goto_line(&self.quick_input_query) {
                    let hint = col.map_or_else(
                        || format!("Line {line}"),
                        |c| format!("Line {line}, Column {c}"),
                    );
                    vec![QuickInputItem {
                        label: format!("Go to {hint}"),
                        detail: "Move cursor in active editor".to_owned(),
                        hint: "Enter".to_owned(),
                        action: QuickInputAction::GotoLine { line, col },
                    }]
                } else {
                    vec![QuickInputItem {
                        label: "Type a line number (e.g. 15 or 15:8)".to_owned(),
                        detail: "Go to Line/Column".to_owned(),
                        hint: ":".to_owned(),
                        action: QuickInputAction::GotoLine { line: 1, col: None },
                    }]
                }
            }
            QuickInputMode::WorkspaceSymbols | QuickInputMode::TaskPicker => {
                self.m6_quick_input_items(self.quick_input_mode, needle)
            }
            QuickInputMode::ThemePicker => self
                .theme_registry
                .all()
                .iter()
                .filter(|t| {
                    needle_lower.is_empty()
                        || t.label.to_ascii_lowercase().contains(&needle_lower)
                        || t.id.to_ascii_lowercase().contains(&needle_lower)
                })
                .map(|t| {
                    let hint = if t.id == self.committed_theme_id {
                        "Current".to_owned()
                    } else if t.is_dark {
                        "Dark".to_owned()
                    } else {
                        "Light".to_owned()
                    };
                    QuickInputItem {
                        label: t.label.clone(),
                        detail: t.id.clone(),
                        hint,
                        action: QuickInputAction::SelectTheme(t.id.clone()),
                    }
                })
                .collect(),
        }
    }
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
