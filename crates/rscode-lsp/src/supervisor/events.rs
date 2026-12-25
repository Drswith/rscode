//! Incoming JSON-RPC response, notification, and server-to-client request dispatcher.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use rscode_syntax::SyntaxEngine;
use serde_json::{Value, json};

use super::{RequestKind, ServerHandle, SupervisorInner};
use crate::LspEvent;
use crate::hover::hover_contents_to_blocks;
use crate::position::PositionEncoding;
use crate::requests::{handle_extended_response, parse_locations};

impl ServerHandle {
    pub(crate) fn send_immediate(&self, msg: Value) {
        if let Some(tx) = self
            .outgoing_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = tx.send(msg);
        }
    }

    pub(crate) fn send_or_queue(&self, msg: Value) {
        if self.ready.load(Ordering::Acquire) {
            self.send_immediate(msg);
            return;
        }
        // Hold lock across ready re-check to prevent losing messages at the handshake boundary.
        let mut queue = self
            .pre_ready_queue
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.ready.load(Ordering::Acquire) {
            drop(queue);
            self.send_immediate(msg);
        } else {
            queue.push(msg);
        }
    }
}

pub(super) fn handle_incoming_message(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    msg: Value,
    syntax_engine: &mut SyntaxEngine,
) {
    let has_method = msg.get("method").and_then(Value::as_str);
    let rpc_id = msg.get("id").and_then(Value::as_u64);

    if let (Some(method), Some(id_val)) = (has_method, msg.get("id")) {
        handle_server_request(inner, handle, method, id_val.clone(), msg.get("params"));
        return;
    }

    if let Some(method) = has_method {
        crate::window_events::handle_notification(inner, handle, method, msg.get("params"));
        return;
    }

    let Some(id) = rpc_id else {
        return;
    };
    let pending = handle
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    let Some(req) = pending else {
        return;
    };
    if let Some(req_id) = req.req_id {
        inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .req_routing
            .remove(&req_id);
    }

    let result = msg.get("result");
    let has_error = msg.get("error").is_some();

    match req.kind {
        RequestKind::Initialize => handle_initialize_response(inner, handle, result, has_error),
        RequestKind::Shutdown => {
            let (lock, cv) = &handle.shutdown_ack;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
            cv.notify_all();
        }
        RequestKind::Completion => {
            if has_error {
                return;
            }
            let Some(req_id) = req.req_id else { return };
            let items = match result.cloned() {
                Some(Value::Null) | None => Vec::new(),
                Some(val) => match serde_json::from_value::<lsp_types::CompletionResponse>(val) {
                    Ok(lsp_types::CompletionResponse::Array(items)) => items,
                    Ok(lsp_types::CompletionResponse::List(list)) => list.items,
                    Err(_) => Vec::new(),
                },
            };
            inner.emit(LspEvent::CompletionResolved { req_id, items });
        }
        RequestKind::Hover => {
            if has_error {
                return;
            }
            let Some(req_id) = req.req_id else { return };
            let blocks = match result.cloned() {
                Some(Value::Null) | None => Vec::new(),
                Some(val) => match serde_json::from_value::<lsp_types::Hover>(val) {
                    Ok(hover) => {
                        hover_contents_to_blocks(&hover.contents, handle.language, syntax_engine)
                    }
                    Err(_) => Vec::new(),
                },
            };
            inner.emit(LspEvent::HoverResolved { req_id, blocks });
        }
        RequestKind::Location => {
            if has_error {
                return;
            }
            let Some(req_id) = req.req_id else { return };
            let locations = parse_locations(result.cloned());
            inner.emit(LspEvent::LocationResolved { req_id, locations });
        }
        RequestKind::Rename { label } => {
            if has_error {
                return;
            }
            let Some(req_id) = req.req_id else { return };
            if let Some(val) = result.cloned()
                && !val.is_null()
                && let Ok(edit) = serde_json::from_value::<lsp_types::WorkspaceEdit>(val)
            {
                inner.emit(LspEvent::WorkspaceEditApplied {
                    req_id: Some(req_id),
                    label,
                    edit,
                });
            }
        }
        RequestKind::Formatting { buffer_id, version } => {
            if has_error {
                return;
            }
            let Some(req_id) = req.req_id else { return };
            let edits = match result.cloned() {
                Some(Value::Null) | None => Vec::new(),
                Some(val) => {
                    serde_json::from_value::<Vec<lsp_types::TextEdit>>(val).unwrap_or_default()
                }
            };
            inner.emit(LspEvent::FormattingEdits {
                req_id,
                buffer_id,
                version,
                edits,
            });
        }
        other => handle_extended_response(inner, handle, req.req_id, other, result, has_error),
    }
}

