//! Subsystem routing bridge connecting `rscode-lsp`, Git, Tasks, and Extensions
//! to the global Notifications Center (`DRS-327`).

use std::path::PathBuf;

use lsp_types::{MessageActionItem, MessageType};
use rscode_lsp::{LspProgressValue, LspServerId};
use rscode_syntax::LanguageId;

use super::store::{
    NotificationAction, NotificationActionKind, NotificationId, NotificationLink,
    NotificationProgress, NotificationSeverity, NotificationSource,
};
use crate::WorkbenchApp;

fn strip_jsonc_comments_and_trailing_commas(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_str = false;
    let mut escape = false;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if in_str {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            i += 1;
        } else if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
        } else if ch == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if ch == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            out.push(ch);
            i += 1;
        }
    }
    let ob = out.as_bytes();
    let mut clean = String::with_capacity(out.len());
    in_str = false;
    escape = false;
    i = 0;
    while i < ob.len() {
        let b = ob[i];
        if in_str {
            clean.push(b as char);
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
            clean.push('"');
        } else if b == b',' {
            let mut j = i + 1;
            while j < ob.len() && ob[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < ob.len() && (ob[j] == b'}' || ob[j] == b']') {
                i += 1;
                continue;
            }
            clean.push(',');
        } else {
            clean.push(b as char);
        }
        i += 1;
    }
    clean
}

/// Parses `path/to/file.ext:line[:col]` tokens inside notification text into clickable links.
///
/// Called once when inserting a notification (never during steady `ui()` frames).
#[must_use]
pub fn extract_file_links(text: &str) -> Vec<NotificationLink> {
    let mut links = Vec::new();
    for raw_tok in text.split_whitespace() {
        let tok = raw_tok.trim_matches(|c: char| {
            matches!(c, '(' | ')' | '[' | ']' | ',' | ';' | '"' | '\'' | '`')
        });
        let mut parts = tok.split(':');
        let Some(path_part) = parts.next() else {
            continue;
        };
        let Some(line_part) = parts.next() else {
            continue;
        };
        if !path_part.contains('.') && !path_part.contains('/') && !path_part.contains('\\') {
            continue;
        }
        if path_part.starts_with("http://") || path_part.starts_with("https://") {
            continue;
        }
        let Ok(line_1) = line_part.parse::<u32>() else {
            continue;
        };
        if line_1 == 0 {
            continue;
        }
        let col_1 = parts.next().and_then(|c| c.parse::<u32>().ok()).unwrap_or(1).max(1);
        links.push(NotificationLink {
            label: tok.to_owned(),
            path: PathBuf::from(path_part),
            line_1,
            col_1,
        });
    }
    links
}

fn lsp_message_type_to_severity(typ: MessageType) -> NotificationSeverity {
    if typ == MessageType::ERROR {
        NotificationSeverity::Error
    } else if typ == MessageType::WARNING {
        NotificationSeverity::Warning
    } else {
        NotificationSeverity::Info
    }
}

fn lsp_source_label(language: LanguageId) -> String {
    match language {
        LanguageId::Rust => "rust-analyzer".to_owned(),
        LanguageId::TypeScript | LanguageId::Tsx | LanguageId::JavaScript => {
            "TypeScript".to_owned()
        }
        LanguageId::Python => "pyright".to_owned(),
        LanguageId::Toml => "taplo".to_owned(),
        _ => format!("LSP ({})", language.display_name()),
    }
}

impl WorkbenchApp {
    /// Routes an LSP `window/showMessage` notification into the Notifications bus.
    pub fn route_lsp_show_message(
        &mut self,
        _server_id: LspServerId,
        language: LanguageId,
        typ: MessageType,
        message: String,
    ) -> NotificationId {
        let severity = lsp_message_type_to_severity(typ);
        let links = extract_file_links(&message);
        let source = NotificationSource::Lsp(lsp_source_label(language));
        self.notifications.push(
            severity,
            message,
            source,
            NotificationProgress::None,
            Vec::new(),
            links,
            false,
            None,
        )
    }

    /// Routes an LSP `window/showMessageRequest` prompt as an actionable Toast card.
    pub fn route_lsp_show_message_request(
        &mut self,
        server_id: LspServerId,
        language: LanguageId,
        rpc_id: serde_json::Value,
        typ: MessageType,
        message: String,
        actions: Vec<MessageActionItem>,
    ) -> NotificationId {
        let severity = lsp_message_type_to_severity(typ);
        let links = extract_file_links(&message);
        let source = NotificationSource::Lsp(lsp_source_label(language));
        let buttons = actions
            .into_iter()
            .enumerate()
            .map(|(i, item)| NotificationAction {
                label: item.title.clone(),
                is_primary: i == 0,
                kind: NotificationActionKind::LspMessageResponse {
                    server_id,
                    rpc_id: rpc_id.clone(),
                    action_item: Some(item),
                },
            })
            .collect();
        self.notifications.push(
            severity,
            message,
            source,
            NotificationProgress::None,
            buttons,
            links,
            true, // Explicit server prompt awaiting user action.
            Some((server_id, rpc_id)),
        )
    }

