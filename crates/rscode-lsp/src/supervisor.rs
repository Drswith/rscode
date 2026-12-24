//! Multi-language lazy stdio LSP process supervisor.
//!
//! Manages per-[`LanguageId`] child processes with `initialize`/`initialized` handshake,
//! UTF-8/UTF-16 position-encoding negotiation, `O(1)`-cloned shadow ropes for exact
//! incremental `didChange` deltas, `$/cancelRequest`, timeout sweeping, exponential
//! backoff crash recovery (up to 3 retries), and clean shutdown/reap on `Drop`.

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ropey::Rope;
use rscode_core::{BufferId, EditDelta, TextBuffer};
use rscode_syntax::{LanguageId, SyntaxEngine};
use serde_json::{Value, json};

use crate::hover::hover_contents_to_blocks;
use crate::position::{PositionEncoding, build_content_changes};
use crate::requests::{handle_extended_response, parse_locations};
use crate::transport::{read_message, write_message};
use crate::uri::{path_to_uri, strip_windows_verbatim_prefix, uri_to_path};
use crate::{LanguageServerSpec, LspEvent, LspRequestId, LspServerId};

const MAX_CRASH_RETRIES: u32 = 3;
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_RESTART_BACKOFF_BASE: Duration = Duration::from_millis(250);
const SHUTDOWN_RESPONSE_WAIT: Duration = Duration::from_millis(400);
const CHILD_EXIT_WAIT: Duration = Duration::from_millis(300);

/// Headless supervisor managing lazy per-language stdio JSON-RPC 2.0 LSP servers.
pub struct LspSupervisor {
    pub(crate) inner: Arc<SupervisorInner>,
    monitor_thread: Mutex<Option<JoinHandle<()>>>,
}

pub(crate) struct SupervisorInner {
    workspace_root: PathBuf,
    specs: HashMap<LanguageId, LanguageServerSpec>,
    wake: Box<dyn Fn() + Send + Sync>,
    events: Mutex<VecDeque<LspEvent>>,
    next_server_id: AtomicU32,
    pub(crate) next_request_id: AtomicU64,
    pub(crate) next_rpc_id: AtomicU64,
    next_generation: AtomicU64,
    pub(crate) request_timeout: Mutex<Duration>,
    restart_backoff_base: Mutex<Duration>,
    pub(crate) shutdown_flag: AtomicBool,
    pub(crate) monitor_cv: Condvar,
    pub(crate) state: Mutex<SupervisorState>,
}

#[derive(Default)]
pub(crate) struct SupervisorState {
    pub(crate) servers: HashMap<LanguageId, Arc<ServerHandle>>,
    pub(crate) docs: HashMap<BufferId, OpenDocument>,
    pub(crate) req_routing: HashMap<LspRequestId, (LanguageId, u64)>,
    crash_retries: HashMap<LanguageId, u32>,
    pending_restarts: HashMap<LanguageId, Instant>,
    active_generation: HashMap<LanguageId, u64>,
}

pub(crate) struct OpenDocument {
    uri: lsp_types::Uri,
    pub(crate) language: LanguageId,
    lsp_version: i32,
    buffer_version: u64,
    shadow_rope: Rope,
}

pub(crate) struct ServerHandle {
    server_id: LspServerId,
    language: LanguageId,
    generation: u64,
    pub(crate) ready: AtomicBool,
    shutting_down: AtomicBool,
    negotiated_encoding: Mutex<PositionEncoding>,
    outgoing_tx: Mutex<Option<mpsc::Sender<Value>>>,
    pub(crate) pending: Mutex<HashMap<u64, PendingRequest>>,
    pre_ready_queue: Mutex<Vec<Value>>,
    shutdown_ack: (Mutex<bool>, Condvar),
    child: Mutex<Option<Child>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

pub(crate) struct PendingRequest {
    pub(crate) req_id: Option<LspRequestId>,
    pub(crate) kind: RequestKind,
    pub(crate) deadline: Instant,
}

pub(crate) enum RequestKind {
    Initialize,
    Shutdown,
    Completion,
    Hover,
    Location,
    Rename { label: String },
    PrepareRename,
    RenamePreview { new_name: String },
    CodeActions,
    WorkspaceSymbols,
    InlayHints { buffer_id: BufferId },
    Formatting { buffer_id: BufferId, version: u64 },
}

impl LspSupervisor {
    /// Creates a new supervisor using [`LanguageServerSpec::default_specs()`].
    pub fn new(workspace_root: PathBuf, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        Self::with_specs(workspace_root, LanguageServerSpec::default_specs(), wake)
    }

