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
