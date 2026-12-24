//! Background stdio Debug Adapter Protocol (DAP) process supervisor.
//!
//! Spawns a debug adapter child process with dedicated reader/writer threads,
//! orchestrates the `initialize` -> `launch`/`attach` -> `setBreakpoints` ->
//! `configurationDone` handshake, routes request responses into [`DapEvent`],
//! and guarantees clean `disconnect` and child reaping on [`Drop`].

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::launch::{normalize_path_fields, strip_windows_verbatim_prefix, strip_windows_verbatim_str};
use crate::protocol::{
    extract_error_message, parse_breakpoints, parse_evaluate, parse_output_event, parse_scopes,
    parse_stack_frames, parse_stopped_event, parse_threads, parse_variables,
};
use crate::transport::{read_message, write_message};
use crate::{DapError, DapEvent, DapLaunchConfig, DapRequestKind};

const DISCONNECT_ACK_WAIT: Duration = Duration::from_millis(400);
const CHILD_EXIT_WAIT: Duration = Duration::from_millis(300);

/// Headless supervisor managing a single active stdio DAP debug adapter session.
pub struct DapSupervisor {
    inner: Arc<SupervisorInner>,
}

struct SupervisorInner {
    workspace_root: PathBuf,
    wake: Box<dyn Fn() + Send + Sync>,
    events: Mutex<VecDeque<DapEvent>>,
    breakpoints: Mutex<HashMap<PathBuf, Vec<u32>>>,
    session: Mutex<Option<Arc<SessionHandle>>>,
    next_eval_id: AtomicU64,
}

struct SessionHandle {
    request_kind: DapRequestKind,
    launch_arguments: Value,
    next_seq: AtomicU64,
    shutting_down: AtomicBool,
    terminated_emitted: AtomicBool,
    outgoing_tx: Mutex<Option<mpsc::Sender<Value>>>,
    pending: Mutex<HashMap<u64, PendingCommand>>,
    handshake: Mutex<HandshakeState>,
    disconnect_ack: (Mutex<bool>, Condvar),
    child: Mutex<Option<Child>>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

struct HandshakeState {
    supports_configuration_done: bool,
    launch_sent: bool,
    initialized_received: bool,
    configuration_sent: bool,
    session_started_emitted: bool,
}

impl Default for HandshakeState {
    fn default() -> Self {
        Self {
            supports_configuration_done: true,
            launch_sent: false,
            initialized_received: false,
            configuration_sent: false,
            session_started_emitted: false,
        }
    }
}

enum PendingCommand {
    Initialize,
    LaunchOrAttach,
    SetBreakpoints { source: PathBuf },
    ConfigurationDone,
    Threads,
    StackTrace { thread_id: i64 },
    Scopes { frame_id: i64 },
    Variables { variables_ref: i64 },
    Evaluate { req_id: u64 },
    Control,
    Disconnect,
}

impl DapSupervisor {
    /// Creates a new headless DAP supervisor scoped to `workspace_root`.
    ///
    /// `wake` is invoked whenever new [`DapEvent`] entries are queued.
    pub fn new(workspace_root: PathBuf, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            inner: Arc::new(SupervisorInner {
                workspace_root: strip_windows_verbatim_prefix(&workspace_root),
                wake,
                events: Mutex::new(VecDeque::new()),
                breakpoints: Mutex::new(HashMap::new()),
                session: Mutex::new(None),
                next_eval_id: AtomicU64::new(1),
            }),
        }
    }

    /// Returns `true` if a debug adapter session handle is currently active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.inner
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Drains all queued [`DapEvent`] entries in FIFO order.
    pub fn drain_events(&self) -> Vec<DapEvent> {
        self.inner
            .events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }

