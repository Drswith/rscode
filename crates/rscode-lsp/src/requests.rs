//! M6 LSP refactoring, code action, workspace symbol, and inlay hint requests & response parsers.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use rscode_core::BufferId;
use serde_json::{Value, json};

use crate::supervisor::{LspSupervisor, PendingRequest, RequestKind, ServerHandle, SupervisorInner};
use crate::{LspEvent, LspRequestId};

impl LspSupervisor {
    /// Requests `textDocument/prepareRename` at `pos` to validate the symbol range and placeholder.
    pub fn request_prepare_rename(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/prepareRename",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                })
            },
            |_| RequestKind::PrepareRename,
        )
    }

    /// Requests `textDocument/rename` returning a [`LspEvent::RenamePreviewReady`] event
    /// instead of immediately mutating open buffers or files on disk.
    pub fn request_rename_preview(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
        new_name: String,
    ) -> Option<LspRequestId> {
        let param_name = new_name.clone();
        self.send_buffer_request(
            buffer_id,
            "textDocument/rename",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                    "newName": param_name,
                })
            },
            move |_| RequestKind::RenamePreview { new_name },
        )
    }

    /// Requests `textDocument/codeAction` for `range` and the associated `diagnostics`.
    pub fn request_code_actions(
        &self,
        buffer_id: BufferId,
        range: lsp_types::Range,
        diagnostics: Vec<lsp_types::Diagnostic>,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/codeAction",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "range": range,
                    "context": {
                        "diagnostics": diagnostics,
                        "triggerKind": lsp_types::CodeActionTriggerKind::INVOKED,
                    },
                })
            },
            |_| RequestKind::CodeActions,
        )
    }

    /// Requests `workspace/symbol` matching `query` from an active/ready language server.
    pub fn request_workspace_symbols(&self, query: String) -> Option<LspRequestId> {
        if self.inner.shutdown_flag.load(Ordering::Acquire) {
            return None;
        }
        let target_lang = {
            let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state
                .servers
                .iter()
                .find(|(_, handle)| handle.ready.load(Ordering::Acquire))
                .map(|(&lang, _)| lang)
                .or_else(|| state.servers.keys().next().copied())
                .or_else(|| state.docs.values().next().map(|d| d.language))
        }?;
        let handle = self.inner.ensure_server(target_lang)?;
        let req_id = LspRequestId(self.inner.next_request_id.fetch_add(1, Ordering::Relaxed));
        let rpc_id = self.inner.next_rpc_id.fetch_add(1, Ordering::Relaxed);
        let timeout = *self
            .inner
            .request_timeout
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        {
            let mut pending = handle.pending.lock().unwrap_or_else(|e| e.into_inner());
            pending.insert(
                rpc_id,
                PendingRequest {
                    req_id: Some(req_id),
                    kind: RequestKind::WorkspaceSymbols,
                    deadline: Instant::now() + timeout,
                },
            );
        }
        {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.req_routing.insert(req_id, (target_lang, rpc_id));
        }

        let msg = json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "method": "workspace/symbol",
            "params": {
                "query": query,
            },
        });
        handle.send_or_queue(msg);
        self.inner.monitor_cv.notify_all();
        Some(req_id)
    }

    /// Requests `textDocument/inlayHint` annotations for the visible document `range`.
    pub fn request_inlay_hints(
        &self,
        buffer_id: BufferId,
        range: lsp_types::Range,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/inlayHint",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "range": range,
                })
            },
            move |_| RequestKind::InlayHints { buffer_id },
        )
    }
}

