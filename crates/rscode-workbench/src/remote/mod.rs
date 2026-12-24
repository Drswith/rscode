//! Remote SSH workspace client backed by headless `rscode-server` (`M9-AC4`).
//!
//! Runs all SSH/pipe I/O off the UI thread with `Waker::wake` delivery so local
//! `WorkbenchApp::ui()` frames never block even under high network latency.

pub mod client;
pub mod protocol;

use std::path::PathBuf;
use std::sync::Arc;

pub use client::RemoteSshClient;
pub use protocol::{
    RemoteConnectionState, RemoteEvent, RemoteFileEntry, RemoteGrepHit, RemoteQuickOpenHit,
    RemoteRequest, RemoteSshTarget, RemoteTransport, build_ssh_command_args, parse_remote_ssh_uri,
    shell_single_quote,
};

use crate::WorkbenchApp;
use crate::editor_groups::{ExplorerNode, WorkspaceFileEntry};
use rscode_core::LineEnding;
use rscode_syntax::LanguageId;
use rscode_workspace::CommandId;

/// Workbench-side state for an active remote SSH session.
///
/// Empty/default sessions perform zero heap allocations and render no Status Bar
/// badge so local M1–M5 snapshots remain pixel-identical.
#[derive(Default)]
pub struct RemoteSessionState {
    client: Option<RemoteSshClient>,
    /// Current connection state (None when running purely locally).
    pub connection_state: Option<RemoteConnectionState>,
    /// Pre-formatted Status Bar badge text (`"SSH: <host>"`).
    pub status_badge: Option<String>,
    /// Handshake server version string.
    pub server_version: Option<String>,
    /// Remote workspace root path reported by `server/handshake`.
    pub remote_workspace: Option<String>,
    /// Cached remote directory entries from `fs/tree`.
    pub tree_entries: Vec<RemoteFileEntry>,
    /// Most recent Quick Open results from `search/quickOpen`.
    pub quick_open_hits: Vec<RemoteQuickOpenHit>,
    /// Most recent grep hits from `search/grep`.
    pub grep_hits: Vec<RemoteGrepHit>,
    /// Most recent confirmed remote save `(path, bytes)`.
    pub last_saved: Option<(String, usize)>,
    /// Most recent RPC error message.
    pub last_error: Option<String>,
}

impl RemoteSessionState {
    /// Returns `true` if a remote transport is attached.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.client.is_some()
    }

    /// Returns the pre-formatted Status Bar badge when a remote session is active.
    #[must_use]
    pub fn status_badge(&self) -> Option<&str> {
        self.status_badge.as_deref()
    }

    /// Disconnects any active remote client and clears remote status metadata.
    pub fn disconnect(&mut self) {
        self.client = None;
        self.connection_state = None;
        self.status_badge = None;
        self.server_version = None;
        self.remote_workspace = None;
        self.tree_entries.clear();
        self.quick_open_hits.clear();
        self.grep_hits.clear();
        self.last_saved = None;
        self.last_error = None;
    }
}

impl WorkbenchApp {
    /// Returns read-only access to the remote SSH session state.
    #[must_use]
    pub fn remote_session(&self) -> &RemoteSessionState {
        &self.remote
    }

    /// Initiates an off-thread remote SSH/pipe session using `transport`.
    pub fn connect_remote(&mut self, transport: RemoteTransport) {
        let host = transport.host_label().to_owned();
        let waker_arc = Arc::clone(&self.shared_waker);
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if let Ok(guard) = waker_arc.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
        let client = RemoteSshClient::connect(transport, Some(wake));
        self.remote.connection_state = Some(RemoteConnectionState::Connecting);
        self.remote.status_badge = Some(format!("SSH: {host}"));
        self.remote.last_error = None;
        self.remote.client = Some(client);
    }

    /// Parses and connects to a remote `ssh://[user@]host[:port]/path` URI.
    pub fn connect_remote_uri(&mut self, raw_uri: &str) -> Result<(), String> {
        let target = parse_remote_ssh_uri(raw_uri)?;
        self.connect_remote(RemoteTransport::Ssh(target));
        Ok(())
    }

    /// Requests a remote file read via `fs/readFile` without blocking `ui()`.
    pub fn request_remote_open_file(&self, path: &str) -> Result<(), String> {
        let Some(client) = &self.remote.client else {
            return Err("no remote session connected".to_owned());
        };
        client.send(RemoteRequest::ReadFile {
            path: path.to_owned(),
        })
    }

