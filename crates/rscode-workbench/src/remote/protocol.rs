//! Wire protocol, SSH URI parser, and shell-escaping helpers for `rscode-server` sessions.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum accepted JSON-RPC frame size (`32 MiB`).
pub const MAX_REMOTE_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Parsed `ssh://[user@]host[:port]/path` remote connection target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSshTarget {
    /// Optional SSH username (`user` in `ssh://user@host/path`).
    pub user: Option<String>,
    /// Remote hostname or IP literal.
    pub host: String,
    /// Optional SSH port (`port` in `ssh://host:2222/path`).
    pub port: Option<u16>,
    /// Absolute remote workspace path (starts with `/`).
    pub workspace_path: String,
}

impl RemoteSshTarget {
    /// Returns the display destination (`user@host` or `host`).
    #[must_use]
    pub fn destination(&self) -> String {
        match &self.user {
            Some(user) => format!("{user}@{}", self.host),
            None => self.host.clone(),
        }
    }

    /// Returns the Status Bar label (`SSH: <host>`).
    #[must_use]
    pub fn status_badge(&self) -> String {
        format!("SSH: {}", self.host)
    }
}

/// Strictly parses `ssh://[user@]host[:port]/path`, rejecting malformed URIs,
/// empty hosts, invalid ports, and control characters / whitespace.
pub fn parse_remote_ssh_uri(raw: &str) -> Result<RemoteSshTarget, String> {
    let trimmed = raw.trim();
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("remote URI must not contain control characters".to_owned());
    }
    let Some(rest) = trimmed.strip_prefix("ssh://") else {
        return Err(format!(
            "remote URI must start with `ssh://`, got `{trimmed}`"
        ));
    };
    let (authority, path_part) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => {
            return Err("remote SSH URI must include a workspace path (e.g. ssh://host/path)".to_owned());
        }
    };
    if authority.is_empty() {
        return Err("remote SSH URI is missing host".to_owned());
    }
    if authority.chars().any(char::is_whitespace) {
        return Err("remote SSH authority must not contain whitespace".to_owned());
    }

    let (user, host_port) = match authority.rsplit_once('@') {
        Some((u, hp)) => {
            if u.is_empty() {
                return Err("remote SSH user before `@` must not be empty".to_owned());
            }
            if u.starts_with('-') {
                return Err("remote SSH user must not start with `-`".to_owned());
            }
            (Some(u.to_owned()), hp)
        }
        None => (None, authority),
    };

    let (host, port) = if let Some(after_bracket) = host_port.strip_prefix('[') {
        let Some((ipv6, tail)) = after_bracket.split_once(']') else {
            return Err("unterminated IPv6 literal in SSH URI".to_owned());
        };
        if ipv6.is_empty() {
            return Err("empty IPv6 host in SSH URI".to_owned());
        }
        let port = if let Some(p_str) = tail.strip_prefix(':') {
            Some(parse_port(p_str)?)
        } else if tail.is_empty() {
            None
        } else {
            return Err(format!("invalid trailing authority text `{tail}`"));
        };
        (ipv6.to_owned(), port)
    } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
        (h.to_owned(), Some(parse_port(p_str)?))
    } else {
        (host_port.to_owned(), None)
    };

    if host.is_empty() {
        return Err("remote SSH host must not be empty".to_owned());
    }
    if host.starts_with('-') {
        return Err("remote SSH host must not start with `-`".to_owned());
    }

    Ok(RemoteSshTarget {
        user,
        host,
        port,
        workspace_path: path_part.to_owned(),
    })
}

fn parse_port(raw: &str) -> Result<u16, String> {
    let port: u16 = raw
        .parse()
        .map_err(|_| format!("invalid SSH port `{raw}`"))?;
    if port == 0 {
        return Err("SSH port must be between 1 and 65535".to_owned());
    }
    Ok(port)
}

/// POSIX single-quote escaping safe against shell injection (including spaces,
/// quotes, `$()`, backticks, and semicolons).
#[must_use]
pub fn shell_single_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('\'');
    for ch in raw.chars() {
        if ch == '\'' {
            out.push_str("'\"'\"'");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Builds argv for spawning system `ssh` to launch remote `rscode-server --stdio`.
#[must_use]
pub fn build_ssh_command_args(target: &RemoteSshTarget) -> Vec<String> {
    let mut args = vec!["-T".to_owned()];
    if let Some(port) = target.port {
        args.push("-p".to_owned());
        args.push(port.to_string());
    }
    args.push(target.destination());
    let quoted_ws = shell_single_quote(&target.workspace_path);
    args.push(format!("rscode-server --stdio --workspace {quoted_ws}"));
    args
}

/// Current lifecycle state of a remote SSH connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteConnectionState {
    /// Connecting and waiting for `server/handshake`.
    Connecting,
    /// Connected and handshake succeeded.
    Connected,
    /// Attempting to reconnect after a transient error.
    Reconnecting,
    /// Disconnected with an optional error detail.
    Disconnected(String),
}

/// Transport configuration for [`crate::remote::RemoteSshClient`].
#[derive(Clone, Debug)]
pub enum RemoteTransport {
    /// Production transport spawning system `ssh -T ... rscode-server --stdio`.
    Ssh(RemoteSshTarget),
    /// Injectable local command/pipe transport (used by E2E tests and local tunnels).
    Command {
        /// Display host badge shown in the Status Bar (e.g. `"test-host"`).
        host_label: String,
        /// Program path (e.g. compiled `rscode-server` binary).
        program: PathBuf,
        /// Arguments passed directly without a shell.
        args: Vec<String>,
        /// Optional simulated per-request round-trip latency injected on the worker thread.
        simulated_latency: Duration,
    },
}

impl RemoteTransport {
    /// Returns the display host label for Status Bar badges.
    #[must_use]
    pub fn host_label(&self) -> &str {
        match self {
            Self::Ssh(target) => &target.host,
            Self::Command { host_label, .. } => host_label,
        }
    }
}

/// File entry returned by remote `fs/tree`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RemoteFileEntry {
    /// Workspace-relative forward-slash path.
    pub path: String,
    /// Basename.
    pub name: String,
    /// Whether this entry is a directory.
    pub is_dir: bool,
    /// Nesting depth (`0` for root children).
    pub depth: usize,
    /// File size in bytes.
    pub size_bytes: u64,
}

