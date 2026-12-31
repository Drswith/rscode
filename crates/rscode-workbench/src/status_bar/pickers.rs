//! QuickPick candidate providers and mutation handlers for every Status Bar item (`DRS-325`).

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
        QuickInputMode::RemotePicker if app.resolved_settings().workbench_enable_frozen_views() => vec![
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
        QuickInputMode::RemotePicker => Vec::new(),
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
    let cached = app.branch_picker.cached_branches();
    if cached.is_empty() {
        items.push(
            QuickInputItem::new(
                current.to_owned(),
                "Local branch",
                "current",
                QuickInputAction::CheckoutBranch(current.to_owned()),
            )
            .with_plain_hint()
            .with_group("Branches"),
        );
    } else {
        for b in cached {
            if !query_lower.is_empty() && !b.to_ascii_lowercase().contains(query_lower) {
                continue;
            }
            let hint = if b == current { "current" } else { "" };
            items.push(
                QuickInputItem::new(
                    b.clone(),
                    "Local branch",
                    hint,
                    QuickInputAction::CheckoutBranch(b.clone()),
                )
                .with_plain_hint()
                .with_group("Branches"),
            );
        }
    }
    items
}

fn build_indentation_items(app: &WorkbenchApp) -> Vec<QuickInputItem> {
    let (_, tab_size) = active_buffer_indentation(app);
    // Exact order, labels, and inline separators from
    // `$VSCODE_SRC/src/vs/workbench/browser/parts/editor/editorStatus.ts:415-439` (`01_06`).
    vec![
        QuickInputItem::new(
            "Indent Using Spaces",
            "",
            "",
            QuickInputAction::SetIndentation {
                insert_spaces: true,
                tab_size,
            },
        )
        .with_inline_group("change view"),
        QuickInputItem::new(
            "Indent Using Tabs",
            "",
            "",
            QuickInputAction::SetIndentation {
                insert_spaces: false,
                tab_size,
            },
        )
        .with_inline_group("change view"),
        QuickInputItem::new(
            "Change Tab Display Size",
            "",
            "",
            QuickInputAction::SetIndentation {
                insert_spaces: false,
                tab_size: if tab_size == 4 { 2 } else { 4 },
            },
        )
        .with_inline_group("change view"),
        QuickInputItem::new(
            "Detect Indentation from Content",
            "",
            "",
            QuickInputAction::SetIndentation {
                insert_spaces: true,
                tab_size,
            },
        )
        .with_inline_group("convert file"),
        QuickInputItem::new(
            "Convert Indentation to Spaces",
            "",
            "",
            QuickInputAction::ConvertIndentation { to_spaces: true },
        )
        .with_inline_group("convert file"),
        QuickInputItem::new(
            "Convert Indentation to Tabs",
            "",
            "",
            QuickInputAction::ConvertIndentation { to_spaces: false },
        )
        .with_inline_group("convert file"),
        QuickInputItem::new(
            "Trim Trailing Whitespace",
            "",
            "",
            QuickInputAction::RunCommand(CommandId::SHOW_COMMANDS),
        )
        .with_inline_group("convert file"),
    ]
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
            .with_plain_hint()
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
        )
        .with_plain_hint(),
        QuickInputItem::new(
            "CRLF",
            "Windows (\\r\\n)",
            if active == LineEnding::CrLf { "active" } else { "" },
            QuickInputAction::SetLineEnding(LineEnding::CrLf),
        )
        .with_plain_hint(),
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
        items.push(
            QuickInputItem::new(
                name,
                id,
                if lang == active_lang { "active" } else { "" },
                QuickInputAction::SetLanguage(lang),
            )
            .with_plain_hint(),
        );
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

fn checkout_git_branch(app: &mut WorkbenchApp, branch: &str, create: bool) {
    let trimmed = branch.trim();
    if trimmed.is_empty() {
        return;
    }
    if app.branch_picker.root.as_deref() != app.workspace_index.as_ref().map(|i| i.root()) {
        app.route_git_error("Workspace changed. Reopen the branch picker.".into());
        return;
    }
    if let Some(root) = app.branch_picker.root.clone() {
        app.branch_picker
            .spawn_checkout(root, trimmed.to_owned(), create, app.make_wake_cb());
        app.lsp_status_message = Some(format!("Switching to branch {trimmed}..."));
    } else {
        app.git_branch = Some(trimmed.to_owned());
    }
}

/// Polls completed off-thread branch list/checkout events without blocking.
pub(crate) fn poll_branch_picker_updates(app: &mut WorkbenchApp) {
    let events = app.branch_picker.drain();
    if app.branch_picker.root.as_deref() != app.workspace_index.as_ref().map(|i| i.root()) {
        return;
    }
    let mut need_scm_refresh = false;
    for evt in events {
        if let super::BranchWorkerEvent::CheckedOut { branch, ok, error } = evt {
            if ok {
                app.git_branch = Some(branch.clone());
                app.scm_view.set_status_branch_label(&branch);
                app.lsp_status_message = Some(format!("Switched to branch {branch}"));
                need_scm_refresh = true;
            } else {
                app.lsp_status_message = Some(error.clone());
                app.route_git_error(error);
            }
        }
    }
    if need_scm_refresh {
        if let Some(worker) = &app.git_scm_worker {
            worker.refresh();
        }
        if let Some(root) = app.workspace_index.as_ref().map(|i| i.root().to_path_buf()) {
            app.branch_picker.spawn_list(root, app.make_wake_cb());
        }
    }
}

#[cfg(test)]
mod frozen_view_tests {
    use super::*;

    #[test]
    fn remote_picker_is_hidden_by_default_and_restored_by_opt_in() {
        let mut app = WorkbenchApp::new(Vec::new());
        assert!(status_bar_picker_items(&app, QuickInputMode::RemotePicker, "").is_empty());
        app.apply_settings_jsonc(
            Some(r#"{"workbench.experimental.enableFrozenViews":true}"#),
            None,
        ).expect("enable frozen views");
        let items = status_bar_picker_items(&app, QuickInputMode::RemotePicker, "");
        assert!(items.iter().any(|item| item.label == "Connect to Remote SSH Host..."));
    }
}
