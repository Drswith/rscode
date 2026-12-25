//! Document synchronization notifications and outgoing LSP requests for [`super::LspSupervisor`].

use std::sync::atomic::Ordering;
use std::time::Instant;

use rscode_core::{BufferId, EditDelta, TextBuffer};
use rscode_syntax::LanguageId;
use serde_json::{Value, json};

use super::{LspSupervisor, OpenDocument, PendingRequest, RequestKind};
use crate::position::{PositionEncoding, build_content_changes};
use crate::uri::path_to_uri;
use crate::LspRequestId;

impl LspSupervisor {
    /// Registers an opened buffer, seeds its `O(1)`-cloned shadow rope, lazily spawns
    /// the language server if configured, and emits `textDocument/didOpen`.
    pub fn notify_did_open(&self, buffer: &TextBuffer, language: LanguageId) {
        if self.inner.shutdown_flag.load(Ordering::Acquire) {
            return;
        }
        if !self.inner.specs.contains_key(&language) {
            return;
        }
        let Some(path) = buffer.path() else {
            return;
        };
        let Some(uri) = path_to_uri(path) else {
            return;
        };

        let text = buffer.text();
        let lsp_version = 1_i32;
        let doc = OpenDocument {
            uri: uri.clone(),
            language,
            lsp_version,
            buffer_version: buffer.version(),
            shadow_rope: buffer.rope().clone(),
        };

        {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.docs.insert(buffer.id(), doc);
        }

        let server = self.inner.ensure_server(language);
        if let Some(handle) = server {
            let msg = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didOpen",
                "params": {
                    "textDocument": {
                        "uri": uri.as_str(),
                        "languageId": language.vscode_id(),
                        "version": lsp_version,
                        "text": text,
                    }
                }
            });
            handle.send_or_queue(msg);
        }
    }

    /// Computes exact incremental UTF-16 (or negotiated UTF-8) `didChange` deltas from the
    /// shadow rope, updates the shadow rope to `buffer.rope().clone()`, and notifies the server.
    pub fn notify_did_change(&self, buffer: &TextBuffer, delta: &EditDelta) {
        if self.inner.shutdown_flag.load(Ordering::Acquire) {
            return;
        }
        let (handle, uri, version, content_changes) = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(language) = state.docs.get(&delta.buffer_id).map(|d| d.language) else {
                return;
            };
            let handle = state.servers.get(&language).cloned();
            let encoding = handle.as_ref().map_or(PositionEncoding::Utf16, |h| {
                *h.negotiated_encoding
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
            });
            let Some(doc) = state.docs.get_mut(&delta.buffer_id) else {
                return;
            };
            let changes = build_content_changes(&mut doc.shadow_rope, buffer, delta, encoding);
            doc.buffer_version = buffer.version();
            if changes.is_empty() {
                return;
            }
            doc.lsp_version = doc.lsp_version.wrapping_add(1);
            (handle, doc.uri.clone(), doc.lsp_version, changes)
        };

        if let Some(handle) = handle {
            let msg = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didChange",
                "params": {
                    "textDocument": {
                        "uri": uri.as_str(),
                        "version": version,
                    },
                    "contentChanges": content_changes,
                }
            });
            handle.send_or_queue(msg);
        }
    }

    /// Emits `textDocument/didSave` for an open buffer.
    pub fn notify_did_save(&self, buffer: &TextBuffer) {
        let (handle, uri) = {
            let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(doc) = state.docs.get(&buffer.id()) else {
                return;
            };
            (state.servers.get(&doc.language).cloned(), doc.uri.clone())
        };
        if let Some(handle) = handle {
            let msg = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didSave",
                "params": {
                    "textDocument": { "uri": uri.as_str() }
                }
            });
            handle.send_or_queue(msg);
        }
    }

    /// Emits `textDocument/didClose` and releases the buffer's shadow rope.
    pub fn notify_did_close(&self, buffer_id: BufferId) {
        let (handle, uri) = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(doc) = state.docs.remove(&buffer_id) else {
                return;
            };
            (state.servers.get(&doc.language).cloned(), doc.uri)
        };
        if let Some(handle) = handle {
            let msg = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didClose",
                "params": {
                    "textDocument": { "uri": uri.as_str() }
                }
            });
            handle.send_or_queue(msg);
        }
    }

    /// Requests completion items at `pos` for an open buffer.
    pub fn request_completion(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/completion",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                })
            },
            |_| RequestKind::Completion,
        )
    }

    /// Requests hover documentation at `pos` for an open buffer.
    pub fn request_hover(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/hover",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                })
            },
            |_| RequestKind::Hover,
        )
    }

    /// Requests go-to-definition locations at `pos` for an open buffer.
    pub fn request_definition(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/definition",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                })
            },
            |_| RequestKind::Location,
        )
    }

    /// Requests reference locations at `pos` for an open buffer.
    pub fn request_references(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
        include_declaration: bool,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/references",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                    "context": { "includeDeclaration": include_declaration },
                })
            },
            |_| RequestKind::Location,
        )
    }

    /// Requests a symbol rename workspace edit at `pos`.
    pub fn request_rename(
        &self,
        buffer_id: BufferId,
        pos: lsp_types::Position,
        new_name: String,
    ) -> Option<LspRequestId> {
        let label = format!("Rename to {new_name}");
        self.send_buffer_request(
            buffer_id,
            "textDocument/rename",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "position": pos,
                    "newName": new_name,
                })
            },
            move |_| RequestKind::Rename { label },
        )
    }

    /// Requests whole-document formatting edits for an open buffer.
    pub fn request_formatting(
        &self,
        buffer_id: BufferId,
        tab_size: u32,
        insert_spaces: bool,
    ) -> Option<LspRequestId> {
        self.send_buffer_request(
            buffer_id,
            "textDocument/formatting",
            |uri| {
                json!({
                    "textDocument": { "uri": uri.as_str() },
                    "options": {
                        "tabSize": tab_size,
                        "insertSpaces": insert_spaces,
                    },
                })
            },
            move |version| RequestKind::Formatting { buffer_id, version },
        )
    }

    /// Cancels an in-flight request via `$/cancelRequest` and discards any late response.
    pub fn cancel_request(&self, req_id: LspRequestId) {
        let (handle, rpc_id) = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let Some((lang, rpc_id)) = state.req_routing.remove(&req_id) else {
                return;
            };
            (state.servers.get(&lang).cloned(), rpc_id)
        };
        if let Some(handle) = handle {
            handle
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&rpc_id);
            handle.send_immediate(json!({
                "jsonrpc": "2.0",
                "method": "$/cancelRequest",
                "params": { "id": rpc_id },
            }));
        }
    }

    pub(crate) fn send_buffer_request<P, K>(
        &self,
        buffer_id: BufferId,
        method: &'static str,
        build_params: P,
        build_kind: K,
    ) -> Option<LspRequestId>
    where
        P: FnOnce(&lsp_types::Uri) -> Value,
        K: FnOnce(u64) -> RequestKind,
    {
        if self.inner.shutdown_flag.load(Ordering::Acquire) {
            return None;
        }
        let (language, uri, buffer_version) = {
            let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let doc = state.docs.get(&buffer_id)?;
            (doc.language, doc.uri.clone(), doc.buffer_version)
        };
        let handle = self.inner.ensure_server(language)?;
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
                    kind: build_kind(buffer_version),
                    deadline: Instant::now() + timeout,
                },
            );
        }
        {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.req_routing.insert(req_id, (language, rpc_id));
        }

        let msg = json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "method": method,
            "params": build_params(&uri),
        });
        handle.send_or_queue(msg);
        self.inner.monitor_cv.notify_all();
        Some(req_id)
    }
}
