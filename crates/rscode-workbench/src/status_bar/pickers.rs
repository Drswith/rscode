//! QuickPick candidate providers and mutation handlers for every Status Bar item (`DRS-325`).

use std::process::Command;

use rscode_core::{EditCommand, LineEnding, Selection, SelectionSet};
use rscode_syntax::LanguageId;
use rscode_workspace::CommandId;

use super::{AVAILABLE_ENCODINGS, active_buffer_indentation, convert_leading_indentation};
use crate::WorkbenchApp;
use crate::editor_groups::EditorGroup;
use crate::quick_input::{QuickInputAction, QuickInputItem, QuickInputMode};

/// All supported language modes surfaced by `Change Language Mode`.
const ALL_LANGUAGES: [LanguageId; 12] = [
    LanguageId::PlainText,
    LanguageId::Rust,
    LanguageId::TypeScript,
    LanguageId::Tsx,
    LanguageId::JavaScript,
    LanguageId::Json,
    LanguageId::Toml,
    LanguageId::Markdown,
    LanguageId::Python,
    LanguageId::Bash,
    LanguageId::Css,
    LanguageId::Html,
];

/// Builds QuickPick items for any Status Bar picker [`QuickInputMode`].
#[must_use]
pub(crate) fn status_bar_picker_items(
    app: &WorkbenchApp,
    mode: QuickInputMode,
    query_lower: &str,
) -> Vec<QuickInputItem> {
    match mode {
        QuickInputMode::RemotePicker => vec![
            QuickInputItem::new(
                "Connect to Remote SSH Host...",
                "Open a workspace over rscode-server",
                "",
                QuickInputAction::RunCommand(CommandId::SHOW_COMMANDS),
            ),
            QuickInputItem::new(
                "Close Remote Connection",
                app.remote.status_badge().unwrap_or("Local window"),
                "",
                QuickInputAction::CloseRemoteOrNoop,
            ),
        ],
        QuickInputMode::BranchPicker => build_branch_items(app, query_lower),
        QuickInputMode::IndentationPicker => build_indentation_items(app),
        QuickInputMode::EncodingPicker => build_encoding_items(app, query_lower),
        QuickInputMode::EolPicker => build_eol_items(app),
        QuickInputMode::LanguagePicker => build_language_items(app, query_lower),
        _ => Vec::new(),
    }
}

fn build_branch_items(app: &WorkbenchApp, query_lower: &str) -> Vec<QuickInputItem> {
    let mut items = Vec::new();
    let trimmed = app.quick_input_query.trim();
    if !trimmed.is_empty() {
        items.push(
            QuickInputItem::new(
                format!("Create new branch: {trimmed}"),
                "git checkout -b",
                "",
                QuickInputAction::CreateBranch(trimmed.to_owned()),
            )
            .with_group("Actions"),
        );
    }
    let current = app
        .scm_view
        .status_branch_label()
        .or(app.git_branch.as_deref())
        .unwrap_or("main");
    let branches = list_local_git_branches(app);
    for b in branches {
        if !query_lower.is_empty() && !b.to_ascii_lowercase().contains(query_lower) {
            continue;
        }
        let hint = if b == current { "current" } else { "" };
        items.push(
            QuickInputItem::new(
                b.clone(),
                "Local branch",
                hint,
                QuickInputAction::CheckoutBranch(b),
            )
            .with_group("Branches"),
        );
    }
    items
}

fn build_indentation_items(app: &WorkbenchApp) -> Vec<QuickInputItem> {
    let (is_spaces, size) = active_buffer_indentation(app);
    let mut items = vec![
        QuickInputItem::new(
            "Convert Indentation to Spaces",
            "Rewrite leading tabs in active buffer",
            "",
            QuickInputAction::ConvertIndentation { to_spaces: true },
        )
        .with_group("Convert"),
        QuickInputItem::new(
            "Convert Indentation to Tabs",
            "Rewrite leading spaces in active buffer",
            "",
            QuickInputAction::ConvertIndentation { to_spaces: false },
        )
        .with_group("Convert"),
    ];
    for sz in [2_u32, 4, 8] {
        items.push(
            QuickInputItem::new(
                format!("Indent Using Spaces: {sz}"),
                "",
                if is_spaces && size == sz { "active" } else { "" },
                QuickInputAction::SetIndentation {
                    insert_spaces: true,
                    tab_size: sz,
                },
            )
            .with_group("View"),
        );
    }
    for sz in [2_u32, 4, 8] {
        items.push(
            QuickInputItem::new(
                format!("Indent Using Tabs: {sz}"),
                "",
                if !is_spaces && size == sz { "active" } else { "" },
                QuickInputAction::SetIndentation {
                    insert_spaces: false,
                    tab_size: sz,
                },
            )
            .with_group("View"),
        );
    }
    items
}

fn build_encoding_items(app: &WorkbenchApp, query_lower: &str) -> Vec<QuickInputItem> {
    let active_enc = app
        .active_buffer_entry()
        .map_or("UTF-8", |e| e.buffer.encoding().name());
    let mut items = Vec::new();
    for &(label, display) in AVAILABLE_ENCODINGS {
        if !query_lower.is_empty()
            && !display.to_ascii_lowercase().contains(query_lower)
            && !label.to_ascii_lowercase().contains(query_lower)
        {
            continue;
        }
        let hint = if active_enc.eq_ignore_ascii_case(label) {
            "active"
        } else {
            ""
        };
        items.push(
            QuickInputItem::new(
                format!("Save with Encoding: {display}"),
                label,
                hint,
                QuickInputAction::SetEncoding(label),
            )
            .with_group("Encoding"),
        );
    }
    items
}

