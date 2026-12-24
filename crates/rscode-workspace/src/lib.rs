//! Headless workspace index contracts, VS Code central command bus, and keychord engine.

#![forbid(unsafe_code)]

pub mod commands;
pub mod fuzzy;
pub mod index;
pub mod keymap;
pub mod search;

use std::path::PathBuf;

pub use commands::{CommandDescriptor, CommandId, CommandRegistry};
pub use fuzzy::QuickOpenCandidate;
pub use index::WorkspaceIndex;
pub use keymap::{
    ChordOutcome, KeyChord, KeyMods, KeyStroke, KeyToken, KeybindingRule, KeychordMachine,
    KeymapError, Platform, WhenContext, WhenExpr,
};
pub use search::{
    BatchReplaceReport, FileSearchGroup, ProjectSearchQuery, ProjectSearchResults, SearchJobHandle,
    SearchMatch, apply_project_batch_replace,
};

/// Lightweight Git working-tree file status displayed in Explorer and tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitFileStatus {
    /// Unmodified tracked file.
    #[default]
    Clean,
    /// Modified in working tree.
    Modified,
    /// Newly added to index.
    Added,
    /// Deleted from working tree or index.
    Deleted,
    /// Renamed in index.
    Renamed,
    /// Untracked file.
    Untracked,
    /// Ignored by `.gitignore`.
    Ignored,
    /// Merge conflict.
    Conflicted,
}

/// Flattened visible tree row projected for `cpui::Tree` virtual rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlatTreeRow {
    /// Stable node identifier.
    pub node_id: u64,
    /// Indentation depth from workspace root (`0` = top-level child).
    pub depth: u16,
    /// Whether this entry is a directory.
    pub is_dir: bool,
    /// Whether a directory node is currently expanded.
    pub is_expanded: bool,
    /// File or directory basename.
    pub name: String,
    /// Workspace-relative path.
    pub rel_path: PathBuf,
    /// Current Git status decoration.
    pub git_status: GitFileStatus,
}