    /// Spawns a debug adapter process for `config` and begins the DAP handshake
    /// (`initialize` -> `launch`/`attach` -> `setBreakpoints` -> `configurationDone`).
    ///
    /// Any previously active session is cleanly disconnected and reaped first.
    pub fn start_session(&self, config: &DapLaunchConfig) -> Result<(), DapError> {
        self.disconnect();

        let clean_program = strip_windows_verbatim_str(&config.adapter_program);
        let clean_args: Vec<String> = config
            .adapter_args
            .iter()
            .map(|a| strip_windows_verbatim_str(a))
            .collect();

        let mut cmd = Command::new(&clean_program);
        cmd.args(&clean_args)
            .current_dir(&self.inner.workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                self.inner.push_event(DapEvent::Error {
                    message: format!("failed to launch debug adapter `{clean_program}`: {err}"),
                });
                return Err(DapError::Io(err));
            }
        };

        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            let msg = "debug adapter stdin pipe unavailable".to_owned();
            self.inner.push_event(DapEvent::Error {
                message: msg.clone(),
            });
            return Err(DapError::InvalidLaunchConfig(msg));
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            let msg = "debug adapter stdout pipe unavailable".to_owned();
            self.inner.push_event(DapEvent::Error {
                message: msg.clone(),
            });
            return Err(DapError::InvalidLaunchConfig(msg));
        };
        let stderr = child.stderr.take();

        let mut launch_arguments = config.launch_arguments.clone();
        if let Some(obj) = launch_arguments.as_object_mut() {
            normalize_path_fields(obj);
        }

        let adapter_id = launch_arguments
            .get("type")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                Path::new(&clean_program)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("rscode")
                    .to_owned()
            });

        let (outgoing_tx, outgoing_rx) = mpsc::channel::<Value>();
        let handle = Arc::new(SessionHandle {
            request_kind: config.request,
            launch_arguments,
            next_seq: AtomicU64::new(1),
            shutting_down: AtomicBool::new(false),
            terminated_emitted: AtomicBool::new(false),
            outgoing_tx: Mutex::new(Some(outgoing_tx)),
            pending: Mutex::new(HashMap::new()),
            handshake: Mutex::new(HandshakeState::default()),
            disconnect_ack: (Mutex::new(false), Condvar::new()),
            child: Mutex::new(Some(child)),
            threads: Mutex::new(Vec::new()),
        });

        let mut threads = Vec::with_capacity(3);
        let writer_thread = thread::Builder::new()
            .name("rscode-dap-writer".into())
            .spawn(move || {
                let mut writer = BufWriter::new(stdin);
                while let Ok(msg) = outgoing_rx.recv() {
                    if write_message(&mut writer, &msg).is_err() {
                        break;
                    }
                }
            })
            .ok();
        if let Some(t) = writer_thread {
            threads.push(t);
        }

        if let Some(stderr_pipe) = stderr {
            let stderr_inner = Arc::clone(&self.inner);
            let stderr_handle = Arc::clone(&handle);
            let stderr_thread = thread::Builder::new()
                .name("rscode-dap-stderr".into())
                .spawn(move || {
                    use std::io::BufRead;
                    let reader = BufReader::new(stderr_pipe);
                    for line in reader.lines() {
                        let Ok(text) = line else {
                            break;
                        };
                        if !stderr_handle.shutting_down.load(Ordering::Acquire) {
                            stderr_inner.push_event(DapEvent::Output {
                                category: "stderr".to_owned(),
                                text: format!("{text}\n"),
                            });
                        }
                    }
                })
                .ok();
            if let Some(t) = stderr_thread {
                threads.push(t);
            }
        }

        let reader_inner = Arc::clone(&self.inner);
        let reader_handle = Arc::clone(&handle);
        let reader_thread = thread::Builder::new()
            .name("rscode-dap-reader".into())
            .spawn(move || reader_loop(reader_inner, reader_handle, stdout))
            .ok();
        if let Some(t) = reader_thread {
            threads.push(t);
        }

        *handle.threads.lock().unwrap_or_else(|e| e.into_inner()) = threads;
        *self.inner.session.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&handle));

        // Begin DAP initialization handshake.
        let init_args = json!({
            "clientID": "rscode",
            "clientName": "rscode",
            "adapterID": adapter_id,
            "linesStartAt1": true,
            "columnsStartAt1": true,
            "pathFormat": "path",
            "supportsVariableType": true,
            "supportsRunInTerminalRequest": false,
        });
        send_request(&handle, "initialize", init_args, PendingCommand::Initialize);
        Ok(())
    }

    /// Stores breakpoints for `source_path` and sends `setBreakpoints` immediately
    /// if the adapter has already emitted `initialized`.
    ///
    /// Breakpoints registered before `initialized` are flushed automatically
    /// right before `configurationDone`.
    pub fn set_breakpoints(&self, source_path: &Path, lines: &[u32]) {
        let clean = strip_windows_verbatim_prefix(source_path);
        {
            let mut bps = self
                .inner
                .breakpoints
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if lines.is_empty() {
                bps.remove(&clean);
            } else {
                bps.insert(clean.clone(), lines.to_vec());
            }
        }

        if let Some(handle) = self.active_handle() {
            let initialized = handle
                .handshake
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .initialized_received;
            if initialized {
                send_set_breakpoints(&handle, &clean, lines);
            }
        }
    }

    /// Requests the active list of threads from the debug adapter.
    pub fn request_threads(&self) {
        if let Some(handle) = self.active_handle() {
            send_request(&handle, "threads", json!({}), PendingCommand::Threads);
        }
    }

    /// Requests the call stack frames for `thread_id`.
    pub fn request_stack_trace(&self, thread_id: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "stackTrace",
                json!({ "threadId": thread_id }),
                PendingCommand::StackTrace { thread_id },
            );
        }
    }

    /// Requests the variable scopes for stack frame `frame_id`.
    pub fn request_scopes(&self, frame_id: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "scopes",
                json!({ "frameId": frame_id }),
                PendingCommand::Scopes { frame_id },
            );
        }
    }

    /// Requests child variables for `variables_ref`.
    pub fn request_variables(&self, variables_ref: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "variables",
                json!({ "variablesReference": variables_ref }),
                PendingCommand::Variables { variables_ref },
            );
        }
    }

    /// Evaluates `expression` in the context of optional `frame_id` and returns a
    /// correlation ID matched by [`DapEvent::EvaluateResolved::req_id`].
    pub fn evaluate(&self, expression: &str, frame_id: Option<i64>) -> u64 {
        let req_id = self.inner.next_eval_id.fetch_add(1, Ordering::Relaxed);
        if let Some(handle) = self.active_handle() {
            let mut args = json!({
                "expression": expression,
                "context": "watch",
            });
            if let Some(fid) = frame_id {
                args["frameId"] = json!(fid);
            }
            send_request(
                &handle,
                "evaluate",
                args,
                PendingCommand::Evaluate { req_id },
            );
        }
        req_id
    }

    /// Resumes execution on `thread_id` (`continue`, `F5`).
    pub fn continue_exec(&self, thread_id: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "continue",
                json!({ "threadId": thread_id }),
                PendingCommand::Control,
            );
        }
    }

    /// Steps over one statement on `thread_id` (`next`, `F10`).
    pub fn step_over(&self, thread_id: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "next",
                json!({ "threadId": thread_id }),
                PendingCommand::Control,
            );
        }
    }

    /// Steps into the next call on `thread_id` (`stepIn`, `F11`).
    pub fn step_into(&self, thread_id: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "stepIn",
                json!({ "threadId": thread_id }),
                PendingCommand::Control,
            );
        }
    }

    /// Steps out of the current frame on `thread_id` (`stepOut`, `Shift+F11`).
    pub fn step_out(&self, thread_id: i64) {
        if let Some(handle) = self.active_handle() {
            send_request(
                &handle,
                "stepOut",
                json!({ "threadId": thread_id }),
                PendingCommand::Control,
            );
        }
    }

    /// Gracefully sends `disconnect`, closes stdio pipes, and reaps the child PID.
    pub fn disconnect(&self) {
        let maybe_handle = self
            .inner
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = maybe_handle {
            shutdown_session(&handle);
        }
    }

    fn active_handle(&self) -> Option<Arc<SessionHandle>> {
        self.inner
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Drop for DapSupervisor {
    fn drop(&mut self) {
        self.disconnect();
    }
}

impl SupervisorInner {
    fn push_event(&self, event: DapEvent) {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(event);
        (self.wake)();
    }
}

fn send_request(
    handle: &SessionHandle,
    command: &str,
    arguments: Value,
    kind: PendingCommand,
) {
    let seq = handle.next_seq.fetch_add(1, Ordering::Relaxed);
    handle
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(seq, kind);

    let msg = json!({
        "seq": seq,
        "type": "request",
        "command": command,
        "arguments": arguments,
    });

    if let Some(tx) = handle
        .outgoing_tx
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        let _ = tx.send(msg);
    }
}

