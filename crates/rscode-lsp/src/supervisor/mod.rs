//! Multi-language lazy stdio LSP process supervisor.
//!
//! Manages per-[`LanguageId`] child processes with `initialize`/`initialized` handshake,
//! UTF-8/UTF-16 position-encoding negotiation, `workspaceFolders` hot updates via
//! `workspace/didChangeWorkspaceFolders`, `O(1)`-cloned shadow ropes for exact incremental
//! `didChange` deltas, `$/cancelRequest`, timeout sweeping, exponential backoff crash recovery
//! (up to 3 retries), and clean shutdown/reap on `Drop`.

mod events;
mod lifecycle;
mod requests;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ropey::Rope;
use rscode_core::BufferId;
use rscode_syntax::LanguageId;
use serde_json::{Value, json};

use crate::position::PositionEncoding;
use crate::uri::{path_to_uri, strip_windows_verbatim_prefix};
use crate::{LanguageServerSpec, LspEvent, LspRequestId, LspServerId};

pub(crate) const MAX_CRASH_RETRIES: u32 = 3;
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_RESTART_BACKOFF_BASE: Duration = Duration::from_millis(250);
pub(crate) const SHUTDOWN_RESPONSE_WAIT: Duration = Duration::from_millis(400);
pub(crate) const CHILD_EXIT_WAIT: Duration = Duration::from_millis(300);

/// Headless supervisor managing lazy per-language stdio JSON-RPC 2.0 LSP servers.
pub struct LspSupervisor {
    pub(crate) inner: Arc<SupervisorInner>,
    monitor_thread: Mutex<Option<JoinHandle<()>>>,
}

pub(crate) struct SupervisorInner {
    pub(crate) workspace_root: PathBuf,
    pub(crate) workspace_folders: Mutex<Vec<PathBuf>>,
    pub(crate) specs: HashMap<LanguageId, LanguageServerSpec>,
    wake: Box<dyn Fn() + Send + Sync>,
    events: Mutex<VecDeque<LspEvent>>,
    pub(crate) next_server_id: AtomicU32,
    pub(crate) next_request_id: AtomicU64,
    pub(crate) next_rpc_id: AtomicU64,
    pub(crate) next_generation: AtomicU64,
    pub(crate) request_timeout: Mutex<Duration>,
    pub(crate) restart_backoff_base: Mutex<Duration>,
    pub(crate) shutdown_flag: AtomicBool,
    pub(crate) monitor_cv: Condvar,
    pub(crate) state: Mutex<SupervisorState>,
}

#[derive(Default)]
pub(crate) struct SupervisorState {
    pub(crate) servers: HashMap<LanguageId, Arc<ServerHandle>>,
    pub(crate) docs: HashMap<BufferId, OpenDocument>,
    pub(crate) req_routing: HashMap<LspRequestId, (LanguageId, u64)>,
    pub(crate) crash_retries: HashMap<LanguageId, u32>,
    pub(crate) pending_restarts: HashMap<LanguageId, Instant>,
    pub(crate) active_generation: HashMap<LanguageId, u64>,
}

pub(crate) struct OpenDocument {
    pub(crate) uri: lsp_types::Uri,
    pub(crate) language: LanguageId,
    pub(crate) lsp_version: i32,
    pub(crate) buffer_version: u64,
    pub(crate) shadow_rope: Rope,
}

