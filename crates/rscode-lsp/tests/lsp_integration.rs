//! End-to-end integration tests for `rscode-lsp` using an independent Python 3
//! JSON-RPC 2.0 mock language server (cross-checking UTF-16 encoding independently).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rscode_core::{BufferId, EditCommand, Selection, SelectionSet, TextBuffer};
use rscode_lsp::{
    LanguageServerSpec, LspEvent, LspRequestId, LspSupervisor, PositionEncoding, PureCpuHoverBlock,
    apply_lsp_text_edits, path_to_uri,
};
use rscode_syntax::LanguageId;

const MOCK_LSP_PY: &str = r#"
import json
import os
import sys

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

def write_msg(obj):
    data = json.dumps(obj, ensure_ascii=False).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii"))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()

def lsp_pos_to_index(text, line, char_units, encoding):
    lines = text.split("\n")
    if line >= len(lines):
        return len(text)
    prefix_len = sum(len(lines[i]) + 1 for i in range(line))
    target = lines[line]
    if encoding == "utf-8":
        raw = target.encode("utf-8")[:char_units]
        col = len(raw.decode("utf-8", errors="ignore"))
    else:
        raw = target.encode("utf-16-le")[:char_units * 2]
        col = len(raw.decode("utf-16-le", errors="ignore"))
    return prefix_len + col

def apply_change(text, change, encoding):
    if "range" not in change or change["range"] is None:
        return change["text"]
    r = change["range"]
    s = lsp_pos_to_index(text, r["start"]["line"], r["start"]["character"], encoding)
    e = lsp_pos_to_index(text, r["end"]["line"], r["end"]["character"], encoding)
    return text[:s] + change["text"] + text[e:]

def log_event(log_path, entry):
    if not log_path:
        return
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")

def main():
    mode = os.environ.get("MOCK_LSP_MODE", "normal")
    log_path = os.environ.get("MOCK_LSP_LOG", "")
    pid_path = os.environ.get("MOCK_LSP_PID", "")
    count_path = os.environ.get("MOCK_LSP_COUNT", "")
    preferred_enc = os.environ.get("MOCK_LSP_ENCODING", "utf-16")

    if pid_path:
        with open(pid_path, "a", encoding="utf-8") as f:
            f.write(f"{os.getpid()}\n")

    spawn_num = 1
    if count_path:
        if os.path.exists(count_path):
            with open(count_path, "r", encoding="utf-8") as f:
                spawn_num = int(f.read().strip() or "0") + 1
        with open(count_path, "w", encoding="utf-8") as f:
            f.write(str(spawn_num))

    if mode == "crash_always":
        os._exit(42)

    docs = {}
    encoding = preferred_enc

    while True:
        msg = read_msg()
        if msg is None:
            break
        method = msg.get("method")
        msg_id = msg.get("id")
        params = msg.get("params") or {}

        if method == "initialize":
            caps = {
                "textDocumentSync": 2,
                "completionProvider": {"triggerCharacters": ["."]},
                "hoverProvider": True,
                "definitionProvider": True,
                "referencesProvider": True,
                "renameProvider": True,
                "documentFormattingProvider": True,
                "positionEncoding": encoding,
            }
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {"capabilities": caps},
            })
            log_event(log_path, {"event": "initialize", "spawn": spawn_num, "encoding": encoding})
        elif method == "initialized":
            log_event(log_path, {"event": "initialized", "spawn": spawn_num})
            if mode == "crash_once" and spawn_num == 1:
                os._exit(13)
        elif method == "textDocument/didOpen":
            td = params["textDocument"]
            docs[td["uri"]] = td["text"]
            log_event(log_path, {"event": "didOpen", "spawn": spawn_num, "uri": td["uri"], "text": td["text"]})
            write_msg({
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {
                    "uri": td["uri"],
                    "version": td["version"],
                    "diagnostics": [{
                        "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 3},
                        },
                        "severity": 1,
                        "message": "mock diagnostic",
                    }],
                },
            })
        elif method == "textDocument/didChange":
            uri = params["textDocument"]["uri"]
            text = docs.get(uri, "")
            for ch in params["contentChanges"]:
                text = apply_change(text, ch, encoding)
            docs[uri] = text
            log_event(log_path, {
                "event": "didChange",
                "version": params["textDocument"]["version"],
                "changes": params["contentChanges"],
                "text": text,
            })
        elif method == "textDocument/didSave":
            log_event(log_path, {"event": "didSave", "uri": params["textDocument"]["uri"]})
        elif method == "textDocument/didClose":
            uri = params["textDocument"]["uri"]
            docs.pop(uri, None)
            log_event(log_path, {"event": "didClose", "uri": uri})
        elif method == "$/cancelRequest":
            log_event(log_path, {"event": "cancel", "id": params.get("id")})
        elif method == "textDocument/completion":
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "isIncomplete": False,
                    "items": [{"label": "answer", "detail": "fn() -> i32"}],
                },
            })
        elif method == "textDocument/hover":
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "contents": {
                        "kind": "markdown",
                        "value": "```rust\npub fn answer() -> i32\n```\n\n---\n\nComputes **the** *answer* `42`.",
                    }
                },
            })
        elif method == "textDocument/definition":
            uri = params["textDocument"]["uri"]
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "uri": uri,
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 6},
                    },
                },
            })
        elif method == "textDocument/references":
            uri = params["textDocument"]["uri"]
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": [
                    {
                        "uri": uri,
                        "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 6},
                        },
                    },
                    {
                        "uri": uri,
                        "range": {
                            "start": {"line": 1, "character": 0},
                            "end": {"line": 1, "character": 6},
                        },
                    },
                ],
            })
        elif method == "textDocument/rename":
            uri = params["textDocument"]["uri"]
            new_name = params["newName"]
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "changes": {
                        uri: [{
                            "range": {
                                "start": {"line": 0, "character": 0},
                                "end": {"line": 0, "character": 3},
                            },
                            "newText": new_name,
                        }]
                    }
                },
            })
        elif method == "textDocument/formatting":
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": [{
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": 0, "character": 0},
                    },
                    "newText": "// formatted\n",
                }],
            })
        elif method == "shutdown":
            log_event(log_path, {"event": "shutdown"})
            write_msg({"jsonrpc": "2.0", "id": msg_id, "result": None})
        elif method == "exit":
            log_event(log_path, {"event": "exit"})
            break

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
            "rscode-lsp-test-{label}-{}-{id}",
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

