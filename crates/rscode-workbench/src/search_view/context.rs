//! searchView.ts::onContextMenu, searchActionsCopy.ts and searchActionsRemoveReplace.ts.
//! Commands are selected against the actual row, independent of the active editor.
use super::{SearchViewAction, SearchViewState};
use crate::explorer::row::row_menu_with_env;
use crate::menus::MenuId;
use cpui::{Response, Ui};
use rscode_workspace::{FileSearchGroup, SearchMatch};
use std::fmt::Write;

const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

fn copy_line(out: &mut String, m: &SearchMatch) {
    // VS Code columns are UTF-16, not the byte offsets produced by the search worker.
    let column = m
        .line_text
        .get(..m.byte_col)
        .unwrap_or("")
        .encode_utf16()
        .count()
        + 1;
    let _ = write!(out, "{},{}: {}", m.line + 1, column, m.line_text);
}

fn copy_file(out: &mut String, state: &SearchViewState, file: &FileSearchGroup) {
    let _ = write!(
        out,
        "{}",
        state.workspace_root.join(&file.rel_path).display()
    );
    for m in &file.matches {
        out.push_str(NEWLINE);
        out.push_str("  ");
        copy_line(out, m);
    }
}

pub(super) fn menu(
    ui: &mut Ui<'_>,
    r: &Response,
    state: &SearchViewState,
    file: &FileSearchGroup,
    line: Option<&SearchMatch>,
    keymap: Option<&rscode_workspace::KeychordMachine>,
) -> Option<SearchViewAction> {
    let env = crate::menus::MenuWhenEnv::for_context_menu()
        .for_search_row(line.is_some(), state.replace_expanded);
    let command = row_menu_with_env(ui, r, MenuId::SearchContext, env, keymap, |cmd| match cmd {
        "search.action.remove" | "search.action.copyMatch" | "search.action.copyAll" => true,
        "search.action.copyPath" | "search.action.revealInSideBar" => true,
        "search.action.replaceAllInFile" => true,
        "search.action.includeFileTypeInSearch" | "search.action.excludeFileTypeFromSearch" => file
            .rel_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                !ext.is_empty() && !ext.contains([',', '*', '?', '[', ']', '{', '}', '\\'])
            }),
        _ => false,
    })?;
    match command {
        "search.action.revealInSideBar" => {
            Some(SearchViewAction::RevealInExplorer(file.rel_path.clone()))
        }
        "search.action.remove" => Some(if let Some(m) = line {
            SearchViewAction::DismissMatch {
                rel_path: m.rel_path.clone(),
                match_id: m.match_id,
            }
        } else {
            SearchViewAction::DismissFile {
                rel_path: file.rel_path.clone(),
            }
        }),
        "search.action.replaceAllInFile" => Some(SearchViewAction::ReplaceFile {
            rel_path: file.rel_path.clone(),
        }),
        "search.action.includeFileTypeInSearch" | "search.action.excludeFileTypeFromSearch" => {
            Some(SearchViewAction::FilterType {
                include: command == "search.action.includeFileTypeInSearch",
                extension: file.rel_path.extension()?.to_string_lossy().into_owned(),
            })
        }
        _ => {
            let mut text = String::new();
            if command == "search.action.copyAll" {
                for f in state.results.groups() {
                    if !text.is_empty() {
                        text.push_str(NEWLINE);
                        text.push_str(NEWLINE);
                    }
                    copy_file(&mut text, state, f);
                }
            } else if command == "search.action.copyPath" {
                let _ = write!(
                    text,
                    "{}",
                    state.workspace_root.join(&file.rel_path).display()
                );
            } else if let Some(m) = line {
                copy_line(&mut text, m);
            } else {
                copy_file(&mut text, state, file);
            }
            ui.copy_text(text);
            None
        }
    }
}

#[test]
fn copied_columns_use_utf16_code_units() {
    let mut out = String::new();
    copy_line(
        &mut out,
        &SearchMatch {
            match_id: 1,
            rel_path: "lib.rs".into(),
            line: 1,
            byte_col: 7,
            match_len: 1,
            line_text: "字😀x".into(),
        },
    );
    assert_eq!(out, "2,4: 字😀x");
}

#[test]
fn file_type_filters_preserve_the_other_field_and_avoid_duplicates() {
    let mut state = SearchViewState::default();
    state.filter_type(true, "rs");
    state.filter_type(true, "ts");
    state.filter_type(true, "rs");
    state.filter_type(false, "js");
    assert!(state.filters_expanded);
    assert_eq!(state.include_globs, "*.rs, *.ts");
    assert_eq!(state.exclude_globs, "*.js");
}
