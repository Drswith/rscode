//! M8 integration tests (`DRS-305`):
//! - `M8-AC1`: Zero-WebView pure-CPU Markdown & SVG live split preview (`Cmd/Ctrl+K V`),
//!   headings, GFM tables, highlighted Rust code fence, local SVG rasterization via `zeno`,
//!   synchronized scroll ratio, and pure-CPU frame render budget (`< 2.5 ms/frame` under
//!   `RSCODE_STRICT_BENCH=1`, generous cap in Debug builds per `DRS-310`).
//! - `M8-AC3`: Full Mock DAP E2E loop (`F9` breakpoint -> `F5` launch -> `Stopped` highlights
//!   line + populates Call Stack & Variables -> `DEBUG CONSOLE` REPL `evaluate` -> `F10` step
//!   over -> `F11` step into -> `Shift+F5` stop & clean exit).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cpui::{Context, Offscreen, Theme};
use rscode_dap::{DapLaunchConfig, DapRequestKind, DapSupervisor};
use rscode_workbench::preview::{MdBlock, parse_svg_dimensions};
use rscode_workbench::{
    ActivityView, DebugOutputKind, DebugSessionStatus, PanelTab, TabKind, WorkbenchApp,
};
use rscode_workspace::{CommandId, WhenContext};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn make_temp_dir(prefix: &str) -> PathBuf {
    let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn new_harness(workspace: PathBuf) -> (Offscreen, Context, WorkbenchApp) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).expect("offscreen");
    let ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(vec![workspace]);
    app.set_font_kinds(kinds);
    (renderer, ctx, app)
}

