//! End-to-end integration tests for `rscode-dap` using an independent Python 3
//! stdio mock Debug Adapter Protocol (DAP) server.

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rscode_dap::{
    DapError, DapEvent, DapLaunchConfig, DapRequestKind, DapSupervisor, load_launch_configs,
};

const MOCK_DAP_PY: &str = r#"
import json
import os
import sys
import time

def read_msg():
    content_length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        stripped = line.rstrip(b"\r\n")
        if not stripped:
            break
        if b":" in stripped:
            name, val = stripped.split(b":", 1)
            if name.strip().lower() == b"content-length":
                content_length = int(val.strip())
    if content_length is None:
        return None
    body = sys.stdin.buffer.read(content_length)
    if len(body) < content_length:
        return None
    return json.loads(body.decode("utf-8"))

seq_counter = 0

def write_msg(obj):
    global seq_counter
    seq_counter += 1
    obj.setdefault("seq", seq_counter)
    data = json.dumps(obj, ensure_ascii=False).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii"))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()

def respond(req, body=None, success=True, message=None):
    resp = {
        "type": "response",
        "request_seq": req["seq"],
        "success": success,
        "command": req["command"],
    }
    if body is not None:
        resp["body"] = body
    if message is not None:
        resp["message"] = message
    write_msg(resp)

def emit(event, body=None):
    msg = {"type": "event", "event": event}
    if body is not None:
        msg["body"] = body
    write_msg(msg)

def log_event(log_path, entry):
    if not log_path:
        return
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")

def main():
    mode = os.environ.get("MOCK_DAP_MODE", "normal")
    log_path = os.environ.get("MOCK_DAP_LOG", "")
    pid_path = os.environ.get("MOCK_DAP_PID", "")
    src_path = os.environ.get("MOCK_DAP_SOURCE", "/tmp/main.rs")

    if pid_path:
        with open(pid_path, "a", encoding="utf-8") as f:
            f.write(f"{os.getpid()}\n")

    current_line = 10
    current_func = "main"
    x_val = 41
    breakpoints = []

    while True:
        msg = read_msg()
        if msg is None:
            break
        cmd = msg.get("command")
        args = msg.get("arguments") or {}
        log_event(log_path, {"command": cmd, "args": args})

        if cmd == "initialize":
            respond(msg, {
                "supportsConfigurationDoneRequest": True,
                "supportsEvaluateForHovers": True,
            })
        elif cmd == "launch" or cmd == "attach":
            if mode == "fail_launch":
                respond(msg, {"error": {"format": "mock launch rejected"}}, success=False)
                continue
            respond(msg)
            emit("output", {"category": "console", "output": "mock adapter ready\n"})
            emit("initialized")
        elif cmd == "setBreakpoints":
            req_bps = args.get("breakpoints") or []
            breakpoints = [bp.get("line", 1) for bp in req_bps]
            respond(msg, {
                "breakpoints": [
                    {"id": i + 1, "verified": True, "line": ln}
                    for i, ln in enumerate(breakpoints)
                ]
            })
        elif cmd == "configurationDone":
            respond(msg)
            if mode == "stubborn":
                continue
            emit("output", {"category": "stdout", "output": "hello from debuggee\n"})
            if breakpoints:
                current_line = breakpoints[0]
            emit("stopped", {
                "reason": "breakpoint",
                "description": "Paused on breakpoint",
                "threadId": 1,
                "source": {"path": src_path},
                "line": current_line,
                "column": 1,
            })
        elif cmd == "threads":
            respond(msg, {"threads": [{"id": 1, "name": "main-thread"}]})
        elif cmd == "stackTrace":
            frames = [
                {
                    "id": 100,
                    "name": current_func,
                    "source": {"path": src_path},
                    "line": current_line,
                    "column": 1,
                },
                {
                    "id": 101,
                    "name": "entry",
                    "source": {"path": src_path},
                    "line": 1,
                    "column": 1,
                },
            ]
            respond(msg, {"stackFrames": frames, "totalFrames": len(frames)})
        elif cmd == "scopes":
            respond(msg, {
                "scopes": [
                    {"name": "Locals", "variablesReference": 200, "expensive": False}
                ]
            })
        elif cmd == "variables":
            vref = args.get("variablesReference")
            if vref == 200:
                respond(msg, {
                    "variables": [
                        {"name": "x", "value": str(x_val), "type": "i32", "variablesReference": 0},
                        {"name": "label", "value": "\"中文😀\"", "type": "&str", "variablesReference": 0},
                    ]
                })
            else:
                respond(msg, {"variables": []})
        elif cmd == "evaluate":
            expr = args.get("expression", "")
            if expr == "x + 1":
                respond(msg, {"result": str(x_val + 1), "type": "i32", "variablesReference": 0})
            else:
                respond(msg, {"result": f"eval({expr})", "type": "String", "variablesReference": 0})
        elif cmd == "next":
            current_line += 1
            x_val += 1
            respond(msg)
            emit("stopped", {
                "reason": "step",
                "threadId": args.get("threadId", 1),
                "source": {"path": src_path},
                "line": current_line,
                "column": 1,
            })
        elif cmd == "stepIn":
            current_func = "helper"
            current_line = 25
            respond(msg)
            emit("stopped", {
                "reason": "step",
                "threadId": args.get("threadId", 1),
                "source": {"path": src_path},
                "line": current_line,
                "column": 5,
            })
        elif cmd == "stepOut":
            current_func = "main"
            current_line = 12
            respond(msg)
            emit("stopped", {
                "reason": "step",
                "threadId": args.get("threadId", 1),
                "source": {"path": src_path},
                "line": current_line,
                "column": 1,
            })
        elif cmd == "continue":
            respond(msg, {"allThreadsContinued": True})
            emit("continued", {"threadId": args.get("threadId", 1)})
            emit("exited", {"exitCode": 0})
            emit("terminated")
        elif cmd == "disconnect":
            if mode == "stubborn":
                # Intentionally hang without responding to test kill/reap on Drop.
                time.sleep(60)
                break
            respond(msg)
            break
        else:
            respond(msg, success=False, message=f"unknown command: {cmd}")

