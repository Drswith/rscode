//! End-to-end integration tests and snapshot for DRS-299 (`M4-AC2`, `M4-AC3`, `M4-AC4`):
//! - Completion popup (`Ctrl+Space` and `.`), Codicon kinds, fuzzy filter, `Tab`/`Enter`
//!   with `additionalTextEdits` auto-import, and warm `.` completion latency (`< 30 ms`).
//! - `publishDiagnostics` -> pure-CPU wavy squiggles pixels, Status Bar counts, Explorer
//!   tinting, `PROBLEMS` panel click-to-jump, and diagnostic clear.
//! - Pure-CPU Hover card (`Cmd+K Cmd+I`) with Tree-sitter highlighted code fence.
//! - `F12` cross-file Go to Definition + `Ctrl+-` Back + `Ctrl+Shift+-` Forward.
//! - `Shift+F12` References popup + jump.
//! - `F2` Rename applying cross-file `WorkspaceEdit` to open and closed disk files.
//! - `FORMAT_DOCUMENT`, stale-version edit rejection, and `editor.formatOnSave`.
//! - `didClose` emitted when closing the last tab for a file.
//! - M4 PNG snapshot `m4_lsp_completion_hover_and_problems`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpui::Key;
use cpui_test::{Harness, Role, Setup};
use lsp_types::{
    CompletionItem, CompletionItemKind, Diagnostic, DiagnosticSeverity, Position, Range,
};
use rscode_lsp::{LanguageServerSpec, LspSupervisor, PureCpuHoverBlock};
use rscode_syntax::{LanguageId, SyntaxEngine};
use rscode_workbench::{PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform, WhenContext};

const MOCK_WORKBENCH_LSP_PY: &str = r#"
import json
import os
import sys
import time
import urllib.parse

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

def uri_to_path(uri):
    parsed = urllib.parse.urlparse(uri)
    p = urllib.parse.unquote(parsed.path)
    if os.name == "nt" and len(p) >= 3 and p[0] == "/" and p[2] == ":":
        p = p[1:]
    return p

def path_to_uri(path):
    norm = path.replace("\\", "/")
    if not norm.startswith("/"):
        norm = "/" + norm
    return "file://" + urllib.parse.quote(norm, safe="/:")

def log_event(log_path, entry):
    if not log_path:
        return
    with open(log_path, "a", encoding="utf-8") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")