#[test]
fn markdown_live_split_preview_renders_tables_code_svg_and_syncs_scroll() {
    let ws = make_temp_dir("rscode-m8-md-preview");
    let svg_path = ws.join("diagram.svg");
    fs::write(
        &svg_path,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" viewBox="0 0 120 80">
  <rect x="4" y="4" width="112" height="72" rx="8" fill="#007ACC"/>
  <circle cx="60" cy="40" r="20" fill="#FFFFFF"/>
</svg>"##,
    )
    .expect("write svg");

    let mut md = String::from(
        "# rscode M8 Preview\n\n\
         Pure-CPU **bold**, *italic*, and `inline_code` with zero WebView.\n\n\
         > Blockquote rendered natively via cpui.\n\n\
         - [x] Headings\n\
         - [ ] Zero GPU crates\n\n\
         | Track | Engine |\n\
         | :--- | :--- |\n\
         | Markdown | pulldown-cmark |\n\
         | Vector | zeno |\n\n\
         ```rust\n\
         pub fn render_pure_cpu(fps: u32) -> bool {\n\
             fps >= 120\n\
         }\n\
         ```\n\n\
         ---\n\n\
         ![Architecture Diagram](diagram.svg)\n\n",
    );
    // Add prose lines so both source and preview viewports have real scroll range.
    for i in 1..=60 {
        md.push_str(&format!("Paragraph line {i} testing synchronized pure-CPU scrolling.\n\n"));
    }
    let md_path = ws.join("README.md");
    fs::write(&md_path, &md).expect("write markdown");

    let (mut renderer, mut ctx, mut app) = new_harness(ws.clone());
    assert!(app.open_file(Path::new("README.md"), false));
    // Cmd/Ctrl+K V -> PREVIEW_MARKDOWN_SIDE
    app.execute_command(CommandId::PREVIEW_MARKDOWN_SIDE);
    assert_eq!(app.editor_groups.leaf_count(), 2);
    let active_tab = app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .expect("preview tab");
    assert_eq!(active_tab.kind, TabKind::MarkdownPreview);

    // Pump frames until background Markdown parse + zeno SVG rasterizer finishes loading diagram.svg.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.poll_background_updates();
        let _ = ctx.frame(&mut renderer, &mut app);
        if app.preview.markdown_doc(Path::new("README.md")).is_some()
            && app.preview.has_loaded_image(&svg_path)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for off-thread Markdown parse + zeno SVG rasterization"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // Verify parsed AST contains heading, table, highlighted Rust code fence, and SVG image.
    let doc = app
        .preview
        .markdown_doc(Path::new("README.md"))
        .expect("cached markdown doc");
    assert!(doc.blocks.iter().any(|b| matches!(b, MdBlock::Heading { level: 1, .. })));
    assert!(doc.blocks.iter().any(|b| matches!(b, MdBlock::Table { headers, rows } if headers.len() == 2 && rows.len() == 2)));
    assert!(doc.blocks.iter().any(|b| matches!(
        b,
        MdBlock::CodeFence { lang_label, highlights, .. }
        if lang_label == "rust" && !highlights.is_empty() && !highlights[0].is_empty()
    )));
    assert!(doc.blocks.iter().any(|b| matches!(b, MdBlock::Image { alt, .. } if alt == "Architecture Diagram")));

    // Verify proportional synchronized scroll when the source editor tab scrolls.
    let source_tab_id = match &app.editor_groups.root {
        rscode_workbench::EditorGroupNode::Split { first, .. } => {
            if let rscode_workbench::EditorGroupNode::Leaf(g) = first.as_ref() {
                g.tabs[0].id
            } else {
                panic!("expected left leaf");
            }
        }
        _ => panic!("expected horizontal split"),
    };
    if let Some(view) = app.tab_views_mut_for_test(source_tab_id) {
        view.scroll_y = 600.0;
    }
    let _ = ctx.frame(&mut renderer, &mut app);
    let _ = ctx.frame(&mut renderer, &mut app);
    let synced_ratio = app.preview.scroll_ratio_for(Path::new("README.md"));
    assert!(
        synced_ratio > 0.15 && synced_ratio <= 1.0,
        "expected preview scroll ratio to follow source scroll, got {synced_ratio}"
    );

    // Pure-CPU preview render timing check (< 2.5 ms/frame under RSCODE_STRICT_BENCH=1).
    let warmup = ctx.frame(&mut renderer, &mut app);
    let _ = warmup;
    let iters = 20_u32;
    let start = Instant::now();
    for _ in 0..iters {
        let _ = ctx.frame(&mut renderer, &mut app);
    }
    let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(iters);
    let strict = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
    let cap_ms = if strict { 2.5 } else { 25.0 };
    assert!(
        avg_ms < cap_ms,
        "markdown preview avg frame {avg_ms:.3} ms exceeded cap {cap_ms:.1} ms (strict={strict})"
    );
    eprintln!("M8-AC1 markdown preview avg frame: {avg_ms:.3} ms (strict={strict})");

    // Verify standalone .svg preview dimensions & rasterization.
    let dims = parse_svg_dimensions(&fs::read_to_string(&svg_path).expect("read svg"));
    assert_eq!((dims.width, dims.height), (120, 80));
    assert!(app.open_file(Path::new("diagram.svg"), false));
    app.execute_command(CommandId::PREVIEW_MARKDOWN);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.poll_background_updates();
        let _ = ctx.frame(&mut renderer, &mut app);
        if app.preview.svg_assets.contains_key(Path::new("diagram.svg")) {
            break;
        }
        assert!(Instant::now() < deadline, "timed out loading standalone SVG preview");
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn preview_blocks_outside_workspace_image_paths() {
    let parent = make_temp_dir("rscode-m8-boundary");
    let ws = parent.join("repo");
    let outside = parent.join("outside.svg");
    fs::create_dir_all(&ws).expect("mkdir repo");
    fs::write(
        &outside,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" fill="#FF0000"/></svg>"##,
    )
    .expect("write outside svg");

    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(&outside, ws.join("escape_link.svg"));
    }

    let md = format!(
        "# Security Check\n\n\
         ![rel](../outside.svg)\n\n\
         ![abs]({})\n\n\
         ![link](escape_link.svg)\n",
        outside.display()
    );
    fs::write(ws.join("README.md"), md).expect("write md");

    let (mut renderer, mut ctx, mut app) = new_harness(ws.clone());
    assert!(app.open_file(Path::new("README.md"), false));
    app.execute_command(CommandId::PREVIEW_MARKDOWN_SIDE);

    pump_until(&mut renderer, &mut ctx, &mut app, "md parse complete", |a| {
        a.preview.markdown_doc(Path::new("README.md")).is_some()
    });
    // Allow any queued symlink image check to settle off-thread.
    for _ in 0..10 {
        app.poll_background_updates();
        let _ = ctx.frame(&mut renderer, &mut app);
        std::thread::sleep(Duration::from_millis(10));
    }

    let doc = app.preview.markdown_doc(Path::new("README.md")).expect("doc");
    let img_blocks: Vec<_> = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            MdBlock::Image {
                alt, resolved_path, ..
            } => Some((alt.as_str(), resolved_path.as_ref())),
            _ => None,
        })
        .collect();
    assert!(img_blocks.iter().any(|(alt, p)| *alt == "rel" && p.is_none()));
    assert!(img_blocks.iter().any(|(alt, p)| *alt == "abs" && p.is_none()));
    assert!(!app.preview.has_loaded_image(&outside));
    assert!(
        !app.preview.has_loaded_image(&ws.join("escape_link.svg")),
        "symlink escaping workspace must never be loaded"
    );

    let _ = fs::remove_dir_all(&parent);
}

const MOCK_DAP_PY: &str = r#"
import json, os, sys

