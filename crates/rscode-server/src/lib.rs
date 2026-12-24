//! Headless single-binary `stdio` JSON-RPC remote server for `rscode` SSH sessions.
//!
//! Strictly `#![forbid(unsafe_code)]`, zero `cpui*`, zero GUI/WebView dependencies.
//! Designed for static Linux `musl` distribution (`<= 6 MB` stripped).

#![forbid(unsafe_code)]

pub mod forward_ops;
pub mod fs_ops;
pub mod git_ops;
pub mod protocol;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub use fs_ops::{
    GrepHit, QuickOpenHit, ReadFileResult, TreeEntry, normalize_workspace_root,
    strip_windows_verbatim_prefix,
};
pub use git_ops::{GitStatusEntry, GitStatusSnapshot};
pub use protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};

/// Server version synchronized with root `VERSION`.
pub const SERVER_VERSION: &str = match option_env!("RSCODE_VERSION") {
    Some(ver) => ver,
    None => env!("CARGO_PKG_VERSION"),
};

/// Capabilities advertised in `server/handshake`.
pub const SERVER_CAPABILITIES: &[&str] = &[
    "fs/tree",
    "fs/readFile",
    "fs/writeFile",
    "search/quickOpen",
    "search/grep",
    "git/status",
    "git/diff",
    "git/stage",
    "git/unstage",
    "lsp/forward",
    "dap/forward",
    "pty/exec",
    "ext/status",
];

/// Runtime configuration for a `rscode-server` session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    /// Workspace root directory served over JSON-RPC.
    pub workspace: PathBuf,
}

/// Dispatches a single [`JsonRpcRequest`] against `workspace` and returns a response.
#[must_use]
pub fn dispatch_request(workspace: &Path, req: &JsonRpcRequest) -> JsonRpcResponse {
    let id = req.id.clone().unwrap_or(Value::Null);
    let params = &req.params;

    let res = match req.method.as_str() {
        "server/handshake" => {
            let root = normalize_workspace_root(workspace)
                .unwrap_or_else(|_| workspace.to_path_buf())
                .to_string_lossy()
                .into_owned();
            Ok(json!({
                "version": SERVER_VERSION,
                "workspace": root,
                "capabilities": SERVER_CAPABILITIES,
                "protocol": "jsonrpc-2.0-content-length"
            }))
        }
        "fs/tree" => {
            let max_entries = params
                .get("maxEntries")
                .and_then(Value::as_u64)
                .map_or(2_000, |n| n.min(20_000) as usize);
            let max_depth = params
                .get("maxDepth")
                .and_then(Value::as_u64)
                .map(|n| n as usize);
            fs_ops::list_workspace_tree(workspace, max_entries, max_depth)
                .map(|entries| json!({ "entries": entries }))
        }
        "fs/readFile" => match params.get("path").and_then(Value::as_str) {
            Some(p) => fs_ops::read_workspace_file(workspace, p)
                .and_then(|res| serde_json::to_value(res).map_err(|e| e.to_string())),
            None => Err("missing string param `path`".to_owned()),
        },
        "fs/writeFile" => {
            let path = params.get("path").and_then(Value::as_str);
            let content = params.get("content").and_then(Value::as_str);
            match (path, content) {
                (Some(p), Some(c)) => fs_ops::write_workspace_file(workspace, p, c)
                    .map(|(rel, bytes)| json!({ "path": rel, "bytesWritten": bytes })),
                _ => Err("missing string params `path` and/or `content`".to_owned()),
            }
        }
        "search/quickOpen" => {
            let query = params.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = params
                .get("limit")
                .and_then(Value::as_u64)
                .map_or(100, |n| n.min(1_000) as usize);
            fs_ops::search_quick_open(workspace, query, limit)
                .map(|hits| json!({ "hits": hits }))
        }
        "search/grep" => {
            let pattern = params.get("pattern").and_then(Value::as_str).unwrap_or("");
            let case_sensitive = params
                .get("caseSensitive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let limit = params
                .get("limit")
                .and_then(Value::as_u64)
                .map_or(200, |n| n.min(2_000) as usize);
            fs_ops::search_grep(workspace, pattern, case_sensitive, limit)
                .map(|hits| json!({ "hits": hits }))
        }
        "git/status" => git_ops::git_status(workspace)
            .and_then(|s| serde_json::to_value(s).map_err(|e| e.to_string())),
        "git/diff" => {
            let path = params.get("path").and_then(Value::as_str);
            let staged = params
                .get("staged")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            git_ops::git_diff(workspace, path, staged).map(|diff| json!({ "diff": diff }))
        }
        "git/stage" => match params.get("path").and_then(Value::as_str) {
            Some(p) => git_ops::git_stage(workspace, p).map(|rel| json!({ "path": rel })),
            None => Err("missing string param `path`".to_owned()),
        },
        "git/unstage" => match params.get("path").and_then(Value::as_str) {
            Some(p) => git_ops::git_unstage(workspace, p).map(|rel| json!({ "path": rel })),
            None => Err("missing string param `path`".to_owned()),
        },
        "lsp/forward" => Ok(forward_ops::handle_lsp_forward(params)),
        "dap/forward" => Ok(forward_ops::handle_dap_forward(params)),
        "pty/exec" => match params.get("program").and_then(Value::as_str) {
            Some(program) => {
                let args: Vec<String> = params
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                forward_ops::exec_command(workspace, program, &args)
                    .and_then(|r| serde_json::to_value(r).map_err(|e| e.to_string()))
            }
            None => Err("missing string param `program`".to_owned()),
        },
        "ext/status" => Ok(forward_ops::handle_ext_status()),
        other => {
            return JsonRpcResponse::err(id, -32601, format!("method not found: {other}"));
        }
    };

    match res {
        Ok(value) => JsonRpcResponse::ok(id, value),
        Err(message) => JsonRpcResponse::err(id, -32000, message),
    }
}

/// Runs the framed JSON-RPC `stdio` loop until clean EOF on `reader`.
pub fn run_stdio_loop(
    config: &ServerConfig,
    reader: &mut impl BufRead,
    writer: &mut impl Write,
) -> io::Result<()> {
    let workspace = normalize_workspace_root(&config.workspace)
        .unwrap_or_else(|_| config.workspace.clone());

    while let Some(body) = protocol::read_frame(reader)? {
        let req: JsonRpcRequest = match serde_json::from_slice(&body) {
            Ok(req) => req,
            Err(err) => {
                let resp = JsonRpcResponse::err(Value::Null, -32700, format!("parse error: {err}"));
                protocol::write_response(writer, &resp)?;
                continue;
            }
        };

        let is_notification = req.id.is_none();
        let resp = dispatch_request(&workspace, &req);
        if !is_notification {
            protocol::write_response(writer, &resp)?;
        }
    }
    Ok(())
}
