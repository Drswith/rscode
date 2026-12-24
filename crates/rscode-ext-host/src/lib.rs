//! Headless extension host for `rscode` (`ADR-0002`).
//!
//! Provides two clean-room extension tiers without Node/Bun, Cranelift JIT,
//! or OS WebViews:
//!
//! - **Tier 2 (`extension.toml`)**: Declarative language/LSP/formatter/linter/DAP
//!   toolchain manifests with cross-platform binary discovery and HTTPS-validated
//!   GitHub Releases download URL templates.
//! - **Tier 3 (`wasmi`)**: Pure-Rust WebAssembly interpreter sandbox enforcing
//!   explicit [`CapabilityPolicy`] allowlists, linear memory caps (`32 MiB`
//!   default), fuel quotas per invocation, and background-thread supervision with
//!   automatic trap quarantine.

#![forbid(unsafe_code)]

mod capability;
mod discovery;
#[cfg(feature = "local-script")]
pub mod local_script;
mod manifest;
mod runtime;
mod supervisor;

use std::path::PathBuf;

use rscode_core::BufferId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use capability::CapabilityPolicy;
pub use discovery::{discover_binary, validate_download_url};
pub use manifest::{
    DapAdapterSpec, DownloadTemplate, ExtensionManifest, ExtensionMetadata, FormatterSpec,
    LanguageBinding, LinterSpec, LspServerSpec, ResolvedToolCommand, discover_extension_manifests,
    load_extension_manifest, parse_extension_manifest,
};
pub use rscode_dap::strip_windows_verbatim_prefix;
pub use runtime::{CallReport, WasmiPluginRuntime};
pub use supervisor::ExtensionHostSupervisor;

/// Default maximum linear memory granted to a sandboxed `wasmi` plugin (`32 MiB`).
pub const DEFAULT_MAX_MEMORY_BYTES: usize = 32 * 1024 * 1024;

/// Default instruction fuel budget per plugin invocation.
pub const DEFAULT_FUEL_PER_INVOCATION: u64 = 1_000_000;