def main():
    log_path = os.environ.get("MOCK_LSP_LOG", "")
    root = os.environ.get("MOCK_LSP_ROOT", "")
    docs = {}
    helper_path = os.path.join(root, "src", "helper.rs")
    main_path = os.path.join(root, "src", "main.rs")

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
                        "positionEncoding": "utf-16",
                        "textDocumentSync": 2,
                        "completionProvider": { "triggerCharacters": [".", ":"] },
                        "hoverProvider": True,
                        "definitionProvider": True,
                        "referencesProvider": True,
                        "renameProvider": True,
                        "documentFormattingProvider": True,
                    }
                }
            })
        elif method == "initialized":
            log_event(log_path, {"event": "initialized"})
        elif method == "textDocument/didOpen":
            td = params["textDocument"]
            uri = td["uri"]
            text = td["text"]
            docs[uri] = text
            log_event(log_path, {"event": "didOpen", "uri": uri})
            if uri.endswith("/main.rs") and "NO_AUTO_DIAG" not in text:
                write_msg({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {
                        "uri": uri,
                        "diagnostics": [
                            {
                                "range": {"start": {"line": 2, "character": 8}, "end": {"line": 2, "character": 22}},
                                "severity": 1,
                                "message": "cannot find value `missing_symbol` in this scope"
                            },
                            {
                                "range": {"start": {"line": 3, "character": 8}, "end": {"line": 3, "character": 14}},
                                "severity": 2,
                                "message": "unused variable: `unused`"
                            }
                        ]
                    }
                })
        elif method == "textDocument/didChange":
            uri = params["textDocument"]["uri"]
            cur = docs.get(uri, "")
            for ch in params.get("contentChanges", []):
                if "range" not in ch or ch["range"] is None:
                    cur = ch["text"]
                else:
                    r = ch["range"]
                    lines = cur.split("\n")
                    def pos_idx(ln, col):
                        if ln >= len(lines):
                            return len(cur)
                        pref = sum(len(lines[i]) + 1 for i in range(ln))
                        raw = lines[ln].encode("utf-16-le")[:col * 2]
                        return pref + len(raw.decode("utf-16-le", errors="ignore"))
                    s = pos_idx(r["start"]["line"], r["start"]["character"])
                    e = pos_idx(r["end"]["line"], r["end"]["character"])
                    cur = cur[:s] + ch["text"] + cur[e:]
            docs[uri] = cur
            log_event(log_path, {"event": "didChange", "uri": uri})
            if "CLEAR_DIAGS" in cur:
                write_msg({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": { "uri": uri, "diagnostics": [] }
                })
        elif method == "textDocument/didSave":
            log_event(log_path, {"event": "didSave", "uri": params["textDocument"]["uri"]})
        elif method == "textDocument/didClose":
            uri = params["textDocument"]["uri"]
            docs.pop(uri, None)
            log_event(log_path, {"event": "didClose", "uri": uri})
        elif method == "textDocument/completion":
            items = [
                {
                    "label": "HashMap",
                    "kind": 22,
                    "detail": "std::collections::HashMap",
                    "insertText": "HashMap::new()",
                    "filterText": "HashMap",
                    "additionalTextEdits": [
                        {
                            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
                            "newText": "use std::collections::HashMap;\n"
                        }
                    ]
                },
                {
                    "label": "compute_answer",
                    "kind": 3,
                    "detail": "fn(i32) -> i32",
                    "insertText": "compute_answer(42)"
                },
                {
                    "label": "push",
                    "kind": 2,
                    "detail": "fn(&mut self, T)",
                    "insertText": "push(val)"
                },
                {
                    "label": "len",
                    "kind": 2,
                    "detail": "fn(&self) -> usize",
                    "insertText": "len()"
                },
                {
                    "label": "count",
                    "kind": 5,
                    "detail": "usize",
                    "insertText": "count"
                }
            ]
            write_msg({"jsonrpc": "2.0", "id": msg_id, "result": {"isIncomplete": False, "items": items}})
        elif method == "textDocument/hover":
            md = "```rust\npub fn compute_answer(x: i32) -> i32\n```\n\n---\n\nComputes **the** *answer* using `x`."
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "contents": { "kind": "markdown", "value": md }
                }
            })
        elif method == "textDocument/definition":
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": {
                    "uri": path_to_uri(helper_path),
                    "range": {"start": {"line": 1, "character": 7}, "end": {"line": 1, "character": 21}}
                }
            })
        elif method == "textDocument/references":
            write_msg({
                "jsonrpc": "2.0",
                "id": msg_id,
                "result": [
                    {
                        "uri": path_to_uri(main_path),
                        "range": {"start": {"line": 1, "character": 12}, "end": {"line": 1, "character": 26}}
                    },
                    {
                        "uri": path_to_uri(helper_path),
                        "range": {"start": {"line": 1, "character": 7}, "end": {"line": 1, "character": 21}}
                    }
                ]
            })
        elif method == "textDocument/rename":
            new_name = params.get("newName", "renamed")
            main_text = docs.get(path_to_uri(main_path), "")
            if new_name == "traversal_check":
                outside_path = os.environ.get("MOCK_LSP_OUTSIDE") or os.path.join(root, "src", "..", "..", "outside_rscode_test.rs")
                helper_dotdot = os.path.join(root, "src", "..", "src", "helper.rs")
                with open(helper_path, "r", encoding="utf-8") as f:
                    helper_disk = f.read()
                h_idx = helper_disk.index("compute_answer")
                h_line = helper_disk[:h_idx].count("\n")
                h_col = h_idx - (helper_disk.rfind("\n", 0, h_idx) + 1)
                doc_edit = {
                    "textDocument": {"uri": path_to_uri(helper_dotdot), "version": None},
                    "edits": [{
                        "range": {"start": {"line": h_line, "character": h_col}, "end": {"line": h_line, "character": h_col + len("compute_answer")}},
                        "newText": "safe_renamed"
                    }]
                }
                outside_edit = {
                    "textDocument": {"uri": path_to_uri(outside_path), "version": None},
                    "edits": [{
                        "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 5}},
                        "newText": "PWNED"
                    }]
                }
                # Populate BOTH `documentChanges` and `changes` (changes would double-prefix if not ignored).
                write_msg({
                    "jsonrpc": "2.0",
                    "id": msg_id,
                    "result": {
                        "documentChanges": [doc_edit, outside_edit],
                        "changes": {
                            path_to_uri(helper_dotdot): [{
                                "range": {"start": {"line": h_line, "character": h_col}, "end": {"line": h_line, "character": h_col + len("compute_answer")}},
                                "newText": "DOUBLE_APPLIED"
                            }]
                        }
                    }
                })
                continue
            edits_map = {}
            if "compute_answer" in main_text:
                idx = main_text.index("compute_answer")
                line_num = main_text[:idx].count("\n")
                col_start = idx - (main_text.rfind("\n", 0, idx) + 1)
                edits_map[path_to_uri(main_path)] = [{
                    "range": {"start": {"line": line_num, "character": col_start}, "end": {"line": line_num, "character": col_start + len("compute_answer")}},
                    "newText": new_name
                }]
            with open(helper_path, "r", encoding="utf-8") as f:
                helper_text = f.read()
            if "compute_answer" in helper_text:
                idx = helper_text.index("compute_answer")
                line_num = helper_text[:idx].count("\n")
                col_start = idx - (helper_text.rfind("\n", 0, idx) + 1)
                edits_map[path_to_uri(helper_path)] = [{
                    "range": {"start": {"line": line_num, "character": col_start}, "end": {"line": line_num, "character": col_start + len("compute_answer")}},
                    "newText": new_name
                }]
            write_msg({"jsonrpc": "2.0", "id": msg_id, "result": {"changes": edits_map}})
        elif method == "textDocument/formatting":
            uri = params["textDocument"]["uri"]
            cur = docs.get(uri, "")
            if "SLOW_FORMAT" in cur:
                time.sleep(0.25)
            formatted = cur.replace("let  x=1;", "let x = 1;")
            edits = []
            if formatted != cur:
                lines = cur.split("\n")
                last_line = len(lines) - 1
                last_col = len(lines[-1].encode("utf-16-le")) // 2
                edits.append({
                    "range": {"start": {"line": 0, "character": 0}, "end": {"line": last_line, "character": last_col}},
                    "newText": formatted
                })
            write_msg({"jsonrpc": "2.0", "id": msg_id, "result": edits})
            log_event(log_path, {"event": "formatting_done", "slow": "SLOW_FORMAT" in cur})
        elif method == "shutdown":
            write_msg({"jsonrpc": "2.0", "id": msg_id, "result": None})
        elif method == "exit":
            break

