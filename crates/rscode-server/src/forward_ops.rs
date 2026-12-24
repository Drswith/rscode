//! LSP/DAP forwarding hooks, workspace-scoped PTY command exec, and ext-host status.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::fs_ops::normalize_workspace_root;

/// Output captured from a `pty/exec` command request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PtyExecResult {
    /// Exit status code (`-1` if terminated by signal).
    pub exit_code: i32,
    /// Captured UTF-8 stdout (lossy).
    pub stdout: String,
    /// Captured UTF-8 stderr (lossy).
    pub stderr: String,
}

/// Executes a command inside the normalized workspace root without a shell.
pub fn exec_command(
    workspace_root: &Path,
    program: &str,
    args: &[String],
) -> Result<PtyExecResult, String> {
    if program.trim().is_empty() {
        return Err("program must not be empty".to_owned());
    }
    let root_clean = normalize_workspace_root(workspace_root)?;
    let output = Command::new(program)
        .args(args)
        .current_dir(&root_clean)
        .output()
        .map_err(|e| format!("failed to spawn `{program}`: {e}"))?;
    Ok(PtyExecResult {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Forwarding hook for `lsp/forward` messages.
#[must_use]
pub fn handle_lsp_forward(params: &Value) -> Value {
    let server = params
        .get("server")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let method = params
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("");
    json!({
        "forwarded": true,
        "channel": "lsp",
        "server": server,
        "method": method,
        "accepted": true
    })
}

/// Forwarding hook for `dap/forward` messages.
#[must_use]
pub fn handle_dap_forward(params: &Value) -> Value {
    let adapter = params
        .get("adapter")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let command = params
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("");
    json!({
        "forwarded": true,
        "channel": "dap",
        "adapter": adapter,
        "command": command,
        "accepted": true
    })
}

/// Status report for `ext/status`.
#[must_use]
pub fn handle_ext_status() -> Value {
    json!({
        "active": true,
        "runtime": "wasmi-sandbox",
        "webview": false,
        "loadedPlugins": []
    })
}