if __name__ == "__main__":
    main()
"#;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rscode-dap-test-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_wrapper_script(dir: &Path, mode: &str, log: &Path, pid: &Path, source: &Path) -> PathBuf {
    let py_path = dir.join("mock_dap.py");
    fs::write(&py_path, MOCK_DAP_PY).expect("write mock_dap.py");
    #[cfg(windows)]
    {
        let wrapper = dir.join("run_mock_dap.cmd");
        let script = format!(
            "@echo off\r\nset \"MOCK_DAP_MODE={mode}\"\r\nset \"MOCK_DAP_LOG={}\"\r\nset \"MOCK_DAP_PID={}\"\r\nset \"MOCK_DAP_SOURCE={}\"\r\npython \"{}\"\r\n",
            log.display(),
            pid.display(),
            source.display(),
            py_path.display(),
        );
        fs::write(&wrapper, script).expect("write wrapper");
        wrapper
    }
    #[cfg(not(windows))]
    {
        let wrapper = dir.join("run_mock_dap.sh");
        let script = format!(
            "#!/bin/sh\nexport MOCK_DAP_MODE={mode}\nexport MOCK_DAP_LOG=\"{}\"\nexport MOCK_DAP_PID=\"{}\"\nexport MOCK_DAP_SOURCE=\"{}\"\nexec python3 \"{}\"\n",
            log.display(),
            pid.display(),
            source.display(),
            py_path.display(),
        );
        fs::write(&wrapper, script).expect("write wrapper");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&wrapper).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&wrapper, perms).unwrap();
        }
        wrapper
    }
}

fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut pred: F) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

fn read_log_entries(log: &Path) -> Vec<serde_json::Value> {
    let Ok(raw) = fs::read_to_string(log) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .collect()
}