    /// Requests an atomic remote save via `fs/writeFile` for the active or given path.
    pub fn request_remote_save_file(&self, rel_path: &str, content: &str) -> Result<(), String> {
        let Some(client) = &self.remote.client else {
            return Err("no remote session connected".to_owned());
        };
        client.send(RemoteRequest::WriteFile {
            path: rel_path.to_owned(),
            content: content.to_owned(),
        })
    }

    /// Requests a remote regex grep via `search/grep` without blocking `ui()`.
    pub fn request_remote_grep(
        &self,
        pattern: &str,
        case_sensitive: bool,
        limit: usize,
    ) -> Result<(), String> {
        let Some(client) = &self.remote.client else {
            return Err("no remote session connected".to_owned());
        };
        client.send(RemoteRequest::Grep {
            pattern: pattern.to_owned(),
            case_sensitive,
            limit,
        })
    }

    /// Requests a remote Quick Open query via `search/quickOpen` without blocking `ui()`.
    pub fn request_remote_quick_open(&self, query: &str, limit: usize) -> Result<(), String> {
        let Some(client) = &self.remote.client else {
            return Err("no remote session connected".to_owned());
        };
        client.send(RemoteRequest::QuickOpen {
            query: query.to_owned(),
            limit,
        })
    }

    /// Non-blocking drain of events emitted by the background `RemoteSshClient`.
    pub(crate) fn poll_remote_updates(&mut self) {
        let Some(client) = self.remote.client.as_ref() else {
            return;
        };
        let mut drained = Vec::new();
        while let Some(evt) = client.poll_event() {
            drained.push(evt);
        }
        if drained.is_empty() {
            return;
        }
        for evt in drained {
            self.apply_remote_event(evt);
        }
    }

    fn apply_remote_event(&mut self, evt: RemoteEvent) {
        match evt {
            RemoteEvent::StateChanged(state) => {
                if let RemoteConnectionState::Disconnected(ref msg) = state {
                    self.remote.last_error = Some(msg.clone());
                }
                self.remote.connection_state = Some(state);
            }
            RemoteEvent::HandshakeOk {
                version,
                workspace,
                ..
            } => {
                self.remote.server_version = Some(version);
                self.remote.remote_workspace = Some(workspace);
                self.remote.connection_state = Some(RemoteConnectionState::Connected);
            }
            RemoteEvent::TreeLoaded { entries } => {
                let mut files = Vec::new();
                let mut nodes = Vec::new();
                for (idx, entry) in entries.iter().enumerate() {
                    let rel = PathBuf::from(&entry.path);
                    let lang = if entry.is_dir {
                        LanguageId::PlainText
                    } else {
                        LanguageId::from_path(&rel)
                    };
                    nodes.push(ExplorerNode {
                        id: (idx + 1) as u64,
                        name: entry.name.clone(),
                        rel_path: rel.clone(),
                        depth: entry.depth as u16,
                        is_dir: entry.is_dir,
                        expanded: entry.is_dir && entry.depth == 0,
                    });
                    if !entry.is_dir {
                        files.push(WorkspaceFileEntry {
                            rel_path: rel,
                            name: entry.name.clone(),
                            depth: entry.depth as u16,
                            language: lang,
                            line_ending: LineEnding::Lf,
                            breadcrumbs: Vec::new(),
                            symbols: Vec::new(),
                            lines: Vec::new(),
                        });
                    }
                }
                self.workspace_files = files;
                self.explorer_nodes = nodes;
                self.remote.tree_entries = entries;
            }
            RemoteEvent::FileRead { path, content } => {
                let rel = PathBuf::from(&path);
                let _ = self.open_memory_buffer(rel, &content, false);
            }
            RemoteEvent::FileWritten {
                path,
                bytes_written,
            } => {
                let rel = PathBuf::from(&path);
                if let Some(&buf_id) = self.path_to_buffer.get(&rel)
                    && let Some(entry) = self.buffers.get_mut(&buf_id)
                {
                    entry.buffer.mark_saved();
                }
                self.remote.last_saved = Some((path, bytes_written));
                self.last_command = Some(CommandId::SAVE);
            }
            RemoteEvent::QuickOpenResults { hits, .. } => {
                self.remote.quick_open_hits = hits;
            }
            RemoteEvent::GrepResults { hits, .. } => {
                self.remote.grep_hits = hits;
            }
            RemoteEvent::RpcError { message, .. } => {
                self.remote.last_error = Some(message);
            }
        }
    }
}