/// Errors produced by `rscode-ext-host` manifest loading, capability checks, or
/// `wasmi` sandbox execution.
#[derive(Debug, Error)]
pub enum ExtHostError {
    /// Filesystem or OS I/O error.
    #[error("extension host I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// TOML manifest parse error.
    #[error("invalid extension.toml TOML: {0}")]
    Toml(#[from] toml::de::Error),
    /// JSON payload parse error.
    #[error("invalid extension JSON payload: {0}")]
    Json(#[from] serde_json::Error),
    /// Semantic validation failure in an `extension.toml` manifest.
    #[error("invalid extension manifest: {0}")]
    InvalidManifest(String),
    /// Rejected download URL template (non-HTTPS or disallowed host).
    #[error("disallowed extension download URL `{url}`: {reason}")]
    DisallowedDownloadUrl {
        /// Original or expanded URL string.
        url: String,
        /// Reason the URL was rejected.
        reason: String,
    },
    /// Capability check rejected a plugin action.
    #[error("capability `{capability}` denied for plugin `{plugin_id}`: {detail}")]
    CapabilityDenied {
        /// Plugin identifier attempting the operation.
        plugin_id: String,
        /// Capability category name.
        capability: String,
        /// Human-readable rejection detail.
        detail: String,
    },
    /// Plugin module failed validation, instantiation, or runtime execution.
    #[error("wasmi runtime error for plugin `{plugin_id}`: {message}")]
    Runtime {
        /// Plugin identifier.
        plugin_id: String,
        /// Failure detail.
        message: String,
    },
    /// Plugin execution exhausted its per-invocation fuel budget.
    #[error("plugin `{plugin_id}` trapped: fuel exhausted")]
    FuelExhausted {
        /// Plugin identifier.
        plugin_id: String,
    },
    /// Plugin exceeded its linear memory ceiling (`memory.grow` or initial size).
    #[error("plugin `{plugin_id}` exceeded memory limit of {limit_bytes} bytes: {detail}")]
    MemoryLimitExceeded {
        /// Plugin identifier.
        plugin_id: String,
        /// Configured byte ceiling.
        limit_bytes: usize,
        /// Failure detail.
        detail: String,
    },
    /// Plugin was already quarantined after a prior trap or resource violation.
    #[error("plugin `{plugin_id}` is quarantined: {reason}")]
    PluginQuarantined {
        /// Plugin identifier.
        plugin_id: String,
        /// Reason the plugin was quarantined.
        reason: String,
    },
    /// Requested plugin identifier is not loaded in the supervisor.
    #[error("plugin `{plugin_id}` is not loaded")]
    PluginNotFound {
        /// Plugin identifier.
        plugin_id: String,
    },
    /// Supervisor background channel is disconnected or full.
    #[error("extension host supervisor channel error: {0}")]
    Channel(String),
}

/// Resource limits enforced on every sandboxed `wasmi` plugin instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WasmiSandboxLimits {
    /// Maximum linear memory size in bytes (defaults to `32 MiB`).
    pub max_memory_bytes: usize,
    /// Fuel budget granted to each exported invocation (and module instantiation).
    pub fuel_per_invocation: u64,
}

impl Default for WasmiSandboxLimits {
    fn default() -> Self {
        Self {
            max_memory_bytes: DEFAULT_MAX_MEMORY_BYTES,
            fuel_per_invocation: DEFAULT_FUEL_PER_INVOCATION,
        }
    }
}

/// Declarative row rendered in an extension-owned virtual sidebar `TreeView`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionTreeRow {
    /// Stable row identifier within its tree view.
    pub id: String,
    /// Primary display label.
    pub label: String,
    /// Optional secondary muted description.
    #[serde(default)]
    pub description: Option<String>,
    /// Nesting depth (`0` for root rows).
    #[serde(default)]
    pub depth: u16,
    /// Whether this row can be expanded to reveal child rows.
    #[serde(default)]
    pub expandable: bool,
    /// Whether this row is currently expanded.
    #[serde(default)]
    pub expanded: bool,
    /// Optional VS Code-style command ID invoked when the row is activated.
    #[serde(default)]
    pub command: Option<String>,
}

/// Pure-CPU Markdown information card emitted by a sandboxed plugin.
///
/// Replaces HTML/CSS/DOM WebViews with structured Markdown rendered natively by
/// `rscode`'s pure-CPU preview pipeline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownCard {
    /// Stable card identifier (updates replace an existing card with the same ID).
    pub card_id: String,
    /// Card header title.
    pub title: String,
    /// Markdown body text (no arbitrary HTML/CSS/JS execution).
    pub markdown: String,
}

/// Pure-CPU declarative semantic UI operation emitted by a sandboxed extension.
///
/// Deliberately excludes arbitrary HTML/CSS/DOM WebView surfaces (`ADR-0002`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PureCpuExtensionUiOp {
    /// Register a command palette / keybinding command contributed by the extension.
    RegisterCommand {
        /// Command identifier (e.g. `"myext.format"`).
        id: String,
        /// Human-readable command title.
        title: String,
    },
    /// Prompt the user with a QuickPick selection list.
    ShowQuickPick {
        /// Correlation identifier for returning the user's selection.
        request_id: u64,
        /// Placeholder prompt text.
        placeholder: String,
        /// Display items offered in the picker.
        items: Vec<String>,
    },
    /// Insert or update an extension-owned status bar item.
    UpsertStatusBarItem {
        /// Stable item identifier.
        item_id: String,
        /// Short status bar text.
        text: String,
        /// Optional hover tooltip.
        tooltip: Option<String>,
        /// Optional command ID invoked on click.
        command: Option<String>,
    },
    /// Replace rows inside a virtual sidebar `TreeView`.
    PublishTreeViewRows {
        /// Target tree view identifier.
        view_id: String,
        /// Ordered flattened rows for virtual rendering.
        rows: Vec<ExtensionTreeRow>,
    },
    /// Publish inline virtual annotations `(0-based line, text)` for an open buffer.
    SetInlineAnnotations {
        /// Target buffer identifier.
        buffer_id: BufferId,
        /// List of `(line, annotation_text)` entries.
        annotations: Vec<(u32, String)>,
    },
    /// Display or update a pure-CPU Markdown info card (zero HTML/CSS/DOM WebView).
    ShowMarkdownCard(MarkdownCard),
}

