//! Headless workspace index contracts, VS Code central command bus, and keychord engine.

#![forbid(unsafe_code)]

pub mod commands;
pub mod fuzzy;
pub mod git;
pub mod import;
pub mod index;
pub mod keymap;
pub mod local_history;
pub mod multi_root;
pub mod nls;
pub mod search;
pub mod settings;
pub mod tasks;
pub mod tree_projection;

use std::path::PathBuf;

pub use commands::{CommandDescriptor, CommandId, CommandRegistry};
pub use fuzzy::QuickOpenCandidate;
pub use git::{
    DEFAULT_HISTORY_LIMIT, GRAPH_COLOR_HEAD_REF, GRAPH_COLOR_REMOTE_REF, GRAPH_COLOR_TAG_REF,
    GitCommitDetails, GitCommitDiff, GitCommitFile, GitError, GitHistoryCommit, GitHistoryRef,
    GitHistorySnapshot, GitRefKind, GitScmSnapshot, GitScmWorker, ScmFileEntry, SwimlaneHalf,
    SwimlaneSegment, SwimlaneSegmentKind, assign_swimlanes, commit, discard_changes,
    parse_git_log_output, parse_porcelain_v2_z, read_commit_blob, read_commit_details,
    read_git_history, read_head_blob, read_index_blob, read_scm_snapshot, resolve_git_dir,
    revert_hunk_patch, stage_all, stage_file, stage_hunk_patch, unstage_all, unstage_file,
};
pub use index::WorkspaceIndex;
pub use keymap::{
    ChordOutcome, ExtensionKeybindingSpec, KeyChord, KeyMods, KeyStroke, KeyToken,
    KeybindingMutation, KeybindingOverride, KeybindingRule, KeybindingSource,
    KeybindingsWatchEvent, KeybindingsWatcher, KeychordMachine, KeymapError, Platform,
    WhenContext, WhenExpr, default_user_keybindings_path, mutate_keybindings_jsonc,
    parse_keybindings_jsonc, read_vscode_user_keybindings, vscode_user_keybindings_path,
};
pub use local_history::{
    LocalHistoryConfig, LocalHistoryEntry, LocalHistoryEvent, LocalHistoryManifest,
    LocalHistoryWorker, default_local_history_root, delete_history_entry,
    format_history_timestamp, list_history_entries, normalize_resource_key,
    read_history_entry_bytes, record_rename_history, record_snapshot, rename_history_entry_source,
    uri_hash_dir_name,
};
pub use multi_root::{
    CodeWorkspaceFile, GitRepoState, MultiRootError, MultiRootGitAggregator,
    MultiRootQuickOpenCandidate, MultiRootSearchJobHandle, MultiRootSearchMatch,
    MultiRootWorkspace, RootId, RootIncludeScope, UntitledWorkspaceSession, WorkspaceFolderEntry,
    WorkspaceMode, WorkspaceRoot, lexical_normalize, normalize_folder_path_for_save,
    resolve_folder_path, resolve_root_include_scopes,
};
pub use nls::{
    DEFAULT_LOCALE, LocaleSource, NlsCatalog, NlsCatalogBuilder, NlsKey, OfficialLanguagePack,
    ResolvedLocale, default_argv_path, detect_os_locale, format_template, normalize_locale_tag,
    official_language_packs, parse_mnemonic, read_argv_locale, read_argv_locale_str,
    resolve_desktop_locale, resolve_headless_locale, resolve_locale_with_sources,
    write_argv_locale, write_argv_locale_str,
};
pub use search::{
    BatchReplaceReport, FileSearchGroup, ProjectSearchQuery, ProjectSearchResults, SearchJobHandle,
    SearchMatch, apply_project_batch_replace,
};
pub use settings::{
    DEFAULT_EDITOR_FONT_FAMILY, DEFAULT_MONO_FONT_SIZE, ExtensionConfigProperty,
    ExtensionConfigSchema, MergedSettingDescriptor, MultiRootSettings, ResolvedSettings,
    SETTING_DESCRIPTORS, SecurityWarning, SettingDescriptor, SettingScope, SettingSupportTier,
    SettingValueType, SettingsError, SettingsLayer, SettingsWatchEvent, SettingsWatcher,
    TypedSettingValue, default_user_settings_path, find_descriptor, is_application_scoped,
    is_window_scoped, merge_extension_configs, mutate_jsonc_setting, parse_jsonc_object,
    read_jsonc_setting, read_vscode_user_settings, search_descriptors, tier_counts,
    vscode_user_settings_path,
};
pub use tasks::{
    ProblemMatcherKind, ProblemMatcherState, TaskDefinition, TaskDiagnostic,
    TaskDiagnosticSeverity, TaskEvent, TaskGroup, TaskHandle, TaskPresentation, TaskReveal,
    TaskRunner, TaskSource, TaskStream,
    default_build_task, detect_workspace_tasks, match_problem_line, parse_tasks_jsonc,
    strip_windows_verbatim_prefix,
};
pub use tree_projection::{CompactSegment, CompactTreeRow, flat_rows_to_compact_uncollapsed};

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