/// Fuzzy Quick Open match returned by remote `search/quickOpen`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RemoteQuickOpenHit {
    /// Workspace-relative forward-slash path.
    pub path: String,
    /// Relevance score.
    pub score: i64,
}

/// Regex grep hit returned by remote `search/grep`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RemoteGrepHit {
    /// Workspace-relative forward-slash path.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// 0-based UTF-8 column.
    pub column: usize,
    /// Matching line preview.
    pub preview: String,
}

/// High-level request sent from the UI thread to the background remote worker.
#[derive(Clone, Debug)]
pub enum RemoteRequest {
    /// List remote workspace files via `fs/tree`.
    ListTree {
        /// Maximum entries to return.
        max_entries: usize,
    },
    /// Read a remote UTF-8 file via `fs/readFile`.
    ReadFile {
        /// Workspace-relative path.
        path: String,
    },
    /// Atomically write a remote UTF-8 file via `fs/writeFile`.
    WriteFile {
        /// Workspace-relative path.
        path: String,
        /// Full UTF-8 file text.
        content: String,
    },
    /// Fuzzy-search remote files via `search/quickOpen`.
    QuickOpen {
        /// Query string.
        query: String,
        /// Maximum hits.
        limit: usize,
    },
    /// Regex grep across remote workspace via `search/grep`.
    Grep {
        /// Regex pattern.
        pattern: String,
        /// Case sensitivity flag.
        case_sensitive: bool,
        /// Maximum hits.
        limit: usize,
    },
    /// Gracefully shut down the remote session.
    Shutdown,
}

/// Asynchronous event delivered from the background remote worker to `WorkbenchApp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteEvent {
    /// Connection state transition.
    StateChanged(RemoteConnectionState),
    /// Remote `server/handshake` succeeded.
    HandshakeOk {
        /// Remote server version string (e.g. `"0.2.0"`).
        version: String,
        /// Canonicalized remote workspace root path.
        workspace: String,
        /// Advertised RPC capability names.
        capabilities: Vec<String>,
    },
    /// Remote workspace tree snapshot arrived.
    TreeLoaded {
        /// Ordered workspace entries.
        entries: Vec<RemoteFileEntry>,
    },
    /// Remote file contents arrived.
    FileRead {
        /// Workspace-relative path.
        path: String,
        /// Decoded UTF-8 content.
        content: String,
    },
    /// Remote file write confirmed.
    FileWritten {
        /// Workspace-relative path.
        path: String,
        /// Bytes written on disk.
        bytes_written: usize,
    },
    /// Remote Quick Open search results arrived.
    QuickOpenResults {
        /// Original query string.
        query: String,
        /// Ranked matches.
        hits: Vec<RemoteQuickOpenHit>,
    },
    /// Remote grep search results arrived.
    GrepResults {
        /// Original regex pattern.
        pattern: String,
        /// Matching lines.
        hits: Vec<RemoteGrepHit>,
    },
    /// Non-fatal RPC error reported by the remote server.
    RpcError {
        /// Method that failed.
        method: String,
        /// Human-readable error message.
        message: String,
    },
}

/// Reads a single `Content-Length`-framed JSON payload from `reader`.
pub fn read_rpc_frame(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any = false;
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            if !saw_any {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "EOF while reading remote JSON-RPC headers",
            ));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if !saw_any {
                continue;
            }
            break;
        }
        saw_any = true;
        if let Some((name, val)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            let parsed = val.trim().parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid remote Content-Length")
            })?;
            if parsed > MAX_REMOTE_FRAME_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "remote JSON-RPC frame exceeds size limit",
                ));
            }
            content_length = Some(parsed);
        }
    }

    let len = content_length.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "missing remote Content-Length")
    })?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Writes a `Content-Length`-framed JSON-RPC request to `writer`.
pub fn write_rpc_request(
    writer: &mut impl Write,
    id: u64,
    method: &str,
    params: Value,
) -> io::Result<()> {
    let payload = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params
    });
    let bytes = serde_json::to_vec(&payload)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    write!(writer, "Content-Length: {}\r\n\r\n", bytes.len())?;
    writer.write_all(&bytes)?;
    writer.flush()
}