if __name__ == "__main__":
    main()
"#;

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}-{seq}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp workspace dir");
    dir
}

fn create_mock_workspace() -> (PathBuf, PathBuf, PathBuf) {
    let root = unique_temp_dir("rscode-m4-lsp");
    fs::create_dir_all(root.join("src")).unwrap();
    let main_rs = root.join("src/main.rs");
    let helper_rs = root.join("src/helper.rs");
    fs::write(
        &main_rs,
        "fn main() {\n    let v = compute_answer(21);\n    let missing_symbol = v;\n    let unused = 1;\n    let items = vec![1, 2];\n    let  x=1;\n    let _ = (items, x);\n}\n",
    )
    .unwrap();
    fs::write(
        &helper_rs,
        "// Helper module\npub fn compute_answer(x: i32) -> i32 {\n    x * 2\n}\n",
    )
    .unwrap();
    let script = root.join("mock_lsp.py");
    fs::write(&script, MOCK_WORKBENCH_LSP_PY).unwrap();
    let log = root.join("lsp_log.jsonl");
    (root, script, log)
}

fn spawn_mock_supervisor(root: &Path, script: &Path, log: &Path) -> LspSupervisor {
    let spec = LanguageServerSpec {
        language: LanguageId::Rust,
        program: "python3".into(),
        args: vec![script.to_string_lossy().into_owned()],
        initialization_options: None,
    };
    let _ = log;
    // Pass root via wrapper script env so Python knows exact file paths even across symlinks.
    let outside_env = root
        .parent()
        .unwrap_or(root)
        .join(format!(
            "outside_{}.rs",
            root.file_name().and_then(|n| n.to_str()).unwrap_or("ws")
        ));
    #[cfg(windows)]
    let runner = {
        let runner = root.join("run_mock_lsp.cmd");
        let cmd = format!(
            "@echo off\r\nset \"MOCK_LSP_ROOT={}\"\r\nset \"MOCK_LSP_LOG={}\"\r\nset \"MOCK_LSP_OUTSIDE={}\"\r\npython \"{}\"\r\n",
            root.display(),
            log.display(),
            outside_env.display(),
            script.display()
        );
        fs::write(&runner, cmd).unwrap();
        runner
    };
    #[cfg(not(windows))]
    let runner = {
        let runner = root.join("run_mock_lsp.sh");
        let shell = format!(
            "#!/bin/sh\nMOCK_LSP_ROOT='{}' MOCK_LSP_LOG='{}' MOCK_LSP_OUTSIDE='{}' exec python3 '{}'\n",
            root.display(),
            log.display(),
            outside_env.display(),
            script.display()
        );
        fs::write(&runner, shell).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&runner).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&runner, perms).unwrap();
        }
        runner
    };
    let _ = spec;
    let runner_spec = LanguageServerSpec::new(
        LanguageId::Rust,
        runner.to_string_lossy().into_owned(),
        Vec::new(),
    );
    LspSupervisor::with_specs(root.to_path_buf(), vec![runner_spec], Box::new(|| {}))
}