    /// Creates a new supervisor configured with explicit language server specs.
    pub fn with_specs(
        workspace_root: PathBuf,
        specs: Vec<LanguageServerSpec>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let mut spec_map = HashMap::new();
        for spec in specs {
            spec_map.insert(spec.language, spec);
        }

        let inner = Arc::new(SupervisorInner {
            workspace_root,
            specs: spec_map,
            wake,
            events: Mutex::new(VecDeque::new()),
            next_server_id: AtomicU32::new(1),
            next_request_id: AtomicU64::new(1),
            next_rpc_id: AtomicU64::new(1),
            next_generation: AtomicU64::new(1),
            request_timeout: Mutex::new(DEFAULT_REQUEST_TIMEOUT),
            restart_backoff_base: Mutex::new(DEFAULT_RESTART_BACKOFF_BASE),
            shutdown_flag: AtomicBool::new(false),
            monitor_cv: Condvar::new(),
            state: Mutex::new(SupervisorState::default()),
        });

        let monitor_inner = Arc::clone(&inner);
        let monitor_thread = thread::Builder::new()
            .name("rscode-lsp-monitor".into())
            .spawn(move || monitor_loop(monitor_inner))
            .ok();

        Self {
            inner,
            monitor_thread: Mutex::new(monitor_thread),
        }
    }

    /// Overrides the timeout applied to outgoing LSP requests.
    pub fn set_request_timeout(&self, timeout: Duration) {
        *self.inner.request_timeout.lock().unwrap_or_else(|e| e.into_inner()) = timeout;
        self.inner.monitor_cv.notify_all();
    }

    /// Overrides the base exponential backoff duration used when restarting crashed servers.
    pub fn set_restart_backoff_base(&self, base: Duration) {
        *self.inner.restart_backoff_base.lock().unwrap_or_else(|e| e.into_inner()) = base;
    }

    /// Returns `true` when the server for `language` has completed its `initialize` handshake.
    #[must_use]
    pub fn is_server_ready(&self, language: LanguageId) -> bool {
        let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state
            .servers
            .get(&language)
            .is_some_and(|s| s.ready.load(Ordering::Acquire))
    }

    /// Returns the position encoding negotiated with the server for `language` (defaults to UTF-16).
    #[must_use]
    pub fn position_encoding(&self, language: LanguageId) -> PositionEncoding {
        let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state
            .servers
            .get(&language)
            .map_or(PositionEncoding::Utf16, |s| {
                *s.negotiated_encoding
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
            })
    }

    /// Drains all queued [`LspEvent`] notifications in FIFO order.
    pub fn drain_events(&self) -> Vec<LspEvent> {
        let mut q = self.inner.events.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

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

    /// Gracefully shuts down all active language servers and stops the monitor thread.
    /// Safe to call multiple times; also invoked automatically by [`Drop`].
    pub fn shutdown(&self) {
        if self.inner.shutdown_flag.swap(true, Ordering::AcqRel) {
            return;
        }
        self.inner.monitor_cv.notify_all();

        let monitor = self
            .monitor_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = monitor {
            let _ = handle.join();
        }

        let servers: Vec<Arc<ServerHandle>> = {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.pending_restarts.clear();
            state.servers.drain().map(|(_, s)| s).collect()
        };

        for server in servers {
            shutdown_server(&self.inner, &server);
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

impl Drop for LspSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl SupervisorInner {
    pub(crate) fn emit(&self, event: LspEvent) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(event);
        (self.wake)();
    }

    pub(crate) fn ensure_server(self: &Arc<Self>, language: LanguageId) -> Option<Arc<ServerHandle>> {
        if self.shutdown_flag.load(Ordering::Acquire) {
            return None;
        }
        let spec = self.specs.get(&language)?.clone();
        {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = state.servers.get(&language) {
                return Some(Arc::clone(existing));
            }
        }
        self.spawn_server(language, spec)
    }

    fn spawn_server(
        self: &Arc<Self>,
        language: LanguageId,
        spec: LanguageServerSpec,
    ) -> Option<Arc<ServerHandle>> {
        let server_id = LspServerId(self.next_server_id.fetch_add(1, Ordering::Relaxed));
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);

        let clean_root = strip_windows_verbatim_prefix(&self.workspace_root);
        let clean_program = strip_windows_verbatim_prefix(std::path::Path::new(&spec.program));
        let clean_args: Vec<String> = spec.args.iter().map(|a| strip_windows_verbatim_prefix(std::path::Path::new(a)).to_string_lossy().into_owned()).collect();
        let mut cmd = Command::new(&clean_program);
        cmd.args(&clean_args).current_dir(&clean_root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) => {
                self.emit(LspEvent::ServerStateChanged {
                    server_id,
                    language,
                    ready: false,
                    message: Some(format!("failed to spawn {}: {err}", spec.program)),
                });
                return None;
            }
        };

        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };

        let (tx, rx) = mpsc::channel::<Value>();
        let handle = Arc::new(ServerHandle {
            server_id,
            language,
            generation,
            ready: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
            negotiated_encoding: Mutex::new(PositionEncoding::Utf16),
            outgoing_tx: Mutex::new(Some(tx)),
            pending: Mutex::new(HashMap::new()),
            pre_ready_queue: Mutex::new(Vec::new()),
            shutdown_ack: (Mutex::new(false), Condvar::new()),
            child: Mutex::new(Some(child)),
            threads: Mutex::new(Vec::new()),
        });

        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if self.shutdown_flag.load(Ordering::Acquire) {
                drop(state);
                shutdown_server(self, &handle);
                return None;
            }
            if let Some(existing) = state.servers.get(&language) {
                let existing = Arc::clone(existing);
                drop(state);
                shutdown_server(self, &handle);
                return Some(existing);
            }
            state.servers.insert(language, Arc::clone(&handle));
            state.active_generation.insert(language, generation);
        }

