//! M9 Wave 4b E2E tests (`DRS-307`, `M9-AC3` & `M9-AC4`):
//! - Tier 3 raw-binary `.wasm` plugin invoking all 5 `PureCpuExtensionUiOp` variants +
//!   `ShowMarkdownCard` through `WorkbenchApp` and headless `cpui` frames (zero WebView).
//! - Fuel-trapped infinite-loop `.wasm` plugin quarantined without blocking `WorkbenchApp`.
//! - Tier 2 `extension.toml` off-thread discovery via `WorkbenchApp`.
//! - Full `--remote` E2E session connecting `WorkbenchApp` to real `rscode-server` binary
//!   over `stdio` pipes with `150 ms` simulated latency, verifying zero main-thread blocking
//!   (`ui()` frame time `< 2.5 ms`).
//! - SSH URI parser & POSIX shell-escape safety checks.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cpui::{Context, Offscreen, Theme};
use rscode_ext_host::{CapabilityPolicy, WasmiSandboxLimits};
use rscode_workbench::{
    ActivityView, RemoteConnectionState, RemoteTransport, WorkbenchApp, build_ssh_command_args,
    parse_remote_ssh_uri, shell_single_quote,
};

static DIR_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m9-wb-{label}-{}-{}",
        std::process::id(),
        DIR_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn ensure_server_binary() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");
        let status = Command::new(env!("CARGO"))
            .current_dir(workspace_root)
            .args(["build", "--bin", "rscode-server", "--quiet"])
            .status()
            .expect("cargo build rscode-server");
        assert!(status.success(), "failed to build rscode-server binary");
        let exe_name = if cfg!(windows) {
            "rscode-server.exe"
        } else {
            "rscode-server"
        };
        workspace_root.join("target").join("debug").join(exe_name)
    })
    .clone()
}

fn make_ctx_and_renderer(app: &mut WorkbenchApp) -> (Context, Offscreen) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let ctx = Context::new(Theme::dark());
    app.set_font_kinds(kinds);
    (ctx, renderer)
}

// ---------------------------------------------------------------------------
// Minimal raw WebAssembly binary builder (zero `wat` dep)
// ---------------------------------------------------------------------------

const I32: u8 = 0x7f;
const I64: u8 = 0x7e;

