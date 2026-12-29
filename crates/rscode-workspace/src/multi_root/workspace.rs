//! Core [`MultiRootWorkspace`] state machine managing `SingleFolder`, `UntitledMultiRoot`,
//! and `.code-workspace` `WorkspaceFile` modes (`ADR-0005` Decision G).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::format::{
    CodeWorkspaceFile, UntitledWorkspaceSession, WorkspaceFolderEntry,
    disambiguate_parent_suffixes, lexical_normalize, normalize_folder_path_for_save,
    resolve_folder_path, write_file_atomic,
};
use super::git::GitRepoState;
use super::search::{
    MultiRootQuickOpenCandidate, MultiRootSearchJobHandle, fuzzy_match_multi_root,
    spawn_multi_root_search,
};
use super::{MultiRootError, RootId};
use crate::index::WorkspaceIndex;
use crate::search::ProjectSearchQuery;
use crate::tasks::strip_windows_verbatim_prefix;

/// Workspace mode distinguishing single-folder, unsaved multi-root, and `.code-workspace` states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkspaceMode {
    /// Single opened folder (`<root>/.vscode/settings.json` serves as the `Workspace` layer).
    SingleFolder(PathBuf),
    /// Unsaved multi-root workspace promoted when adding a second folder (persisted in session
    /// storage until saved via [`MultiRootWorkspace::save_workspace_as`]).
    UntitledMultiRoot,
    /// Multi-root workspace backed by a `.code-workspace` JSONC file.
    WorkspaceFile(PathBuf),
}

/// One ordered folder entry inside a [`MultiRootWorkspace`].
pub struct WorkspaceRoot {
    /// Stable identifier assigned when this root joined the workspace.
    pub id: RootId,
    /// Display label (explicit `.code-workspace` `"name"`, or disambiguated folder basename).
    pub display_name: String,
    /// Normalized directory path on disk.
    pub root_path: PathBuf,
    /// Optional per-root file & fuzzy index.
    pub index: Option<WorkspaceIndex>,
    /// Optional per-root Git repository state (populated for `.git`-bearing roots).
    pub git_state: Option<GitRepoState>,
}

/// Ordered multi-root workspace container supporting smooth promotion from single-folder to
/// `UntitledMultiRoot` and lossless `.code-workspace` JSONC CST persistence.
pub struct MultiRootWorkspace {
    mode: WorkspaceMode,
    roots: Vec<WorkspaceRoot>,
    explicit_names: BTreeMap<RootId, String>,
    next_root_id: u64,
    workspace_settings: Map<String, Value>,
    backing_file: Option<CodeWorkspaceFile>,
    tasks: Option<Value>,
    launch: Option<Value>,
    extensions: Option<Value>,
    dirty: bool,
}

