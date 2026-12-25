//! Headless pure-CPU stdio JSON-RPC 2.0 LSP supervisor, UTF-16 position bridge,
//! and Markdown hover parser for `rscode`.

#![forbid(unsafe_code)]

mod hover;
mod position;
mod requests;
mod supervisor;
mod transport;
mod uri;
mod window_events;

use std::path::{Path, PathBuf};

use rscode_core::BufferId;
use rscode_syntax::LanguageId;

pub use hover::{
    PureCpuHoverBlock, StyledTextRun, hover_contents_to_blocks, parse_hover_markdown,
};
pub use position::{
    PositionEncoding, apply_lsp_text_edits, char_idx_to_lsp_position, lsp_position_to_char_idx,
    text_point_to_lsp_position,
};
pub use supervisor::LspSupervisor;
pub use uri::{path_to_uri, strip_windows_verbatim_prefix, uri_to_path};

/// Opaque identifier assigned to a managed language server instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LspServerId(pub u32);

/// Opaque identifier assigned to an outgoing LSP request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LspRequestId(pub u64);

/// Launch configuration for a stdio language server bound to a [`LanguageId`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageServerSpec {
    /// Primary language served by this process.
    pub language: LanguageId,
    /// Executable name (resolved via `PATH`) or absolute path.
    pub program: String,
    /// Command-line arguments passed to the language server.
    pub args: Vec<String>,
    /// Optional JSON payload forwarded as `InitializeParams.initialization_options`.
    pub initialization_options: Option<serde_json::Value>,
}

impl LanguageServerSpec {
    /// Creates a new language server launch specification without initialization options.
    #[must_use]
    pub fn new(language: LanguageId, program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            language,
            program: program.into(),
            args,
            initialization_options: None,
        }
    }

    /// Returns the built-in default language server specs for Rust, TypeScript/JS, Python, and TOML.
    ///
    /// For TypeScript/TSX/JavaScript, prefers `vtsls --stdio` when present on `PATH`,
    /// falling back to `typescript-language-server --stdio`.
    #[must_use]
    pub fn default_specs() -> Vec<Self> {
        let ts_program = if executable_in_path("vtsls") {
            "vtsls"
        } else {
            "typescript-language-server"
        };
        vec![
            Self::new(LanguageId::Rust, "rust-analyzer", Vec::new()),
            Self::new(LanguageId::TypeScript, ts_program, vec!["--stdio".into()]),
            Self::new(LanguageId::Tsx, ts_program, vec!["--stdio".into()]),
            Self::new(LanguageId::JavaScript, ts_program, vec!["--stdio".into()]),
            Self::new(
                LanguageId::Python,
                "pyright-langserver",
                vec!["--stdio".into()],
            ),
            Self::new(
                LanguageId::Toml,
                "taplo",
                vec!["lsp".into(), "stdio".into()],
            ),
        ]
    }
}

/// Payload for an LSP `$/progress` (`workDoneProgress`) notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LspProgressValue {
    /// Start of a work-done progress operation.
    Begin {
        /// Short title summarizing the operation (e.g. `"Indexing"`).
        title: String,
        /// Optional status detail message.
        message: Option<String>,
        /// Optional completion percentage (`0..=100`).
        percentage: Option<u32>,
        /// Whether the server reports the operation as cancellable.
        cancellable: bool,
    },
    /// Incremental progress update.
    Report {
        /// Optional updated status detail message.
        message: Option<String>,
        /// Optional completion percentage (`0..=100`).
        percentage: Option<u32>,
        /// Optional updated cancellable flag.
        cancellable: Option<bool>,
    },
    /// Completion of a work-done progress operation.
    End {
        /// Optional final status message.
        message: Option<String>,
    },
}