#[cfg(unix)]
fn is_pid_alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn loads_vscode_launch_json_from_disk_and_handles_missing_file() {
    let dir = TempDir::new("launch");
    assert!(load_launch_configs(dir.path()).unwrap().is_empty());

    let vscode_dir = dir.path().join(".vscode");
    fs::create_dir_all(&vscode_dir).unwrap();
    fs::write(
        vscode_dir.join("launch.json"),
        r#"{
            // Mock launch config with trailing commas
            "version": "0.2.0",
            "configurations": [
                {
                    "name": "Run App",
                    "type": "lldb",
                    "request": "launch",
                    "program": "${workspaceFolder}/target/debug/app",
                },
                {
                    "name": "Run Py",
                    "type": "python",
                    "request": "launch",
                    "program": "${workspaceFolder}/app.py",
                },
                {
                    "name": "Run Go",
                    "type": "go",
                    "request": "launch",
                    "program": "${workspaceFolder}",
                },
            ],
        }"#,
    )
    .unwrap();

    let configs = load_launch_configs(dir.path()).unwrap();
    assert_eq!(configs.len(), 3);
    assert_eq!(configs[0].adapter_program, "codelldb");
    assert_eq!(configs[1].adapter_program, "debugpy");
    assert_eq!(configs[2].adapter_program, "dlv");
    assert_eq!(configs[2].adapter_args, vec!["dap"]);
    let expected_prog = format!("{}/target/debug/app", dir.path().display());
    assert_eq!(configs[0].launch_arguments["program"], expected_prog);
}

