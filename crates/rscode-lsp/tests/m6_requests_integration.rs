//! End-to-end integration test for M6 `rscode-lsp` requests:
//! `prepareRename`, `rename` preview, `codeAction`, `workspace/symbol`, and `inlayHint`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rscode_core::{BufferId, TextBuffer};
use rscode_lsp::{LanguageServerSpec, LspEvent, LspRequestId, LspSupervisor, path_to_uri};
use rscode_syntax::LanguageId;

const M6_MOCK_LSP_PY: &str = r#"
import json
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
    return json.loads(body.decode("utf-8"))

def write_msg(obj):
    data = json.dumps(obj, ensure_ascii=False).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii"))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method")
    msg_id = msg.get("id")
    params = msg.get("params") or {}

    if method == "initialize":
        write_msg({
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": {
                "capabilities": {
                    "textDocumentSync": 2,
                    "renameProvider": {"prepareProvider": True},
                    "codeActionProvider": True,
                    "workspaceSymbolProvider": True,
                    "inlayHintProvider": True,
                }
            }
        })
    elif method == "textDocument/prepareRename":
        write_msg({
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": {
                "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 6}},
                "placeholder": "foo"
            }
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
                        "range": {"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 6}},
                        "newText": new_name
                    }]
                }
            }
        })
    elif method == "textDocument/codeAction":
        uri = params["textDocument"]["uri"]
        write_msg({
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": [{
                "title": "Import std::fmt::Display",
                "kind": "quickfix",
                "isPreferred": True,
                "edit": {
                    "changes": {
                        uri: [{
                            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
                            "newText": "use std::fmt::Display;\n"
                        }]
                    }
                }
            }]
        })
    elif method == "workspace/symbol":
        q = params.get("query", "")
        uri = "file:///ws/src/lib.rs"
        write_msg({
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": [{
                "name": f"matched_{q}",
                "kind": 12,
                "location": {
                    "uri": uri,
                    "range": {"start": {"line": 4, "character": 0}, "end": {"line": 4, "character": 10}}
                }
            }]
        })
    elif method == "textDocument/inlayHint":
        write_msg({
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": [{
                "position": {"line": 0, "character": 10},
                "label": ": i32",
                "kind": 1
            }]
        })
    elif method == "shutdown":
        write_msg({"jsonrpc": "2.0", "id": msg_id, "result": None})
    elif method == "exit":
        break
"#;

fn make_tmp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m6-lsp-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn python_bin() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

fn wait_for_event<F>(
    sup: &LspSupervisor,
    timeout: Duration,
    mut pred: F,
) -> Option<LspEvent>
where
    F: FnMut(&LspEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        for ev in sup.drain_events() {
            if pred(&ev) {
                return Some(ev);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn build_spec(script: &Path) -> LanguageServerSpec {
    LanguageServerSpec::new(
        LanguageId::Rust,
        python_bin(),
        vec![script.to_string_lossy().into_owned()],
    )
}

#[test]
fn round_trips_prepare_rename_preview_code_actions_symbols_and_inlay_hints() {
    let ws = make_tmp_dir("m6");
    let script = ws.join("mock_m6_lsp.py");
    fs::write(&script, M6_MOCK_LSP_PY).unwrap();
    let src = ws.join("main.rs");
    fs::write(&src, "fn foo() { let x = 1; }\n").unwrap();

    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = Arc::clone(&wakes);
    let sup = LspSupervisor::with_specs(
        ws.clone(),
        vec![build_spec(&script)],
        Box::new(move || {
            wakes_cb.fetch_add(1, Ordering::Relaxed);
        }),
    );

    let buf = TextBuffer::from_bytes_auto_detect(
        BufferId(1),
        Some(src.clone()),
        b"fn foo() { let x = 1; }\n",
    );
    sup.notify_did_open(&buf, LanguageId::Rust);

    let ready = wait_for_event(&sup, Duration::from_secs(5), |ev| {
        matches!(ev, LspEvent::ServerStateChanged { ready: true, .. })
    });
    assert!(ready.is_some(), "server did not become ready");

    let pos = lsp_types::Position::new(0, 3);
    let range = lsp_types::Range::new(pos, lsp_types::Position::new(0, 10));

    let prep_id = sup.request_prepare_rename(BufferId(1), pos).unwrap();
    let ren_id = sup
        .request_rename_preview(BufferId(1), pos, "bar".into())
        .unwrap();
    let ca_id = sup
        .request_code_actions(BufferId(1), range, Vec::new())
        .unwrap();
    let sym_id = sup.request_workspace_symbols("Widget".into()).unwrap();
    let hint_id = sup.request_inlay_hints(BufferId(1), range).unwrap();

    let mut got_prep = false;
    let mut got_ren = false;
    let mut got_ca = false;
    let mut got_sym = false;
    let mut got_hint = false;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !(got_prep && got_ren && got_ca && got_sym && got_hint) {
        for ev in sup.drain_events() {
            match ev {
                LspEvent::PrepareRenameResolved {
                    req_id,
                    range,
                    placeholder,
                } if req_id == prep_id => {
                    assert!(range.is_some());
                    assert_eq!(placeholder.as_deref(), Some("foo"));
                    got_prep = true;
                }
                LspEvent::RenamePreviewReady {
                    req_id,
                    new_name,
                    edit,
                } if req_id == ren_id => {
                    assert_eq!(new_name, "bar");
                    let uri = path_to_uri(&src).unwrap();
                    assert!(edit.changes.as_ref().unwrap().contains_key(&uri));
                    got_ren = true;
                }
                LspEvent::CodeActionsResolved { req_id, actions } if req_id == ca_id => {
                    assert_eq!(actions.len(), 1);
                    got_ca = true;
                }
                LspEvent::WorkspaceSymbolsResolved { req_id, symbols } if req_id == sym_id => {
                    assert_eq!(symbols.len(), 1);
                    assert_eq!(symbols[0].name, "matched_Widget");
                    got_sym = true;
                }
                LspEvent::InlayHintsResolved {
                    req_id,
                    buffer_id,
                    hints,
                } if req_id == hint_id => {
                    assert_eq!(buffer_id, BufferId(1));
                    assert_eq!(hints.len(), 1);
                    got_hint = true;
                }
                other => {
                    let _: LspRequestId = match other {
                        LspEvent::CompletionResolved { req_id, .. }
                        | LspEvent::HoverResolved { req_id, .. }
                        | LspEvent::LocationResolved { req_id, .. }
                        | LspEvent::FormattingEdits { req_id, .. }
                        | LspEvent::PrepareRenameResolved { req_id, .. }
                        | LspEvent::RenamePreviewReady { req_id, .. }
                        | LspEvent::CodeActionsResolved { req_id, .. }
                        | LspEvent::WorkspaceSymbolsResolved { req_id, .. }
                        | LspEvent::InlayHintsResolved { req_id, .. } => req_id,
                        _ => continue,
                    };
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(got_prep, "missing PrepareRenameResolved");
    assert!(got_ren, "missing RenamePreviewReady");
    assert!(got_ca, "missing CodeActionsResolved");
    assert!(got_sym, "missing WorkspaceSymbolsResolved");
    assert!(got_hint, "missing InlayHintsResolved");

    sup.shutdown();
    let _ = fs::remove_dir_all(&ws);
}