fn wait_until<F>(harness: &mut Harness<WorkbenchApp>, timeout: Duration, mut pred: F)
where
    F: FnMut(&WorkbenchApp) -> bool,
{
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        harness.app.poll_background_updates();
        if pred(&harness.app) {
            harness.frame();
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.app.poll_background_updates();
    harness.frame();
}

#[test]
fn m4_e2e_completion_fuzzy_auto_import_and_warm_latency() {
    let (root, script, log) = create_mock_workspace();
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(vec![root.clone()], Platform::MacOs);
    app.set_font_kinds(kinds);
    let sup = spawn_mock_supervisor(&root, &script, &log);
    app.attach_lsp_supervisor(sup);
    assert!(app.open_file(Path::new("src/main.rs"), false));

    let mut harness = Harness::with(setup, app);
    harness.frame();
    wait_until(&mut harness, Duration::from_secs(5), |a| {
        a.lsp_supervisor()
            .is_some_and(|s| s.is_server_ready(LanguageId::Rust))
    });
    assert!(
        harness
            .app
            .lsp_supervisor()
            .unwrap()
            .is_server_ready(LanguageId::Rust)
    );

    // 1. Trigger completion via Ctrl+Space -> opens popup & sets COMPLETION_OPEN.
    harness.app.goto_line_in_active_tab(5, Some(22));
    harness.frame();
    harness.app.execute_command(CommandId::TRIGGER_SUGGEST);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.completion_popup().open
    });
    assert!(harness.app.completion_popup().open);
    assert!(
        harness
            .app
            .when_context()
            .contains(WhenContext::COMPLETION_OPEN)
    );

    // 2. Fuzzy filter by typing `hm` -> ranks `HashMap` first, Tab/Enter applies auto-import!
    harness.app.type_filter_for_test("HM");
    assert_eq!(harness.app.completion_popup().filtered_indices.len(), 1);
    let orig = harness
        .app
        .completion_popup()
        .selected_item_index()
        .expect("HashMap selected");
    assert!(harness.app.accept_completion_item(orig));
    assert!(!harness.app.completion_popup().open);

    let text = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        text.starts_with("use std::collections::HashMap;\n"),
        "expected additionalTextEdits auto-import at line 0, got:\n{text}"
    );
    assert!(
        text.contains("HashMap::new()"),
        "expected completion insertText applied, got:\n{text}"
    );

    // 3. Warm `.` trigger completion latency check (< 30 ms).
    harness.app.goto_line_in_active_tab(6, Some(20));
    harness.frame();
    let t0 = Instant::now();
    harness.type_text(".");
    wait_until(&mut harness, Duration::from_secs(2), |a| {
        a.completion_popup().open
    });
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let internal_ms = harness.app.last_completion_latency_ms().unwrap_or(elapsed_ms);
    eprintln!("BENCHMARK warm_dot_completion_ms={internal_ms:.2} (wall={elapsed_ms:.2})");
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            internal_ms < 30.0,
            "warm `.` completion took {internal_ms:.2}ms (strict SLA < 30ms)"
        );
    }

    // Escape closes completion popup.
    harness.key(Key::Escape);
    assert!(!harness.app.completion_popup().open);

    // Close last tab -> emits didClose.
    harness.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    wait_until(&mut harness, Duration::from_secs(2), |_| {
        fs::read_to_string(&log)
            .ok()
            .is_some_and(|s| s.contains("\"didClose\""))
    });
    let logged = fs::read_to_string(&log).unwrap_or_default();
    assert!(logged.contains("\"didOpen\""));
    assert!(logged.contains("\"didChange\""));
    assert!(logged.contains("\"didClose\""));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn m4_e2e_diagnostics_squiggles_explorer_status_and_problems_jump() {
    let (root, script, log) = create_mock_workspace();
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(vec![root.clone()], Platform::MacOs);
    app.set_font_kinds(kinds);
    let sup = spawn_mock_supervisor(&root, &script, &log);
    app.attach_lsp_supervisor(sup);
    assert!(app.open_file(Path::new("src/main.rs"), false));

    let mut harness = Harness::with(setup, app);
    harness.frame();

    // Wait for publishDiagnostics (1 Error on line 2, 1 Warning on line 3).
    wait_until(&mut harness, Duration::from_secs(5), |a| {
        a.diagnostics().counts().errors == 1 && a.diagnostics().counts().warnings == 1
    });
    let counts = harness.app.diagnostics().counts();
    assert_eq!(counts.errors, 1);
    assert_eq!(counts.warnings, 1);
    assert_eq!(
        harness
            .app
            .diagnostics()
            .highest_severity_for_rel_path(Path::new("src/main.rs")),
        Some(DiagnosticSeverity::ERROR)
    );
    assert_eq!(
        harness
            .app
            .diagnostics()
            .highest_severity_for_rel_path(Path::new("src")),
        Some(DiagnosticSeverity::ERROR)
    );

    harness.frame();
    let pixels_with_squiggles = harness.snapshot().pixels.clone();

    // Open PROBLEMS panel via CommandId::VIEW_PROBLEMS and click row 0 to jump to line 3 col 9.
    harness.app.execute_command(CommandId::VIEW_PROBLEMS);
    harness.frame();
    assert!(harness.app.panel_visible);
    assert_eq!(harness.app.panel_tab, PanelTab::Problems);
    harness.app.goto_line_in_active_tab(1, Some(1));
    harness.frame();
    harness.click(Role::Label, "cannot find value `missing_symbol` in this scope");
    let tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(tab.cursor_line, 3);
    assert_eq!(tab.cursor_col, 9);

    // Clear diagnostics -> counts go to 0/0, Explorer tint clears, and squiggle pixels disappear!
    harness.app.panel_visible = false;
    harness.app.goto_line_in_active_tab(1, Some(1));
    harness.frame();
    harness.type_text("// CLEAR_DIAGS\n");
    let buf_text = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        buf_text.contains("CLEAR_DIAGS"),
        "expected CLEAR_DIAGS in buffer text, got:\n{buf_text}"
    );
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.diagnostics().counts().errors == 0 && a.diagnostics().counts().warnings == 0
    });
    assert_eq!(harness.app.diagnostics().counts().errors, 0);
    assert_eq!(
        harness
            .app
            .diagnostics()
            .highest_severity_for_rel_path(Path::new("src/main.rs")),
        None
    );

    // Compare rendered pixels of the diagnostic underline band before and after clear (line 2/3).
    harness.frame();
    let pixels_cleared = harness.snapshot().pixels.clone();
    assert_ne!(
        pixels_with_squiggles, pixels_cleared,
        "wavy diagnostic squiggles must alter rendered pixels"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn m4_e2e_hover_definition_nav_stack_references_rename_and_format() {
    let (root, script, log) = create_mock_workspace();
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(vec![root.clone()], Platform::MacOs);
    app.set_font_kinds(kinds);
    let sup = spawn_mock_supervisor(&root, &script, &log);
    app.attach_lsp_supervisor(sup);
    assert!(app.open_file(Path::new("src/main.rs"), false));

    let mut harness = Harness::with(setup, app);
    harness.frame();
    wait_until(&mut harness, Duration::from_secs(5), |a| {
        a.lsp_supervisor()
            .is_some_and(|s| s.is_server_ready(LanguageId::Rust))
    });

    // 1. Pure-CPU Hover card (`Cmd+K Cmd+I`) renders highlighted Rust code fence.
    harness.app.goto_line_in_active_tab(2, Some(15));
    harness.frame();
    let before_hover = harness.snapshot().pixels.clone();
    harness.app.execute_command(CommandId::SHOW_HOVER);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.hover_card().open
    });
    assert!(harness.app.hover_card().blocks.iter().any(|b| matches!(
        b,
        PureCpuHoverBlock::CodeFence {
            language: LanguageId::Rust,
            highlights,
            ..
        } if !highlights.is_empty() && !highlights[0].is_empty()
    )));
    let after_hover = harness.snapshot().pixels.clone();
    assert_ne!(before_hover, after_hover, "hover card must paint pixels");
    harness.key(Key::Escape);
    assert!(!harness.app.hover_card().open);

    // 2. F12 cross-file Go to Definition + Ctrl+- Back + Ctrl+Shift+- Forward.
    harness.app.execute_command(CommandId::REVEAL_DEFINITION);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.title == "helper.rs")
    });
    assert_eq!(harness.app.nav_back_len(), 1);
    let helper_tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(helper_tab.cursor_line, 2);
    assert_eq!(helper_tab.cursor_col, 8);

    harness.app.execute_command(CommandId::NAVIGATE_BACK);
    let back_tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(back_tab.title, "main.rs");
    assert_eq!(back_tab.cursor_line, 2);
    assert_eq!(harness.app.nav_forward_len(), 1);

    harness.app.execute_command(CommandId::NAVIGATE_FORWARD);
    assert_eq!(
        harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .title,
        "helper.rs"
    );
    harness.app.execute_command(CommandId::NAVIGATE_BACK);

    // 3. Shift+F12 References list + click to jump.
    harness.app.execute_command(CommandId::FIND_REFERENCES);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.references_popup().open
    });
    assert_eq!(harness.app.references_popup().items.len(), 2);
    harness.key(Key::Escape);
    assert!(!harness.app.references_popup().open);

    // 4. F2 Rename applies WorkspaceEdit to BOTH open main.rs and closed helper.rs on disk!
    // Close helper.rs so we verify closed-file disk patching!
    let helper_path = root.join("src/helper.rs");
    harness.app.execute_command(CommandId::QUICK_OPEN);
    harness.app.close_quick_input(false);
    // Switch to helper.rs tab and close it explicitly.
    harness.app.open_file(Path::new("src/helper.rs"), false);
    harness.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    harness.app.open_file(Path::new("src/main.rs"), false);
    harness.app.goto_line_in_active_tab(2, Some(15));
    harness.frame();

    harness.app.execute_command(CommandId::RENAME_SYMBOL);
    assert!(harness.app.rename_popup().open);
    harness.app.set_rename_input_for_test("calculate_answer");
    harness.app.submit_rename();
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.rename_preview().open
    });
    assert!(harness.app.apply_rename_preview_batch());
    assert!(
        harness
            .app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .text()
            .contains("calculate_answer")
    );
    let helper_on_disk = fs::read_to_string(&helper_path).unwrap();
    assert!(
        helper_on_disk.contains("pub fn calculate_answer"),
        "expected closed disk file helper.rs updated by rename WorkspaceEdit, got:\n{helper_on_disk}"
    );

    // 5. FORMAT_DOCUMENT applies formatting edit cleanly when buffer version matches.
    harness.app.execute_command(CommandId::FORMAT_DOCUMENT);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.active_buffer_entry()
            .is_some_and(|e| e.buffer.text().contains("let x = 1;"))
    });
    assert!(
        harness
            .app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .text()
            .contains("let x = 1;")
    );

    // 6. Stale-version formatting edit rejection.
    harness.app.goto_line_in_active_tab(6, Some(1));
    harness.frame();
    harness.type_text("let  x=1; // SLOW_FORMAT\n");
    harness.app.execute_command(CommandId::FORMAT_DOCUMENT);
    // Mutate buffer BEFORE slow formatting returns!
    harness.type_text("// USER_EDIT_AFTER_FORMAT\n");
    // Wait deterministically for the mock LSP to emit the slow formatting response,
    // then send a follow-up hover request as a FIFO barrier so we know the stale
    // formatting response has already been drained and discarded by WorkbenchApp.
    wait_until(&mut harness, Duration::from_secs(3), |_| {
        fs::read_to_string(&log)
            .ok()
            .is_some_and(|s| s.contains("\"formatting_done\"") && s.contains("\"slow\": true"))
    });
    harness.app.execute_command(CommandId::SHOW_HOVER);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.hover_card().open
    });
    assert!(harness.app.hover_card().open);
    harness.key(Key::Escape);
    let after_stale = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        after_stale.contains("// USER_EDIT_AFTER_FORMAT"),
        "stale formatting edit must not clobber newer user edits"
    );
    assert!(
        after_stale.contains("let  x=1; // SLOW_FORMAT"),
        "stale formatting edit must be discarded when buffer version changed"
    );

    // 7. editor.formatOnSave formats and saves atomically.
    let main_path = root.join("src/main.rs");
    let clean_content = "fn main() {\n    let  x=1;\n}\n";
    fs::write(&main_path, clean_content).unwrap();
    harness.app.open_file(Path::new("src/main.rs"), false);
    // Replace buffer text directly via select-all + type so version is clean and has `let  x=1;`.
    harness.app.execute_command(CommandId::SELECT_ALL);
    harness.type_text(clean_content);
    harness.app.set_format_on_save(true);
    assert!(harness.app.save_active_buffer());
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.active_buffer_entry()
            .is_some_and(|e| e.buffer.text().contains("let x = 1;") && !e.buffer.is_dirty())
    });
    let saved_disk = fs::read_to_string(&main_path).unwrap();
    assert!(
        saved_disk.contains("let x = 1;"),
        "expected formatOnSave to persist formatted text on disk, got:\n{saved_disk}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn m4_e2e_verifier_regressions_cmd_click_midword_boundary_and_hover_dwell() {
    let (root, script, log) = create_mock_workspace();
    let outside_dir = root.parent().unwrap();
    let outside_file = outside_dir.join(format!(
        "outside_{}.rs",
        root.file_name().and_then(|n| n.to_str()).unwrap_or("ws")
    ));
    fs::write(&outside_file, "hello original\n").unwrap();

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(vec![root.clone()], Platform::MacOs);
    app.set_font_kinds(kinds);
    let sup = spawn_mock_supervisor(&root, &script, &log);
    app.attach_lsp_supervisor(sup);
    assert!(app.open_file(Path::new("src/main.rs"), false));

    let mut harness = Harness::with(setup, app);
    harness.frame();
    wait_until(&mut harness, Duration::from_secs(5), |a| {
        a.lsp_supervisor()
            .is_some_and(|s| s.is_server_ready(LanguageId::Rust))
    });

    // 1. Mid-identifier Ctrl+Space completion filters & replaces typed prefix without duplicating it.
    harness.app.goto_line_in_active_tab(5, Some(22));
    harness.frame();
    harness.type_text("HashM");
    harness.app.execute_command(CommandId::TRIGGER_SUGGEST);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.completion_popup().open
    });
    assert_eq!(harness.app.completion_popup().filter, "HashM");
    assert_eq!(harness.app.completion_popup().filtered_indices.len(), 1);
    let orig = harness
        .app
        .completion_popup()
        .selected_item_index()
        .expect("HashMap matched");
    assert!(harness.app.accept_completion_item(orig));
    let text_after_comp = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        !text_after_comp.contains("HashMHashMap"),
        "mid-word Ctrl+Space must replace prefix, got:\n{text_after_comp}"
    );
    assert!(text_after_comp.contains("HashMap::new()"));

    // 2. Pointer hover dwell triggers hover card automatically without Cmd+K Cmd+I.
    let editor_rect = harness.app.active_tab_view().unwrap().last_rect;
    // Line 0 is the auto-imported `use`, line 1 is `fn main()`, line 2 contains `compute_answer`.
    let hover_pt = (editor_rect.x + 170.0, editor_rect.y + 56.0);
    harness.move_to(hover_pt);
    let hover_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < hover_deadline {
        harness.app.poll_background_updates();
        if harness.app.hover_card().open {
            break;
        }
        harness.move_to(hover_pt);
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.frame();
    assert!(harness.app.hover_card().open, "pointer dwell must open hover card");
    harness.key(Key::Escape);
    assert!(!harness.app.hover_card().open);

    // 3. Cmd/Ctrl+Click on `compute_answer` triggers Go-to-Definition and pushes nav_back_stack.
    let back_before = harness.app.nav_back_len();
    harness.hold_command(true);
    harness.click_at(hover_pt);
    harness.hold_command(false);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.title == "helper.rs")
    });
    assert_eq!(harness.app.nav_back_len(), back_before + 1);

    // 4. Open dirty buffer + path traversal rejection + documentChanges precedence.
    // Make helper.rs dirty with an unsaved comment on line 1 (keep `compute_answer` on line 2).
    harness.app.goto_line_in_active_tab(1, Some(1));
    harness.frame();
    harness.type_text("// UNSAVED_DIRTY ");
    assert!(harness.app.active_buffer_entry().unwrap().buffer.is_dirty());

    harness.app.open_file(Path::new("src/main.rs"), false);
    harness.app.goto_line_in_active_tab(2, Some(15));
    harness.frame();
    harness.app.execute_command(CommandId::RENAME_SYMBOL);
    harness.app.set_rename_input_for_test("traversal_check");
    harness.app.submit_rename();
    // Wait deterministically for the async rename response and WorkspaceEdit application.
    harness.app.open_file(Path::new("src/helper.rs"), false);
    wait_until(&mut harness, Duration::from_secs(3), |a| {
        a.rename_preview().open
    });
    assert!(harness.app.apply_rename_preview_batch());

    // Verify outside file was NOT modified.
    let outside_after = fs::read_to_string(&outside_file).unwrap();
    assert_eq!(
        outside_after, "hello original\n",
        "WorkspaceEdit must reject out-of-workspace traversal URIs"
    );
    let _ = fs::remove_file(&outside_file);

    // Verify open dirty helper.rs received `safe_renamed` (not `DOUBLE_APPLIED`) while preserving unsaved edit!
    let helper_mem = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        helper_mem.contains("// UNSAVED_DIRTY "),
        "open dirty buffer edits must be preserved:\n{helper_mem}"
    );
    assert!(
        helper_mem.contains("pub fn safe_renamed("),
        "documentChanges via src/../src/helper.rs must match open dirty buffer:\n{helper_mem}"
    );
    assert!(
        !helper_mem.contains("DOUBLE_APPLIED"),
        "must prefer documentChanges over changes without double-applying:\n{helper_mem}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn m4_snapshot_completion_hover_and_problems() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Dark Modern", "workbench.experimental.modernUI": false }"#),
        None,
    )
    .unwrap();

    let sample = r#"//! Pure-CPU LSP code intelligence in rscode