def read_msg():
    cl = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        s = line.rstrip(b"\r\n")
        if not s:
            break
        if b":" in s:
            k, v = s.split(b":", 1)
            if k.strip().lower() == b"content-length":
                cl = int(v.strip())
    if cl is None:
        return None
    body = sys.stdin.buffer.read(cl)
    return json.loads(body.decode("utf-8")) if len(body) == cl else None

seq = 0
def write_msg(obj):
    global seq
    seq += 1
    obj.setdefault("seq", seq)
    data = json.dumps(obj).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii"))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()

def respond(req, body=None, success=True):
    m = {"type": "response", "request_seq": req["seq"], "success": success, "command": req["command"]}
    if body is not None:
        m["body"] = body
    write_msg(m)

def emit(event, body=None):
    m = {"type": "event", "event": event}
    if body is not None:
        m["body"] = body
    write_msg(m)

def main():
    src = os.environ.get("MOCK_DAP_SOURCE", "main.rs")
    line = 4
    func = "main"
    bps = []
    while True:
        msg = read_msg()
        if msg is None:
            break
        cmd = msg.get("command")
        args = msg.get("arguments") or {}
        if cmd == "initialize":
            respond(msg, {"supportsConfigurationDoneRequest": True})
            emit("initialized")
        elif cmd == "launch":
            respond(msg, {})
        elif cmd == "setBreakpoints":
            bps = [b["line"] for b in args.get("breakpoints", [])]
            if bps:
                line = bps[0]
            respond(msg, {"breakpoints": [{"id": i+1, "verified": True, "line": l} for i, l in enumerate(bps)]})
        elif cmd == "configurationDone":
            respond(msg, {})
            emit("output", {"category": "stdout", "output": "mock target started\n"})
            emit("stopped", {"reason": "breakpoint", "threadId": 1, "source": {"path": src}, "line": line, "column": 1})
        elif cmd == "stackTrace":
            respond(msg, {"stackFrames": [{"id": 100, "name": func, "source": {"path": src}, "line": line, "column": 1}]})
        elif cmd == "scopes":
            respond(msg, {"scopes": [{"name": "Locals", "variablesReference": 200, "expensive": False}]})
        elif cmd == "variables":
            respond(msg, {"variables": [{"name": "counter", "value": "42", "type": "i32", "variablesReference": 0}]})
        elif cmd == "evaluate":
            expr = args.get("expression", "")
            respond(msg, {"result": f"eval({expr})=42", "type": "String", "variablesReference": 0})
        elif cmd == "next":
            line += 1
            respond(msg, {})
            emit("stopped", {"reason": "step", "threadId": 1, "source": {"path": src}, "line": line, "column": 1})
        elif cmd == "stepIn":
            line = 2
            func = "helper"
            respond(msg, {})
            emit("stopped", {"reason": "step", "threadId": 1, "source": {"path": src}, "line": line, "column": 1})
        elif cmd == "disconnect":
            respond(msg, {})
            emit("exited", {"exitCode": 0})
            emit("terminated")
            break
        else:
            respond(msg, {})

if __name__ == "__main__":
    main()
"#;

fn write_mock_dap_launcher(dir: &Path, src_path: &Path) -> (String, Vec<String>) {
    let py_script = dir.join("mock_dap.py");
    fs::write(&py_script, MOCK_DAP_PY).expect("write mock dap py");
    #[cfg(windows)]
    {
        let cmd_path = dir.join("mock_dap.cmd");
        fs::write(
            &cmd_path,
            format!(
                "@echo off\r\nset MOCK_DAP_SOURCE={}\r\npython \"{}\" %*\r\n",
                src_path.display(),
                py_script.display()
            ),
        )
        .expect("write cmd launcher");
        (cmd_path.to_string_lossy().into_owned(), Vec::new())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let sh_path = dir.join("mock_dap.sh");
        fs::write(
            &sh_path,
            format!(
                "#!/bin/sh\nexport MOCK_DAP_SOURCE=\"{}\"\nexec python3 \"{}\" \"$@\"\n",
                src_path.display(),
                py_script.display()
            ),
        )
        .expect("write sh launcher");
        let mut perms = fs::metadata(&sh_path).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&sh_path, perms).expect("chmod");
        (sh_path.to_string_lossy().into_owned(), Vec::new())
    }
}

