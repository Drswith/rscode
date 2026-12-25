//! Process lifecycle, `initialize` handshake with `workspaceFolders`, crash recovery monitor,
//! and graceful shutdown for [`super::LspSupervisor`].

use std::collections::HashMap;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use rscode_syntax::{LanguageId, SyntaxEngine};
use serde_json::{Value, json};

use super::events::handle_incoming_message;
use super::{
    CHILD_EXIT_WAIT, MAX_CRASH_RETRIES, PendingRequest, RequestKind, SHUTDOWN_RESPONSE_WAIT,
    ServerHandle, SupervisorInner,
};
use crate::position::PositionEncoding;
use crate::transport::{read_message, write_message};
use crate::uri::{path_to_uri, strip_windows_verbatim_prefix};
use crate::{LanguageServerSpec, LspEvent, LspServerId};

impl SupervisorInner {
    pub(crate) fn ensure_server(
        self: &Arc<Self>,
        language: LanguageId,
    ) -> Option<Arc<ServerHandle>> {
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

    pub(crate) fn spawn_server(
        self: &Arc<Self>,
        language: LanguageId,
        spec: LanguageServerSpec,
    ) -> Option<Arc<ServerHandle>> {
        let server_id = LspServerId(self.next_server_id.fetch_add(1, Ordering::Relaxed));
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);

        let clean_root = strip_windows_verbatim_prefix(&self.workspace_root);
        let clean_program = strip_windows_verbatim_prefix(Path::new(&spec.program));
        let clean_args: Vec<String> = spec
            .args
            .iter()
            .map(|a| {
                strip_windows_verbatim_prefix(Path::new(a))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let mut cmd = Command::new(&clean_program);
        cmd.args(&clean_args)
            .current_dir(&clean_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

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
            supports_workspace_folders: AtomicBool::new(true),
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
        handle
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                init_rpc_id,
                PendingRequest {
                    req_id: None,
                    kind: RequestKind::Initialize,
                    deadline: Instant::now() + timeout,
                },
            );

        let root_uri = path_to_uri(&clean_root);
        let folders_vec = self.workspace_folders_json();
        let workspace_folders = if folders_vec.is_empty() {
            Value::Null
        } else {
            Value::Array(folders_vec)
        };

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
                        "workspaceFolders": true,
                        "symbol": { "dynamicRegistration": false }
                    },
                    "window": {
                        "workDoneProgress": true,
                        "showMessage": { "messageActionItem": { "additionalPropertiesSupport": false } }
                    }
                }
            }
        });
        handle.send_immediate(init_msg);
        Some(handle)
    }
}

fn handle_server_eof(inner: &Arc<SupervisorInner>, handle: &Arc<ServerHandle>) {
    handle.ready.store(false, Ordering::Release);
    if handle.shutting_down.load(Ordering::Acquire) || inner.shutdown_flag.load(Ordering::Acquire) {
        return;
    }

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
            format!("server exited unexpectedly; max retries ({MAX_CRASH_RETRIES}) exhausted")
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

pub(super) fn monitor_loop(inner: Arc<SupervisorInner>) {
    loop {
        if inner.shutdown_flag.load(Ordering::Acquire) {
            return;
        }

        let now = Instant::now();
        let mut to_restart = Vec::new();
        let mut next_wake: Option<Instant> = None;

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
            .unwrap_or_else(|| Duration::from_secs(60))
            .min(Duration::from_secs(1));

        let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.shutdown_flag.load(Ordering::Acquire) {
            let _ = inner.monitor_cv.wait_timeout(guard, wait_duration);
        }
    }
}

pub(super) fn shutdown_server(inner: &SupervisorInner, handle: &Arc<ServerHandle>) {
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

    handle
        .outgoing_tx
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();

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

    let threads = std::mem::take(&mut *handle.threads.lock().unwrap_or_else(|e| e.into_inner()));
    for t in threads {
        let _ = t.join();
    }
}
