//! Tier 2 declarative `extension.toml` toolchain bridge (`M9-AC1`, `ADR-0002`).
//!
//! Replaces imperative LSP, formatter, linter, and DAP glue code with a small
//! declarative TOML manifest supporting cross-platform `PATH` discovery,
//! Windows `\\?\` verbatim prefix stripping, and strict HTTPS download URL
//! template validation.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rscode_dap::{DapLaunchConfig, DapRequestKind, strip_windows_verbatim_prefix};
use serde::{Deserialize, Serialize};

use crate::ExtHostError;
use crate::discovery::{discover_binary, validate_download_url};

/// Parsed Tier 2 `extension.toml` manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    /// Core extension metadata (`[extension]`).
    pub extension: ExtensionMetadata,
    /// Associated language definitions (`[[languages]]`).
    #[serde(default)]
    pub languages: Vec<LanguageBinding>,
    /// Declarative `stdio` LSP servers (`[[lsp]]`).
    #[serde(default)]
    pub lsp: Vec<LspServerSpec>,
    /// Declarative code formatters (`[[formatters]]`).
    #[serde(default)]
    pub formatters: Vec<FormatterSpec>,
    /// Declarative linters (`[[linters]]`).
    #[serde(default)]
    pub linters: Vec<LinterSpec>,
    /// Declarative Debug Adapter Protocol servers (`[[debug_adapters]]`).
    #[serde(default)]
    pub debug_adapters: Vec<DapAdapterSpec>,
}

/// Extension identity table (`[extension]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionMetadata {
    /// Unique reverse-DNS or slug identifier (e.g. `"drswith.rust-tools"`).
    pub id: String,
    /// Human-readable extension display name.
    pub name: String,
    /// Semantic version string.
    pub version: String,
    /// Optional short description.
    #[serde(default)]
    pub description: Option<String>,
}

/// File-association binding for a language (`[[languages]]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageBinding {
    /// Language ID (e.g. `"rust"`, `"python"`, `"go"`).
    pub id: String,
    /// File extensions without leading dot (e.g. `["rs"]`).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Exact filenames (e.g. `["Cargo.toml"]`).
    #[serde(default)]
    pub filenames: Vec<String>,
}

/// Cross-platform HTTPS download template for a toolchain binary.
///
/// Supports `{version}`, `{os}`, `{arch}`, and `{ext}` placeholders.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadTemplate {
    /// HTTPS URL template on an approved host (`github.com`, `open-vsx.org`, etc.).
    pub url_template: String,
    /// Optional archive format override (`"tar.gz"`, `"zip"`, or `"bin"`).
    #[serde(default)]
    pub archive_format: Option<String>,
    /// Optional relative path to the executable inside the unpacked archive.
    #[serde(default)]
    pub binary_subpath: Option<String>,
    /// Optional expected lowercase SHA-256 hex digest.
    #[serde(default)]
    pub sha256: Option<String>,
}

impl DownloadTemplate {
    /// Expands `{version}`, `{os}`, `{arch}`, and `{ext}` placeholders and
    /// validates the resulting URL uses `https://` on an approved host.
    pub fn resolve_url(
        &self,
        version: &str,
        os: &str,
        arch: &str,
        ext: &str,
    ) -> Result<String, ExtHostError> {
        let expanded = self
            .url_template
            .replace("{version}", version)
            .replace("{os}", os)
            .replace("{arch}", arch)
            .replace("{ext}", ext);
        validate_download_url(&expanded)?;
        Ok(expanded)
    }

    /// Expands the template for the current compile target OS/architecture.
    pub fn resolve_current_platform(&self, version: &str) -> Result<String, ExtHostError> {
        let os = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let arch = std::env::consts::ARCH;
        let ext = self.archive_format.as_deref().unwrap_or(if cfg!(windows) {
            "zip"
        } else {
            "tar.gz"
        });
        self.resolve_url(version, os, arch, ext)
    }
}