fn send_set_breakpoints(handle: &SessionHandle, source_path: &Path, lines: &[u32]) {
    let clean = strip_windows_verbatim_prefix(source_path);
    let bp_entries: Vec<Value> = lines.iter().map(|&line| json!({ "line": line })).collect();
    send_request(
        handle,
        "setBreakpoints",
        json!({
            "source": { "path": clean.to_string_lossy() },
            "breakpoints": bp_entries,
        }),
        PendingCommand::SetBreakpoints { source: clean },
    );
}

fn reader_loop(
    inner: Arc<SupervisorInner>,
    handle: Arc<SessionHandle>,
    stdout: std::process::ChildStdout,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        match read_message(&mut reader) {
            Ok(Some(msg)) => dispatch_incoming(&inner, &handle, msg),
            Ok(None) => break,
            Err(err) => {
                if !handle.shutting_down.load(Ordering::Acquire) {
                    inner.push_event(DapEvent::Error {
                        message: format!("DAP transport read error: {err}"),
                    });
                }
                break;
            }
        }
    }

    // Wake any disconnect() waiter so teardown never blocks on a dead adapter.
    mark_disconnect_ack(&handle);

    if !handle.shutting_down.load(Ordering::Acquire)
        && !handle.terminated_emitted.swap(true, Ordering::AcqRel)
    {
        inner.push_event(DapEvent::Terminated);
    }
}