pub(crate) struct ServerHandle {
    pub(crate) server_id: LspServerId,
    pub(crate) language: LanguageId,
    pub(crate) generation: u64,
    pub(crate) ready: AtomicBool,
    pub(crate) shutting_down: AtomicBool,
    pub(crate) supports_workspace_folders: AtomicBool,
    pub(crate) negotiated_encoding: Mutex<PositionEncoding>,
    pub(crate) outgoing_tx: Mutex<Option<mpsc::Sender<Value>>>,
    pub(crate) pending: Mutex<HashMap<u64, PendingRequest>>,
    pub(crate) pre_ready_queue: Mutex<Vec<Value>>,
    pub(crate) shutdown_ack: (Mutex<bool>, Condvar),
    pub(crate) child: Mutex<Option<Child>>,
    pub(crate) threads: Mutex<Vec<JoinHandle<()>>>,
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
        let initial_folders = if workspace_root.as_os_str().is_empty() {
            Vec::new()
        } else {
            vec![workspace_root.clone()]
        };
        Self::with_workspace_folders(workspace_root, initial_folders, specs, wake)
    }

    /// Creates a new supervisor initialized with multiple workspace root folders.
    pub fn with_workspace_folders(
        workspace_root: PathBuf,
        workspace_folders: Vec<PathBuf>,
        specs: Vec<LanguageServerSpec>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let mut spec_map = HashMap::new();
        for spec in specs {
            spec_map.insert(spec.language, spec);
        }

        let clean_root = strip_windows_verbatim_prefix(&workspace_root);
        let mut normalized_folders = Vec::with_capacity(workspace_folders.len());
        for folder in workspace_folders {
            let clean = strip_windows_verbatim_prefix(&folder);
            if !clean.as_os_str().is_empty() && !normalized_folders.contains(&clean) {
                normalized_folders.push(clean);
            }
        }

        let inner = Arc::new(SupervisorInner {
            workspace_root: clean_root,
            workspace_folders: Mutex::new(normalized_folders),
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
            .spawn(move || lifecycle::monitor_loop(monitor_inner))
            .ok();

        Self {
            inner,
            monitor_thread: Mutex::new(monitor_thread),
        }
    }

    /// Overrides the timeout applied to outgoing LSP requests.
    pub fn set_request_timeout(&self, timeout: Duration) {
        *self
            .inner
            .request_timeout
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = timeout;
        self.inner.monitor_cv.notify_all();
    }

    /// Overrides the base exponential backoff duration used when restarting crashed servers.
    pub fn set_restart_backoff_base(&self, base: Duration) {
        *self
            .inner
            .restart_backoff_base
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = base;
    }

    /// Returns a snapshot of the currently registered workspace folder paths.
    #[must_use]
    pub fn workspace_folders(&self) -> Vec<PathBuf> {
        self.inner
            .workspace_folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Emits LSP 3.17 `workspace/didChangeWorkspaceFolders` to all active language servers
    /// without restarting any server process.
    ///
    /// Windows verbatim (`\\?\`) prefixes are stripped before encoding URIs.
    pub fn change_workspace_folders(&self, added: Vec<PathBuf>, removed: Vec<PathBuf>) {
        if self.inner.shutdown_flag.load(Ordering::Acquire) {
            return;
        }

        let (added_entries, removed_entries) = {
            let mut folders = self
                .inner
                .workspace_folders
                .lock()
                .unwrap_or_else(|e| e.into_inner());

            let mut added_out = Vec::new();
            for path in added {
                let clean = strip_windows_verbatim_prefix(&path);
                if clean.as_os_str().is_empty() || folders.contains(&clean) {
                    continue;
                }
                if let Some(entry) = workspace_folder_json(&clean) {
                    folders.push(clean);
                    added_out.push(entry);
                }
            }

            let mut removed_out = Vec::new();
            for path in removed {
                let clean = strip_windows_verbatim_prefix(&path);
                if let Some(pos) = folders.iter().position(|p| p == &clean) {
                    let prev = folders.remove(pos);
                    if let Some(entry) = workspace_folder_json(&prev) {
                        removed_out.push(entry);
                    }
                }
            }
            (added_out, removed_out)
        };

        if added_entries.is_empty() && removed_entries.is_empty() {
            return;
        }

        let msg = json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeWorkspaceFolders",
            "params": {
                "event": {
                    "added": added_entries,
                    "removed": removed_entries,
                }
            }
        });

        let servers: Vec<Arc<ServerHandle>> = {
            let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.servers.values().cloned().collect()
        };
        for handle in servers {
            if handle.supports_workspace_folders.load(Ordering::Acquire) {
                handle.send_or_queue(msg.clone());
            }
        }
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
            lifecycle::shutdown_server(&self.inner, &server);
        }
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

    pub(crate) fn workspace_folders_json(&self) -> Vec<Value> {
        let folders = self
            .workspace_folders
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        folders
            .iter()
            .filter_map(|p| workspace_folder_json(p))
            .collect()
    }
}

pub(crate) fn workspace_folder_json(path: &Path) -> Option<Value> {
    let clean = strip_windows_verbatim_prefix(path);
    let uri = path_to_uri(&clean)?;
    let name = clean
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("workspace");
    Some(json!({
        "uri": uri.as_str(),
        "name": name,
    }))
}