/// Declarative `stdio` LSP server entry (`[[lsp]]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspServerSpec {
    /// Server identifier.
    pub id: String,
    /// Language IDs served by this LSP binary.
    #[serde(default)]
    pub language_ids: Vec<String>,
    /// Executable name searched on `PATH` (or relative/absolute path).
    pub binary: String,
    /// Additional candidate directories searched before `PATH`.
    #[serde(default)]
    pub search_paths: Vec<String>,
    /// Command-line arguments to run the server in `stdio` mode.
    #[serde(default)]
    pub stdio_args: Vec<String>,
    /// JSON `initializationOptions` sent during the LSP `initialize` handshake.
    #[serde(default = "empty_json_object")]
    pub initialization_options: serde_json::Value,
    /// Optional cross-platform GitHub Releases download template.
    #[serde(default)]
    pub download: Option<DownloadTemplate>,
}

impl LspServerSpec {
    /// Resolves the LSP binary path and arguments, stripping Windows `\\?\` prefixes.
    #[must_use]
    pub fn resolve_command(
        &self,
        workspace_root: Option<&Path>,
        path_env: Option<&OsStr>,
    ) -> Option<ResolvedToolCommand> {
        let program = discover_binary(&self.binary, &self.search_paths, workspace_root, path_env)?;
        Some(ResolvedToolCommand {
            program,
            args: self.stdio_args.clone(),
            initialization_options: self.initialization_options.clone(),
        })
    }
}

/// Declarative formatter entry (`[[formatters]]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatterSpec {
    /// Formatter identifier.
    pub id: String,
    /// Language IDs handled by this formatter.
    #[serde(default)]
    pub language_ids: Vec<String>,
    /// Formatter executable name or path.
    pub binary: String,
    /// Additional candidate directories searched before `PATH`.
    #[serde(default)]
    pub search_paths: Vec<String>,
    /// Command-line arguments passed to the formatter.
    #[serde(default)]
    pub args: Vec<String>,
    /// Whether the formatter reads source text from `stdin` and writes to `stdout`.
    #[serde(default = "default_true")]
    pub stdin: bool,
    /// Optional cross-platform download template.
    #[serde(default)]
    pub download: Option<DownloadTemplate>,
}

impl FormatterSpec {
    /// Resolves the formatter binary path and arguments.
    #[must_use]
    pub fn resolve_command(
        &self,
        workspace_root: Option<&Path>,
        path_env: Option<&OsStr>,
    ) -> Option<ResolvedToolCommand> {
        let program = discover_binary(&self.binary, &self.search_paths, workspace_root, path_env)?;
        Some(ResolvedToolCommand {
            program,
            args: self.args.clone(),
            initialization_options: serde_json::Value::Null,
        })
    }
}

/// Declarative linter entry (`[[linters]]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinterSpec {
    /// Linter identifier.
    pub id: String,
    /// Language IDs checked by this linter.
    #[serde(default)]
    pub language_ids: Vec<String>,
    /// Linter executable name or path.
    pub binary: String,
    /// Additional candidate directories searched before `PATH`.
    #[serde(default)]
    pub search_paths: Vec<String>,
    /// Command-line arguments passed to the linter.
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional cross-platform download template.
    #[serde(default)]
    pub download: Option<DownloadTemplate>,
}

impl LinterSpec {
    /// Resolves the linter binary path and arguments.
    #[must_use]
    pub fn resolve_command(
        &self,
        workspace_root: Option<&Path>,
        path_env: Option<&OsStr>,
    ) -> Option<ResolvedToolCommand> {
        let program = discover_binary(&self.binary, &self.search_paths, workspace_root, path_env)?;
        Some(ResolvedToolCommand {
            program,
            args: self.args.clone(),
            initialization_options: serde_json::Value::Null,
        })
    }
}

