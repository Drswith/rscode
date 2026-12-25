//! LSP `window/showMessage`, `window/showMessageRequest`, and `$/progress` handling (`DRS-327`).
//!
//! Keeps `supervisor.rs` below its downward-only line-count ratchet while exposing
//! clean event plumbing and async JSON-RPC responses for message action requests.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::supervisor::{LspSupervisor, ServerHandle, SupervisorInner};
use crate::uri::uri_to_path;
use crate::{LspEvent, LspProgressValue, LspServerId};

impl LspSupervisor {
    /// Sends the JSON-RPC response for a pending `window/showMessageRequest`.
    ///
    /// Pass `selected: None` when the user dismissed or cancelled the prompt without
    /// clicking an action button (responds with `"result": null`).
    pub fn respond_show_message_request(
        &self,
        server_id: LspServerId,
        rpc_id: Value,
        selected: Option<lsp_types::MessageActionItem>,
    ) {
        let handle = {
            let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state
                .servers
                .values()
                .find(|s| s.server_id == server_id)
                .cloned()
        };
        if let Some(handle) = handle {
            let result = match selected {
                Some(item) => serde_json::to_value(item).unwrap_or(Value::Null),
                None => Value::Null,
            };
            handle.send_immediate(json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "result": result,
            }));
        }
    }
}

/// Dispatches server-to-client notifications (`publishDiagnostics`, `window/showMessage`, `$/progress`).
pub(crate) fn handle_notification(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    method: &str,
    params: Option<&Value>,
) {
    let Some(params_val) = params else {
        return;
    };
    match method {
        "textDocument/publishDiagnostics" => {
            if let Ok(parsed) =
                serde_json::from_value::<lsp_types::PublishDiagnosticsParams>(params_val.clone())
                && let Some(path) = uri_to_path(&parsed.uri)
            {
                inner.emit(LspEvent::DiagnosticsPublished {
                    path,
                    version: parsed.version,
                    items: parsed.diagnostics,
                });
            }
        }
        "window/showMessage" => {
            if let Ok(parsed) =
                serde_json::from_value::<lsp_types::ShowMessageParams>(params_val.clone())
            {
                inner.emit(LspEvent::ShowMessage {
                    server_id: handle.server_id,
                    language: handle.language,
                    typ: parsed.typ,
                    message: parsed.message,
                });
            }
        }
        "$/progress" => {
            if let Some((token, value)) = parse_progress_params(params_val) {
                inner.emit(LspEvent::WorkDoneProgress {
                    server_id: handle.server_id,
                    language: handle.language,
                    token,
                    value,
                });
            }
        }
        _ => {}
    }
}

/// Intercepts `window/showMessageRequest` and emits [`LspEvent::ShowMessageRequest`].
///
/// Returns `true` when the request was accepted for deferred user response via
/// [`LspSupervisor::respond_show_message_request`].
pub(crate) fn handle_show_message_request(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    id: &Value,
    params: Option<&Value>,
) -> bool {
    let Some(params_val) = params else {
        return false;
    };
    let Ok(parsed) =
        serde_json::from_value::<lsp_types::ShowMessageRequestParams>(params_val.clone())
    else {
        return false;
    };
    inner.emit(LspEvent::ShowMessageRequest {
        server_id: handle.server_id,
        language: handle.language,
        rpc_id: id.clone(),
        typ: parsed.typ,
        message: parsed.message,
        actions: parsed.actions.unwrap_or_default(),
    });
    true
}

fn parse_progress_params(params: &Value) -> Option<(String, LspProgressValue)> {
    let token_val = params.get("token")?;
    let token = match token_val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let value = params.get("value")?;
    let kind = value.get("kind").and_then(Value::as_str)?;
    let parsed = match kind {
        "begin" => {
            let title = value
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Working...")
                .to_owned();
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let percentage = value
                .get("percentage")
                .and_then(Value::as_u64)
                .map(|p| p.min(100) as u32);
            let cancellable = value
                .get("cancellable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            LspProgressValue::Begin {
                title,
                message,
                percentage,
                cancellable,
            }
        }
        "report" => {
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let percentage = value
                .get("percentage")
                .and_then(Value::as_u64)
                .map(|p| p.min(100) as u32);
            let cancellable = value.get("cancellable").and_then(Value::as_bool);
            LspProgressValue::Report {
                message,
                percentage,
                cancellable,
            }
        }
        "end" => {
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned);
            LspProgressValue::End { message }
        }
        _ => return None,
    };
    Some((token, parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_work_done_progress_begin_report_end() {
        let begin = json!({
            "token": "rust-analyzer/Indexing",
            "value": { "kind": "begin", "title": "Indexing", "message": "roots", "percentage": 10 }
        });
        let (tok, val) = parse_progress_params(&begin).expect("begin");
        assert_eq!(tok, "rust-analyzer/Indexing");
        assert_eq!(
            val,
            LspProgressValue::Begin {
                title: "Indexing".into(),
                message: Some("roots".into()),
                percentage: Some(10),
                cancellable: false,
            }
        );

        let report = json!({
            "token": 42,
            "value": { "kind": "report", "message": "50/100 crates", "percentage": 150 }
        });
        let (tok, val) = parse_progress_params(&report).expect("report");
        assert_eq!(tok, "42");
        assert_eq!(
            val,
            LspProgressValue::Report {
                message: Some("50/100 crates".into()),
                percentage: Some(100),
                cancellable: None,
            }
        );

        let end = json!({
            "token": "rust-analyzer/Indexing",
            "value": { "kind": "end", "message": "Done" }
        });
        let (_, val) = parse_progress_params(&end).expect("end");
        assert_eq!(
            val,
            LspProgressValue::End {
                message: Some("Done".into())
            }
        );
    }
}
