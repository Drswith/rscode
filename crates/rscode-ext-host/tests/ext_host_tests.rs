//! End-to-end tests for Tier 2 `extension.toml` toolchain bridge (`M9-AC1`)
//! and Tier 3 pure-Rust `wasmi` capability sandbox (`M9-AC2`).
//!
//! All WebAssembly fixtures are assembled directly as raw binary `.wasm` bytes
//! so production builds never need the `wat` text parser.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rscode_core::BufferId;
use rscode_dap::DapRequestKind;
use rscode_ext_host::{
    BufferEditProposal, CapabilityPolicy, ExtHostError, ExtensionHostEvent,
    ExtensionHostSupervisor, ExtensionTreeRow, MarkdownCard, PureCpuExtensionUiOp,
    WasmiPluginRuntime, WasmiSandboxLimits, discover_binary, discover_extension_manifests,
    parse_extension_manifest, strip_windows_verbatim_prefix, validate_download_url,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("rscode-ext-host-{label}-{pid}-{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Minimal raw WebAssembly binary builder (no `wat` crate required)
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

fn encode_code_body(locals: &[(u32, u8)], instrs: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    push_uleb(&mut body, locals.len() as u64);
    for (count, ty) in locals {
        push_uleb(&mut body, u64::from(*count));
        body.push(*ty);
    }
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

/// Builds `(module (func (export "spin") (loop (br 0))))`.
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
    // loop (void); br 0; end
    code.extend_from_slice(&encode_code_body(&[], &[0x03, 0x40, 0x0c, 0x00, 0x0b]));
    push_section(&mut wasm, 10, &code);
    wasm
}

/// Builds a module with `min_pages` initial memory that exports `bomb()`,
/// calling `memory.grow(grow_pages)` and trapping only if the host allows it
/// (with `trap_on_grow_failure(true)` the host traps immediately on denial).
fn build_memory_bomb_wasm(min_pages: u64, grow_pages: i64) -> Vec<u8> {
    let mut wasm = wasm_header();
    let mut types = Vec::new();
    push_uleb(&mut types, 1);
    encode_func_type(&mut types, &[], &[]);
    push_section(&mut wasm, 1, &types);

    let mut funcs = Vec::new();
    push_uleb(&mut funcs, 1);
    push_uleb(&mut funcs, 0);
    push_section(&mut wasm, 3, &funcs);

    let mut mems = Vec::new();
    push_uleb(&mut mems, 1);
    mems.push(0x00);
    push_uleb(&mut mems, min_pages);
    push_section(&mut wasm, 5, &mems);

    let mut exports = Vec::new();
    push_uleb(&mut exports, 2);
    push_name(&mut exports, "memory");
    exports.push(0x02);
    push_uleb(&mut exports, 0);
    push_name(&mut exports, "bomb");
    exports.push(0x00);
    push_uleb(&mut exports, 0);
    push_section(&mut wasm, 7, &exports);

    let mut instrs = Vec::new();
    i32_const(&mut instrs, grow_pages);
    instrs.push(0x40); // memory.grow
    instrs.push(0x00);
    instrs.push(0x1a); // drop

    let mut code = Vec::new();
    push_uleb(&mut code, 1);
    code.extend_from_slice(&encode_code_body(&[], &instrs));
    push_section(&mut wasm, 10, &code);
    wasm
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

/// Builds a plugin that invokes `rscode.read_workspace_file(path, out_buf, 1024)`.
/// If the host returns `< 0`, it emits `unreachable`? No — we keep it returning
/// cleanly and also call `show_markdown_card` on success so we can observe both
/// allowed reads and capability denials cleanly.
fn build_fs_read_plugin_wasm(target_path: &str) -> Vec<u8> {
    let mut arena = DataArena::new();
    let (path_ptr, path_len) = arena.alloc(target_path);
    let (card_id_ptr, card_id_len) = arena.alloc("fs-read-card");
    let (title_ptr, title_len) = arena.alloc("Read Result");
    let out_buf_ptr: i64 = 1024;
    let out_buf_cap: i64 = 1024;

    let mut wasm = wasm_header();
    // Types:
    // 0: (i32,i32,i32,i32) -> i32   (read_workspace_file)
    // 1: (i32,i32,i32,i32,i32,i32) -> i32 (show_markdown_card)
    // 2: () -> ()                   (run)
    let mut types = Vec::new();
    push_uleb(&mut types, 3);
    encode_func_type(&mut types, &[I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[I32, I32, I32, I32, I32, I32], &[I32]);
    encode_func_type(&mut types, &[], &[]);
    push_section(&mut wasm, 1, &types);

    // Imports
    let mut imports = Vec::new();
    push_uleb(&mut imports, 2);
    push_name(&mut imports, "rscode");
    push_name(&mut imports, "read_workspace_file");
    imports.push(0x00);
    push_uleb(&mut imports, 0);
    push_name(&mut imports, "rscode");
    push_name(&mut imports, "show_markdown_card");
    imports.push(0x00);
    push_uleb(&mut imports, 1);
    push_section(&mut wasm, 2, &imports);

    // Func 2 = run
    let mut funcs = Vec::new();
    push_uleb(&mut funcs, 1);
    push_uleb(&mut funcs, 2);
    push_section(&mut wasm, 3, &funcs);

    // Memory: 1 page
    let mut mems = Vec::new();
    push_uleb(&mut mems, 1);
    mems.push(0x00);
    push_uleb(&mut mems, 1);
    push_section(&mut wasm, 5, &mems);

    // Exports: memory + run
    let mut exports = Vec::new();
    push_uleb(&mut exports, 2);
    push_name(&mut exports, "memory");
    exports.push(0x02);
    push_uleb(&mut exports, 0);
    push_name(&mut exports, "run");
    exports.push(0x00);
    push_uleb(&mut exports, 2);
    push_section(&mut wasm, 7, &exports);

    // Code for `run`: local 0 (i32) = bytes read
    let mut instrs = Vec::new();
    i32_const(&mut instrs, path_ptr);
    i32_const(&mut instrs, path_len);
    i32_const(&mut instrs, out_buf_ptr);
    i32_const(&mut instrs, out_buf_cap);
    call_fn(&mut instrs, 0);
    instrs.extend_from_slice(&[0x21, 0x00]); // local.set 0
    // if local.get 0 >= 0 (i.e. not < 0)
    instrs.extend_from_slice(&[0x20, 0x00]);
    i32_const(&mut instrs, 0);
    instrs.push(0x4e); // i32.ge_s
    instrs.extend_from_slice(&[0x04, 0x40]); // if
    i32_const(&mut instrs, card_id_ptr);
    i32_const(&mut instrs, card_id_len);
    i32_const(&mut instrs, title_ptr);
    i32_const(&mut instrs, title_len);
    i32_const(&mut instrs, out_buf_ptr);
    instrs.extend_from_slice(&[0x20, 0x00]); // len = bytes read
    call_fn(&mut instrs, 1);
    instrs.push(0x1a); // drop
    instrs.push(0x0b); // end if

    let mut code = Vec::new();
    push_uleb(&mut code, 1);
    code.extend_from_slice(&encode_code_body(&[(1, I32)], &instrs));
    push_section(&mut wasm, 10, &code);

    // Data segment at offset 0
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

/// Builds a well-behaved plugin exercising all 5 `PureCpuExtensionUiOp` imports,
/// `ShowMarkdownCard`, and `propose_buffer_edit`.
fn build_full_ui_ops_plugin_wasm() -> Vec<u8> {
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
    let (ann_p, ann_l) = arena.alloc(r#"[[3,"// inferred: i32"]]"#);
    let (card_id_p, card_id_l) = arena.alloc("demo.card");
    let (card_title_p, card_title_l) = arena.alloc("Summary");
    let (card_md_p, card_md_l) = arena.alloc("# Hello\n\nPure-CPU **Markdown** card.");
    let (edit_txt_p, edit_txt_l) = arena.alloc("fn main() {}");

    let mut wasm = wasm_header();
    // Types 0..=7
    let mut types = Vec::new();
    push_uleb(&mut types, 8);
    // 0: register_command(i32,i32,i32,i32) -> i32
    encode_func_type(&mut types, &[I32, I32, I32, I32], &[I32]);
    // 1: show_quick_pick(i64,i32,i32,i32,i32) -> i32
    encode_func_type(&mut types, &[I64, I32, I32, I32, I32], &[I32]);
    // 2: upsert_status_bar_item(8xi32) -> i32
    encode_func_type(&mut types, &[I32, I32, I32, I32, I32, I32, I32, I32], &[I32]);
    // 3: publish_tree_view_rows(i32,i32,i32,i32) -> i32
    encode_func_type(&mut types, &[I32, I32, I32, I32], &[I32]);
    // 4: set_inline_annotations(i64,i32,i32) -> i32
    encode_func_type(&mut types, &[I64, I32, I32], &[I32]);
    // 5: show_markdown_card(6xi32) -> i32
    encode_func_type(&mut types, &[I32, I32, I32, I32, I32, I32], &[I32]);
    // 6: propose_buffer_edit(i64,i32,i32,i32,i32) -> i32
    encode_func_type(&mut types, &[I64, I32, I32, I32, I32], &[I32]);
    // 7: run() -> ()
    encode_func_type(&mut types, &[], &[]);
    push_section(&mut wasm, 1, &types);

    let import_defs = [
        ("register_command", 0u64),
        ("show_quick_pick", 1),
        ("upsert_status_bar_item", 2),
        ("publish_tree_view_rows", 3),
        ("set_inline_annotations", 4),
        ("show_markdown_card", 5),
        ("propose_buffer_edit", 6),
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

    // Func 7 = run
    let mut funcs = Vec::new();
    push_uleb(&mut funcs, 1);
    push_uleb(&mut funcs, 7);
    push_section(&mut wasm, 3, &funcs);

    // Memory: 1 page
    let mut mems = Vec::new();
    push_uleb(&mut mems, 1);
    mems.push(0x00);
    push_uleb(&mut mems, 1);
    push_section(&mut wasm, 5, &mems);

    // Exports
    let mut exports = Vec::new();
    push_uleb(&mut exports, 2);
    push_name(&mut exports, "memory");
    exports.push(0x02);
    push_uleb(&mut exports, 0);
    push_name(&mut exports, "activate");
    exports.push(0x00);
    push_uleb(&mut exports, 7);
    push_section(&mut wasm, 7, &exports);

    // Calls inside activate()
    let mut instrs = Vec::new();
    // 0: register_command
    for v in [cmd_id_p, cmd_id_l, cmd_title_p, cmd_title_l] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 0);
    instrs.push(0x1a);
    // 1: show_quick_pick
    i64_const(&mut instrs, 42);
    for v in [qp_ph_p, qp_ph_l, qp_items_p, qp_items_l] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 1);
    instrs.push(0x1a);
    // 2: upsert_status_bar_item
    for v in [
        sb_id_p, sb_id_l, sb_txt_p, sb_txt_l, sb_tip_p, sb_tip_l, sb_cmd_p, sb_cmd_l,
    ] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 2);
    instrs.push(0x1a);
    // 3: publish_tree_view_rows
    for v in [tv_id_p, tv_id_l, tv_rows_p, tv_rows_l] {
        i32_const(&mut instrs, v);
    }
    call_fn(&mut instrs, 3);
    instrs.push(0x1a);
    // 4: set_inline_annotations
    i64_const(&mut instrs, 7);
    i32_const(&mut instrs, ann_p);
    i32_const(&mut instrs, ann_l);
    call_fn(&mut instrs, 4);
    instrs.push(0x1a);
    // 5: show_markdown_card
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
    // 6: propose_buffer_edit
    i64_const(&mut instrs, 7);
    i32_const(&mut instrs, 0);
    i32_const(&mut instrs, 0);
    i32_const(&mut instrs, edit_txt_p);
    i32_const(&mut instrs, edit_txt_l);
    call_fn(&mut instrs, 6);
    instrs.push(0x1a);

    let mut code = Vec::new();
    push_uleb(&mut code, 1);
    code.extend_from_slice(&encode_code_body(&[], &instrs));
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

#[test]
fn traps_infinite_loop_via_fuel_under_50ms_and_quarantines() {
    let wasm = build_infinite_loop_wasm();
    let limits = WasmiSandboxLimits {
        max_memory_bytes: 32 * 1024 * 1024,
        fuel_per_invocation: 10_000,
    };
    let mut runtime =
        WasmiPluginRuntime::load("evil.loop", &wasm, CapabilityPolicy::deny_all(), limits)
            .expect("load infinite loop module");

    let start = Instant::now();
    let err = runtime.call("spin").expect_err("loop must trap");
    let elapsed = start.elapsed();

    assert!(
        matches!(err, ExtHostError::FuelExhausted { .. }),
        "expected FuelExhausted, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_millis(50),
        "fuel trap took too long: {elapsed:?}"
    );
    assert!(runtime.quarantine_reason().is_some());

    // Subsequent calls must be refused because the runtime is quarantined.
    let second = runtime.call("spin").expect_err("must stay quarantined");
    assert!(matches!(second, ExtHostError::PluginQuarantined { .. }));
}

#[test]
fn rejects_memory_grow_and_initial_memory_past_32_mib() {
    let default_limits = WasmiSandboxLimits::default();
    assert_eq!(default_limits.max_memory_bytes, 32 * 1024 * 1024);

    // Case 1: 1 page initial memory attempting memory.grow(600) (~37.5 MiB > 32 MiB).
    let grow_wasm = build_memory_bomb_wasm(1, 600);
    let mut runtime = WasmiPluginRuntime::load(
        "evil.grow",
        &grow_wasm,
        CapabilityPolicy::deny_all(),
        default_limits,
    )
    .expect("1-page module loads");
    let err = runtime
        .call("bomb")
        .expect_err("memory.grow past 32 MiB must fail");
    assert!(
        matches!(err, ExtHostError::MemoryLimitExceeded { .. }),
        "expected MemoryLimitExceeded, got {err:?}"
    );

    // Case 2: initial memory declaration of 513 pages (> 32 MiB) rejected at load.
    let oversized_init = build_memory_bomb_wasm(513, 0);
    let load_err = WasmiPluginRuntime::load(
        "evil.init-mem",
        &oversized_init,
        CapabilityPolicy::deny_all(),
        default_limits,
    )
    .err()
    .expect("513-page initial memory must be rejected");
    assert!(
        matches!(load_err, ExtHostError::MemoryLimitExceeded { .. }),
        "expected MemoryLimitExceeded on load, got {load_err:?}"
    );
}

#[test]
fn capability_policy_denies_escapes_and_allows_workspace_read() {
    let ws = TempDir::new("ws");
    let outside = TempDir::new("outside");
    let inside_file = ws.path().join("hello.md");
    fs::write(&inside_file, "inside workspace").expect("write inside file");
    let secret_file = outside.path().join("secret.txt");
    fs::write(&secret_file, "top secret").expect("write outside file");

    // Default policy denies everything.
    let deny_all = CapabilityPolicy::deny_all();
    assert!(deny_all.check_network("p", "example.com").is_err());
    assert!(deny_all.check_subprocess("p", "sh").is_err());
    assert!(deny_all.check_workspace_read("p", "hello.md").is_err());

    let policy = CapabilityPolicy::default()
        .with_workspace_root(ws.path())
        .allow_workspace_read(true)
        .allow_ui_ops(true);

    // Lexical traversal rejected.
    assert!(
        policy
            .check_workspace_read("p", "../outside/secret.txt")
            .is_err()
    );
    // Absolute path outside workspace rejected.
    assert!(
        policy
            .check_workspace_read("p", &secret_file.to_string_lossy())
            .is_err()
    );

    // Symlink escape rejected (Unix).
    #[cfg(unix)]
    {
        let link = ws.path().join("escape_link.txt");
        std::os::unix::fs::symlink(&secret_file, &link).expect("create escape symlink");
        assert!(
            policy.check_workspace_read("p", "escape_link.txt").is_err(),
            "symlink escaping workspace must be denied"
        );
    }

    // Wasm guest trying to read outside workspace is denied and emits no card.
    let evil_wasm = build_fs_read_plugin_wasm("../outside/secret.txt");
    let mut evil_rt = WasmiPluginRuntime::load(
        "evil.reader",
        &evil_wasm,
        policy.clone(),
        WasmiSandboxLimits::default(),
    )
    .expect("load reader");
    let evil_report = evil_rt.call("run").expect("host returns -1 without trap");
    assert!(evil_report.ui_ops.is_empty());
    assert_eq!(evil_report.capability_denials.len(), 1);
    assert_eq!(evil_report.capability_denials[0].0, "fs.read");

    // Wasm guest reading authorized workspace file succeeds.
    let ok_wasm = build_fs_read_plugin_wasm("hello.md");
    let mut ok_rt = WasmiPluginRuntime::load(
        "ok.reader",
        &ok_wasm,
        policy,
        WasmiSandboxLimits::default(),
    )
    .expect("load authorized reader");
    let ok_report = ok_rt.call("run").expect("authorized read succeeds");
    assert!(ok_report.capability_denials.is_empty());
    assert_eq!(
        ok_report.ui_ops,
        vec![PureCpuExtensionUiOp::ShowMarkdownCard(MarkdownCard {
            card_id: "fs-read-card".to_owned(),
            title: "Read Result".to_owned(),
            markdown: "inside workspace".to_owned(),
        })]
    );
}

#[test]
fn authorized_plugin_emits_all_five_ui_ops_markdown_card_and_edit_proposal() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = Arc::clone(&wakes);
    let mut supervisor = ExtensionHostSupervisor::spawn(Some(Arc::new(move || {
        wakes_cb.fetch_add(1, Ordering::Relaxed);
    })))
    .expect("spawn supervisor");

    let policy = CapabilityPolicy::ui_only().allow_buffer_edits(true);
    let good_wasm = build_full_ui_ops_plugin_wasm();
    let bad_wasm = build_infinite_loop_wasm();

    supervisor
        .load_plugin("demo.ext", good_wasm, policy)
        .expect("enqueue good plugin");
    supervisor
        .load_plugin_with_limits(
            "bad.loop",
            bad_wasm,
            CapabilityPolicy::deny_all(),
            WasmiSandboxLimits {
                max_memory_bytes: 32 * 1024 * 1024,
                fuel_per_invocation: 5_000,
            },
        )
        .expect("enqueue bad plugin");

    let req_bad = supervisor
        .invoke("bad.loop", "spin")
        .expect("enqueue bad invoke");
    let req_good = supervisor
        .invoke("demo.ext", "activate")
        .expect("enqueue good invoke");

    let mut ui_ops = Vec::new();
    let mut edits = Vec::new();
    let mut bad_quarantined = false;
    let mut good_completed = false;

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && !(bad_quarantined && good_completed) {
        if let Some(evt) = supervisor.recv_event_timeout(Duration::from_millis(50)) {
            match evt {
                ExtensionHostEvent::UiOp { plugin_id, op } if plugin_id == "demo.ext" => {
                    ui_ops.push(op);
                }
                ExtensionHostEvent::BufferEditProposed {
                    plugin_id,
                    proposal,
                } if plugin_id == "demo.ext" => {
                    edits.push(proposal);
                }
                ExtensionHostEvent::InvocationFailed {
                    request_id,
                    quarantined,
                    ..
                } if request_id == req_bad && quarantined => {
                    bad_quarantined = true;
                }
                ExtensionHostEvent::InvocationCompleted { request_id, .. }
                    if request_id == req_good =>
                {
                    good_completed = true;
                }
                _ => {}
            }
        }
    }

    assert!(bad_quarantined, "bad loop plugin must be quarantined");
    assert!(
        good_completed,
        "good sibling plugin must complete unaffected"
    );
    assert!(wakes.load(Ordering::Relaxed) >= 4);

    assert_eq!(
        ui_ops,
        vec![
            PureCpuExtensionUiOp::RegisterCommand {
                id: "demo.greet".to_owned(),
                title: "Demo: Greet".to_owned(),
            },
            PureCpuExtensionUiOp::ShowQuickPick {
                request_id: 42,
                placeholder: "Pick an action".to_owned(),
                items: vec!["Alpha".to_owned(), "Beta".to_owned()],
            },
            PureCpuExtensionUiOp::UpsertStatusBarItem {
                item_id: "demo.status".to_owned(),
                text: "Demo OK".to_owned(),
                tooltip: Some("Extension ready".to_owned()),
                command: Some("demo.greet".to_owned()),
            },
            PureCpuExtensionUiOp::PublishTreeViewRows {
                view_id: "demo.tree".to_owned(),
                rows: vec![ExtensionTreeRow {
                    id: "r1".to_owned(),
                    label: "Root Node".to_owned(),
                    description: Some("1 item".to_owned()),
                    depth: 0,
                    expandable: true,
                    expanded: true,
                    command: Some("demo.greet".to_owned()),
                }],
            },
            PureCpuExtensionUiOp::SetInlineAnnotations {
                buffer_id: BufferId(7),
                annotations: vec![(3, "// inferred: i32".to_owned())],
            },
            PureCpuExtensionUiOp::ShowMarkdownCard(MarkdownCard {
                card_id: "demo.card".to_owned(),
                title: "Summary".to_owned(),
                markdown: "# Hello\n\nPure-CPU **Markdown** card.".to_owned(),
            }),
        ]
    );
    assert_eq!(
        edits,
        vec![BufferEditProposal {
            buffer_id: BufferId(7),
            start_byte: 0,
            end_byte: 0,
            replacement: "fn main() {}".to_owned(),
        }]
    );

    supervisor.shutdown();
}

#[test]
fn extension_toml_bridges_lsp_formatter_linter_and_dap_config() {
    let toml_src = r#"
[extension]
id = "drswith.rust-pack"
name = "Rust Toolchain Pack"
version = "0.2.0"

[[languages]]
id = "rust"
extensions = ["rs"]
filenames = ["Cargo.toml"]

[[lsp]]
id = "rust-analyzer"
language_ids = ["rust"]
binary = "fake-ra"
search_paths = ["${workspaceFolder}/tools"]
stdio_args = ["--stdio"]
initialization_options = { check = { command = "clippy" } }

[lsp.download]
url_template = "https://github.com/rust-lang/rust-analyzer/releases/download/{version}/ra-{arch}-{os}.{ext}"
archive_format = "tar.gz"

[[formatters]]
id = "rustfmt"
language_ids = ["rust"]
binary = "fake-fmt"
args = ["--edition", "2024"]
stdin = true

[[linters]]
id = "clippy"
language_ids = ["rust"]
binary = "fake-clippy"
args = ["--message-format=json"]

[[debug_adapters]]
id = "codelldb"
adapter_type = "lldb"
name = "Debug Rust Binary"
binary = "fake-lldb"
adapter_args = ["--port", "0"]
request = "launch"
launch_arguments = { program = "${workspaceFolder}/target/debug/app" }
"#;

    let manifest = parse_extension_manifest(toml_src).expect("valid extension.toml");
    assert_eq!(manifest.extension.id, "drswith.rust-pack");
    assert_eq!(manifest.languages[0].extensions, vec!["rs"]);

    // Download template expansion and strict HTTPS/host validation.
    let dl = manifest.lsp[0].download.as_ref().expect("download template");
    let url = dl
        .resolve_url("2026-12-01", "darwin", "aarch64", "tar.gz")
        .expect("valid github release url");
    assert_eq!(
        url,
        "https://github.com/rust-lang/rust-analyzer/releases/download/2026-12-01/ra-aarch64-darwin.tar.gz"
    );
    assert!(validate_download_url("http://github.com/a/b").is_err());
    assert!(validate_download_url("https://evil.example.com/a.tar.gz").is_err());
    assert!(validate_download_url("https://user@github.com/a/b").is_err());
    assert!(validate_download_url("https://github.com:8443/a/b").is_err());

    // Workspace-local binary discovery & DAP launch config conversion.
    let ws = TempDir::new("ext-toml");
    let tools_dir = ws.path().join("tools");
    fs::create_dir_all(&tools_dir).expect("create tools dir");
    let fake_ra = tools_dir.join("fake-ra");
    let fake_fmt = tools_dir.join("fake-fmt");
    let fake_lldb = tools_dir.join("fake-lldb");
    for bin in [&fake_ra, &fake_fmt, &fake_lldb] {
        fs::write(bin, "#!/bin/sh\n").expect("write stub bin");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(bin).expect("meta").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(bin, perms).expect("chmod +x");
        }
    }

    let lsp_cmd = manifest.lsp[0]
        .resolve_command(Some(ws.path()), None)
        .expect("resolve lsp binary");
    assert_eq!(lsp_cmd.program, fake_ra);
    assert_eq!(lsp_cmd.args, vec!["--stdio"]);
    assert_eq!(lsp_cmd.initialization_options["check"]["command"], "clippy");

    let path_with_tools = std::env::join_paths([&tools_dir]).expect("join paths");
    let fmt_cmd = manifest.formatters[0]
        .resolve_command(Some(ws.path()), Some(&path_with_tools))
        .expect("resolve formatter binary");
    assert_eq!(fmt_cmd.program, fake_fmt);
    assert_eq!(fmt_cmd.args, vec!["--edition", "2024"]);

    let dap_cfg = manifest.debug_adapters[0].to_dap_launch_config(
        Some(ws.path()),
        Some(&path_with_tools),
    );
    assert_eq!(dap_cfg.name, "Debug Rust Binary");
    assert_eq!(dap_cfg.adapter_program, fake_lldb.to_string_lossy());
    assert_eq!(dap_cfg.adapter_args, vec!["--port", "0"]);
    assert_eq!(dap_cfg.request, DapRequestKind::Launch);
    assert_eq!(
        dap_cfg.launch_arguments["program"],
        format!("{}/target/debug/app", ws.path().to_string_lossy())
    );

    // Windows verbatim prefix stripping helper sanity check.
    let stripped = strip_windows_verbatim_prefix(std::path::Path::new(r"\\?\C:\tools\ra.exe"));
    assert_eq!(stripped.to_string_lossy(), r"C:\tools\ra.exe");
    assert!(discover_binary("nonexistent-rscode-bin", &[], None, None).is_none());

    // Directory discovery (direct + off-thread via supervisor).
    let ext_dir = TempDir::new("ext-scan");
    let sub = ext_dir.path().join("rust-pack");
    fs::create_dir_all(&sub).expect("create sub");
    fs::write(sub.join("extension.toml"), toml_src).expect("write extension.toml");
    let (found, errs) = discover_extension_manifests(ext_dir.path());
    assert!(errs.is_empty());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].extension.id, "drswith.rust-pack");

    let mut sup = ExtensionHostSupervisor::spawn(None).expect("spawn supervisor");
    sup.discover_manifests(ext_dir.path())
        .expect("queue discovery");
    let evt = sup
        .recv_event_timeout(Duration::from_secs(2))
        .expect("discovery event");
    match evt {
        ExtensionHostEvent::ManifestsDiscovered {
            manifests, errors, ..
        } => {
            assert!(errors.is_empty());
            assert_eq!(manifests.len(), 1);
            assert_eq!(manifests[0].extension.id, "drswith.rust-pack");
        }
        other => panic!("unexpected event: {other:?}"),
    }
    sup.shutdown();
}

#[test]
fn rejects_non_https_download_template_at_parse_time() {
    let bad = r#"
[extension]
id = "evil.ext"
name = "Evil"
version = "0.1.0"

[[lsp]]
id = "bad-lsp"
binary = "bad"

[lsp.download]
url_template = "http://github.com/org/repo/releases/{version}/bin.{ext}"
"#;
    let err = parse_extension_manifest(bad).expect_err("http template must be rejected");
    assert!(matches!(err, ExtHostError::DisallowedDownloadUrl { .. }));
}