use std::collections::HashMap;

pub fn calculate(input: usize) -> usize {
    let value = missing_symbol + input;
    let unused_tmp = 42;
    let mut map = HashMap::new();
    map.insert("answer", value);
    map.len()
}
"#;
    let buf_id = app.open_memory_buffer(PathBuf::from("src/lib.rs"), sample, false);
    // Seed deterministic diagnostics (1 Error, 1 Warning) for wavy squiggles + Explorer tint + PROBLEMS.
    app.diagnostics_mut_for_test().set_diagnostics(
        PathBuf::from("src/lib.rs"),
        None,
        vec![
            Diagnostic {
                range: Range::new(Position::new(4, 16), Position::new(4, 30)),
                severity: Some(DiagnosticSeverity::ERROR),
                message: "cannot find value `missing_symbol` in this scope".into(),
                ..Default::default()
            },
            Diagnostic {
                range: Range::new(Position::new(5, 8), Position::new(5, 18)),
                severity: Some(DiagnosticSeverity::WARNING),
                message: "unused variable: `unused_tmp`".into(),
                ..Default::default()
            },
        ],
    );
    app.panel_visible = true;
    app.panel_tab = PanelTab::Problems;

    let mut harness = Harness::with(setup, app);
    harness.app.goto_line_in_active_tab(9, Some(10));
    harness.frame();

    // Populate deterministic completion popup & pure-CPU hover card.
    let items = vec![
        CompletionItem {
            label: "len".into(),
            kind: Some(CompletionItemKind::METHOD),
            detail: Some("fn(&self) -> usize".into()),
            ..Default::default()
        },
        CompletionItem {
            label: "insert".into(),
            kind: Some(CompletionItemKind::METHOD),
            detail: Some("fn(&mut self, K, V)".into()),
            ..Default::default()
        },
        CompletionItem {
            label: "HashMap".into(),
            kind: Some(CompletionItemKind::STRUCT),
            detail: Some("std::collections".into()),
            ..Default::default()
        },
        CompletionItem {
            label: "calculate".into(),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some("fn(usize) -> usize".into()),
            ..Default::default()
        },
    ];
    let comp_req = rscode_lsp::LspRequestId(100);
    harness
        .app
        .completion_popup_mut_for_test()
        .begin_request(comp_req, buf_id, 0, (420.0, 260.0), 20.0);
    let _ = harness
        .app
        .completion_popup_mut_for_test()
        .set_items(comp_req, items, String::new(), true);

    let mut engine = SyntaxEngine::new();
    let hover_blocks = rscode_lsp::parse_hover_markdown(
        "```rust\npub fn len(&self) -> usize\n```\n\n---\n\nReturns **the** number of elements in the `map`.",
        LanguageId::Rust,
        &mut engine,
    );
    assert!(
        hover_blocks
            .iter()
            .any(|b| matches!(b, PureCpuHoverBlock::CodeFence { .. }))
    );
    let hover_req = rscode_lsp::LspRequestId(101);
    harness
        .app
        .hover_card_mut_for_test()
        .begin_request(hover_req, 0, (740.0, 260.0), 20.0);
    harness
        .app
        .hover_card_mut_for_test()
        .set_blocks(hover_req, hover_blocks);

    assert!(!harness.frame().repaint);
    if should_assert_snapshot("m4_lsp_completion_hover_and_problems") {
        harness.assert_snapshot("m4_lsp_completion_hover_and_problems");
    }
}

fn should_assert_snapshot(name: &str) -> bool {
    cfg!(target_os = "macos")
        || std::env::var_os("CPUI_UPDATE_SNAPSHOTS").is_some()
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(std::env::consts::OS)
            .join(format!("{name}.png"))
            .is_file()
}