    /// Routes an LSP `$/progress` (`workDoneProgress`) event into the Notifications bus.
    pub fn route_lsp_progress(
        &mut self,
        server_id: LspServerId,
        language: LanguageId,
        token: String,
        value: LspProgressValue,
    ) {
        let key = format!("lsp:{}:{token}", server_id.0);
        let source = NotificationSource::Lsp(lsp_source_label(language));
        match value {
            LspProgressValue::Begin {
                title,
                message,
                percentage,
                ..
            } => {
                self.notifications.upsert_progress(
                    key,
                    NotificationSeverity::Info,
                    source,
                    title,
                    message,
                    percentage,
                    false,
                );
            }
            LspProgressValue::Report {
                message,
                percentage,
                ..
            } => {
                self.notifications.upsert_progress(
                    key,
                    NotificationSeverity::Info,
                    source,
                    String::new(),
                    message,
                    percentage,
                    false,
                );
            }
            LspProgressValue::End { message } => {
                self.notifications.finish_progress(&key, message);
            }
        }
    }

    /// Routes a Git SCM or branch checkout error into the Notifications bus.
    pub fn route_git_error(&mut self, error: String) -> NotificationId {
        let links = extract_file_links(&error);
        self.notifications.push(
            NotificationSeverity::Error,
            error,
            NotificationSource::Git,
            NotificationProgress::None,
            Vec::new(),
            links,
            false,
            None,
        )
    }

    /// Routes a Tasks runner failure or error into the Notifications bus.
    pub fn route_task_error(&mut self, task_label: &str, summary: String) -> NotificationId {
        let body = format!("Task '{task_label}': {summary}");
        let links = extract_file_links(&body);
        self.notifications.push(
            NotificationSeverity::Error,
            body,
            NotificationSource::Tasks,
            NotificationProgress::None,
            Vec::new(),
            links,
            false,
            None,
        )
    }

    /// Routes an extension / `.vsix` message into the Notifications bus.
    pub fn route_extension_message(
        &mut self,
        ext_name: &str,
        severity: NotificationSeverity,
        message: String,
    ) -> NotificationId {
        let links = extract_file_links(&message);
        self.notifications.push(
            severity,
            message,
            NotificationSource::Extension(ext_name.to_owned()),
            NotificationProgress::None,
            Vec::new(),
            links,
            false,
            None,
        )
    }

    /// Dispatches a clicked notification action button and dismisses the notification.
    pub fn dispatch_notification_action(&mut self, id: NotificationId, action_idx: usize) {
        let Some(pos) = self.notifications.items.iter().position(|n| n.id == id) else {
            return;
        };
        let Some(action) = self.notifications.items[pos].actions.get(action_idx).cloned() else {
            return;
        };
        self.notifications.last_action_event = Some((id, action.label.clone()));
        // Remove notification first so unread count updates and LSP response is sent exactly once.
        let _ = self.notifications.dismiss(id);
        self.notifications.clear_frame_rects();

        match action.kind {
            NotificationActionKind::LspMessageResponse {
                server_id,
                rpc_id,
                action_item,
            } => {
                if let Some(sup) = &self.lsp_supervisor {
                    sup.respond_show_message_request(server_id, rpc_id, action_item);
                }
            }
            NotificationActionKind::Command(cmd) => {
                self.execute_command(cmd);
            }
            NotificationActionKind::OpenLocation {
                path,
                line_1,
                col_1,
            } => {
                self.jump_to_location(
                    &path,
                    line_1.saturating_sub(1),
                    col_1.saturating_sub(1),
                    true,
                );
            }
            NotificationActionKind::Custom(_) => {}
        }
    }

    /// Dismisses a notification, answering any pending LSP `window/showMessageRequest` with `null`.
    pub fn dismiss_notification(&mut self, id: NotificationId) {
        if let Some((server_id, rpc_id)) = self.notifications.dismiss(id)
            && let Some(sup) = &self.lsp_supervisor
        {
            sup.respond_show_message_request(server_id, rpc_id, None);
        }
    }

    /// Clears all notifications, answering any pending LSP `window/showMessageRequest` with `null`.
    pub fn clear_all_notifications(&mut self) {
        let pending = self.notifications.clear_all();
        if let Some(sup) = &self.lsp_supervisor {
            for (server_id, rpc_id) in pending {
                sup.respond_show_message_request(server_id, rpc_id, None);
            }
        }
    }