fn pump_until(
    renderer: &mut Offscreen,
    ctx: &mut Context,
    app: &mut WorkbenchApp,
    desc: &str,
    mut pred: impl FnMut(&WorkbenchApp) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !pred(app) {
        app.poll_background_updates();
        let _ = ctx.frame(renderer, app);
        if pred(app) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for: {desc}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn mock_dap_full_debug_lifecycle_e2e() {
    let ws = make_temp_dir("rscode-m8-dap-e2e");
    let src_path = ws.join("main.rs");
    fs::write(
        &src_path,
        "fn helper() -> i32 {\n    let counter = 42;\n    counter\n}\nfn main() {\n    let _ = helper();\n}\n",
    )
    .expect("write main.rs");

    let (adapter_program, adapter_args) = write_mock_dap_launcher(&ws, &src_path);
    let vscode_dir = ws.join(".vscode");
    fs::create_dir_all(&vscode_dir).expect("mkdir .vscode");
    fs::write(
        vscode_dir.join("launch.json"),
        serde_json::json!({
            "version": "0.2.0",
            "configurations": [{
                "name": "Mock Rust Debug",
                "type": "lldb",
                "request": "launch",
                "program": "${workspaceFolder}/target/debug/app"
            }]
        })
        .to_string(),
    )
    .expect("write launch.json");

    let (mut renderer, mut ctx, mut app) = new_harness(ws.clone());
    assert!(app.open_file(Path::new("main.rs"), false));
    app.goto_line_in_active_tab(5, Some(1));

    // Toggle Debug sidebar (Cmd/Ctrl+Shift+D) and await async launch.json load.
    app.execute_command(CommandId::VIEW_DEBUG);
    assert_eq!(app.activity_view, ActivityView::Debug);
    pump_until(&mut renderer, &mut ctx, &mut app, "async launch.json load", |a| {
        a.debug_state().launch_configs.len() == 1
    });

    // Override selected config to point directly at our cross-platform mock DAP server.
    app.debug_state_mut().launch_configs = vec![DapLaunchConfig {
        name: "Mock DAP".to_owned(),
        adapter_program,
        adapter_args,
        request: DapRequestKind::Launch,
        launch_arguments: serde_json::json!({ "type": "mock" }),
    }];
    app.attach_dap_supervisor(DapSupervisor::new(ws.clone(), Box::new(|| {})));

    // F9 -> toggle breakpoint on line 5.
    app.execute_command(CommandId::TOGGLE_BREAKPOINT);
    assert!(
        app.debug_state()
            .breakpoints_for_path(Path::new("main.rs"))
            .is_some_and(|s| s.contains(&5))
    );

    // F5 -> launch session, await Stopped at line 5 + Call Stack + Variables + stdout Output.
    app.execute_command(CommandId::DEBUG_START_CONTINUE);
    assert!(app.when_context().contains(WhenContext::DEBUG_IN_PROGRESS));
    assert_eq!(app.panel_tab, PanelTab::DebugConsole);

    pump_until(&mut renderer, &mut ctx, &mut app, "stopped with stack & vars", |a| {
        let d = a.debug_state();
        d.status == DebugSessionStatus::Stopped
            && d.stopped_line_for_path(Path::new("main.rs")) == Some(5)
            && !d.call_stack.is_empty()
            && d.variables_by_ref
                .values()
                .flatten()
                .any(|v| v.name == "counter" && v.value == "42")
            && d.console_output
                .iter()
                .any(|l| l.kind == DebugOutputKind::Stdout && l.text.contains("mock target started"))
    });

    // DEBUG CONSOLE REPL evaluate.
    app.debug_evaluate_console("counter".to_owned());
    pump_until(&mut renderer, &mut ctx, &mut app, "REPL evaluate result", |a| {
        a.debug_state()
            .console_output
            .iter()
            .any(|l| l.kind == DebugOutputKind::EvalResult && l.text == "eval(counter)=42")
    });

    // F10 -> step over moves stopped line from 5 to 6.
    app.execute_command(CommandId::DEBUG_STEP_OVER);
    pump_until(&mut renderer, &mut ctx, &mut app, "step over to line 6", |a| {
        a.debug_state().status == DebugSessionStatus::Stopped
            && a.debug_state().stopped_line_for_path(Path::new("main.rs")) == Some(6)
    });

    // F11 -> step into jumps to helper() on line 2.
    app.execute_command(CommandId::DEBUG_STEP_INTO);
    pump_until(&mut renderer, &mut ctx, &mut app, "step into helper line 2", |a| {
        let d = a.debug_state();
        d.status == DebugSessionStatus::Stopped
            && d.stopped_line_for_path(Path::new("main.rs")) == Some(2)
            && d.call_stack.first().is_some_and(|f| f.name == "helper")
    });

    // Shift+F5 -> stop & clean exit.
    app.execute_command(CommandId::DEBUG_STOP);
    assert_eq!(app.debug_state().status, DebugSessionStatus::Idle);
    assert!(!app.when_context().contains(WhenContext::DEBUG_IN_PROGRESS));
    assert!(app.debug_state().stopped_location.is_none());
    assert!(app.debug_state().call_stack.is_empty());

    let _ = fs::remove_dir_all(&ws);
}
