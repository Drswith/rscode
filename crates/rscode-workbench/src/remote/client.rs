//! Background-thread `RemoteSshClient` multiplexing `rscode-server` over `stdio` pipes.

use std::io::{BufReader, BufWriter};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{Value, json};

use crate::remote::protocol::{
    RemoteConnectionState, RemoteEvent, RemoteFileEntry, RemoteGrepHit, RemoteQuickOpenHit,
    RemoteRequest, RemoteTransport, build_ssh_command_args, read_rpc_frame, write_rpc_request,
};

const REQ_CHANNEL_CAP: usize = 64;
const EVT_CHANNEL_CAP: usize = 128;

/// Non-blocking handle to a background `rscode-server` SSH/pipe session.
///
/// All process spawning, latency simulation, serialization, and socket/pipe I/O
/// run exclusively on the worker thread so `WorkbenchApp::ui()` never blocks.
pub struct RemoteSshClient {
    host_label: String,
    req_tx: Option<SyncSender<RemoteRequest>>,
    evt_rx: Receiver<RemoteEvent>,
    worker: Option<JoinHandle<()>>,
}

impl RemoteSshClient {
    /// Spawns a background worker connected via `transport` and immediately
    /// sends `server/handshake` + initial `fs/tree`.
    pub fn connect(
        transport: RemoteTransport,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let host_label = transport.host_label().to_owned();
        let (req_tx, req_rx) = mpsc::sync_channel::<RemoteRequest>(REQ_CHANNEL_CAP);
        let (evt_tx, evt_rx) = mpsc::sync_channel::<RemoteEvent>(EVT_CHANNEL_CAP);

        let worker = thread::Builder::new()
            .name("rscode-remote-ssh".to_owned())
            .spawn(move || run_worker(transport, req_rx, evt_tx, wake))
            .expect("failed to spawn remote SSH worker thread");

        Self {
            host_label,
            req_tx: Some(req_tx),
            evt_rx,
            worker: Some(worker),
        }
    }

    /// Returns the display host label (`host` portion of the SSH target).
    #[must_use]
    pub fn host_label(&self) -> &str {
        &self.host_label
    }

    /// Queues a request onto the background worker without blocking the UI thread.
    pub fn send(&self, req: RemoteRequest) -> Result<(), String> {
        let Some(tx) = self.req_tx.as_ref() else {
            return Err("remote client shut down".to_owned());
        };
        tx.try_send(req)
            .map_err(|e| format!("remote request queue unavailable: {e}"))
    }

    /// Drains all currently ready events without blocking or allocating when empty.
    pub fn poll_event(&self) -> Option<RemoteEvent> {
        self.evt_rx.try_recv().ok()
    }
}

impl Drop for RemoteSshClient {
    fn drop(&mut self) {
        if let Some(tx) = self.req_tx.take() {
            let _ = tx.try_send(RemoteRequest::Shutdown);
            // Drop sender before joining so a full bounded channel cannot deadlock.
            drop(tx);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn emit(
    tx: &SyncSender<RemoteEvent>,
    wake: &Option<Arc<dyn Fn() + Send + Sync>>,
    evt: RemoteEvent,
) {
    let _ = tx.try_send(evt);
    if let Some(cb) = wake {
        cb();
    }
}

fn spawn_transport(transport: &RemoteTransport) -> Result<(Child, Duration), String> {
    match transport {
        RemoteTransport::Ssh(target) => {
            let args = build_ssh_command_args(target);
            let child = Command::new("ssh")
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("failed to spawn ssh: {e}"))?;
            Ok((child, Duration::ZERO))
        }
        RemoteTransport::Command {
            program,
            args,
            simulated_latency,
            ..
        } => {
            let child = Command::new(program)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("failed to spawn `{}`: {e}", program.display()))?;
            Ok((child, *simulated_latency))
        }
    }
}

fn rpc_round_trip(
    writer: &mut BufWriter<std::process::ChildStdin>,
    reader: &mut BufReader<std::process::ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
    simulated_latency: Duration,
) -> Result<Value, String> {
    if !simulated_latency.is_zero() {
        thread::sleep(simulated_latency);
    }
    write_rpc_request(writer, id, method, params)
        .map_err(|e| format!("failed to send `{method}`: {e}"))?;
    let frame = read_rpc_frame(reader)
        .map_err(|e| format!("failed to read `{method}` response: {e}"))?
        .ok_or_else(|| format!("remote server closed stdout during `{method}`"))?;
    let resp: Value = serde_json::from_slice(&frame)
        .map_err(|e| format!("invalid JSON-RPC response for `{method}`: {e}"))?;
    if let Some(err) = resp.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("remote RPC error");
        return Err(msg.to_owned());
    }
    Ok(resp.get("result").cloned().unwrap_or(Value::Null))
}