fn write_wrapper_script(dir: &Path, mode: &str, encoding: &str, log: &Path, pid: &Path, count: &Path) -> PathBuf {
    let py_path = dir.join("mock_lsp.py");
    fs::write(&py_path, MOCK_LSP_PY).expect("write mock_lsp.py");
    #[cfg(windows)]
    {
        let wrapper = dir.join("run_mock_lsp.cmd");
        let script = format!(
            "@echo off\r\nset \"MOCK_LSP_MODE={mode}\"\r\nset \"MOCK_LSP_ENCODING={encoding}\"\r\nset \"MOCK_LSP_LOG={}\"\r\nset \"MOCK_LSP_PID={}\"\r\nset \"MOCK_LSP_COUNT={}\"\r\npython \"{}\"\r\n",
            log.display(),
            pid.display(),
            count.display(),
            py_path.display(),
        );
        fs::write(&wrapper, script).expect("write wrapper");
        return wrapper;
    }
    #[cfg(not(windows))]
    {
        let wrapper = dir.join("run_mock_lsp.sh");
        let script = format!(
            "#!/bin/sh\nexport MOCK_LSP_MODE={mode}\nexport MOCK_LSP_ENCODING={encoding}\nexport MOCK_LSP_LOG=\"{}\"\nexport MOCK_LSP_PID=\"{}\"\nexport MOCK_LSP_COUNT=\"{}\"\nexec python3 \"{}\"\n",
            log.display(),
            pid.display(),
            count.display(),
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
fn mock_lsp_full_lifecycle_utf16_emoji_cjk_requests_and_clean_exit() {
    let dir = TempDir::new("full");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let count_file = dir.path().join("count.txt");
    let wrapper = write_wrapper_script(dir.path(), "normal", "utf-16", &log, &pid_file, &count_file);

    let file_path = dir.path().join("中文 test.rs");
    let initial = "let msg = \"你好😀world\";\nanswer();\n";
    fs::write(&file_path, initial).unwrap();

    let wake_count = Arc::new(AtomicUsize::new(0));
    let wake_ref = Arc::clone(&wake_count);
    let supervisor = LspSupervisor::with_specs(
        dir.path().to_path_buf(),
        vec![LanguageServerSpec::new(
            LanguageId::Rust,
            wrapper.to_string_lossy().into_owned(),
            Vec::new(),
        )],
        Box::new(move || {
            wake_ref.fetch_add(1, Ordering::Release);
        }),
    );

    let mut buffer = TextBuffer::from_bytes_auto_detect(
        BufferId(7),
        Some(file_path.clone()),
        initial.as_bytes(),
    );
    supervisor.notify_did_open(&buffer, LanguageId::Rust);

    let mut events = Vec::new();
    let got_ready = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        supervisor.is_server_ready(LanguageId::Rust)
    });
    assert!(got_ready, "server never became ready: {events:?}");
    assert_eq!(supervisor.position_encoding(LanguageId::Rust), PositionEncoding::Utf16);

    // Wait for publishDiagnostics.
    let got_diag = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events.iter().any(|e| matches!(e, LspEvent::DiagnosticsPublished { .. }))
    });
    assert!(got_diag, "missing publishDiagnostics: {events:?}");
    assert!(events.iter().any(|e| matches!(
        e,
        LspEvent::DiagnosticsPublished { path, version: Some(1), items }
            if path == &file_path && items.len() == 1 && items[0].message == "mock diagnostic"
    )));

    // 1) Incremental edit: delete Emoji `😀`!
    let emoji_idx = buffer.text().chars().position(|c| c == '😀').unwrap();
    buffer.set_selections(SelectionSet::single(Selection::range(emoji_idx, emoji_idx + 1)));
    let d1 = buffer.apply_edit(EditCommand::Backspace);
    supervisor.notify_did_change(&buffer, &d1);

    // 2) Incremental edit: insert CJK + Emoji right after `你好`!
    let insert_idx = buffer.text().chars().position(|c| c == 'w').unwrap();
    buffer.set_selections(SelectionSet::single(Selection::caret(insert_idx)));
    let d2 = buffer.apply_edit(EditCommand::InsertText("🚀世界".into()));
    supervisor.notify_did_change(&buffer, &d2);

    // 3) Save & verify mock server reconstructed the exact UTF-8 document independently via UTF-16!
    supervisor.notify_did_save(&buffer);
    let expected_text = buffer.text();
    let matched_text = wait_until(Duration::from_secs(5), || {
        let entries = read_log_entries(&log);
        entries
            .iter()
            .rfind(|e| e["event"] == "didChange")
            .and_then(|e| e["text"].as_str())
            == Some(expected_text.as_str())
    });
    assert!(
        matched_text,
        "mock server document mismatch; log={:?}; expected={expected_text:?}",
        read_log_entries(&log)
    );

    // Verify all LSP requests.
    let pos = lsp_types::Position::new(0, 4);
    let comp_id = supervisor.request_completion(buffer.id(), pos).unwrap();
    let hover_id = supervisor.request_hover(buffer.id(), pos).unwrap();
    let def_id = supervisor.request_definition(buffer.id(), pos).unwrap();
    let refs_id = supervisor.request_references(buffer.id(), pos, true).unwrap();
    let rename_id = supervisor
        .request_rename(buffer.id(), pos, "renamed_sym".into())
        .unwrap();
    let fmt_id = supervisor.request_formatting(buffer.id(), 4, true).unwrap();

    let all_resolved = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        let has_comp = events
            .iter()
            .any(|e| matches!(e, LspEvent::CompletionResolved { req_id, .. } if *req_id == comp_id));
        let has_hover = events
            .iter()
            .any(|e| matches!(e, LspEvent::HoverResolved { req_id, .. } if *req_id == hover_id));
        let has_def = events
            .iter()
            .any(|e| matches!(e, LspEvent::LocationResolved { req_id, .. } if *req_id == def_id));
        let has_refs = events
            .iter()
            .any(|e| matches!(e, LspEvent::LocationResolved { req_id, .. } if *req_id == refs_id));
        let has_rename = events.iter().any(|e| {
            matches!(e, LspEvent::WorkspaceEditApplied { req_id: Some(id), .. } if *id == rename_id)
        });
        let has_fmt = events
            .iter()
            .any(|e| matches!(e, LspEvent::FormattingEdits { req_id, .. } if *req_id == fmt_id));
        has_comp && has_hover && has_def && has_refs && has_rename && has_fmt
    });
    assert!(all_resolved, "not all LSP requests resolved: {events:?}");

    // Check hover blocks include syntax-highlighted Rust code fence + rule + styled paragraph.
    let hover_blocks = events.iter().find_map(|e| match e {
        LspEvent::HoverResolved { req_id, blocks } if *req_id == hover_id => Some(blocks),
        _ => None,
    }).unwrap();
    assert!(matches!(
        &hover_blocks[0],
        PureCpuHoverBlock::CodeFence {
            language: LanguageId::Rust,
            highlights,
            ..
        } if !highlights.is_empty() && !highlights[0].is_empty()
    ));
    assert!(hover_blocks.contains(&PureCpuHoverBlock::Rule));

    // Check references count.
    let ref_locs = events.iter().find_map(|e| match e {
        LspEvent::LocationResolved { req_id, locations } if *req_id == refs_id => Some(locations),
        _ => None,
    }).unwrap();
    assert_eq!(ref_locs.len(), 2);

    // Apply formatting edits onto buffer.
    let (fmt_version, fmt_edits) = events.iter().find_map(|e| match e {
        LspEvent::FormattingEdits {
            req_id,
            version,
            edits,
            ..
        } if *req_id == fmt_id => Some((*version, edits)),
        _ => None,
    }).unwrap();
    assert_eq!(fmt_version, buffer.version());
    assert!(apply_lsp_text_edits(&mut buffer, fmt_edits, PositionEncoding::Utf16).is_some());
    assert!(buffer.text().starts_with("// formatted\n"));

    // Verify $/cancelRequest is sent for a cancelled request ID.
    let cancel_req: LspRequestId = supervisor.request_hover(buffer.id(), pos).unwrap();
    supervisor.cancel_request(cancel_req);
    let saw_cancel = wait_until(Duration::from_secs(3), || {
        read_log_entries(&log).iter().any(|e| e["event"] == "cancel")
    });
    assert!(saw_cancel, "expected $/cancelRequest in server log");

    // Verify didClose & clean shutdown with zero orphan PIDs.
    supervisor.notify_did_close(buffer.id());
    assert!(wait_until(Duration::from_secs(3), || {
        read_log_entries(&log).iter().any(|e| e["event"] == "didClose")
    }));

    assert!(path_to_uri(&file_path).is_some());
    drop(supervisor);

    let final_log = read_log_entries(&log);
    assert!(final_log.iter().any(|e| e["event"] == "shutdown"));
    assert!(final_log.iter().any(|e| e["event"] == "exit"));

    #[cfg(unix)]
    {
        let pids_raw = fs::read_to_string(&pid_file).unwrap();
        for line in pids_raw.lines() {
            let pid: u32 = line.trim().parse().unwrap();
            assert!(!is_pid_alive(pid), "orphan LSP process still alive: pid {pid}");
        }
    }
    assert!(wake_count.load(Ordering::Acquire) > 0);
}