#[test]
fn mock_dap_full_debug_lifecycle_and_clean_reap() {
    let dir = TempDir::new("full");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let source_file = dir.path().join("main.rs");
    fs::write(&source_file, "fn main() {}\n").unwrap();

    let wrapper = write_wrapper_script(dir.path(), "normal", &log, &pid_file, &source_file);
    let wake_count = Arc::new(AtomicUsize::new(0));
    let wake_ref = Arc::clone(&wake_count);

    let supervisor = DapSupervisor::new(
        dir.path().to_path_buf(),
        Box::new(move || {
            wake_ref.fetch_add(1, Ordering::Release);
        }),
    );

    // Pre-register breakpoint before session launch so it is sent prior to configurationDone.
    supervisor.set_breakpoints(&source_file, &[10]);

    let config = DapLaunchConfig {
        name: "Mock Rust".to_owned(),
        adapter_program: wrapper.to_string_lossy().into_owned(),
        adapter_args: Vec::new(),
        request: DapRequestKind::Launch,
        launch_arguments: serde_json::json!({
            "type": "lldb",
            "request": "launch",
            "name": "Mock Rust",
            "program": source_file.to_string_lossy(),
        }),
    };
    supervisor.start_session(&config).unwrap();
    assert!(supervisor.is_active());

    let mut events = Vec::new();
    let got_stopped = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events.iter().any(|e| matches!(e, DapEvent::Stopped { .. }))
    });
    assert!(got_stopped, "expected initial Stopped event, got {events:?}");

    assert!(events.contains(&DapEvent::Initialized));
    assert!(events.contains(&DapEvent::SessionStarted));
    assert!(events.iter().any(|e| matches!(
        e,
        DapEvent::Output { category, text } if category == "stdout" && text.contains("hello from debuggee")
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        DapEvent::Stopped { thread_id: 1, reason, line: Some(10), col: Some(1), source: Some(p), .. }
            if reason == "breakpoint" && p == &source_file
    )));

    // Verify exact handshake command sequence: initialize -> launch -> setBreakpoints -> configurationDone.
    let commands: Vec<String> = read_log_entries(&log)
        .iter()
        .filter_map(|e| e["command"].as_str().map(str::to_owned))
        .collect();
    assert!(
        commands.len() >= 4
            && commands[0] == "initialize"
            && commands[1] == "launch"
            && commands[2] == "setBreakpoints"
            && commands[3] == "configurationDone",
        "unexpected DAP handshake sequence: {commands:?}"
    );

    // Inspect threads -> stackTrace -> scopes -> variables -> evaluate.
    supervisor.request_threads();
    supervisor.request_stack_trace(1);
    let got_stack = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events
            .iter()
            .any(|e| matches!(e, DapEvent::StackTraceResolved { thread_id: 1, .. }))
    });
    assert!(got_stack, "missing StackTraceResolved: {events:?}");
    assert!(events.iter().any(|e| matches!(
        e,
        DapEvent::ThreadsResolved { threads } if threads.len() == 1 && threads[0].id == 1
    )));

    supervisor.request_scopes(100);
    supervisor.request_variables(200);
    let eval_id = supervisor.evaluate("x + 1", Some(100));
    let got_inspect = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        let has_scopes = events
            .iter()
            .any(|e| matches!(e, DapEvent::ScopesResolved { frame_id: 100, .. }));
        let has_vars = events
            .iter()
            .any(|e| matches!(e, DapEvent::VariablesResolved { variables_ref: 200, .. }));
        let has_eval = events.iter().any(|e| {
            matches!(
                e,
                DapEvent::EvaluateResolved { req_id, result, var_type, variables_ref: 0 }
                    if *req_id == eval_id && result == "42" && var_type.as_deref() == Some("i32")
            )
        });
        has_scopes && has_vars && has_eval
    });
    assert!(got_inspect, "missing scopes/variables/evaluate: {events:?}");
    assert!(events.iter().any(|e| matches!(
        e,
        DapEvent::VariablesResolved { variables, .. }
            if variables.iter().any(|v| v.name == "x" && v.value == "41")
                && variables.iter().any(|v| v.name == "label" && v.value.contains("中文😀"))
    )));

    // Step Over (F10).
    let stopped_before = events
        .iter()
        .filter(|e| matches!(e, DapEvent::Stopped { .. }))
        .count();
    supervisor.step_over(1);
    let got_step_over = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events
            .iter()
            .filter(|e| matches!(e, DapEvent::Stopped { .. }))
            .count()
            > stopped_before
    });
    assert!(got_step_over, "missing Stopped after stepOver");
    assert!(events.iter().any(|e| matches!(
        e,
        DapEvent::Stopped { reason, line: Some(11), .. } if reason == "step"
    )));

    // Step Into (F11).
    let stopped_before = events
        .iter()
        .filter(|e| matches!(e, DapEvent::Stopped { .. }))
        .count();
    supervisor.step_into(1);
    let got_step_into = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events
            .iter()
            .filter(|e| matches!(e, DapEvent::Stopped { .. }))
            .count()
            > stopped_before
    });
    assert!(got_step_into, "missing Stopped after stepInto");
    assert!(events.iter().any(|e| matches!(
        e,
        DapEvent::Stopped { reason, line: Some(25), col: Some(5), .. } if reason == "step"
    )));

    // Step Out (Shift+F11).
    let stopped_before = events
        .iter()
        .filter(|e| matches!(e, DapEvent::Stopped { .. }))
        .count();
    supervisor.step_out(1);
    let got_step_out = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events
            .iter()
            .filter(|e| matches!(e, DapEvent::Stopped { .. }))
            .count()
            > stopped_before
    });
    assert!(got_step_out, "missing Stopped after stepOut");

    // Continue (F5) -> Continued + Exited + Terminated.
    supervisor.continue_exec(1);
    let got_end = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        let has_cont = events
            .iter()
            .any(|e| matches!(e, DapEvent::Continued { thread_id: 1 }));
        let has_exit = events
            .iter()
            .any(|e| matches!(e, DapEvent::Exited { exit_code: 0 }));
        let has_term = events.contains(&DapEvent::Terminated);
        has_cont && has_exit && has_term
    });
    assert!(got_end, "missing Continued/Exited/Terminated: {events:?}");

    supervisor.disconnect();
    assert!(!supervisor.is_active());
    assert!(
        read_log_entries(&log)
            .iter()
            .any(|e| e["command"] == "disconnect"),
        "expected disconnect request in adapter log"
    );

    drop(supervisor);
    #[cfg(unix)]
    {
        let pids_raw = fs::read_to_string(&pid_file).unwrap();
        for line in pids_raw.lines() {
            let pid: u32 = line.trim().parse().unwrap();
            assert!(!is_pid_alive(pid), "orphan DAP process still alive: pid {pid}");
        }
    }
    assert!(wake_count.load(Ordering::Acquire) > 0);
}

