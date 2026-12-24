//! Headless pure-CPU stdio Debug Adapter Protocol (DAP) client and supervisor
//! for `rscode`.
//!
//! Written clean-room from the public Microsoft Debug Adapter Protocol
//! specification (`Content-Length: N\r\n\r\n` JSON framing).

#![forbid(unsafe_code)]

mod launch;
mod protocol;
mod supervisor;
mod transport;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use launch::{load_launch_configs, parse_launch_json, strip_windows_verbatim_prefix};
pub use supervisor::DapSupervisor;

/// Errors produced by `rscode-dap` configuration parsing or adapter launch.
#[derive(Debug, Error)]
pub enum DapError {
    /// Filesystem or stdio I/O failure.
    #[error("DAP I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid JSON payload in `launch.json` or adapter configuration.
    #[error("DAP JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Invalid or unsupported `.vscode/launch.json` configuration entry.
    #[error("invalid DAP launch configuration: {0}")]
    InvalidLaunchConfig(String),
    /// A session-scoped request was issued with no active debug adapter process.
    #[error("no active debug adapter session")]
    NoActiveSession,
}

/// Whether a debug session launches a new target process or attaches to an existing one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DapRequestKind {
    /// Launch a new debuggee process.
    #[default]
    Launch,
    /// Attach to an already-running debuggee process.
    Attach,
}

/// Resolved launch or attach configuration for spawning a stdio debug adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DapLaunchConfig {
    /// Human-readable configuration name displayed in the Run and Debug panel.
    pub name: String,
    /// Adapter executable name (resolved on `PATH`) or path.
    pub adapter_program: String,
    /// Command-line arguments passed to the debug adapter executable.
    pub adapter_args: Vec<String>,
    /// `launch` or `attach` request kind.
    pub request: DapRequestKind,
    /// JSON arguments forwarded to the DAP `launch` or `attach` request.
    pub launch_arguments: serde_json::Value,
}

/// Thread summary returned by a DAP `threads` response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DapThread {
    /// Adapter-assigned thread identifier.
    pub id: i64,
    /// Human-readable thread name.
    pub name: String,
}

/// Verified breakpoint status returned by a DAP `setBreakpoints` response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DapBreakpoint {
    /// Optional adapter-assigned breakpoint identifier.
    pub id: Option<i64>,
    /// Whether the adapter successfully bound this breakpoint.
    pub verified: bool,
    /// Optional diagnostic message when unverified or adjusted.
    pub message: Option<String>,
    /// Actual 1-based line number chosen by the adapter.
    pub line: Option<u32>,
}

/// Single stack frame returned by a DAP `stackTrace` response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DapStackFrame {
    /// Adapter-assigned stack frame identifier (used for `scopes` and `evaluate`).
    pub id: i64,
    /// Function or frame label.
    pub name: String,
    /// Source file path, if known.
    pub source: Option<PathBuf>,
    /// 1-based source line number.
    pub line: u32,
    /// 1-based source column number.
    pub col: u32,
}

/// Variable scope returned by a DAP `scopes` response (e.g. `Locals`, `Globals`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DapScope {
    /// Scope display name.
    pub name: String,
    /// Reference passed to `variables` to inspect this scope's bindings.
    pub variables_ref: i64,
    /// Hint indicating the scope is expensive to retrieve automatically.
    pub expensive: bool,
}

/// Single variable entry returned by a DAP `variables` response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DapVariable {
    /// Variable identifier or key name.
    pub name: String,
    /// Formatted value string.
    pub value: String,
    /// Optional static or runtime type name.
    pub var_type: Option<String>,
    /// Non-zero reference when this variable has expandable child fields.
    pub variables_ref: i64,
}

/// Asynchronous event emitted by [`DapSupervisor`] for consumption by the workbench.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DapEvent {
    /// Adapter emitted the DAP `initialized` event and is ready for breakpoints.
    Initialized,
    /// Initial handshake (`initialize` -> `launch`/`attach` -> `setBreakpoints` -> `configurationDone`) succeeded.
    SessionStarted,
    /// Debuggee execution paused (breakpoint, step, exception, pause, etc.).
    Stopped {
        /// Identifier of the thread that stopped.
        thread_id: i64,
        /// Short machine-readable stop reason (e.g. `"breakpoint"`, `"step"`).
        reason: String,
        /// Optional human-readable description from the adapter.
        description: Option<String>,
        /// Optional source file path if provided directly on the `stopped` event.
        source: Option<PathBuf>,
        /// Optional 1-based line number if provided directly on the `stopped` event.
        line: Option<u32>,
        /// Optional 1-based column number if provided directly on the `stopped` event.
        col: Option<u32>,
    },
    /// Debuggee execution resumed.
    Continued {
        /// Thread identifier that resumed (or `0` when unspecified).
        thread_id: i64,
    },
    /// Console, stdout, or stderr output emitted by the adapter or debuggee.
    Output {
        /// Output category (`"console"`, `"stdout"`, `"stderr"`, etc.).
        category: String,
        /// Output text chunk.
        text: String,
    },
    /// Debug session terminated.
    Terminated,
    /// Debuggee exited with a status code.
    Exited {
        /// Process exit code.
        exit_code: i64,
    },
    /// Adapter launch, transport, or protocol request failure.
    Error {
        /// Human-readable error message.
        message: String,
    },
    /// Response to [`DapSupervisor::request_threads`].
    ThreadsResolved {
        /// Active threads reported by the adapter.
        threads: Vec<DapThread>,
    },
    /// Response to [`DapSupervisor::set_breakpoints`].
    BreakpointsResolved {
        /// Source file path (with Windows verbatim prefix stripped).
        source: PathBuf,
        /// Verification status for each requested breakpoint.
        breakpoints: Vec<DapBreakpoint>,
    },
    /// Response to [`DapSupervisor::request_stack_trace`].
    StackTraceResolved {
        /// Thread identifier requested.
        thread_id: i64,
        /// Stack frames from innermost to outermost.
        frames: Vec<DapStackFrame>,
    },
    /// Response to [`DapSupervisor::request_scopes`].
    ScopesResolved {
        /// Stack frame identifier requested.
        frame_id: i64,
        /// Scopes available for the frame.
        scopes: Vec<DapScope>,
    },
    /// Response to [`DapSupervisor::request_variables`].
    VariablesResolved {
        /// Parent variables reference requested.
        variables_ref: i64,
        /// Child variables inside that reference.
        variables: Vec<DapVariable>,
    },
    /// Response to [`DapSupervisor::evaluate`].
    EvaluateResolved {
        /// Correlation identifier returned by [`DapSupervisor::evaluate`].
        req_id: u64,
        /// Evaluated expression result text.
        result: String,
        /// Optional type of the evaluated result.
        var_type: Option<String>,
        /// Non-zero reference if the result can be expanded as a structured value.
        variables_ref: i64,
    },
}