fn dispatch_incoming(inner: &SupervisorInner, handle: &SessionHandle, msg: Value) {
    let msg_type = msg.get("type").and_then(Value::as_str).unwrap_or_default();
    match msg_type {
        "response" => handle_response(inner, handle, &msg),
        "event" => handle_event(inner, handle, &msg),
        _ => {}
    }
}

fn handle_response(inner: &SupervisorInner, handle: &SessionHandle, msg: &Value) {
    let request_seq = msg.get("request_seq").and_then(Value::as_u64).unwrap_or(0);
    let pending = handle
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&request_seq);
    let Some(kind) = pending else {
        return;
    };

    let success = msg.get("success").and_then(Value::as_bool).unwrap_or(false);
    if matches!(kind, PendingCommand::Disconnect) {
        mark_disconnect_ack(handle);
        return;
    }

    if !success {
        inner.push_event(DapEvent::Error {
            message: extract_error_message(msg),
        });
        return;
    }

    let body = msg.get("body").unwrap_or(&Value::Null);
    match kind {
        PendingCommand::Initialize => {
            let supports_cfg_done = body
                .get("supportsConfigurationDoneRequest")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            {
                let mut hs = handle.handshake.lock().unwrap_or_else(|e| e.into_inner());
                hs.supports_configuration_done = supports_cfg_done;
                hs.launch_sent = true;
            }
            let cmd = match handle.request_kind {
                DapRequestKind::Launch => "launch",
                DapRequestKind::Attach => "attach",
            };
            send_request(
                handle,
                cmd,
                handle.launch_arguments.clone(),
                PendingCommand::LaunchOrAttach,
            );
            maybe_send_configuration(inner, handle);
        }
        PendingCommand::LaunchOrAttach => {
            let emit_now = {
                let hs = handle.handshake.lock().unwrap_or_else(|e| e.into_inner());
                !hs.supports_configuration_done && hs.initialized_received
            };
            if emit_now {
                emit_session_started_once(inner, handle);
            }
        }
        PendingCommand::SetBreakpoints { source } => {
            inner.push_event(DapEvent::BreakpointsResolved {
                source,
                breakpoints: parse_breakpoints(body),
            });
        }
        PendingCommand::ConfigurationDone => {
            emit_session_started_once(inner, handle);
        }
        PendingCommand::Threads => {
            inner.push_event(DapEvent::ThreadsResolved {
                threads: parse_threads(body),
            });
        }
        PendingCommand::StackTrace { thread_id } => {
            inner.push_event(DapEvent::StackTraceResolved {
                thread_id,
                frames: parse_stack_frames(body),
            });
        }
        PendingCommand::Scopes { frame_id } => {
            inner.push_event(DapEvent::ScopesResolved {
                frame_id,
                scopes: parse_scopes(body),
            });
        }
        PendingCommand::Variables { variables_ref } => {
            inner.push_event(DapEvent::VariablesResolved {
                variables_ref,
                variables: parse_variables(body),
            });
        }
        PendingCommand::Evaluate { req_id } => {
            inner.push_event(parse_evaluate(req_id, body));
        }
        PendingCommand::Control | PendingCommand::Disconnect => {}
    }
}

