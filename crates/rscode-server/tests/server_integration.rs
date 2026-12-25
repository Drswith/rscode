//! End-to-end stdio JSON-RPC integration tests for the `rscode-server` binary.

use std::fs;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use rscode_server::protocol::{read_frame, write_frame};
use rscode_server::strip_windows_verbatim_prefix;
use serde_json::{Value, json};

static DIR_SEQ: AtomicU64 = AtomicU64::new(1);

fn make_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-server-test-{prefix}-{}-{}",
        std::process::id(),
        DIR_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn send_rpc(
    writer: &mut BufWriter<std::process::ChildStdin>,
    reader: &mut BufReader<std::process::ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
) -> Value {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    });
    let bytes = serde_json::to_vec(&req).unwrap();
    write_frame(writer, &bytes).unwrap();
    let frame = read_frame(reader).unwrap().expect("expected RPC response");
    serde_json::from_slice(&frame).unwrap()
}

fn init_git_repo(dir: &Path) {
    let run = |args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .status()
            .expect("git must be installed");
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-b", "main"]);
    run(&["config", "user.email", "test@example.com"]);
    run(&["config", "user.name", "RSCode Test"]);
    run(&["add", "src/main.rs"]);
    run(&["commit", "-m", "initial"]);
}

#[test]
fn strips_windows_verbatim_prefixes() {
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\C:\workspace\app")),
        PathBuf::from(r"C:\workspace\app")
    );
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\server\share\proj")),
        PathBuf::from(r"\\server\share\proj")
    );
}

#[test]
fn stdio_protocol_covers_handshake_fs_search_git_and_forwarding() {
    let ws = make_temp_dir("stdio");
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(ws.join("src/main.rs"), "fn main() {\n    println!(\"hello remote\");\n}\n").unwrap();
    fs::write(ws.join("README.md"), "# Remote Workspace\n").unwrap();
    init_git_repo(&ws);

    let bin = env!("CARGO_BIN_EXE_rscode-server");
    let mut child = Command::new(bin)
        .args(["--stdio", "--workspace"])
        .arg(&ws)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn rscode-server");

    let mut writer = BufWriter::new(child.stdin.take().unwrap());
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. Handshake
    let hs = send_rpc(&mut writer, &mut reader, 1, "server/handshake", json!({}));
    assert_eq!(hs["result"]["version"], json!("0.2.6"));
    assert!(
        hs["result"]["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "git/status")
    );

    // 2. Tree listing
    let tree = send_rpc(&mut writer, &mut reader, 2, "fs/tree", json!({}));
    let paths: Vec<&str> = tree["result"]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["path"].as_str())
        .collect();
    assert!(paths.contains(&"src/main.rs"));
    assert!(paths.contains(&"README.md"));

    // 3. Read / write round-trip + traversal rejection
    let read_res = send_rpc(
        &mut writer,
        &mut reader,
        3,
        "fs/readFile",
        json!({ "path": "src/main.rs" }),
    );
    assert!(read_res["result"]["content"].as_str().unwrap().contains("hello remote"));

    let write_res = send_rpc(
        &mut writer,
        &mut reader,
        4,
        "fs/writeFile",
        json!({ "path": "src/main.rs", "content": "fn main() {\n    println!(\"updated!\");\n}\n" }),
    );
    assert_eq!(write_res["result"]["path"], json!("src/main.rs"));

    let traversal = send_rpc(
        &mut writer,
        &mut reader,
        5,
        "fs/readFile",
        json!({ "path": "../outside.txt" }),
    );
    assert!(traversal["error"].is_object());

    // 4. Search quickOpen & grep
    let qo = send_rpc(
        &mut writer,
        &mut reader,
        6,
        "search/quickOpen",
        json!({ "query": "main.rs" }),
    );
    assert_eq!(qo["result"]["hits"][0]["path"], json!("src/main.rs"));

    let grep = send_rpc(
        &mut writer,
        &mut reader,
        7,
        "search/grep",
        json!({ "pattern": "updated!" }),
    );
    assert_eq!(grep["result"]["hits"][0]["path"], json!("src/main.rs"));
    assert_eq!(grep["result"]["hits"][0]["line"], json!(2));

    // 5. Git status / diff / stage / unstage
    let st = send_rpc(&mut writer, &mut reader, 8, "git/status", json!({}));
    assert_eq!(st["result"]["branch"], json!("main"));
    assert!(
        st["result"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["path"] == "src/main.rs" && e["unstaged"] == true)
    );

    let diff = send_rpc(
        &mut writer,
        &mut reader,
        9,
        "git/diff",
        json!({ "path": "src/main.rs", "staged": false }),
    );
    assert!(diff["result"]["diff"].as_str().unwrap().contains("+    println!(\"updated!\");"));

    let stage = send_rpc(
        &mut writer,
        &mut reader,
        10,
        "git/stage",
        json!({ "path": "src/main.rs" }),
    );
    assert_eq!(stage["result"]["path"], json!("src/main.rs"));

    let unstage = send_rpc(
        &mut writer,
        &mut reader,
        11,
        "git/unstage",
        json!({ "path": "src/main.rs" }),
    );
    assert_eq!(unstage["result"]["path"], json!("src/main.rs"));

    // 6. Forwarding & exec hooks
    let lsp = send_rpc(
        &mut writer,
        &mut reader,
        12,
        "lsp/forward",
        json!({ "server": "rust-analyzer", "method": "textDocument/hover" }),
    );
    assert_eq!(lsp["result"]["forwarded"], json!(true));

    let dap = send_rpc(
        &mut writer,
        &mut reader,
        13,
        "dap/forward",
        json!({ "adapter": "lldb", "command": "threads" }),
    );
    assert_eq!(dap["result"]["forwarded"], json!(true));

    let ext = send_rpc(&mut writer, &mut reader, 14, "ext/status", json!({}));
    assert_eq!(ext["result"]["webview"], json!(false));

    let exec = send_rpc(
        &mut writer,
        &mut reader,
        15,
        "pty/exec",
        json!({ "program": "git", "args": ["rev-parse", "--abbrev-ref", "HEAD"] }),
    );
    assert_eq!(exec["result"]["exit_code"], json!(0));
    assert_eq!(exec["result"]["stdout"].as_str().unwrap().trim(), "main");

    // 7. Clean EOF exit
    drop(writer);
    let status = child.wait().expect("wait rscode-server");
    assert!(status.success(), "expected clean EOF exit, got {status}");
    let _ = fs::remove_dir_all(&ws);
}