    /// Routes notification-specific `LspEvent` variants, forwarding all others to M6 handlers.
    pub(crate) fn handle_extended_lsp_event(&mut self, event: rscode_lsp::LspEvent) {
        match event {
            rscode_lsp::LspEvent::ShowMessage {
                server_id,
                language,
                typ,
                message,
            } => {
                self.route_lsp_show_message(server_id, language, typ, message);
            }
            rscode_lsp::LspEvent::ShowMessageRequest {
                server_id,
                language,
                rpc_id,
                typ,
                message,
                actions,
            } => {
                self.route_lsp_show_message_request(
                    server_id, language, rpc_id, typ, message, actions,
                );
            }
            rscode_lsp::LspEvent::WorkDoneProgress {
                server_id,
                language,
                token,
                value,
            } => {
                self.route_lsp_progress(server_id, language, token, value);
            }
            other => self.handle_m6_lsp_event(other),
        }
    }

    /// Checks `.vscode/tasks.json` for `"runOptions": { "runOn": "folderOpen" }` tasks and
    /// emits the organic VS Code automatic-tasks confirmation notification toast.
    pub fn maybe_notify_folder_open_tasks(&mut self) -> bool {
        let Some(root) = self
            .workspace_index
            .as_ref()
            .map(rscode_workspace::WorkspaceIndex::root)
            .or_else(|| self.workspace_paths.first().map(std::path::PathBuf::as_path))
        else {
            return false;
        };
        let tasks_path = root.join(".vscode").join("tasks.json");
        let Ok(raw) = std::fs::read_to_string(&tasks_path) else {
            return false;
        };
        let cleaned = strip_jsonc_comments_and_trailing_commas(&raw);
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&cleaned) else {
            return false;
        };
        let auto_labels: Vec<&str> = parsed
            .get("tasks")
            .and_then(serde_json::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|t| {
                        t.get("runOptions")
                            .and_then(|ro| ro.get("runOn"))
                            .and_then(serde_json::Value::as_str)
                            == Some("folderOpen")
                    })
                    .filter_map(|t| t.get("label").and_then(serde_json::Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let has_folder_open = parsed
            .get("tasks")
            .and_then(serde_json::Value::as_array)
            .is_some_and(|arr| {
                arr.iter().any(|t| {
                    t.get("runOptions")
                        .and_then(|ro| ro.get("runOn"))
                        .and_then(serde_json::Value::as_str)
                        == Some("folderOpen")
                })
            });
        if !has_folder_open {
            return false;
        }
        let labels_str = if auto_labels.is_empty() {
            "tasks".to_owned()
        } else {
            auto_labels.join(", ")
        };
        // Exact upstream message from `$VSCODE_SRC/src/vs/workbench/contrib/tasks/browser/runAutomaticTasks.ts:210`.
        let tasks_path_str = tasks_path.display();
        let message = format!(
            "This workspace has tasks ({labels_str}) defined ({tasks_path_str}) that can launch processes automatically when you open this workspace. Do you want to allow automatic tasks to run in all trusted workspaces?"
        );
        self.notifications.push(
            NotificationSeverity::Info,
            message,
            NotificationSource::Tasks,
            NotificationProgress::None,
            vec![
                NotificationAction {
                    label: "Allow".to_owned(),
                    is_primary: true,
                    kind: NotificationActionKind::Command(rscode_workspace::CommandId::RUN_TASK),
                },
                NotificationAction {
                    label: "Disallow".to_owned(),
                    is_primary: false,
                    kind: NotificationActionKind::Custom("tasks.disallowAutoRun".to_owned()),
                },
                NotificationAction {
                    label: "Open File".to_owned(),
                    is_primary: false,
                    kind: NotificationActionKind::OpenLocation {
                        path: tasks_path,
                        line_1: 1,
                        col_1: 1,
                    },
                },
            ],
            Vec::new(),
            true,
            None,
        );
        true
    }

    pub(crate) fn notifications_escape_blocked(&self) -> bool {
        self.keybindings_editor.recording.is_some()
            || self.preferences_modal_open()
            || crate::vsc_ui::floating_menu::active_menu_rect().is_some()
    }

    /// Drains any pending Tasks failure alert and queued LSP events into the workbench.
    pub(crate) fn drain_task_and_lsp_events(&mut self) {
        if let Some((label, summary)) = self.tasks_ui.pending_error_alert.take() {
            self.route_task_error(&label, summary);
        }
        let events = match &self.lsp_supervisor {
            Some(sup) => sup.drain_events(),
            None => return,
        };
        for event in events {
            self.handle_lsp_event(event);
        }
    }
}