        // Spawn writer thread.
        let writer_thread = thread::Builder::new()
            .name(format!("rscode-lsp-tx-{}", language.vscode_id()))
            .spawn(move || {
                let mut writer = BufWriter::new(stdin);
                while let Ok(msg) = rx.recv() {
                    if write_message(&mut writer, &msg).is_err() {
                        break;
                    }
                }
            })
            .ok();

        // Spawn reader thread.
        let reader_inner = Arc::clone(self);
        let reader_handle = Arc::clone(&handle);
        let reader_thread = thread::Builder::new()
            .name(format!("rscode-lsp-rx-{}", language.vscode_id()))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut syntax_engine = SyntaxEngine::new();
                while let Ok(Some(msg)) = read_message(&mut reader) {
                    handle_incoming_message(
                        &reader_inner,
                        &reader_handle,
                        msg,
                        &mut syntax_engine,
                    );
                }
                handle_server_eof(&reader_inner, &reader_handle);
            })
            .ok();

        {
            let mut threads = handle.threads.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = writer_thread {
                threads.push(t);
            }
            if let Some(t) = reader_thread {
                threads.push(t);
            }
        }

        // Kick off `initialize` handshake immediately.
        let init_rpc_id = self.next_rpc_id.fetch_add(1, Ordering::Relaxed);
        let timeout = *self
            .request_timeout
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        handle.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(
            init_rpc_id,
            PendingRequest {
                req_id: None,
                kind: RequestKind::Initialize,
                deadline: Instant::now() + timeout,
            },
        );

        let root_uri = path_to_uri(&clean_root);
        let workspace_name = clean_root.file_name().and_then(|n| n.to_str()).unwrap_or("workspace");
        let workspace_folders = root_uri.as_ref().map(|uri| {
            json!([{
                "uri": uri.as_str(),
                "name": workspace_name,
            }])
        });

        let init_msg = json!({
            "jsonrpc": "2.0",
            "id": init_rpc_id,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "rootUri": root_uri.as_ref().map(|u| u.as_str()),
                "workspaceFolders": workspace_folders,
                "initializationOptions": spec.initialization_options,
                "capabilities": {
                    "general": {
                        "positionEncodings": ["utf-8", "utf-16"]
                    },
                    "textDocument": {
                        "synchronization": {
                            "dynamicRegistration": false,
                            "didSave": true
                        },
                        "completion": {
                            "dynamicRegistration": false,
                            "completionItem": {
                                "snippetSupport": false,
                                "documentationFormat": ["markdown", "plaintext"]
                            }
                        },
                        "hover": {
                            "dynamicRegistration": false,
                            "contentFormat": ["markdown", "plaintext"]
                        },
                        "definition": { "dynamicRegistration": false },
                        "references": { "dynamicRegistration": false },
                        "rename": { "dynamicRegistration": false, "prepareSupport": true },
                        "codeAction": {
                            "dynamicRegistration": false,
                            "codeActionLiteralSupport": {
                                "codeActionKind": {
                                    "valueSet": ["quickfix", "refactor", "source.organizeImports"]
                                }
                            }
                        },
                        "inlayHint": { "dynamicRegistration": false },
                        "formatting": { "dynamicRegistration": false },
                        "publishDiagnostics": { "versionSupport": true }
                    },
                    "workspace": {
                        "applyEdit": true,
                        "configuration": true,
                        "symbol": { "dynamicRegistration": false }
                    }
                }
            }
        });
        handle.send_immediate(init_msg);
        Some(handle)
    }
}