/// Declarative Debug Adapter Protocol entry (`[[debug_adapters]]`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DapAdapterSpec {
    /// Adapter specification identifier.
    pub id: String,
    /// DAP adapter type name (e.g. `"lldb"`, `"codelldb"`, `"debugpy"`).
    pub adapter_type: String,
    /// Human-readable default launch configuration name.
    #[serde(default)]
    pub name: Option<String>,
    /// Adapter executable name or path.
    pub binary: String,
    /// Additional candidate directories searched before `PATH`.
    #[serde(default)]
    pub search_paths: Vec<String>,
    /// Arguments passed when spawning the debug adapter process.
    #[serde(default)]
    pub adapter_args: Vec<String>,
    /// Default DAP request kind (`launch` or `attach`).
    #[serde(default)]
    pub request: DapRequestKind,
    /// JSON arguments forwarded to the DAP `launch` or `attach` request.
    #[serde(default = "empty_json_object")]
    pub launch_arguments: serde_json::Value,
    /// Optional cross-platform download template.
    #[serde(default)]
    pub download: Option<DownloadTemplate>,
}

impl DapAdapterSpec {
    /// Converts this declarative adapter specification into a [`DapLaunchConfig`].
    ///
    /// Resolves the adapter binary from `search_paths`, workspace-local `bin/`
    /// directories, and `path_env` when available; strips Windows `\\?\`
    /// verbatim prefixes from both the adapter executable and any
    /// `${workspaceFolder}` substitution.
    #[must_use]
    pub fn to_dap_launch_config(
        &self,
        workspace_root: Option<&Path>,
        path_env: Option<&OsStr>,
    ) -> DapLaunchConfig {
        let resolved_program =
            discover_binary(&self.binary, &self.search_paths, workspace_root, path_env)
                .unwrap_or_else(|| strip_windows_verbatim_prefix(Path::new(&self.binary)));
        let adapter_program = resolved_program.to_string_lossy().into_owned();
        let name = self
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.id)
            .to_owned();
        let launch_arguments = match workspace_root {
            Some(root) => {
                let clean = strip_windows_verbatim_prefix(root);
                let ws_str = clean.to_string_lossy();
                substitute_workspace_folder(&self.launch_arguments, &ws_str)
            }
            None => self.launch_arguments.clone(),
        };
        DapLaunchConfig {
            name,
            adapter_program,
            adapter_args: self.adapter_args.clone(),
            request: self.request,
            launch_arguments,
        }
    }
}

/// Resolved external tool invocation ready for spawning off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedToolCommand {
    /// Resolved executable path with Windows verbatim prefix stripped.
    pub program: PathBuf,
    /// Command-line arguments.
    pub args: Vec<String>,
    /// Optional JSON initialization payload (used for LSP servers).
    pub initialization_options: serde_json::Value,
}