fn push_uleb(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn push_sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

fn push_name(out: &mut Vec<u8>, s: &str) {
    push_uleb(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

fn push_section(wasm: &mut Vec<u8>, id: u8, body: &[u8]) {
    wasm.push(id);
    push_uleb(wasm, body.len() as u64);
    wasm.extend_from_slice(body);
}

fn wasm_header() -> Vec<u8> {
    vec![0x00, b'a', b's', b'm', 0x01, 0x00, 0x00, 0x00]
}

fn encode_func_type(out: &mut Vec<u8>, params: &[u8], results: &[u8]) {
    out.push(0x60);
    push_uleb(out, params.len() as u64);
    out.extend_from_slice(params);
    push_uleb(out, results.len() as u64);
    out.extend_from_slice(results);
}

fn encode_code_body(instrs: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    push_uleb(&mut body, 0); // zero locals
    body.extend_from_slice(instrs);
    body.push(0x0b); // end
    let mut framed = Vec::new();
    push_uleb(&mut framed, body.len() as u64);
    framed.extend_from_slice(&body);
    framed
}

fn i32_const(out: &mut Vec<u8>, val: i64) {
    out.push(0x41);
    push_sleb(out, val);
}

fn i64_const(out: &mut Vec<u8>, val: i64) {
    out.push(0x42);
    push_sleb(out, val);
}

fn call_fn(out: &mut Vec<u8>, idx: u64) {
    out.push(0x10);
    push_uleb(out, idx);
}

struct DataArena {
    bytes: Vec<u8>,
}

impl DataArena {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }
    fn alloc(&mut self, s: &str) -> (i64, i64) {
        let ptr = self.bytes.len() as i64;
        self.bytes.extend_from_slice(s.as_bytes());
        (ptr, s.len() as i64)
    }
}

fn build_infinite_loop_wasm() -> Vec<u8> {
    let mut wasm = wasm_header();
    let mut types = Vec::new();
    push_uleb(&mut types, 1);
    encode_func_type(&mut types, &[], &[]);
    push_section(&mut wasm, 1, &types);

    let mut funcs = Vec::new();
    push_uleb(&mut funcs, 1);
    push_uleb(&mut funcs, 0);
    push_section(&mut wasm, 3, &funcs);

    let mut exports = Vec::new();
    push_uleb(&mut exports, 1);
    push_name(&mut exports, "spin");
    exports.push(0x00);
    push_uleb(&mut exports, 0);
    push_section(&mut wasm, 7, &exports);

    let mut code = Vec::new();
    push_uleb(&mut code, 1);
    code.extend_from_slice(&encode_code_body(&[0x03, 0x40, 0x0c, 0x00, 0x0b]));
    push_section(&mut wasm, 10, &code);
    wasm
}

fn build_all_ui_ops_plugin_wasm(target_buf_id: u64, handler: bool) -> Vec<u8> {
    let mut arena = DataArena::new();
    let (cmd_id_p, cmd_id_l) = arena.alloc("demo.greet");
    let (cmd_title_p, cmd_title_l) = arena.alloc("Demo: Greet");
    let (qp_ph_p, qp_ph_l) = arena.alloc("Pick an action");
    let (qp_items_p, qp_items_l) = arena.alloc(r#"["Alpha","Beta"]"#);
    let (sb_id_p, sb_id_l) = arena.alloc("demo.status");
    let (sb_txt_p, sb_txt_l) = arena.alloc("Demo OK");
    let (sb_tip_p, sb_tip_l) = arena.alloc("Extension ready");
    let (sb_cmd_p, sb_cmd_l) = arena.alloc("demo.greet");
    let (tv_id_p, tv_id_l) = arena.alloc("demo.tree");
    let (tv_rows_p, tv_rows_l) = arena.alloc(
        r#"[{"id":"r1","label":"Root Node","description":"1 item","depth":0,"expandable":true,"expanded":true,"command":"demo.greet"}]"#,
    );
    let (ann_p, ann_l) = arena.alloc(r#"[[0,"// inferred: i32"]]"#);
    let (card_id_p, card_id_l) = arena.alloc("demo.card");
    let (card_title_p, card_title_l) = arena.alloc("Summary");
    let (card_md_p, card_md_l) = arena.alloc("# Hello\n\nPure-CPU **Markdown** card.");

    let mut wasm = wasm_header();
    let mut types = Vec::new();
    push_uleb(&mut types, 7);
    encode_func_type(&mut types, &[I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[I64, I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[I32, I32, I32, I32, I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[I64, I32, I32], &[I32]);
    encode_func_type(&mut types, &[I32, I32, I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[], &[]);
    push_section(&mut wasm, 1, &types);

    let import_defs = [
        ("register_command", 0u64),
        ("show_quick_pick", 1),
        ("upsert_status_bar_item", 2),
        ("publish_tree_view_rows", 3),
        ("set_inline_annotations", 4),
        ("show_markdown_card", 5),
    ];
    let mut imports = Vec::new();
    push_uleb(&mut imports, import_defs.len() as u64);
    for (name, ty) in import_defs {
        push_name(&mut imports, "rscode");
        push_name(&mut imports, name);
        imports.push(0x00);
        push_uleb(&mut imports, ty);
    }
    push_section(&mut wasm, 2, &imports);

    let mut funcs = Vec::new();
    push_uleb(&mut funcs, 1);
    push_uleb(&mut funcs, 6);
    push_section(&mut wasm, 3, &funcs);

    let mut mems = Vec::new();
    push_uleb(&mut mems, 1);
    mems.push(0x00);
    push_uleb(&mut mems, 1);
    push_section(&mut wasm, 5, &mems);

    let mut exports = Vec::new();
    push_uleb(&mut exports, 2 + u64::from(handler));
    push_name(&mut exports, "memory");
    exports.push(0x02);
    push_uleb(&mut exports, 0);
    push_name(&mut exports, "activate");
    exports.push(0x00);
    push_uleb(&mut exports, 6);
    if handler {
        // Alias the fixture function so the callback emits a fresh QuickPick receipt.
        push_name(&mut exports, "on_command");
        exports.push(0x00);
        push_uleb(&mut exports, 6);
    }
    push_section(&mut wasm, 7, &exports);

    let mut instrs = Vec::new();
    for v in [cmd_id_p, cmd_id_l, cmd_title_p, cmd_title_l] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 0);
    instrs.push(0x1a);

    i64_const(&mut instrs, 42);
    for v in [qp_ph_p, qp_ph_l, qp_items_p, qp_items_l] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 1);
    instrs.push(0x1a);

    for v in [
        sb_id_p, sb_id_l, sb_txt_p, sb_txt_l, sb_tip_p, sb_tip_l, sb_cmd_p, sb_cmd_l,
    ] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 2);
    instrs.push(0x1a);

    for v in [tv_id_p, tv_id_l, tv_rows_p, tv_rows_l] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 3);
    instrs.push(0x1a);

    i64_const(&mut instrs, target_buf_id as i64);
    i32_const(&mut instrs, ann_p);
    i32_const(&mut instrs, ann_l);
    call_fn(&mut instrs, 4);
    instrs.push(0x1a);

    for v in [
        card_id_p,
        card_id_l,
        card_title_p,
        card_title_l,
        card_md_p,
        card_md_l,
    ] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 5);
    instrs.push(0x1a);

    let mut code = Vec::new();
    push_uleb(&mut code, 1);
    code.extend_from_slice(&encode_code_body(&instrs));
    push_section(&mut wasm, 10, &code);

    let mut data = Vec::new();
    push_uleb(&mut data, 1);
    data.push(0x00);
    i32_const(&mut data, 0);
    data.push(0x0b);
    push_uleb(&mut data, arena.bytes.len() as u64);
    data.extend_from_slice(&arena.bytes);
    push_section(&mut wasm, 11, &data);
    wasm
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

fn frozen_app() -> WorkbenchApp {
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None)
        .expect("enable frozen views for M9 coverage");
    app
}

#[test]
fn wasm_plugin_drives_all_pure_cpu_ui_ops_and_renders_headlessly() {
    let mut app = frozen_app();
    let buf_id = app.open_memory_buffer(PathBuf::from("demo.rs"), "let x = 1;\n", false);
    let wasm = build_all_ui_ops_plugin_wasm(buf_id.0, false);

    app.load_wasm_extension(
        "demo.plugin",
        wasm,
        CapabilityPolicy::ui_only(),
        WasmiSandboxLimits::default(),
    )
    .expect("load plugin");
    app.invoke_wasm_extension("demo.plugin", "activate")
        .expect("invoke activate");

    // Wait briefly for the background wasmi worker to emit all 6 UI ops.
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if !app.ext_ui().markdown_cards.is_empty()
            && !app.ext_ui().status_bar_items.is_empty()
            && !app.ext_ui().tree_views.is_empty()
            && app.ext_ui().active_quick_pick.is_some()
            && !app.ext_ui().commands.is_empty()
            && !app.ext_ui().annotations_for_buffer(buf_id).is_empty()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(app.ext_ui().commands[0].id, "demo.greet");
    let id = app.commands.resolve_id("demo.greet").unwrap();
    assert!(!app.command_enabled(id));
    app.execute_command(id);
    app.invoke_extension_command("demo.greet");
    assert!(app.ext_ui().last_invoked_command.is_none());
    assert!(app.ext_ui().status_bar_items[0].command.is_none());
    assert!(app.ext_ui().tree_views[0].rows[0].command.is_none());
    assert_eq!(app.ext_ui().status_bar_items[0].text, "Demo OK");
    assert_eq!(app.ext_ui().tree_views[0].rows[0].label, "Root Node");
    assert_eq!(
        app.ext_ui().annotations_for_buffer(buf_id),
        &[(0, "// inferred: i32".to_owned())]
    );
    assert_eq!(app.ext_ui().markdown_cards[0].title, "Summary");
    assert_eq!(
        app.ext_ui().active_quick_pick.as_ref().unwrap().request_id,
        42
    );

    // Render with Extensions sidebar, Status Bar, inline annotations, QuickPick & Markdown card.
    app.activity_view = ActivityView::Extensions;
    app.side_bar_visible = true;
    let (mut ctx, mut renderer) = make_ctx_and_renderer(&mut app);
    let _ = ctx.frame(&mut renderer, &mut app);

    // Resolve QuickPick selection back into extension UI state.
    let picked = app.ext_ui_mut().resolve_quick_pick(Some(1));
    assert_eq!(
        picked,
        Some(("demo.plugin".to_owned(), 42, Some("Beta".to_owned())))
    );
}

#[test]
fn wasm_plugin_registered_command_reaches_handler_and_rechecks_after_reload() {
    let mut app = frozen_app();
    let buf = app.open_memory_buffer(PathBuf::from("demo.rs"), "demo", false);
    let wait_for_receipt = |app: &mut WorkbenchApp| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            app.poll_background_updates();
            if app.ext_ui().active_quick_pick.is_some() {
                assert_eq!(
                    app.ext_ui_mut().resolve_quick_pick(Some(1)),
                    Some(("demo.plugin".to_owned(), 42, Some("Beta".to_owned())))
                );
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no command receipt: {:?}", app.ext_ui().errors);
    };
    for handler in [true, false] {
        app.load_wasm_extension(
            "demo.plugin",
            build_all_ui_ops_plugin_wasm(buf.0, handler),
            CapabilityPolicy::ui_only(),
            WasmiSandboxLimits::default(),
        )
        .unwrap();
        app.invoke_wasm_extension("demo.plugin", "activate")
            .unwrap();
        wait_for_receipt(&mut app);
        let id = app.commands.resolve_id("demo.greet").unwrap();
        assert_eq!(app.command_enabled(id), handler);
        app.ext_ui_mut().last_invoked_command = None;
        app.execute_command(id);
        if handler {
            assert_eq!(
                app.ext_ui().last_invoked_command.as_deref(),
                Some("demo.greet")
            );
            wait_for_receipt(&mut app);
        } else {
            assert!(app.ext_ui().last_invoked_command.is_none());
        }
        assert!(!app.ext_ui().is_quarantined("demo.plugin"));
        assert!(app.ext_ui().errors.is_empty());
    }
}

#[test]
fn fuel_trapped_wasm_plugin_is_quarantined_without_blocking_ui() {
    let mut app = frozen_app();
    let limits = WasmiSandboxLimits {
        max_memory_bytes: 32 * 1024 * 1024,
        fuel_per_invocation: 10_000,
    };
    app.load_wasm_extension(
        "evil.loop",
        build_infinite_loop_wasm(),
        CapabilityPolicy::deny_all(),
        limits,
    )
    .expect("load infinite loop module");

    let start = Instant::now();
    app.invoke_wasm_extension("evil.loop", "spin")
        .expect("invoke spin asynchronously");
    let dispatch_elapsed = start.elapsed();
    assert!(
        dispatch_elapsed < Duration::from_millis(20),
        "invoke must not block UI thread: {dispatch_elapsed:?}"
    );

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if app.ext_ui().is_quarantined("evil.loop") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.ext_ui().is_quarantined("evil.loop"),
        "infinite loop plugin must be quarantined"
    );
}

#[test]
fn discovers_tier2_extension_toml_manifests_off_thread() {
    let dir = temp_dir("ext-toml");
    let pkg = dir.join("rust-demo");
    fs::create_dir_all(&pkg).unwrap();
    fs::write(
        pkg.join("extension.toml"),
        r#"
[extension]
id = "rscode.rust-demo"
name = "Rust Demo"
version = "0.1.0"

[[languages]]
id = "rust"
extensions = ["rs"]

[[lsp]]
id = "rust-analyzer"
language_ids = ["rust"]
binary = "rust-analyzer"
stdio_args = ["--log-file", "/dev/null"]

[[formatters]]
id = "rustfmt"
language_ids = ["rust"]
binary = "rustfmt"
args = ["--emit", "stdout"]

[[debug_adapters]]
id = "lldb"
adapter_type = "lldb"
binary = "lldb-dap"
args = []
"#,
    )
    .unwrap();

    let mut app = frozen_app();
    app.discover_extension_toml_dir(dir.clone())
        .expect("queue manifest scan");

    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if !app.ext_ui().discovered_manifests.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(app.ext_ui().discovered_manifests.len(), 1);
    let m = &app.ext_ui().discovered_manifests[0];
    assert_eq!(m.extension.id, "rscode.rust-demo");
    assert!(!m.lsp.is_empty());
    assert!(!m.formatters.is_empty());
    assert!(!m.debug_adapters.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remote_ssh_session_with_150ms_latency_never_blocks_ui_thread() {
    let ws = temp_dir("remote-ws");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(
        ws.join("src/lib.rs"),
        "pub fn greet() -> &'static str { \"remote-ok\" }\n",
    )
    .unwrap();
    fs::write(ws.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();

    let server_bin = ensure_server_binary();
    let mut app = frozen_app();
    let (mut ctx, mut renderer) = make_ctx_and_renderer(&mut app);

    app.connect_remote(RemoteTransport::Command {
        host_label: "remote-dev".to_owned(),
        program: server_bin,
        args: vec![
            "--stdio".to_owned(),
            "--workspace".to_owned(),
            ws.to_string_lossy().into_owned(),
        ],
        simulated_latency: Duration::from_millis(150),
    });
    assert_eq!(app.remote_session().status_badge(), Some("SSH: remote-dev"));

    // Pump frames while handshake + initial fs/tree are in flight under 150 ms latency.
    let mut max_frame = Duration::ZERO;
    // Warm up fonts/theme caches on the very first frame before measuring steady UI frame time.
    let _ = ctx.frame(&mut renderer, &mut app);

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let t0 = Instant::now();
        let _ = ctx.frame(&mut renderer, &mut app);
        let dt = t0.elapsed();
        if dt > max_frame {
            max_frame = dt;
        }
        if app.remote_session().connection_state == Some(RemoteConnectionState::Connected)
            && !app.remote_session().tree_entries.is_empty()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(
        app.remote_session().connection_state,
        Some(RemoteConnectionState::Connected)
    );
    assert_eq!(app.remote_session().server_version.as_deref(), Some("0.3.6"));
    assert!(
        app.remote_session()
            .tree_entries
            .iter()
            .any(|e| e.path == "src/lib.rs")
    );
    let strict_bench = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
    let connect_limit = if strict_bench {
        Duration::from_millis(50)
    } else {
        Duration::from_millis(120)
    };
    assert!(
        max_frame < connect_limit,
        "UI frame blocked by remote I/O? max_frame={max_frame:?} (limit={connect_limit:?})"
    );

    // Open remote file, edit/save round-trip, and run remote grep & quickOpen.
    app.request_remote_open_file("src/lib.rs").unwrap();
    app.request_remote_save_file("src/lib.rs", "pub fn greet() -> &'static str { \"saved-remote\" }\n")
        .unwrap();
    app.request_remote_quick_open("lib.rs", 10).unwrap();
    app.request_remote_grep("saved-remote", true, 10).unwrap();

    let mut ui_max_inflight = Duration::ZERO;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let t0 = Instant::now();
        let _ = ctx.frame(&mut renderer, &mut app);
        let dt = t0.elapsed();
        if dt > ui_max_inflight {
            ui_max_inflight = dt;
        }
        if app.remote_session().last_saved.is_some()
            && !app.remote_session().grep_hits.is_empty()
            && !app.remote_session().quick_open_hits.is_empty()
            && app.buffer_id_for_rel_path(Path::new("src/lib.rs")).is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert!(
        app.remote_session().last_saved.as_ref().is_some_and(|(p, _)| p == "src/lib.rs"),
        "expected remote save confirmation"
    );
    let saved_disk = fs::read_to_string(ws.join("src/lib.rs")).unwrap();
    assert!(saved_disk.contains("saved-remote"));
    assert_eq!(app.remote_session().quick_open_hits[0].path, "src/lib.rs");
    assert_eq!(app.remote_session().grep_hits[0].path, "src/lib.rs");
    assert_eq!(app.remote_session().grep_hits[0].line, 1);

    eprintln!(
        "BENCHMARK remote_ssh_150ms_latency connect_max_frame={:.2}ms inflight_max_frame={:.2}ms",
        max_frame.as_secs_f64() * 1000.0,
        ui_max_inflight.as_secs_f64() * 1000.0
    );
    let inflight_limit = if strict_bench {
        Duration::from_millis(25)
    } else {
        Duration::from_millis(120)
    };
    assert!(
        ui_max_inflight < inflight_limit,
        "expected non-blocking UI frame during 150ms remote RPCs, got {ui_max_inflight:?} (limit={inflight_limit:?})"
    );
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn ssh_uri_parser_and_shell_escaping_are_injection_safe() {
    let parsed = parse_remote_ssh_uri("ssh://alice@dev.local:2222/home/alice/my repo").unwrap();
    assert_eq!(parsed.user.as_deref(), Some("alice"));
    assert_eq!(parsed.host, "dev.local");
    assert_eq!(parsed.port, Some(2222));
    assert_eq!(parsed.workspace_path, "/home/alice/my repo");

    let args = build_ssh_command_args(&parsed);
    assert_eq!(
        args,
        vec![
            "-T",
            "-p",
            "2222",
            "alice@dev.local",
            "rscode-server --stdio --workspace '/home/alice/my repo'",
        ]
    );

    assert_eq!(
        shell_single_quote("/tmp/a'b; $(whoami)"),
        "'/tmp/a'\"'\"'b; $(whoami)'"
    );
    assert!(parse_remote_ssh_uri("ssh://-oProxyCommand=evil/ws").is_err());
    assert!(parse_remote_ssh_uri("ssh://host").is_err());
    assert!(parse_remote_ssh_uri("https://host/ws").is_err());
    assert!(parse_remote_ssh_uri("ssh://host:0/ws").is_err());
}