#[test]
fn mock_lsp_negotiates_utf8_position_encoding() {
    let dir = TempDir::new("utf8");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let count_file = dir.path().join("count.txt");
    let wrapper = write_wrapper_script(dir.path(), "normal", "utf-8", &log, &pid_file, &count_file);

    let file_path = dir.path().join("utf8.rs");
    let initial = "let s = \"中文😀!\";\n";
    fs::write(&file_path, initial).unwrap();

    let supervisor = LspSupervisor::with_specs(
        dir.path().to_path_buf(),
        vec![LanguageServerSpec::new(
            LanguageId::Rust,
            wrapper.to_string_lossy().into_owned(),
            Vec::new(),
        )],
        Box::new(|| {}),
    );
    let mut buffer = TextBuffer::from_bytes_auto_detect(BufferId(11), Some(file_path), initial.as_bytes());
    supervisor.notify_did_open(&buffer, LanguageId::Rust);

    assert!(wait_until(Duration::from_secs(5), || {
        supervisor.is_server_ready(LanguageId::Rust)
    }));
    assert_eq!(supervisor.position_encoding(LanguageId::Rust), PositionEncoding::Utf8);

    let bang_idx = buffer.text().chars().position(|c| c == '!').unwrap();
    buffer.set_selections(SelectionSet::single(Selection::range(bang_idx, bang_idx + 1)));
    let delta = buffer.apply_edit(EditCommand::InsertText("OK".into()));
    supervisor.notify_did_change(&buffer, &delta);

    let expected = buffer.text();
    assert!(wait_until(Duration::from_secs(5), || {
        read_log_entries(&log)
            .iter()
            .rfind(|e| e["event"] == "didChange")
            .and_then(|e| e["text"].as_str())
            == Some(expected.as_str())
    }));
}

