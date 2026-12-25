//! Headless multi-root workspace kernel (`.code-workspace` lossless JSONC CST,
//! untitled multi-root promotion, cross-root fuzzy/search, and multi-repo Git aggregation).
//!
//! Implements `ADR-0005` Decision G (`DRS-329`).

pub mod format;
pub mod git;
pub mod search;
pub mod workspace;

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use format::{
    CodeWorkspaceFile, UntitledWorkspaceSession, WorkspaceFolderEntry, lexical_normalize,
    normalize_folder_path_for_save, resolve_folder_path,
};
pub use git::{GitRepoState, MultiRootGitAggregator};
pub use search::{
    MultiRootQuickOpenCandidate, MultiRootSearchJobHandle, MultiRootSearchMatch,
    RootIncludeScope, resolve_root_include_scopes,
};
pub use workspace::{MultiRootWorkspace, WorkspaceMode, WorkspaceRoot};

/// Stable identifier assigned to a [`WorkspaceRoot`] inside a [`MultiRootWorkspace`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RootId(pub u64);

impl fmt::Display for RootId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "root:{}", self.0)
    }
}

/// Errors returned by `.code-workspace` parsing, serialization, and multi-root operations.
#[derive(Debug, Error)]
pub enum MultiRootError {
    /// Source `.code-workspace` text failed strict JSONC parsing or schema validation.
    #[error("invalid .code-workspace file: {0}")]
    Parse(String),
    /// Filesystem I/O failure while reading or saving a `.code-workspace` file.
    #[error("workspace file I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// Caller passed an invalid permutation to [`MultiRootWorkspace::reorder_folders`].
    #[error("invalid folder reorder permutation: {0}")]
    InvalidReorder(String),
    /// Destination `.code-workspace` path had no parent directory.
    #[error("invalid workspace file path: {0}")]
    InvalidPath(std::path::PathBuf),
}