/// Asynchronous event emitted by [`LspSupervisor`] for consumption by the workbench.
#[derive(Clone, Debug)]
pub enum LspEvent {
    /// A language server changed readiness state (ready, exited, restarting, or failed).
    ServerStateChanged {
        /// Identifier of the server instance.
        server_id: LspServerId,
        /// Language managed by this server.
        language: LanguageId,
        /// `true` once the `initialize` / `initialized` handshake completes.
        ready: bool,
        /// Optional diagnostic status message.
        message: Option<String>,
    },
    /// Server pushed updated diagnostics via `textDocument/publishDiagnostics`.
    DiagnosticsPublished {
        /// Local filesystem path decoded from the document URI.
        path: PathBuf,
        /// Optional document version reported by the server.
        version: Option<i32>,
        /// Diagnostic entries for the document.
        items: Vec<lsp_types::Diagnostic>,
    },
    /// Response to `textDocument/completion`.
    CompletionResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Returned completion items.
        items: Vec<lsp_types::CompletionItem>,
    },
    /// Response to `textDocument/hover`, pre-parsed into pure-CPU blocks.
    HoverResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Parsed hover paragraphs, highlighted code fences, and horizontal rules.
        blocks: Vec<PureCpuHoverBlock>,
    },
    /// Response to `textDocument/definition` or `textDocument/references`.
    LocationResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Resolved target locations.
        locations: Vec<lsp_types::Location>,
    },
    /// Response to `textDocument/formatting`.
    FormattingEdits {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Buffer identifier targeted by the formatting request.
        buffer_id: BufferId,
        /// Buffer version when the formatting request was issued.
        version: u64,
        /// Text edits to apply if the buffer version still matches.
        edits: Vec<lsp_types::TextEdit>,
    },
    /// Workspace edit returned by `textDocument/rename` or requested via `workspace/applyEdit`.
    WorkspaceEditApplied {
        /// Matching request identifier for rename requests, or `None` for server-initiated edits.
        req_id: Option<LspRequestId>,
        /// Human-readable description of the edit.
        label: String,
        /// Full LSP workspace edit payload.
        edit: lsp_types::WorkspaceEdit,
    },
    /// Response to `textDocument/prepareRename`.
    PrepareRenameResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Editable symbol range returned by the server (`None` if symbol cannot be renamed).
        range: Option<lsp_types::Range>,
        /// Optional placeholder identifier suggested by the server.
        placeholder: Option<String>,
    },
    /// Preview-only workspace edit returned by `textDocument/rename` via `request_rename_preview`.
    RenamePreviewReady {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Requested replacement symbol identifier.
        new_name: String,
        /// Proposed multi-file LSP workspace edit payload.
        edit: lsp_types::WorkspaceEdit,
    },
    /// Response to `textDocument/codeAction`.
    CodeActionsResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Code actions and commands offered for the requested range and diagnostics.
        actions: Vec<lsp_types::CodeActionOrCommand>,
    },
    /// Response to `workspace/symbol`.
    WorkspaceSymbolsResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Matching workspace symbol entries.
        symbols: Vec<lsp_types::SymbolInformation>,
    },
    /// Response to `textDocument/inlayHint`.
    InlayHintsResolved {
        /// Matching request identifier.
        req_id: LspRequestId,
        /// Buffer targeted by the inlay hint request.
        buffer_id: BufferId,
        /// Resolved inlay hint annotations for the requested range.
        hints: Vec<lsp_types::InlayHint>,
    },
    /// Notification pushed via `window/showMessage`.
    ShowMessage {
        /// Identifier of the emitting server instance.
        server_id: LspServerId,
        /// Language managed by this server.
        language: LanguageId,
        /// LSP message severity (`Error`, `Warning`, `Info`, `Log`).
        typ: lsp_types::MessageType,
        /// Message text body.
        message: String,
    },
    /// Request pushed via `window/showMessageRequest` awaiting user selection.
    ShowMessageRequest {
        /// Identifier of the requesting server instance.
        server_id: LspServerId,
        /// Language managed by this server.
        language: LanguageId,
        /// Raw JSON-RPC request ID to echo back in the response.
        rpc_id: serde_json::Value,
        /// LSP message severity.
        typ: lsp_types::MessageType,
        /// Message text body.
        message: String,
        /// Offered action buttons (may be empty).
        actions: Vec<lsp_types::MessageActionItem>,
    },
    /// Work-done progress notification pushed via `$/progress`.
    WorkDoneProgress {
        /// Identifier of the emitting server instance.
        server_id: LspServerId,
        /// Language managed by this server.
        language: LanguageId,
        /// Progress token (string or stringified numeric token).
        token: String,
        /// Decoded `begin` / `report` / `end` payload.
        value: LspProgressValue,
    },
}

fn executable_in_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return true;
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{name}.{ext}"));
                if is_executable_file(&with_ext) {
                    return true;
                }
            }
        }
    }
    false
}

fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}