#[test]
fn reports_error_on_invalid_adapter_and_rejected_launch() {
    let dir = TempDir::new("errors");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let source_file = dir.path().join("main.rs");
    fs::write(&source_file, "fn main() {}\n").unwrap();

    let supervisor = DapSupervisor::new(dir.path().to_path_buf(), Box::new(|| {}));
    let bad_config = DapLaunchConfig {
        name: "Missing".to_owned(),
        adapter_program: "definitely-not-a-real-rscode-dap-binary-xyz".to_owned(),
        adapter_args: Vec::new(),
        request: DapRequestKind::Launch,
        launch_arguments: serde_json::json!({ "type": "missing" }),
    };
    assert!(matches!(
        supervisor.start_session(&bad_config),
        Err(DapError::Io(_))
    ));
    let errs = supervisor.drain_events();
    assert!(errs.iter().any(|e| matches!(e, DapEvent::Error { .. })));

    // Adapter rejecting `attach` request emits DapEvent::Error.
    let wrapper = write_wrapper_script(dir.path(), "fail_launch", &log, &pid_file, &source_file);
    let reject_cfg = DapLaunchConfig {
        name: "Reject".to_owned(),
        adapter_program: wrapper.to_string_lossy().into_owned(),
        adapter_args: Vec::new(),
        request: DapRequestKind::Attach,
        launch_arguments: serde_json::json!({ "type": "lldb", "request": "attach" }),
    };
    supervisor.start_session(&reject_cfg).unwrap();
    let mut events = Vec::new();
    let got_reject = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events
            .iter()
            .any(|e| matches!(e, DapEvent::Error { message } if message.contains("mock launch rejected")))
    });
    assert!(got_reject, "expected rejected launch error, got {events:?}");
}

#[test]
fn drop_kills_and_reaps_unresponsive_adapter_pid() {
    let dir = TempDir::new("stubborn");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let source_file = dir.path().join("main.rs");
    fs::write(&source_file, "fn main() {}\n").unwrap();

    let wrapper = write_wrapper_script(dir.path(), "stubborn", &log, &pid_file, &source_file);
    let supervisor = DapSupervisor::new(dir.path().to_path_buf(), Box::new(|| {}));
    let cfg = DapLaunchConfig {
        name: "Stubborn".to_owned(),
        adapter_program: wrapper.to_string_lossy().into_owned(),
        adapter_args: Vec::new(),
        request: DapRequestKind::Launch,
        launch_arguments: serde_json::json!({ "type": "lldb", "request": "launch" }),
    };
    supervisor.start_session(&cfg).unwrap();
    assert!(wait_until(Duration::from_secs(5), || {
        supervisor
            .drain_events()
            .contains(&DapEvent::SessionStarted)
    }));

    drop(supervisor);

    #[cfg(unix)]
    {
        let pids_raw = fs::read_to_string(&pid_file).unwrap();
        for line in pids_raw.lines() {
            let pid: u32 = line.trim().parse().unwrap();
            assert!(!is_pid_alive(pid), "stubborn orphan DAP process still alive: pid {pid}");
        }
    }
}

#[test]
fn drains_large_stderr_without_deadlocking_and_emits_output_events() {
    let dir = TempDir::new("stderr-drain");
    let script = dir.path().join("noisy_stderr.py");
    fs::write(
        &script,
        r#"import sys
sys.stderr.write(("stderr-line-" + "x" * 120 + "\n") * 2000)
sys.stderr.flush()
"#,
    )
    .unwrap();
    #[cfg(windows)]
    let (program, args) = ("python".to_owned(), vec![script.to_string_lossy().into_owned()]);
    #[cfg(not(windows))]
    let (program, args) = ("python3".to_owned(), vec![script.to_string_lossy().into_owned()]);

    let supervisor = DapSupervisor::new(dir.path().to_path_buf(), Box::new(|| {}));
    let cfg = DapLaunchConfig {
        name: "NoisyStderr".to_owned(),
        adapter_program: program,
        adapter_args: args,
        request: DapRequestKind::Launch,
        launch_arguments: serde_json::json!({ "type": "mock" }),
    };
    supervisor.start_session(&cfg).unwrap();

    let mut stderr_count = 0usize;
    let reached = wait_until(Duration::from_secs(5), || {
        for ev in supervisor.drain_events() {
            if let DapEvent::Output { category, text } = ev
                && category == "stderr"
                && text.starts_with("stderr-line-")
            {
                stderr_count += 1;
            }
        }
        stderr_count >= 1500
    });
    assert!(reached, "expected drained stderr lines without deadlock, got {stderr_count}");
}