fn run_worker(
    transport: RemoteTransport,
    req_rx: Receiver<RemoteRequest>,
    evt_tx: SyncSender<RemoteEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
) {
    emit(
        &evt_tx,
        &wake,
        RemoteEvent::StateChanged(RemoteConnectionState::Connecting),
    );

    let (mut child, latency) = match spawn_transport(&transport) {
        Ok(pair) => pair,
        Err(err) => {
            emit(
                &evt_tx,
                &wake,
                RemoteEvent::StateChanged(RemoteConnectionState::Disconnected(err)),
            );
            return;
        }
    };

    let Some(stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        emit(
            &evt_tx,
            &wake,
            RemoteEvent::StateChanged(RemoteConnectionState::Disconnected(
                "missing child stdin".to_owned(),
            )),
        );
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        emit(
            &evt_tx,
            &wake,
            RemoteEvent::StateChanged(RemoteConnectionState::Disconnected(
                "missing child stdout".to_owned(),
            )),
        );
        return;
    };

    let mut writer = BufWriter::new(stdin);
    let mut reader = BufReader::new(stdout);
    let mut next_id = 1_u64;

    // Perform initial handshake.
    let hs = rpc_round_trip(
        &mut writer,
        &mut reader,
        next_id,
        "server/handshake",
        json!({}),
        latency,
    );
    next_id += 1;

    match hs {
        Ok(val) => {
            let version = val
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned();
            let workspace = val
                .get("workspace")
                .and_then(Value::as_str)
                .unwrap_or("/")
                .to_owned();
            let capabilities = val
                .get("capabilities")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            emit(
                &evt_tx,
                &wake,
                RemoteEvent::StateChanged(RemoteConnectionState::Connected),
            );
            emit(
                &evt_tx,
                &wake,
                RemoteEvent::HandshakeOk {
                    version,
                    workspace,
                    capabilities,
                },
            );
        }
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            emit(
                &evt_tx,
                &wake,
                RemoteEvent::StateChanged(RemoteConnectionState::Disconnected(err)),
            );
            return;
        }
    }

    // Automatically fetch initial remote workspace tree.
    let init_tree = rpc_round_trip(
        &mut writer,
        &mut reader,
        next_id,
        "fs/tree",
        json!({ "maxEntries": 2000 }),
        latency,
    );
    next_id += 1;
    if let Ok(val) = init_tree
        && let Some(entries_val) = val.get("entries")
        && let Ok(entries) = serde_json::from_value::<Vec<RemoteFileEntry>>(entries_val.clone())
    {
        emit(&evt_tx, &wake, RemoteEvent::TreeLoaded { entries });
    }

    // Process UI requests asynchronously until shutdown or channel disconnect.
    while let Ok(req) = req_rx.recv() {
        let id = next_id;
        next_id += 1;
        match req {
            RemoteRequest::Shutdown => break,
            RemoteRequest::ListTree { max_entries } => {
                match rpc_round_trip(
                    &mut writer,
                    &mut reader,
                    id,
                    "fs/tree",
                    json!({ "maxEntries": max_entries }),
                    latency,
                ) {
                    Ok(val) => {
                        let entries = val
                            .get("entries")
                            .cloned()
                            .and_then(|v| serde_json::from_value::<Vec<RemoteFileEntry>>(v).ok())
                            .unwrap_or_default();
                        emit(&evt_tx, &wake, RemoteEvent::TreeLoaded { entries });
                    }
                    Err(message) => emit(
                        &evt_tx,
                        &wake,
                        RemoteEvent::RpcError {
                            method: "fs/tree".to_owned(),
                            message,
                        },
                    ),
                }
            }
            RemoteRequest::ReadFile { path } => {
                match rpc_round_trip(
                    &mut writer,
                    &mut reader,
                    id,
                    "fs/readFile",
                    json!({ "path": path }),
                    latency,
                ) {
                    Ok(val) => {
                        let out_path = val
                            .get("path")
                            .and_then(Value::as_str)
                            .unwrap_or(&path)
                            .to_owned();
                        let content = val
                            .get("content")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        emit(
                            &evt_tx,
                            &wake,
                            RemoteEvent::FileRead {
                                path: out_path,
                                content,
                            },
                        );
                    }
                    Err(message) => emit(
                        &evt_tx,
                        &wake,
                        RemoteEvent::RpcError {
                            method: "fs/readFile".to_owned(),
                            message,
                        },
                    ),
                }
            }
            RemoteRequest::WriteFile { path, content } => {
                match rpc_round_trip(
                    &mut writer,
                    &mut reader,
                    id,
                    "fs/writeFile",
                    json!({ "path": path, "content": content }),
                    latency,
                ) {
                    Ok(val) => {
                        let out_path = val
                            .get("path")
                            .and_then(Value::as_str)
                            .unwrap_or(&path)
                            .to_owned();
                        let bytes_written = val
                            .get("bytesWritten")
                            .and_then(Value::as_u64)
                            .unwrap_or(0) as usize;
                        emit(
                            &evt_tx,
                            &wake,
                            RemoteEvent::FileWritten {
                                path: out_path,
                                bytes_written,
                            },
                        );
                    }
                    Err(message) => emit(
                        &evt_tx,
                        &wake,
                        RemoteEvent::RpcError {
                            method: "fs/writeFile".to_owned(),
                            message,
                        },
                    ),
                }
            }
            RemoteRequest::QuickOpen { query, limit } => {
                match rpc_round_trip(
                    &mut writer,
                    &mut reader,
                    id,
                    "search/quickOpen",
                    json!({ "query": query, "limit": limit }),
                    latency,
                ) {
                    Ok(val) => {
                        let hits = val
                            .get("hits")
                            .cloned()
                            .and_then(|v| serde_json::from_value::<Vec<RemoteQuickOpenHit>>(v).ok())
                            .unwrap_or_default();
                        emit(
                            &evt_tx,
                            &wake,
                            RemoteEvent::QuickOpenResults { query, hits },
                        );
                    }
                    Err(message) => emit(
                        &evt_tx,
                        &wake,
                        RemoteEvent::RpcError {
                            method: "search/quickOpen".to_owned(),
                            message,
                        },
                    ),
                }
            }
            RemoteRequest::Grep {
                pattern,
                case_sensitive,
                limit,
            } => {
                match rpc_round_trip(
                    &mut writer,
                    &mut reader,
                    id,
                    "search/grep",
                    json!({
                        "pattern": pattern,
                        "caseSensitive": case_sensitive,
                        "limit": limit
                    }),
                    latency,
                ) {
                    Ok(val) => {
                        let hits = val
                            .get("hits")
                            .cloned()
                            .and_then(|v| serde_json::from_value::<Vec<RemoteGrepHit>>(v).ok())
                            .unwrap_or_default();
                        emit(&evt_tx, &wake, RemoteEvent::GrepResults { pattern, hits });
                    }
                    Err(message) => emit(
                        &evt_tx,
                        &wake,
                        RemoteEvent::RpcError {
                            method: "search/grep".to_owned(),
                            message,
                        },
                    ),
                }
            }
        }
    }

    drop(writer);
    let _ = child.wait();
}