fn handle_event(inner: &SupervisorInner, handle: &SessionHandle, msg: &Value) {
    let event = msg.get("event").and_then(Value::as_str).unwrap_or_default();
    let body = msg.get("body").unwrap_or(&Value::Null);

    match event {
        "initialized" => {
            handle
                .handshake
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .initialized_received = true;
            inner.push_event(DapEvent::Initialized);
            maybe_send_configuration(inner, handle);
        }
        "stopped" => inner.push_event(parse_stopped_event(body)),
        "continued" => {
            let thread_id = body.get("threadId").and_then(Value::as_i64).unwrap_or(0);
            inner.push_event(DapEvent::Continued { thread_id });
        }
        "output" => inner.push_event(parse_output_event(body)),
        "terminated" => {
            if !handle.terminated_emitted.swap(true, Ordering::AcqRel) {
                inner.push_event(DapEvent::Terminated);
            }
        }
        "exited" => {
            let exit_code = body.get("exitCode").and_then(Value::as_i64).unwrap_or(0);
            inner.push_event(DapEvent::Exited { exit_code });
        }
        _ => {}
    }
}

fn maybe_send_configuration(inner: &SupervisorInner, handle: &SessionHandle) {
    let should_configure = {
        let mut hs = handle.handshake.lock().unwrap_or_else(|e| e.into_inner());
        if hs.launch_sent && hs.initialized_received && !hs.configuration_sent {
            hs.configuration_sent = true;
            Some(hs.supports_configuration_done)
        } else {
            None
        }
    };

    if let Some(supports_cfg_done) = should_configure {
        let bps: Vec<(PathBuf, Vec<u32>)> = inner
            .breakpoints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(path, lines)| (path.clone(), lines.clone()))
            .collect();
        for (source, lines) in bps {
            send_set_breakpoints(handle, &source, &lines);
        }
        if supports_cfg_done {
            send_request(
                handle,
                "configurationDone",
                json!({}),
                PendingCommand::ConfigurationDone,
            );
        } else {
            emit_session_started_once(inner, handle);
        }
    }
}

fn emit_session_started_once(inner: &SupervisorInner, handle: &SessionHandle) {
    let should_emit = {
        let mut hs = handle.handshake.lock().unwrap_or_else(|e| e.into_inner());
        if hs.session_started_emitted {
            false
        } else {
            hs.session_started_emitted = true;
            true
        }
    };
    if should_emit {
        inner.push_event(DapEvent::SessionStarted);
    }
}

fn mark_disconnect_ack(handle: &SessionHandle) {
    let (lock, cv) = &handle.disconnect_ack;
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
    cv.notify_all();
}

fn shutdown_session(handle: &Arc<SessionHandle>) {
    handle.shutting_down.store(true, Ordering::Release);

    let child_alive = handle
        .child
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .is_some_and(|c| c.try_wait().ok().flatten().is_none());

    if child_alive {
        send_request(
            handle,
            "disconnect",
            json!({
                "restart": false,
                "terminateDebuggee": true,
            }),
            PendingCommand::Disconnect,
        );

        let (lock, cv) = &handle.disconnect_ack;
        let deadline = Instant::now() + DISCONNECT_ACK_WAIT;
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

    let threads = std::mem::take(
        &mut *handle.threads.lock().unwrap_or_else(|e| e.into_inner()),
    );
    for t in threads {
        let _ = t.join();
    }
}
