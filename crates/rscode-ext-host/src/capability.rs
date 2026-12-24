//! Explicit least-privilege capability policy for sandboxed `wasmi` plugins.
//!
//! By default every sensitive capability (network, arbitrary subprocesses,
//! filesystem access, buffer edit proposals, and UI ops) is **denied**.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use rscode_dap::strip_windows_verbatim_prefix;

use crate::ExtHostError;

/// Explicit allowlist governing what host resources a sandboxed plugin may access.
///
/// [`CapabilityPolicy::default`] denies **all** capabilities:
/// - no network access,
/// - no subprocess execution,
/// - no filesystem reads or writes,
/// - no UI ops or buffer edit proposals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityPolicy {
    /// Optional workspace root that confines allowed filesystem access.
    workspace_root: Option<PathBuf>,
    /// Whether reading files inside `workspace_root` is granted.
    allow_workspace_read: bool,
    /// Optional relative path prefixes within `workspace_root` limiting reads.
    allowed_read_prefixes: Vec<PathBuf>,
    /// Explicit allowlist of subprocess executable names (empty = deny all).
    allowed_commands: HashSet<String>,
    /// Whether outbound network access is granted (always `false` by default).
    allow_network: bool,
    /// Explicit allowlist of network hosts when `allow_network` is `true`.
    allowed_hosts: HashSet<String>,
    /// Whether emitting declarative [`crate::PureCpuExtensionUiOp`] messages is granted.
    allow_ui_ops: bool,
    /// Whether emitting headless [`crate::BufferEditProposal`] messages is granted.
    allow_buffer_edits: bool,
}

impl CapabilityPolicy {
    /// Constructs a policy denying every capability.
    #[must_use]
    pub fn deny_all() -> Self {
        Self::default()
    }

    /// Constructs a policy allowing declarative pure-CPU UI ops only.
    #[must_use]
    pub fn ui_only() -> Self {
        Self {
            allow_ui_ops: true,
            ..Self::default()
        }
    }