#[test]
fn mock_lsp_crash_backoff_stops_after_three_retries() {
    let dir = TempDir::new("crash_max");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let count_file = dir.path().join("count.txt");
    let wrapper = write_wrapper_script(dir.path(), "crash_always", "utf-16", &log, &pid_file, &count_file);

    let file_path = dir.path().join("crash.rs");
    fs::write(&file_path, "fn main() {}\n").unwrap();

    let supervisor = LspSupervisor::with_specs(
        dir.path().to_path_buf(),
        vec![LanguageServerSpec::new(
            LanguageId::Rust,
            wrapper.to_string_lossy().into_owned(),
            Vec::new(),
        )],
        Box::new(|| {}),
    );
    supervisor.set_restart_backoff_base(Duration::from_millis(30));

    let buffer = TextBuffer::from_bytes_auto_detect(BufferId(21), Some(file_path), b"fn main() {}\n");
    supervisor.notify_did_open(&buffer, LanguageId::Rust);

    let mut events = Vec::new();
    let exhausted = wait_until(Duration::from_secs(5), || {
        events.extend(supervisor.drain_events());
        events.iter().any(|e| {
            matches!(e, LspEvent::ServerStateChanged { ready: false, message: Some(m), .. } if m.contains("max retries"))
        })
    });
    assert!(exhausted, "expected max retries event, got {events:?}");

    // 1 initial spawn + 3 retries = 4 total spawns.
    let spawn_count: u32 = fs::read_to_string(&count_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(spawn_count, 4);

    // Wait briefly and confirm no 5th spawn happens.
    std::thread::sleep(Duration::from_millis(250));
    let spawn_count_after: u32 = fs::read_to_string(&count_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(spawn_count_after, 4);
}

#[test]
fn mock_lsp_crash_once_recovers_and_reopens_documents() {
    let dir = TempDir::new("crash_once");
    let log = dir.path().join("events.jsonl");
    let pid_file = dir.path().join("pids.txt");
    let count_file = dir.path().join("count.txt");
    let wrapper = write_wrapper_script(dir.path(), "crash_once", "utf-16", &log, &pid_file, &count_file);

    let file_path = dir.path().join("recover.rs");
    let initial = "fn recover() { let x = 1; }\n";
    fs::write(&file_path, initial).unwrap();

    let supervisor = LspSupervisor::with_specs(
        dir.path().to_path_buf(),
        vec![LanguageServerSpec::new(
            LanguageId::Rust,
            wrapper.to_string_lossy().into_owned(),
            Vec::new(),
        )],
        Box::new(|| {}),
    );
    supervisor.set_restart_backoff_base(Duration::from_millis(30));

    let buffer = TextBuffer::from_bytes_auto_detect(BufferId(31), Some(file_path), initial.as_bytes());
    supervisor.notify_did_open(&buffer, LanguageId::Rust);

    let recovered = wait_until(Duration::from_secs(5), || {
        read_log_entries(&log)
            .iter()
            .any(|e| e["event"] == "didOpen" && e["spawn"] == 2)
    });
    assert!(
        recovered,
        "expected restarted server (spawn=2) to receive didOpen, log={:?}",
        read_log_entries(&log)
    );
    assert!(supervisor.is_server_ready(LanguageId::Rust));
}

#[test]
fn live_rust_analyzer_handshake_if_installed() {
    // Query `rustup which` so we never trigger a shim download if unavailable.
    let probe = Command::new("rustup")
        .args(["which", "rust-analyzer"])
        .output();
    let Ok(output) = probe else {
        return;
    };
    if !output.status.success() {
        return;
    }
    let ra_path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if ra_path.is_empty() || !Path::new(&ra_path).is_file() {
        return;
    }

    let dir = TempDir::new("live_ra");
    let file_path = dir.path().join("lib.rs");
    fs::write(&file_path, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();

    let supervisor = LspSupervisor::with_specs(
        dir.path().to_path_buf(),
        vec![LanguageServerSpec::new(
            LanguageId::Rust,
            ra_path,
            Vec::new(),
        )],
        Box::new(|| {}),
    );
    let buffer = TextBuffer::from_bytes_auto_detect(
        BufferId(99),
        Some(file_path),
        b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    supervisor.notify_did_open(&buffer, LanguageId::Rust);
    assert!(wait_until(Duration::from_secs(15), || {
        supervisor.is_server_ready(LanguageId::Rust)
    }));
    drop(supervisor);
}