/// Headless buffer edit proposal returned by a plugin without mutating UI state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BufferEditProposal {
    /// Target buffer identifier.
    pub buffer_id: BufferId,
    /// Inclusive UTF-8 start byte offset.
    pub start_byte: usize,
    /// Exclusive UTF-8 end byte offset.
    pub end_byte: usize,
    /// Replacement UTF-8 text.
    pub replacement: String,
}

/// Asynchronous event emitted by [`ExtensionHostSupervisor`] for consumption by
/// the workbench UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionHostEvent {
    /// A `wasmi` plugin module validated, instantiated, and became ready.
    PluginLoaded {
        /// Plugin identifier.
        plugin_id: String,
    },
    /// A plugin was explicitly unloaded.
    PluginUnloaded {
        /// Plugin identifier.
        plugin_id: String,
    },
    /// A plugin trapped (e.g. fuel exhaustion or memory limit violation) and was
    /// automatically unloaded and quarantined.
    PluginQuarantined {
        /// Plugin identifier.
        plugin_id: String,
        /// Human-readable quarantine reason.
        reason: String,
    },
    /// Declarative pure-CPU UI operation emitted by a plugin.
    UiOp {
        /// Plugin identifier.
        plugin_id: String,
        /// Emitted UI operation.
        op: PureCpuExtensionUiOp,
    },
    /// Headless buffer edit proposal emitted by a plugin.
    BufferEditProposed {
        /// Plugin identifier.
        plugin_id: String,
        /// Proposed edit.
        proposal: BufferEditProposal,
    },
    /// A capability check denied an operation requested by a plugin.
    CapabilityDenied {
        /// Plugin identifier.
        plugin_id: String,
        /// Capability name (e.g. `"fs.read"`, `"ui.op"`, `"buffer.edit"`).
        capability: String,
        /// Rejection reason.
        detail: String,
    },
    /// An exported plugin function finished normally.
    InvocationCompleted {
        /// Correlation identifier returned by [`ExtensionHostSupervisor::invoke`].
        request_id: u64,
        /// Plugin identifier.
        plugin_id: String,
        /// Exported function name.
        function: String,
        /// Approximate fuel consumed during the invocation, if reported by `wasmi`.
        fuel_consumed: Option<u64>,
    },
    /// An exported plugin function failed or trapped.
    InvocationFailed {
        /// Correlation identifier returned by [`ExtensionHostSupervisor::invoke`].
        request_id: u64,
        /// Plugin identifier.
        plugin_id: String,
        /// Exported function name.
        function: String,
        /// Human-readable failure reason.
        reason: String,
        /// Whether the plugin was quarantined and unloaded as a result.
        quarantined: bool,
    },
    /// Background directory scan for `extension.toml` manifests completed.
    ManifestsDiscovered {
        /// Scanned root directory (Windows verbatim prefix stripped).
        root: PathBuf,
        /// Successfully parsed manifests.
        manifests: Vec<ExtensionManifest>,
        /// Non-fatal per-file parse or I/O errors encountered during scanning.
        errors: Vec<String>,
    },
    /// Non-invocation supervisor error (e.g. failed plugin load).
    Error {
        /// Human-readable error message.
        message: String,
    },
}