    /// Sets the workspace root used to confine filesystem capabilities.
    #[must_use]
    pub fn with_workspace_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.workspace_root = Some(strip_windows_verbatim_prefix(&root.into()));
        self
    }

    /// Grants or revokes read-only access inside the configured workspace root.
    #[must_use]
    pub fn allow_workspace_read(mut self, allow: bool) -> Self {
        self.allow_workspace_read = allow;
        self
    }

    /// Restricts allowed workspace reads to the given relative subdirectory prefix.
    #[must_use]
    pub fn allow_read_prefix(mut self, prefix: impl Into<PathBuf>) -> Self {
        self.allowed_read_prefixes.push(prefix.into());
        self
    }

    /// Grants or revokes emitting pure-CPU declarative UI operations.
    #[must_use]
    pub fn allow_ui_ops(mut self, allow: bool) -> Self {
        self.allow_ui_ops = allow;
        self
    }

    /// Grants or revokes emitting headless buffer edit proposals.
    #[must_use]
    pub fn allow_buffer_edits(mut self, allow: bool) -> Self {
        self.allow_buffer_edits = allow;
        self
    }

    /// Explicitly allows invoking a single named subprocess executable.
    #[must_use]
    pub fn allow_command(mut self, command: impl Into<String>) -> Self {
        self.allowed_commands.insert(command.into());
        self
    }

    /// Explicitly allows outbound network access to a single host name.
    #[must_use]
    pub fn allow_network_host(mut self, host: impl Into<String>) -> Self {
        self.allow_network = true;
        self.allowed_hosts.insert(host.into().to_ascii_lowercase());
        self
    }

    /// Returns whether declarative UI operations are permitted.
    #[must_use]
    pub const fn can_emit_ui_ops(&self) -> bool {
        self.allow_ui_ops
    }

    /// Returns whether headless buffer edit proposals are permitted.
    #[must_use]
    pub const fn can_propose_buffer_edits(&self) -> bool {
        self.allow_buffer_edits
    }

    /// Validates whether `plugin_id` may execute an external subprocess `command`.
    pub fn check_subprocess(&self, plugin_id: &str, command: &str) -> Result<(), ExtHostError> {
        if self.allowed_commands.contains(command) {
            Ok(())
        } else {
            Err(ExtHostError::CapabilityDenied {
                plugin_id: plugin_id.to_owned(),
                capability: "process.spawn".to_owned(),
                detail: format!("subprocess `{command}` is not in the explicit allowlist"),
            })
        }
    }

    /// Validates whether `plugin_id` may contact `host`.
    pub fn check_network(&self, plugin_id: &str, host: &str) -> Result<(), ExtHostError> {
        let lower = host.to_ascii_lowercase();
        if self.allow_network && self.allowed_hosts.contains(&lower) {
            Ok(())
        } else {
            Err(ExtHostError::CapabilityDenied {
                plugin_id: plugin_id.to_owned(),
                capability: "net.connect".to_owned(),
                detail: format!("network access to `{host}` is denied by policy"),
            })
        }
    }

    /// Validates that `requested` resolves strictly inside the granted workspace
    /// root, rejecting lexical `..` traversal and symlink escapes.
    ///
    /// On success, returns the canonical target path with Windows verbatim
    /// prefixes stripped.
    pub fn check_workspace_read(
        &self,
        plugin_id: &str,
        requested: &str,
    ) -> Result<PathBuf, ExtHostError> {
        if !self.allow_workspace_read {
            return Err(deny_fs(plugin_id, "workspace read capability not granted"));
        }
        let Some(root) = self.workspace_root.as_deref() else {
            return Err(deny_fs(plugin_id, "no workspace root configured"));
        };
        if requested.is_empty() {
            return Err(deny_fs(plugin_id, "empty path"));
        }
        if requested.contains('\0') {
            return Err(deny_fs(plugin_id, "path contains NUL byte"));
        }

        let normalized_req = strip_windows_verbatim_prefix(Path::new(requested));
        let canon_root = fs::canonicalize(root).map_err(|err| {
            deny_fs(plugin_id, &format!("cannot canonicalize workspace root: {err}"))
        })?;

        let candidate = if normalized_req.is_absolute() {
            normalized_req
        } else {
            if has_parent_dir_escape(&normalized_req) {
                return Err(deny_fs(
                    plugin_id,
                    &format!("lexical parent-directory escape rejected: `{requested}`"),
                ));
            }
            canon_root.join(&normalized_req)
        };

        let canon_target = fs::canonicalize(&candidate).map_err(|err| {
            deny_fs(
                plugin_id,
                &format!("path `{requested}` cannot be resolved inside workspace: {err}"),
            )
        })?;

        if !canon_target.starts_with(&canon_root) {
            return Err(deny_fs(
                plugin_id,
                &format!("path `{requested}` escapes workspace root"),
            ));
        }

        if !self.allowed_read_prefixes.is_empty() {
            let rel = canon_target.strip_prefix(&canon_root).map_err(|_| {
                deny_fs(
                    plugin_id,
                    &format!("path `{requested}` escapes workspace root"),
                )
            })?;
            let matches_prefix = self
                .allowed_read_prefixes
                .iter()
                .any(|prefix| rel.starts_with(prefix));
            if !matches_prefix {
                return Err(deny_fs(
                    plugin_id,
                    &format!("path `{requested}` is outside allowed read prefixes"),
                ));
            }
        }

        Ok(strip_windows_verbatim_prefix(&canon_target))
    }
}

fn deny_fs(plugin_id: &str, detail: &str) -> ExtHostError {
    ExtHostError::CapabilityDenied {
        plugin_id: plugin_id.to_owned(),
        capability: "fs.read".to_owned(),
        detail: detail.to_owned(),
    }
}

/// Rejects any relative path whose `..` segments escape above its starting root.
fn has_parent_dir_escape(path: &Path) -> bool {
    let mut depth: isize = 0;
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    false
}