fn build_eol_items(app: &WorkbenchApp) -> Vec<QuickInputItem> {
    let active = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
        .map_or(app.active_line_ending, |t| t.line_ending);
    vec![
        QuickInputItem::new(
            "LF",
            "Unix / macOS (\\n)",
            if active == LineEnding::Lf { "active" } else { "" },
            QuickInputAction::SetLineEnding(LineEnding::Lf),
        ),
        QuickInputItem::new(
            "CRLF",
            "Windows (\\r\\n)",
            if active == LineEnding::CrLf { "active" } else { "" },
            QuickInputAction::SetLineEnding(LineEnding::CrLf),
        ),
    ]
}

fn build_language_items(app: &WorkbenchApp, query_lower: &str) -> Vec<QuickInputItem> {
    let active_lang = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
        .map_or(app.active_language, |t| t.language);
    let mut items = Vec::new();
    for lang in ALL_LANGUAGES {
        let name = lang.display_name();
        let id = lang.vscode_id();
        if !query_lower.is_empty()
            && !name.to_ascii_lowercase().contains(query_lower)
            && !id.to_ascii_lowercase().contains(query_lower)
        {
            continue;
        }
        items.push(QuickInputItem::new(
            name,
            id,
            if lang == active_lang { "active" } else { "" },
            QuickInputAction::SetLanguage(lang),
        ));
    }
    items
}

/// Applies a Status Bar picker action directly against the active buffer or git repo.
pub(crate) fn apply_status_bar_picker_action(
    app: &mut WorkbenchApp,
    action: &QuickInputAction,
) -> bool {
    match action {
        QuickInputAction::CloseRemoteOrNoop => {
            app.close_quick_input(false);
            true
        }
        QuickInputAction::CheckoutBranch(branch) => {
            app.close_quick_input(false);
            checkout_git_branch(app, branch, false);
            true
        }
        QuickInputAction::CreateBranch(branch) => {
            app.close_quick_input(false);
            checkout_git_branch(app, branch, true);
            true
        }
        QuickInputAction::SetIndentation {
            insert_spaces,
            tab_size,
        } => {
            app.close_quick_input(false);
            if let Some(entry) = app.active_buffer_entry_mut() {
                entry.indent_override = Some((*insert_spaces, (*tab_size).clamp(1, 16)));
            }
            true
        }
        QuickInputAction::ConvertIndentation { to_spaces } => {
            app.close_quick_input(false);
            let (_, tab_size) = active_buffer_indentation(app);
            if let Some(entry) = app.active_buffer_entry_mut() {
                let current = entry.buffer.text();
                let converted = convert_leading_indentation(&current, *to_spaces, tab_size);
                if converted != current {
                    let end = entry.buffer.rope().len_chars();
                    entry.buffer.set_selections(SelectionSet::single(Selection::range(0, end)));
                    let _ = entry.buffer.apply_edit(EditCommand::InsertText(converted));
                    let new_end = entry.buffer.rope().len_chars().min(end);
                    entry.buffer.set_selections(SelectionSet::single(Selection::caret(new_end)));
                }
                entry.indent_override = Some((*to_spaces, tab_size));
            }
            true
        }
        QuickInputAction::SetEncoding(label) => {
            app.close_quick_input(false);
            if let Some(entry) = app.active_buffer_entry_mut() {
                entry.buffer.set_encoding_by_label(label);
            }
            true
        }
        QuickInputAction::SetLineEnding(eol) => {
            app.close_quick_input(false);
            app.active_line_ending = *eol;
            if let Some(entry) = app.active_buffer_entry_mut() {
                entry.buffer.set_line_ending(*eol);
            }
            if let Some(tab) = app
                .editor_groups
                .active_group_mut()
                .and_then(|g| g.tabs.get_mut(g.active_tab))
            {
                tab.line_ending = *eol;
            }
            true
        }
        QuickInputAction::SetLanguage(lang) => {
            app.close_quick_input(false);
            app.active_language = *lang;
            if let Some(entry) = app.active_buffer_entry_mut() {
                entry.language = *lang;
            }
            if let Some(tab) = app
                .editor_groups
                .active_group_mut()
                .and_then(|g| g.tabs.get_mut(g.active_tab))
            {
                tab.language = *lang;
            }
            true
        }
        _ => false,
    }
}

fn list_local_git_branches(app: &WorkbenchApp) -> Vec<String> {
    if let Some(root) = app.workspace_index.as_ref().map(|i| i.root())
        && let Ok(out) = Command::new("git")
            .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
            .current_dir(root)
            .output()
        && out.status.success()
    {
        let mut names: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if !names.is_empty() {
            names.sort();
            return names;
        }
    }
    vec![
        app.scm_view
            .status_branch_label()
            .or(app.git_branch.as_deref())
            .unwrap_or("main")
            .to_owned(),
    ]
}

fn checkout_git_branch(app: &mut WorkbenchApp, branch: &str, create: bool) {
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        return;
    }
    if let Some(root) = app.workspace_index.as_ref().map(|i| i.root().to_path_buf()) {
        let mut cmd = Command::new("git");
        cmd.arg("checkout");
        if create {
            cmd.arg("-b");
        }
        cmd.arg(trimmed).current_dir(&root);
        match cmd.output() {
            Ok(out) if out.status.success() => {
                app.git_branch = Some(trimmed.to_owned());
                app.scm_view.set_status_branch_label(trimmed);
                app.lsp_status_message = Some(format!("Switched to branch {trimmed}"));
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                app.lsp_status_message = Some(if err.is_empty() {
                    format!("Branch checkout failed: {trimmed}")
                } else {
                    err
                });
            }
            Err(e) => {
                app.lsp_status_message = Some(format!("git checkout failed: {e}"));
            }
        }
    } else {
        app.git_branch = Some(trimmed.to_owned());
    }
}