pub(crate) fn handle_extended_response(
    inner: &Arc<SupervisorInner>,
    _handle: &Arc<ServerHandle>,
    req_id: Option<LspRequestId>,
    kind: RequestKind,
    result: Option<&Value>,
    has_error: bool,
) {
    if has_error {
        if let (Some(req_id), RequestKind::PrepareRename) = (req_id, kind) {
            inner.emit(LspEvent::PrepareRenameResolved {
                req_id,
                range: None,
                placeholder: None,
            });
        }
        return;
    }
    let Some(req_id) = req_id else { return };
    match kind {
        RequestKind::PrepareRename => {
            let (range, placeholder) = parse_prepare_rename(result.cloned());
            inner.emit(LspEvent::PrepareRenameResolved {
                req_id,
                range,
                placeholder,
            });
        }
        RequestKind::RenamePreview { new_name } => {
            if let Some(val) = result.cloned()
                && !val.is_null()
                && let Ok(edit) = serde_json::from_value::<lsp_types::WorkspaceEdit>(val)
            {
                inner.emit(LspEvent::RenamePreviewReady {
                    req_id,
                    new_name,
                    edit,
                });
            }
        }
        RequestKind::CodeActions => {
            let actions = parse_code_actions(result.cloned());
            inner.emit(LspEvent::CodeActionsResolved { req_id, actions });
        }
        RequestKind::WorkspaceSymbols => {
            let symbols = parse_workspace_symbols(result.cloned());
            inner.emit(LspEvent::WorkspaceSymbolsResolved { req_id, symbols });
        }
        RequestKind::InlayHints { buffer_id } => {
            let hints = parse_inlay_hints(result.cloned());
            inner.emit(LspEvent::InlayHintsResolved {
                req_id,
                buffer_id,
                hints,
            });
        }
        _ => {}
    }
}

pub(crate) fn parse_locations(result: Option<Value>) -> Vec<lsp_types::Location> {
    let Some(val) = result else {
        return Vec::new();
    };
    if val.is_null() {
        return Vec::new();
    }
    if let Ok(resp) = serde_json::from_value::<lsp_types::GotoDefinitionResponse>(val.clone()) {
        return match resp {
            lsp_types::GotoDefinitionResponse::Scalar(loc) => vec![loc],
            lsp_types::GotoDefinitionResponse::Array(locs) => locs,
            lsp_types::GotoDefinitionResponse::Link(links) => links
                .into_iter()
                .map(|link| lsp_types::Location {
                    uri: link.target_uri,
                    range: link.target_selection_range,
                })
                .collect(),
        };
    }
    serde_json::from_value::<Vec<lsp_types::Location>>(val).unwrap_or_default()
}

fn parse_prepare_rename(result: Option<Value>) -> (Option<lsp_types::Range>, Option<String>) {
    let Some(val) = result else {
        return (None, None);
    };
    if val.is_null() {
        return (None, None);
    }
    match serde_json::from_value::<lsp_types::PrepareRenameResponse>(val) {
        Ok(lsp_types::PrepareRenameResponse::Range(range)) => (Some(range), None),
        Ok(lsp_types::PrepareRenameResponse::RangeWithPlaceholder { range, placeholder }) => {
            (Some(range), Some(placeholder))
        }
        Ok(lsp_types::PrepareRenameResponse::DefaultBehavior { .. }) | Err(_) => (None, None),
    }
}

fn parse_code_actions(result: Option<Value>) -> Vec<lsp_types::CodeActionOrCommand> {
    let Some(val) = result else {
        return Vec::new();
    };
    if val.is_null() {
        return Vec::new();
    }
    serde_json::from_value::<Vec<lsp_types::CodeActionOrCommand>>(val).unwrap_or_default()
}

fn parse_workspace_symbols(result: Option<Value>) -> Vec<lsp_types::SymbolInformation> {
    let Some(val) = result else {
        return Vec::new();
    };
    if val.is_null() {
        return Vec::new();
    }
    if let Ok(syms) = serde_json::from_value::<Vec<lsp_types::SymbolInformation>>(val.clone()) {
        return syms;
    }
    if let Ok(lsp_types::WorkspaceSymbolResponse::Flat(syms)) =
        serde_json::from_value::<lsp_types::WorkspaceSymbolResponse>(val)
    {
        return syms;
    }
    Vec::new()
}

fn parse_inlay_hints(result: Option<Value>) -> Vec<lsp_types::InlayHint> {
    let Some(val) = result else {
        return Vec::new();
    };
    if val.is_null() {
        return Vec::new();
    }
    serde_json::from_value::<Vec<lsp_types::InlayHint>>(val).unwrap_or_default()
}