fn handle_initialize_response(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    result: Option<&Value>,
    has_error: bool,
) {
    if has_error || result.is_none() {
        inner.emit(LspEvent::ServerStateChanged {
            server_id: handle.server_id,
            language: handle.language,
            ready: false,
            message: Some("initialize request failed".into()),
        });
        return;
    }

    let caps = result.and_then(|r| r.get("capabilities"));
    let negotiated = caps
        .and_then(|c| c.get("positionEncoding"))
        .and_then(Value::as_str)
        .map_or(PositionEncoding::Utf16, |enc| {
            if enc == "utf-8" {
                PositionEncoding::Utf8
            } else {
                PositionEncoding::Utf16
            }
        });
    *handle
        .negotiated_encoding
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = negotiated;

    // Respect explicit `workspace.workspaceFolders.supported: false` / `changeNotifications: false`.
    let supports_folders = caps
        .and_then(|c| c.get("workspace"))
        .and_then(|w| w.get("workspaceFolders"))
        .is_none_or(|wf| {
            let supported = wf.get("supported").and_then(Value::as_bool).unwrap_or(true);
            let notify = wf.get("changeNotifications").is_none_or(|v| match v {
                Value::Bool(b) => *b,
                Value::String(s) => !s.is_empty(),
                _ => false,
            });
            supported && notify
        });
    handle
        .supports_workspace_folders
        .store(supports_folders, Ordering::Release);

    handle.send_immediate(json!({
        "jsonrpc": "2.0",
        "method": "initialized",
        "params": {},
    }));

    let queued = {
        let mut queue = handle
            .pre_ready_queue
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        handle.ready.store(true, Ordering::Release);
        std::mem::take(&mut *queue)
    };
    for queued_msg in queued {
        handle.send_immediate(queued_msg);
    }

    inner.emit(LspEvent::ServerStateChanged {
        server_id: handle.server_id,
        language: handle.language,
        ready: true,
        message: None,
    });
}

fn handle_server_request(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    method: &str,
    id: Value,
    params: Option<&Value>,
) {
    if method == "window/showMessageRequest"
        && crate::window_events::handle_show_message_request(inner, handle, &id, params)
    {
        return;
    }
    let response = match method {
        "workspace/applyEdit" => {
            let applied = if let Some(p) = params
                && let Ok(apply_params) =
                    serde_json::from_value::<lsp_types::ApplyWorkspaceEditParams>(p.clone())
            {
                inner.emit(LspEvent::WorkspaceEditApplied {
                    req_id: None,
                    label: apply_params
                        .label
                        .unwrap_or_else(|| "Workspace edit".into()),
                    edit: apply_params.edit,
                });
                true
            } else {
                false
            };
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "applied": applied }
            })
        }
        "workspace/configuration" => {
            let count = params
                .and_then(|p| p.get("items"))
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": vec![Value::Null; count]
            })
        }
        "workspace/workspaceFolders" => {
            let folders = inner.workspace_folders_json();
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": folders
            })
        }
        "window/workDoneProgress/create" | "client/registerCapability" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": Value::Null
        }),
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("unsupported method: {method}")
            }
        }),
    };
    handle.send_immediate(response);
}
