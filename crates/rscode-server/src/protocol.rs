//! Framed `Content-Length` JSON-RPC 2.0 wire codec for `rscode-server`.

use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum accepted JSON-RPC frame body size (`32 MiB`) to prevent OOM DoS.
pub const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Incoming JSON-RPC 2.0 request frame.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonRpcRequest {
    /// Protocol version string (expected `"2.0"`).
    pub jsonrpc: String,
    /// Optional request identifier (`None` indicates a notification).
    #[serde(default)]
    pub id: Option<Value>,
    /// Method name (e.g. `"server/handshake"`, `"fs/readFile"`).
    pub method: String,
    /// Optional structured parameters object.
    #[serde(default)]
    pub params: Value,
}

/// Outgoing JSON-RPC 2.0 response frame.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonRpcResponse {
    /// Protocol version string (`"2.0"`).
    pub jsonrpc: String,
    /// Echoed request identifier.
    pub id: Value,
    /// Successful result payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Structured error payload when the call failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

/// Structured JSON-RPC 2.0 error object.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonRpcError {
    /// Standard or server-defined error code.
    pub code: i32,
    /// Human-readable error message.
    pub message: String,
}

impl JsonRpcResponse {
    /// Constructs a successful JSON-RPC 2.0 response.
    #[must_use]
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Constructs an error JSON-RPC 2.0 response.
    #[must_use]
    pub fn err(id: Value, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// Reads a single `Content-Length`-framed UTF-8 JSON body from `reader`.
///
/// Returns `Ok(None)` cleanly on EOF before any header line.
pub fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "EOF while reading JSON-RPC frame headers",
            ));
        }

        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if !saw_any_header {
                continue;
            }
            break;
        }
        saw_any_header = true;

        if let Some((name, value)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            let parsed = value.trim().parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid Content-Length header")
            })?;
            if parsed > MAX_FRAME_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("frame size {parsed} exceeds limit {MAX_FRAME_BYTES}"),
                ));
            }
            content_length = Some(parsed);
        }
    }

    let len = content_length.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header")
    })?;
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Writes a `Content-Length`-framed JSON payload to `writer` and flushes it.
pub fn write_frame(writer: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n", payload.len())?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Serializes and writes a [`JsonRpcResponse`] frame.
pub fn write_response(writer: &mut impl Write, response: &JsonRpcResponse) -> io::Result<()> {
    let bytes = serde_json::to_vec(response)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    write_frame(writer, &bytes)
}