impl MultiRootWorkspace {
    /// Creates an empty [`WorkspaceMode::UntitledMultiRoot`] workspace with no folders.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            mode: WorkspaceMode::UntitledMultiRoot,
            roots: Vec::new(),
            explicit_names: BTreeMap::new(),
            next_root_id: 1,
            workspace_settings: Map::new(),
            backing_file: None,
            tasks: None,
            launch: None,
            extensions: None,
            dirty: false,
        }
    }

    /// Creates a [`WorkspaceMode::SingleFolder`] workspace for `root_path`.
    #[must_use]
    pub fn single_folder(root_path: PathBuf) -> Self {
        let normalized = normalize_root_path(&root_path);
        let id = RootId(1);
        let display_name = folder_basename(&normalized);
        Self {
            mode: WorkspaceMode::SingleFolder(normalized.clone()),
            roots: vec![WorkspaceRoot {
                id,
                display_name,
                root_path: normalized,
                index: None,
                git_state: None,
            }],
            explicit_names: BTreeMap::new(),
            next_root_id: 2,
            workspace_settings: Map::new(),
            backing_file: None,
            tasks: None,
            launch: None,
            extensions: None,
            dirty: false,
        }
    }

    /// Loads a `.code-workspace` JSONC file from disk, resolving relative folder paths against
    /// `path.parent()` and preserving the raw CST source for lossless saves.
    pub fn from_workspace_file(path: &Path) -> Result<Self, MultiRootError> {
        let clean_path = lexical_normalize(&strip_windows_verbatim_prefix(path));
        let raw = fs::read_to_string(&clean_path)?;
        Self::from_workspace_file_str(clean_path, &raw)
    }

    /// Parses a `.code-workspace` JSONC document from memory associated with `file_path`.
    pub fn from_workspace_file_str(
        file_path: PathBuf,
        jsonc_source: &str,
    ) -> Result<Self, MultiRootError> {
        let clean_file = lexical_normalize(&strip_windows_verbatim_prefix(&file_path));
        let parsed = CodeWorkspaceFile::parse(jsonc_source)?;
        let mut ws = Self {
            mode: WorkspaceMode::WorkspaceFile(clean_file.clone()),
            roots: Vec::with_capacity(parsed.folders.len()),
            explicit_names: BTreeMap::new(),
            next_root_id: 1,
            workspace_settings: parsed.settings.clone(),
            tasks: parsed.tasks.clone(),
            launch: parsed.launch.clone(),
            extensions: parsed.extensions.clone(),
            backing_file: Some(parsed.clone()),
            dirty: false,
        };
        for entry in &parsed.folders {
            let abs = resolve_folder_path(&entry.path, &clean_file);
            let _ = ws.push_root_inner(abs, entry.name.clone());
        }
        ws.recompute_display_names();
        Ok(ws)
    }

    /// Restores an [`WorkspaceMode::UntitledMultiRoot`] workspace from session storage.
    #[must_use]
    pub fn from_session_snapshot(snapshot: UntitledWorkspaceSession) -> Self {
        let mut ws = Self {
            mode: WorkspaceMode::UntitledMultiRoot,
            roots: Vec::with_capacity(snapshot.folders.len()),
            explicit_names: BTreeMap::new(),
            next_root_id: 1,
            workspace_settings: snapshot.settings,
            backing_file: None,
            tasks: snapshot.tasks,
            launch: snapshot.launch,
            extensions: snapshot.extensions,
            dirty: true,
        };
        for entry in snapshot.folders {
            let abs = normalize_root_path(Path::new(&entry.path));
            let _ = ws.push_root_inner(abs, entry.name);
        }
        ws.recompute_display_names();
        ws
    }

    /// Captures the current workspace state as an [`UntitledWorkspaceSession`] for storage.
    #[must_use]
    pub fn to_session_snapshot(&self) -> UntitledWorkspaceSession {
        let folders = self
            .roots
            .iter()
            .map(|r| WorkspaceFolderEntry {
                path: r.root_path.to_string_lossy().into_owned(),
                name: self.explicit_names.get(&r.id).cloned(),
            })
            .collect();
        UntitledWorkspaceSession {
            folders,
            settings: self.workspace_settings.clone(),
            tasks: self.tasks.clone(),
            launch: self.launch.clone(),
            extensions: self.extensions.clone(),
        }
    }

    /// Returns the current [`WorkspaceMode`].
    #[must_use]
    pub fn mode(&self) -> &WorkspaceMode {
        &self.mode
    }

    /// Returns `true` when operating in multi-root mode (`UntitledMultiRoot` or `WorkspaceFile`).
    #[must_use]
    pub fn is_multi_root_mode(&self) -> bool {
        !matches!(self.mode, WorkspaceMode::SingleFolder(_))
    }

    /// Returns `true` if in-memory folders or workspace settings have unsaved edits.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Returns the ordered list of workspace roots.
    #[must_use]
    pub fn roots(&self) -> &[WorkspaceRoot] {
        &self.roots
    }

    /// Returns a mutable slice of the ordered workspace roots.
    pub fn roots_mut(&mut self) -> &mut [WorkspaceRoot] {
        &mut self.roots
    }

    /// Looks up a root by its [`RootId`].
    #[must_use]
    pub fn root(&self, id: RootId) -> Option<&WorkspaceRoot> {
        self.roots.iter().find(|r| r.id == id)
    }

    /// Looks up a mutable root reference by its [`RootId`].
    pub fn root_mut(&mut self, id: RootId) -> Option<&mut WorkspaceRoot> {
        self.roots.iter_mut().find(|r| r.id == id)
    }

    /// Returns the raw `.code-workspace` `"settings"` object (empty in single-folder mode).
    #[must_use]
    pub fn workspace_settings(&self) -> &Map<String, Value> {
        &self.workspace_settings
    }

    /// Inserts, updates, or removes a key in the workspace-level `"settings"` object.
    pub fn set_workspace_setting(&mut self, key: impl Into<String>, value: Option<Value>) {
        let key = key.into();
        match value {
            Some(v) => {
                self.workspace_settings.insert(key, v);
            }
            None => {
                self.workspace_settings.remove(&key);
            }
        }
        self.dirty = true;
    }

    /// Replaces the in-memory workspace-level `"settings"` object (e.g. after external/CST save).
    pub fn replace_workspace_settings(&mut self, settings: Map<String, Value>) {
        self.workspace_settings = settings;
    }

    /// Returns the raw JSONC text of the backing `.code-workspace` file, if any.
    #[must_use]
    pub fn raw_workspace_file_source(&self) -> Option<&str> {
        self.backing_file.as_ref().map(CodeWorkspaceFile::raw_source)
    }

    /// Attaches a [`WorkspaceIndex`] to `id`. Returns `false` if `id` does not exist.
    pub fn set_root_index(&mut self, id: RootId, index: WorkspaceIndex) -> bool {
        if let Some(root) = self.root_mut(id) {
            root.index = Some(index);
            true
        } else {
            false
        }
    }

    /// Returns the display label for `id` (explicit name override or disambiguated basename).
    #[must_use]
    pub fn display_name_for_root(&self, id: RootId) -> Option<&str> {
        self.root(id).map(|r| r.display_name.as_str())
    }

    /// Resolves the owning [`WorkspaceRoot`] for `abs_path` using longest-prefix matching so
    /// nested roots claim files beneath them accurately.
    #[must_use]
    pub fn owner_root_for_path(&self, abs_path: &Path) -> Option<&WorkspaceRoot> {
        // Timeline passes relative paths for primary tabs and absolute paths for other roots.
        // Path::starts_with compares components directly, including drive and UNC prefixes.
        let raw = abs_path.as_os_str().as_encoded_bytes();
        let normalized = (raw.is_empty()
            || raw.starts_with(br"\\?\")
            || raw.starts_with(b"//?/")
            || abs_path.components().any(|c| matches!(c, Component::CurDir | Component::ParentDir)))
            .then(|| normalize_root_path(abs_path));
        let normalized_target = normalized.as_deref().unwrap_or(abs_path);
        let mut best: Option<(&WorkspaceRoot, usize)> = None;
        for root in &self.roots {
            if normalized_target.starts_with(&root.root_path) {
                let depth = root.root_path.components().count();
                if best.is_none_or(|(_, best_depth)| depth > best_depth) {
                    best = Some((root, depth));
                }
            }
        }
        best.map(|(root, _)| root)
    }

    /// Appends a folder to the workspace (deduplicating by normalized path).
    ///
    /// Adding a second distinct folder to a [`WorkspaceMode::SingleFolder`] workspace smoothly
    /// promotes it to [`WorkspaceMode::UntitledMultiRoot`].
    pub fn add_folder(&mut self, root_path: PathBuf, name: Option<String>) -> RootId {
        let normalized = normalize_root_path(&root_path);
        if let Some(existing) = self.roots.iter().find(|r| r.root_path == normalized) {
            let id = existing.id;
            if let Some(explicit) = name {
                self.explicit_names.insert(id, explicit);
                self.recompute_display_names();
                self.dirty = true;
            }
            return id;
        }

        let id = self.push_root_inner(normalized, name);
        if matches!(self.mode, WorkspaceMode::SingleFolder(_)) && self.roots.len() >= 2 {
            self.mode = WorkspaceMode::UntitledMultiRoot;
        }
        self.recompute_display_names();
        self.dirty = true;
        id
    }

    /// Removes the folder with `id` from the workspace, preserving multi-root mode if already
    /// promoted so workspace-level settings do not silently shift scope.
    pub fn remove_folder(&mut self, id: RootId) -> Option<WorkspaceRoot> {
        let pos = self.roots.iter().position(|r| r.id == id)?;
        let removed = self.roots.remove(pos);
        self.explicit_names.remove(&id);
        if matches!(self.mode, WorkspaceMode::SingleFolder(_)) && self.roots.is_empty() {
            self.mode = WorkspaceMode::UntitledMultiRoot;
        }
        self.recompute_display_names();
        self.dirty = true;
        Some(removed)
    }

    /// Reorders workspace roots according to `ordered_ids` (must be an exact permutation).
    pub fn reorder_folders(&mut self, ordered_ids: &[RootId]) -> Result<(), MultiRootError> {
        if ordered_ids.len() != self.roots.len() {
            return Err(MultiRootError::InvalidReorder(format!(
                "expected {} root IDs, got {}",
                self.roots.len(),
                ordered_ids.len()
            )));
        }
        let mut seen = HashSet::with_capacity(ordered_ids.len());
        let mut by_id: HashMap<RootId, WorkspaceRoot> =
            self.roots.drain(..).map(|r| (r.id, r)).collect();
        let mut reordered = Vec::with_capacity(ordered_ids.len());
        for &id in ordered_ids {
            if !seen.insert(id) {
                self.roots = by_id.into_values().chain(reordered).collect();
                return Err(MultiRootError::InvalidReorder(format!(
                    "duplicate root ID: {id}"
                )));
            }
            let Some(root) = by_id.remove(&id) else {
                self.roots = by_id.into_values().chain(reordered).collect();
                return Err(MultiRootError::InvalidReorder(format!(
                    "unknown root ID: {id}"
                )));
            };
            reordered.push(root);
        }
        self.roots = reordered;
        self.dirty = true;
        Ok(())
    }

    /// Serializes and saves the workspace to `dest_path` as a `.code-workspace` JSONC file.
    ///
    /// Same-volume folder paths are normalized to portable relative `/` paths. If this workspace
    /// was loaded from a `.code-workspace` file (or `dest_path` matches a loaded backing file),
    /// comments, blank lines, trailing commas, `tasks`, `launch`, `extensions`, and unknown keys
    /// are preserved losslessly via `jsonc-parser` CST edits.
    pub fn save_workspace_as(&mut self, dest_path: &Path) -> Result<String, MultiRootError> {
        let clean_dest = lexical_normalize(&strip_windows_verbatim_prefix(dest_path));
        if clean_dest.parent().is_none() {
            return Err(MultiRootError::InvalidPath(clean_dest));
        }
        let entries: Vec<WorkspaceFolderEntry> = self
            .roots
            .iter()
            .map(|r| WorkspaceFolderEntry {
                path: normalize_folder_path_for_save(&r.root_path, &clean_dest),
                name: self.explicit_names.get(&r.id).cloned(),
            })
            .collect();

        let serialized = if let Some(ref backing) = self.backing_file {
            backing.update_lossless(&entries, &self.workspace_settings)?
        } else {
            CodeWorkspaceFile::serialize_new(
                &entries,
                &self.workspace_settings,
                self.tasks.as_ref(),
                self.launch.as_ref(),
                self.extensions.as_ref(),
            )?
        };

        if let Some(parent) = clean_dest.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        write_file_atomic(&clean_dest, serialized.as_bytes())?;

        self.backing_file = Some(CodeWorkspaceFile::parse(&serialized)?);
        self.mode = WorkspaceMode::WorkspaceFile(clean_dest);
        self.dirty = false;
        Ok(serialized)
    }

    /// Runs cross-root Quick Open (`Cmd/Ctrl+P`) fuzzy matching across all indexed roots.
    #[must_use]
    pub fn fuzzy_match_files(&self, query: &str, limit: usize) -> Vec<MultiRootQuickOpenCandidate> {
        fuzzy_match_multi_root(self, query, limit)
    }

    /// Spawns a multi-root streaming regex/literal search supporting `./<folderName>/**`
    /// single-root scoping inside `query.include_globs`.
    pub fn spawn_project_search(
        &self,
        query: ProjectSearchQuery,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<MultiRootSearchJobHandle> {
        spawn_multi_root_search(self, query, wake)
    }

    fn push_root_inner(&mut self, root_path: PathBuf, explicit_name: Option<String>) -> RootId {
        let id = RootId(self.next_root_id);
        self.next_root_id += 1;
        let display_name = explicit_name
            .clone()
            .unwrap_or_else(|| folder_basename(&root_path));
        if let Some(name) = explicit_name {
            self.explicit_names.insert(id, name);
        }
        self.roots.push(WorkspaceRoot {
            id,
            display_name,
            root_path,
            index: None,
            git_state: None,
        });
        id
    }

    fn recompute_display_names(&mut self) {
        let mut base_counts: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, root) in self.roots.iter().enumerate() {
            if self.explicit_names.contains_key(&root.id) {
                continue;
            }
            let base = folder_basename(&root.root_path);
            base_counts.entry(base).or_default().push(idx);
        }

        let mut computed: HashMap<usize, String> = HashMap::new();
        for (base, indices) in base_counts {
            if indices.len() == 1 {
                computed.insert(indices[0], base);
                continue;
            }
            let suffixes = disambiguate_parent_suffixes(
                &indices
                    .iter()
                    .map(|&idx| self.roots[idx].root_path.as_path())
                    .collect::<Vec<_>>(),
            );
            for (idx, suffix) in indices.into_iter().zip(suffixes) {
                if suffix.is_empty() {
                    computed.insert(idx, base.clone());
                } else {
                    computed.insert(idx, format!("{base} ({suffix})"));
                }
            }
        }

        for (idx, root) in self.roots.iter_mut().enumerate() {
            if let Some(explicit) = self.explicit_names.get(&root.id) {
                root.display_name = explicit.clone();
            } else if let Some(label) = computed.get(&idx) {
                root.display_name = label.clone();
            }
        }
    }
}

fn normalize_root_path(path: &Path) -> PathBuf {
    lexical_normalize(&strip_windows_verbatim_prefix(path))
}

fn folder_basename(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