impl ServerHandle {
    fn send_immediate(&self, msg: Value) {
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

fn handle_incoming_message(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    msg: Value,
    syntax_engine: &mut SyntaxEngine,
) {
    let has_method = msg.get("method").and_then(Value::as_str);
    let rpc_id = msg.get("id").and_then(Value::as_u64);

    // Server -> Client request (has both `method` and `id`).
    if let (Some(method), Some(id_val)) = (has_method, msg.get("id")) {
        handle_server_request(inner, handle, method, id_val.clone(), msg.get("params"));
        return;
    }

    // Notification (has `method`, no `id`).
    if let Some(method) = has_method {
        if method == "textDocument/publishDiagnostics"
            && let Some(params_val) = msg.get("params")
            && let Ok(params) =
                serde_json::from_value::<lsp_types::PublishDiagnosticsParams>(params_val.clone())
            && let Some(path) = uri_to_path(&params.uri)
        {
            inner.emit(LspEvent::DiagnosticsPublished {
                path,
                version: params.version,
                items: params.diagnostics,
            });
        }
        return;
    }

    // Response (has numeric `id`, no `method`).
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
        RequestKind::Initialize => {
            if has_error || result.is_none() {
                inner.emit(LspEvent::ServerStateChanged {
                    server_id: handle.server_id,
                    language: handle.language,
                    ready: false,
                    message: Some("initialize request failed".into()),
                });
                return;
            }
            let negotiated = result
                .and_then(|r| r.get("capabilities"))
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

            handle.send_immediate(json!({
                "jsonrpc": "2.0",
                "method": "initialized",
                "params": {},
            }));

            // Mark ready and flush any queued requests/notifications.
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
                Some(val) => serde_json::from_value::<Vec<lsp_types::TextEdit>>(val)
                    .unwrap_or_default(),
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

fn handle_server_request(
    inner: &Arc<SupervisorInner>,
    handle: &Arc<ServerHandle>,
    method: &str,
    id: Value,
    params: Option<&Value>,
) {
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
            let values = vec![Value::Null; count];
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": values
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

fn handle_server_eof(inner: &Arc<SupervisorInner>, handle: &Arc<ServerHandle>) {
    handle.ready.store(false, Ordering::Release);
    if handle.shutting_down.load(Ordering::Acquire) || inner.shutdown_flag.load(Ordering::Acquire) {
        return;
    }

    // Reap exited child process if still present.
    if let Some(mut child) = handle
        .child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        let _ = child.wait();
    }

    let retry_msg = {
        let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.active_generation.get(&handle.language) != Some(&handle.generation) {
            return;
        }
        state.servers.remove(&handle.language);

        let retries = state.crash_retries.entry(handle.language).or_insert(0);
        if *retries < MAX_CRASH_RETRIES {
            let attempt = *retries;
            *retries += 1;
            let base = *inner
                .restart_backoff_base
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let delay = base.saturating_mul(1_u32 << attempt);
            state
                .pending_restarts
                .insert(handle.language, Instant::now() + delay);
            format!(
                "server exited unexpectedly; scheduling restart {}/{} in {:?}",
                attempt + 1,
                MAX_CRASH_RETRIES,
                delay
            )
        } else {
            format!(
                "server exited unexpectedly; max retries ({MAX_CRASH_RETRIES}) exhausted"
            )
        }
    };

    inner.emit(LspEvent::ServerStateChanged {
        server_id: handle.server_id,
        language: handle.language,
        ready: false,
        message: Some(retry_msg),
    });
    inner.monitor_cv.notify_all();
}

fn monitor_loop(inner: Arc<SupervisorInner>) {
    loop {
        if inner.shutdown_flag.load(Ordering::Acquire) {
            return;
        }

        let now = Instant::now();
        let mut to_restart = Vec::new();
        let mut next_wake: Option<Instant> = None;

        // Collect due restarts and compute earliest wake deadline.
        {
            let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let due_langs: Vec<LanguageId> = state
                .pending_restarts
                .iter()
                .filter_map(|(&lang, &when)| (when <= now).then_some(lang))
                .collect();
            for lang in due_langs {
                state.pending_restarts.remove(&lang);
                to_restart.push(lang);
            }
            for &when in state.pending_restarts.values() {
                next_wake = Some(next_wake.map_or(when, |cur| cur.min(when)));
            }

            // Sweep timed-out requests across active servers.
            let servers: Vec<Arc<ServerHandle>> = state.servers.values().cloned().collect();
            drop(state);

            for server in servers {
                let mut timed_out = Vec::new();
                {
                    let mut pending = server.pending.lock().unwrap_or_else(|e| e.into_inner());
                    let expired_ids: Vec<u64> = pending
                        .iter()
                        .filter_map(|(&rpc_id, req)| (req.deadline <= now).then_some(rpc_id))
                        .collect();
                    for rpc_id in expired_ids {
                        if let Some(req) = pending.remove(&rpc_id) {
                            timed_out.push((rpc_id, req.req_id));
                        }
                    }
                    for req in pending.values() {
                        next_wake = Some(next_wake.map_or(req.deadline, |cur| cur.min(req.deadline)));
                    }
                }
                if !timed_out.is_empty() {
                    let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                    for (rpc_id, req_id) in timed_out {
                        if let Some(id) = req_id {
                            state.req_routing.remove(&id);
                        }
                        server.send_immediate(json!({
                            "jsonrpc": "2.0",
                            "method": "$/cancelRequest",
                            "params": { "id": rpc_id },
                        }));
                    }
                }
            }
        }

        // Execute scheduled crash restarts and re-open tracked documents for each language.
        for lang in to_restart {
            if inner.shutdown_flag.load(Ordering::Acquire) {
                return;
            }
            let Some(spec) = inner.specs.get(&lang).cloned() else {
                continue;
            };
            if let Some(new_handle) = inner.spawn_server(lang, spec) {
                let reopen_msgs: Vec<Value> = {
                    let state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                    state
                        .docs
                        .values()
                        .filter(|d| d.language == lang)
                        .map(|d| {
                            json!({
                                "jsonrpc": "2.0",
                                "method": "textDocument/didOpen",
                                "params": {
                                    "textDocument": {
                                        "uri": d.uri.as_str(),
                                        "languageId": lang.vscode_id(),
                                        "version": d.lsp_version,
                                        "text": d.shadow_rope.to_string(),
                                    }
                                }
                            })
                        })
                        .collect()
                };
                for msg in reopen_msgs {
                    new_handle.send_or_queue(msg);
                }
            }
        }

        let wait_duration = next_wake
            .map(|t| t.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|| Duration::from_secs(60));
        let wait_duration = wait_duration.min(Duration::from_secs(1));

        let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.shutdown_flag.load(Ordering::Acquire) {
            let _ = inner.monitor_cv.wait_timeout(guard, wait_duration);
        }
    }
}

fn shutdown_server(inner: &SupervisorInner, handle: &Arc<ServerHandle>) {
    handle.shutting_down.store(true, Ordering::Release);
    handle.ready.store(false, Ordering::Release);

    let child_alive = handle
        .child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .is_some_and(|c| c.try_wait().ok().flatten().is_none());

    if child_alive {
        let shutdown_rpc_id = inner.next_rpc_id.fetch_add(1, Ordering::Relaxed);
        handle
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                shutdown_rpc_id,
                PendingRequest {
                    req_id: None,
                    kind: RequestKind::Shutdown,
                    deadline: Instant::now() + SHUTDOWN_RESPONSE_WAIT,
                },
            );
        handle.send_immediate(json!({
            "jsonrpc": "2.0",
            "id": shutdown_rpc_id,
            "method": "shutdown",
            "params": Value::Null,
        }));

        // Wait briefly for the shutdown response.
        let (lock, cv) = &handle.shutdown_ack;
        let deadline = Instant::now() + SHUTDOWN_RESPONSE_WAIT;
        let mut ack = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*ack {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let (next_ack, _) = cv
                .wait_timeout(ack, remaining)
                .unwrap_or_else(|e| e.into_inner());
            ack = next_ack;
        }
        drop(ack);

        handle.send_immediate(json!({
            "jsonrpc": "2.0",
            "method": "exit",
            "params": Value::Null,
        }));
    }

    // Close stdin channel so writer thread finishes cleanly.
    handle
        .outgoing_tx
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();

    // Wait briefly for graceful exit, then kill and reap to guarantee zero orphan PIDs.
    if let Some(mut child) = handle
        .child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        let deadline = Instant::now() + CHILD_EXIT_WAIT;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    }

    let threads = std::mem::take(
        &mut *handle.threads.lock().unwrap_or_else(|e| e.into_inner()),
    );
    for t in threads {
        let _ = t.join();
    }
}