/// Parses and validates an `extension.toml` document string.
pub fn parse_extension_manifest(raw_toml: &str) -> Result<ExtensionManifest, ExtHostError> {
    let manifest: ExtensionManifest = toml::from_str(raw_toml)?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

/// Loads and validates an `extension.toml` file from disk.
pub fn load_extension_manifest(path: &Path) -> Result<ExtensionManifest, ExtHostError> {
    let raw = fs::read_to_string(path)?;
    parse_extension_manifest(&raw)
}

/// Scans `dir` for `extension.toml` directly inside `dir` and inside each
/// immediate subdirectory. Returns `(manifests, non_fatal_errors)`.
#[must_use]
pub fn discover_extension_manifests(dir: &Path) -> (Vec<ExtensionManifest>, Vec<String>) {
    let clean_dir = strip_windows_verbatim_prefix(dir);
    let mut manifests = Vec::new();
    let mut errors = Vec::new();

    let direct = clean_dir.join("extension.toml");
    if direct.is_file() {
        match load_extension_manifest(&direct) {
            Ok(m) => manifests.push(m),
            Err(err) => errors.push(format!("{}: {err}", direct.display())),
        }
    }

    let entries = match fs::read_dir(&clean_dir) {
        Ok(rd) => rd,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return (manifests, errors),
        Err(err) => {
            errors.push(format!("{}: {err}", clean_dir.display()));
            return (manifests, errors);
        }
    };

    let mut subdirs = Vec::new();
    for entry in entries {
        match entry {
            Ok(e) => {
                let p = e.path();
                if p.is_dir() {
                    subdirs.push(p);
                }
            }
            Err(err) => errors.push(format!("{}: {err}", clean_dir.display())),
        }
    }
    subdirs.sort();

    for subdir in subdirs {
        let candidate = subdir.join("extension.toml");
        if !candidate.is_file() {
            continue;
        }
        match load_extension_manifest(&candidate) {
            Ok(m) => manifests.push(m),
            Err(err) => errors.push(format!("{}: {err}", candidate.display())),
        }
    }

    (manifests, errors)
}

fn validate_manifest(manifest: &ExtensionManifest) -> Result<(), ExtHostError> {
    if manifest.extension.id.trim().is_empty() {
        return Err(ExtHostError::InvalidManifest(
            "`extension.id` must be non-empty".to_owned(),
        ));
    }
    if manifest.extension.name.trim().is_empty() {
        return Err(ExtHostError::InvalidManifest(
            "`extension.name` must be non-empty".to_owned(),
        ));
    }
    if manifest.extension.version.trim().is_empty() {
        return Err(ExtHostError::InvalidManifest(
            "`extension.version` must be non-empty".to_owned(),
        ));
    }
    for lsp in &manifest.lsp {
        validate_non_empty(&lsp.id, "lsp.id")?;
        validate_non_empty(&lsp.binary, "lsp.binary")?;
        if let Some(dl) = &lsp.download {
            validate_download_template(dl)?;
        }
    }
    for fmt in &manifest.formatters {
        validate_non_empty(&fmt.id, "formatters.id")?;
        validate_non_empty(&fmt.binary, "formatters.binary")?;
        if let Some(dl) = &fmt.download {
            validate_download_template(dl)?;
        }
    }
    for linter in &manifest.linters {
        validate_non_empty(&linter.id, "linters.id")?;
        validate_non_empty(&linter.binary, "linters.binary")?;
        if let Some(dl) = &linter.download {
            validate_download_template(dl)?;
        }
    }
    for dap in &manifest.debug_adapters {
        validate_non_empty(&dap.id, "debug_adapters.id")?;
        validate_non_empty(&dap.adapter_type, "debug_adapters.adapter_type")?;
        validate_non_empty(&dap.binary, "debug_adapters.binary")?;
        if let Some(dl) = &dap.download {
            validate_download_template(dl)?;
        }
    }
    Ok(())
}

fn validate_non_empty(value: &str, field: &str) -> Result<(), ExtHostError> {
    if value.trim().is_empty() {
        return Err(ExtHostError::InvalidManifest(format!(
            "`{field}` must be non-empty"
        )));
    }
    Ok(())
}

fn validate_download_template(dl: &DownloadTemplate) -> Result<(), ExtHostError> {
    dl.resolve_url("0.0.0", "linux", "x86_64", "tar.gz")?;
    Ok(())
}

fn empty_json_object() -> serde_json::Value {
    serde_json::Value::Object(serde_json::Map::new())
}

const fn default_true() -> bool {
    true
}

fn substitute_workspace_folder(value: &serde_json::Value, ws_str: &str) -> serde_json::Value {
    match value {
        serde_json::Value::String(s) => {
            serde_json::Value::String(s.replace("${workspaceFolder}", ws_str))
        }
        serde_json::Value::Array(arr) => serde_json::Value::Array(
            arr.iter()
                .map(|item| substitute_workspace_folder(item, ws_str))
                .collect(),
        ),
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), substitute_workspace_folder(v, ws_str)))
                .collect(),
        ),
        other => other.clone(),
    }
}
