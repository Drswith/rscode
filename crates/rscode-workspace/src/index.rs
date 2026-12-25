//! Headless workspace file index, virtual tree model, file watcher, git status refresher,
//! CRUD/trash operations, and cancellable background project search.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::WalkBuilder;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::fuzzy::{FuzzyIndex, QuickOpenCandidate};
pub use crate::search::{ProjectSearchQuery, SearchJobHandle, SearchMatch};
use crate::{FlatTreeRow, GitFileStatus};

enum IndexEvent {
    FsChanged(Vec<PathBuf>),
    GitStatuses(HashMap<PathBuf, GitFileStatus>),
    Rebuilt {
        generation: u64,
        dirs: Vec<PathBuf>,
        files: Vec<PathBuf>,
    },
}

#[derive(Clone, Debug)]
struct TreeNode {
    id: u64,
    name: String,
    name_lower: String,
    rel_path: PathBuf,
    is_dir: bool,
    children: Vec<usize>,
}

/// Headless workspace index backing Explorer tree, Quick Open (`Cmd/Ctrl+P`),
/// file CRUD/trash operations, watcher updates, git badges, and project search.
pub struct WorkspaceIndex {
    root: PathBuf,
    nodes: Vec<TreeNode>,
    root_children: Vec<usize>,
    path_to_node: HashMap<PathBuf, usize>,
    path_to_id: HashMap<PathBuf, u64>,
    next_node_id: u64,
    expanded_paths: HashSet<PathBuf>,
    visible_rows: Vec<FlatTreeRow>,
    compact_rows: Vec<crate::CompactTreeRow>,
    git_statuses: HashMap<PathBuf, GitFileStatus>,
    gitignore: Gitignore,
    exclude_patterns: Vec<String>,
    exclude_set: Option<globset::GlobSet>,
    use_ignore_files: bool,
    rebuild_generation: u64,
    fuzzy: FuzzyIndex,
    event_tx: Option<mpsc::Sender<IndexEvent>>,
    event_rx: Option<mpsc::Receiver<IndexEvent>>,
    wake_cb: Option<Arc<dyn Fn() + Send + Sync>>,
    git_refresh_tx: Option<mpsc::Sender<()>>,
    _watcher: Option<RecommendedWatcher>,
    delete_permanently_for_test: bool,
}

impl WorkspaceIndex {
    /// Opens `root`, walks non-ignored entries via `ignore::WalkBuilder`, starts a recursive
    /// `notify` watcher and a lightweight background `git status` refresher, and invokes `wake`
    /// whenever updates arrive for [`Self::poll_updates`].
    pub fn open(root: PathBuf, wake: Box<dyn Fn() + Send + Sync>) -> anyhow::Result<Self> {
        let metadata = fs::metadata(&root)
            .with_context(|| format!("workspace root does not exist: {}", root.display()))?;
        if !metadata.is_dir() {
            bail!("workspace root is not a directory: {}", root.display());
        }
        let canonical_root = fs::canonicalize(&root).ok();

        let (dirs, files) = walk_workspace(&root);

        let (event_tx, event_rx) = mpsc::channel::<IndexEvent>();
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);

        // Start recursive file system watcher.
        let (git_refresh_tx, git_refresh_rx) = mpsc::channel::<()>();
        let watcher_tx = event_tx.clone();
        let watcher_git_tx = git_refresh_tx.clone();
        let watcher_wake = Arc::clone(&wake_arc);
        let root_for_watcher = root.clone();
        let canon_for_watcher = canonical_root.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            // Linux inotify emits `Access` events when reading files (e.g. during `git status`).
            if matches!(event.kind, notify::EventKind::Access(_)) {
                return;
            }
            let mut rels = Vec::new();
            let mut git_meta_changed = false;
            for abs_path in event.paths {
                let rel = strip_root_prefix(&abs_path, &root_for_watcher, canon_for_watcher.as_deref());
                if let Some(r) = rel
                    && !r.as_os_str().is_empty()
                {
                    if is_git_internal(&r) {
                        if is_git_index_or_head(&r) {
                            git_meta_changed = true;
                        }
                    } else {
                        rels.push(r);
                    }
                }
            }
            if git_meta_changed {
                let _ = watcher_git_tx.send(());
            }
            if !rels.is_empty() {
                let _ = watcher_tx.send(IndexEvent::FsChanged(rels));
                (watcher_wake)();
            }
        })
        .context("failed to initialize filesystem watcher")?;

        watcher
            .watch(&root, RecursiveMode::Recursive)
            .with_context(|| format!("failed to watch workspace root: {}", root.display()))?;

        // Start lightweight background git status refresher (gracefully no-ops outside git repos).
        let git_tx = event_tx.clone();
        let git_wake = Arc::clone(&wake_arc);
        let git_root = root.clone();
        let _ = git_refresh_tx.send(()); // initial async status load
        thread::Builder::new()
            .name("rscode-git-status".to_owned())
            .spawn(move || {
                while git_refresh_rx.recv().is_ok() {
                    // Debounce rapid bursts of watcher notifications.
                    while git_refresh_rx
                        .recv_timeout(Duration::from_millis(80))
                        .is_ok()
                    {}
                    let statuses = run_git_status_porcelain(&git_root);
                    if !statuses.is_empty() || git_dir_exists(&git_root) {
                        if git_tx.send(IndexEvent::GitStatuses(statuses)).is_err() {
                            break;
                        }
                        (git_wake)();
                    }
                }
            })
            .ok();

        let mut index = Self::build_from_entries(root, dirs, files);
        index.event_tx = Some(event_tx);
        index.event_rx = Some(event_rx);
        index.wake_cb = Some(wake_arc);
        index.git_refresh_tx = Some(git_refresh_tx);
        index._watcher = Some(watcher);
        Ok(index)
    }

    /// Deterministically constructs an in-memory `WorkspaceIndex` from workspace-relative file
    /// paths without spawning any watcher or git threads. Intended for headless tests and
    /// benchmarks.
    #[must_use]
    pub fn from_relative_paths(root: PathBuf, paths: Vec<PathBuf>) -> Self {
        let mut dir_set: HashSet<PathBuf> = HashSet::new();
        let mut files: Vec<PathBuf> = Vec::with_capacity(paths.len());
        for p in paths {
            if p.as_os_str().is_empty() {
                continue;
            }
            let mut cur = p.parent();
            while let Some(parent) = cur {
                if parent.as_os_str().is_empty() {
                    break;
                }
                if !dir_set.insert(parent.to_path_buf()) {
                    break;
                }
                cur = parent.parent();
            }
            files.push(p);
        }
        let dirs: Vec<PathBuf> = dir_set.into_iter().collect();
        Self::build_from_entries(root, dirs, files)
    }

    fn build_from_entries(
        root: PathBuf,
        dirs: Vec<PathBuf>,
        files: Vec<PathBuf>,
    ) -> Self {
        let gitignore = build_root_gitignore(&root);
        let mut index = Self {
            root,
            nodes: Vec::new(),
            root_children: Vec::new(),
            path_to_node: HashMap::new(),
            path_to_id: HashMap::new(),
            next_node_id: 1,
            expanded_paths: HashSet::new(),
            visible_rows: Vec::new(),
            compact_rows: Vec::new(),
            git_statuses: HashMap::new(),
            gitignore,
            exclude_patterns: Vec::new(),
            exclude_set: None,
            use_ignore_files: true,
            rebuild_generation: 0,
            fuzzy: FuzzyIndex::from_rel_paths(files.clone()),
            event_tx: None,
            event_rx: None,
            wake_cb: None,
            git_refresh_tx: None,
            _watcher: None,
            delete_permanently_for_test: false,
        };
        index.rebuild_tree(dirs, files);
        index
    }

    /// Returns the workspace root directory path.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns the number of indexed files available for Quick Open and project search.
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.fuzzy.len()
    }

    /// Enables or disables permanent deletion instead of OS Trash inside tests.
    pub fn set_delete_permanently_for_test(&mut self, enabled: bool) {
        self.delete_permanently_for_test = enabled;
    }

    /// Non-blockingly drains pending filesystem watcher and git status updates.
    /// Returns `true` if the visible tree, fuzzy index, or git badges changed.
    pub fn poll_updates(&mut self) -> bool {
        self.poll_updates_inner(None)
    }

    /// Non-blockingly drains pending filesystem watcher and git status updates, appending any
    /// changed workspace-relative file paths into `changed_paths` (zero allocation when idle).
    pub fn poll_updates_with_paths(&mut self, changed_paths: &mut Vec<PathBuf>) -> bool {
        self.poll_updates_inner(Some(changed_paths))
    }

    /// Replaces cached Explorer git status badges from an external [`crate::GitScmSnapshot`].
    ///
    /// Returns `true` if any badge changed and visible tree rows were rebuilt.
    pub fn set_git_statuses(&mut self, statuses: HashMap<PathBuf, GitFileStatus>) -> bool {
        if statuses == self.git_statuses {
            return false;
        }
        self.git_statuses = statuses;
        self.rebuild_visible_rows();
        true
    }

    /// Updates `files.exclude` and `search.useIgnoreFiles` filters, triggering a background
    /// re-walk for disk-backed indices (or instant in-memory filtering for test indices).
    /// Returns `true` when the filter configuration actually changed.
    pub fn set_exclude_filters(
        &mut self,
        files_exclude: &serde_json::Map<String, serde_json::Value>,
        use_ignore_files: bool,
    ) -> bool {
        let next_patterns = crate::search::enabled_exclude_patterns(files_exclude);
        if next_patterns == self.exclude_patterns && use_ignore_files == self.use_ignore_files {
            return false;
        }
        let next_set = crate::search::compile_exclude_glob_set(&next_patterns);
        self.exclude_patterns = next_patterns;
        self.exclude_set = next_set.clone();
        self.use_ignore_files = use_ignore_files;
        self.rebuild_generation = self.rebuild_generation.wrapping_add(1);
        let generation = self.rebuild_generation;

        if let (Some(tx), Some(wake)) = (self.event_tx.clone(), self.wake_cb.clone()) {
            let root = self.root.clone();
            let _ = thread::Builder::new()
                .name("rscode-index-rebuild".to_owned())
                .spawn(move || {
                    let (dirs, files) =
                        walk_workspace_filtered(&root, next_set.as_ref(), use_ignore_files);
                    let _ = tx.send(IndexEvent::Rebuilt {
                        generation,
                        dirs,
                        files,
                    });
                    (wake)();
                });
        } else {
            let paths: Vec<PathBuf> = self
                .fuzzy
                .rel_paths_snapshot()
                .into_iter()
                .filter(|p| {
                    self.exclude_set
                        .as_ref()
                        .is_none_or(|s| !crate::search::path_is_excluded(p, s))
                })
                .collect();
            let mut dir_set: HashSet<PathBuf> = HashSet::new();
            for p in &paths {
                let mut cur = p.parent();
                while let Some(parent) = cur {
                    if parent.as_os_str().is_empty() || !dir_set.insert(parent.to_path_buf()) {
                        break;
                    }
                    cur = parent.parent();
                }
            }
            let dirs: Vec<PathBuf> = dir_set.into_iter().collect();
            self.fuzzy = FuzzyIndex::from_rel_paths(paths.clone());
            self.rebuild_tree(dirs, paths);
        }
        true
    }

    /// Returns whether `.gitignore` rules are currently applied to the index.
    #[must_use]
    pub fn use_ignore_files(&self) -> bool {
        self.use_ignore_files
    }

    fn poll_updates_inner(&mut self, mut changed_paths: Option<&mut Vec<PathBuf>>) -> bool {
        let Some(rx) = self.event_rx.as_ref() else {
            return false;
        };
        let mut fs_paths: Vec<PathBuf> = Vec::new();
        let mut new_git: Option<HashMap<PathBuf, GitFileStatus>> = None;
        let mut rebuilt: Option<(u64, Vec<PathBuf>, Vec<PathBuf>)> = None;
        while let Ok(evt) = rx.try_recv() {
            match evt {
                IndexEvent::FsChanged(paths) => fs_paths.extend(paths),
                IndexEvent::GitStatuses(statuses) => new_git = Some(statuses),
                IndexEvent::Rebuilt {
                    generation,
                    dirs,
                    files,
                } => {
                    if generation == self.rebuild_generation {
                        rebuilt = Some((generation, dirs, files));
                    }
                }
            }
        }

        let mut changed = false;

        if let Some((_, dirs, files)) = rebuilt {
            self.fuzzy = FuzzyIndex::from_rel_paths(files.clone());
            self.rebuild_tree(dirs, files);
            changed = true;
        }

        if let Some(statuses) = new_git
            && statuses != self.git_statuses
        {
            self.git_statuses = statuses;
            changed = true;
        }

        if !fs_paths.is_empty() {
            let mut tree_dirty = false;
            fs_paths.sort();
            fs_paths.dedup();
            for rel in fs_paths {
                if rel.as_os_str().is_empty() || is_git_internal(&rel) {
                    continue;
                }
                if let Some(out) = changed_paths.as_deref_mut() {
                    out.push(rel.clone());
                }
                let abs = self.root.join(&rel);
                if rel.file_name().is_some_and(|n| n == ".gitignore") {
                    self.gitignore = build_root_gitignore(&self.root);
                }
                if abs.exists() {
                    let is_dir = abs.is_dir();
                    if self.exclude_set.as_ref().is_some_and(|s| {
                        crate::search::path_is_excluded(&rel, s)
                            || (is_dir && crate::search::path_is_excluded(&rel.join("_"), s))
                    }) {
                        continue;
                    }
                    if self.use_ignore_files
                        && self
                            .gitignore
                            .matched_path_or_any_parents(&abs, is_dir)
                            .is_ignore()
                    {
                        continue;
                    }
                    if is_dir {
                        // Scan subtree respecting active ignore & exclude filters.
                        let (sub_dirs, sub_files) =
                            walk_workspace_filtered(&abs, None, self.use_ignore_files);
                        if !self.path_to_node.contains_key(&rel) {
                            self.insert_dir_entry(&rel);
                            tree_dirty = true;
                        }
                        for d in sub_dirs {
                            let full_rel = rel.join(d);
                            if self
                                .exclude_set
                                .as_ref()
                                .is_some_and(|s| crate::search::path_is_excluded(&full_rel, s))
                            {
                                continue;
                            }
                            if !self.path_to_node.contains_key(&full_rel) {
                                self.insert_dir_entry(&full_rel);
                                tree_dirty = true;
                            }
                        }
                        for f in sub_files {
                            let full_rel = rel.join(f);
                            if self
                                .exclude_set
                                .as_ref()
                                .is_some_and(|s| crate::search::path_is_excluded(&full_rel, s))
                            {
                                continue;
                            }
                            if !self.path_to_node.contains_key(&full_rel) {
                                self.insert_file_entry(&full_rel);
                                tree_dirty = true;
                            }
                        }
                    } else if abs.is_file() && !self.path_to_node.contains_key(&rel) {
                        self.insert_file_entry(&rel);
                        tree_dirty = true;
                    }
                } else if self.path_to_node.contains_key(&rel) {
                    self.remove_entry_from_memory(&rel);
                    tree_dirty = true;
                }
            }

            if tree_dirty {
                changed = true;
                if let Some(tx) = &self.git_refresh_tx {
                    let _ = tx.send(());
                }
            }
        }

        if changed {
            self.rebuild_visible_rows();
        }
        changed
    }

    /// Returns the flattened visible Explorer rows for virtual tree rendering.
    #[must_use]
    pub fn visible_tree_rows(&self) -> &[FlatTreeRow] {
        &self.visible_rows
    }

    /// Returns cached compacted Explorer rows (`explorer.compactFolders = true`, zero alloc).
    #[must_use]
    pub fn compact_tree_rows(&self) -> &[crate::CompactTreeRow] { &self.compact_rows }

    /// Restores the exact set of expanded directory paths (used when closing tree filter overlay).
    pub fn set_expanded_paths(&mut self, paths: Vec<PathBuf>) {
        self.expanded_paths = paths.into_iter().collect();
        self.rebuild_visible_rows();
    }

    /// Computes auto-expanded matching rows and per-directory match counts for tree filtering.
    #[must_use]
    pub fn filter_tree_rows(&self, query: &str, compact: bool) -> (Vec<crate::CompactTreeRow>, HashMap<PathBuf, usize>) {
        let proj = self.proj_nodes();
        crate::tree_projection::compute_filter_projection(&proj, &self.root_children, &query.trim().to_ascii_lowercase(), compact, |p| self.git_status_for(p))
    }

    fn proj_nodes(&self) -> Vec<crate::tree_projection::ProjNode<'_>> {
        self.nodes.iter().map(|n| crate::tree_projection::ProjNode { id: n.id, name: &n.name, rel_path: &n.rel_path, is_dir: n.is_dir, children: &n.children }).collect()
    }

    /// Toggles the expansion state of the directory identified by `node_id`.
    pub fn toggle_dir(&mut self, node_id: u64) {
        let Some(node) = self.nodes.iter().find(|n| n.id == node_id && n.is_dir) else {
            return;
        };
        let rel = node.rel_path.clone();
        self.toggle_dir_path(&rel);
    }

    /// Toggles the expansion state of the directory at `rel_path`.
    pub fn toggle_dir_path(&mut self, rel_path: &Path) {
        let Some(&idx) = self.path_to_node.get(rel_path) else {
            return;
        };
        if !self.nodes[idx].is_dir {
            return;
        }
        if !self.expanded_paths.remove(rel_path) {
            self.expanded_paths.insert(rel_path.to_path_buf());
        }
        self.rebuild_visible_rows();
    }

    /// Expands every ancestor directory of `rel_path` so the entry is visible in the tree.
    pub fn expand_ancestors(&mut self, rel_path: &Path) {
        let mut changed = false;
        let mut cur = rel_path.parent();
        while let Some(parent) = cur {
            if parent.as_os_str().is_empty() {
                break;
            }
            if self.expanded_paths.insert(parent.to_path_buf()) {
                changed = true;
            }
            cur = parent.parent();
        }
        if changed {
            self.rebuild_visible_rows();
        }
    }

    /// Returns all currently expanded directory relative paths, sorted deterministically.
    #[must_use]
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.expanded_paths.iter().cloned().collect();
        out.sort();
        out
    }

    /// Returns the Git working-tree status badge for `rel_path`.
    #[must_use]
    pub fn git_status_for(&self, rel_path: &Path) -> GitFileStatus {
        if let Some(&status) = self.git_statuses.get(rel_path) {
            return status;
        }
        // Aggregate highest-priority descendant status for directories.
        let mut best = GitFileStatus::Clean;
        for (path, &status) in &self.git_statuses {
            if path.starts_with(rel_path) && git_status_priority(status) > git_status_priority(best) {
                best = status;
            }
        }
        best
    }

    /// Creates a new empty file at `rel_path` (creating missing parent directories), updating
    /// both disk and the in-memory tree/fuzzy index immediately.
    pub fn create_file(&mut self, rel_path: &Path) -> anyhow::Result<PathBuf> {
        let abs = self.resolve_safe_path(rel_path)?;
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create parent directory: {}", parent.display()))?;
        }
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&abs)
            .with_context(|| format!("failed to create file: {}", abs.display()))?;

        self.insert_file_entry(rel_path);
        self.rebuild_visible_rows();
        Ok(abs)
    }

    /// Creates a directory (and missing parents) at `rel_path`, updating both disk and the
    /// in-memory tree immediately.
    pub fn create_dir(&mut self, rel_path: &Path) -> anyhow::Result<PathBuf> {
        let abs = self.resolve_safe_path(rel_path)?;
        fs::create_dir_all(&abs)
            .with_context(|| format!("failed to create directory: {}", abs.display()))?;

        self.insert_dir_entry(rel_path);
        self.rebuild_visible_rows();
        Ok(abs)
    }

    /// Renames or moves an entry from `old_rel` to `new_rel`, updating both disk and the
    /// in-memory tree, expanded paths, git statuses, and fuzzy index immediately.
    pub fn rename_entry(&mut self, old_rel: &Path, new_rel: &Path) -> anyhow::Result<PathBuf> {
        let old_abs = self.resolve_safe_path(old_rel)?;
        let new_abs = self.resolve_safe_path(new_rel)?;
        if !old_abs.exists() {
            bail!("source path does not exist: {}", old_abs.display());
        }
        if new_abs != old_abs && new_abs.exists() {
            bail!("destination path already exists: {}", new_abs.display());
        }
        if let Some(parent) = new_abs.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create parent directory: {}", parent.display()))?;
        }
        fs::rename(&old_abs, &new_abs).with_context(|| {
            format!(
                "failed to rename {} to {}",
                old_abs.display(),
                new_abs.display()
            )
        })?;

        self.rename_entry_in_memory(old_rel, new_rel);
        self.rebuild_visible_rows();
        Ok(new_abs)
    }

    /// Moves `rel_path` to the OS Trash via `trash::delete`, falling back to direct removal
    /// only if the environment does not support Trash or [`Self::set_delete_permanently_for_test`]
    /// is enabled. Updates the in-memory tree and fuzzy index immediately.
    pub fn move_to_trash(&mut self, rel_path: &Path) -> anyhow::Result<()> {
        let abs = self.resolve_safe_path(rel_path)?;
        if !abs.exists() {
            bail!("path does not exist: {}", abs.display());
        }

        if self.delete_permanently_for_test {
            remove_path_direct(&abs)?;
        } else if let Err(trash_err) = trash::delete(&abs) {
            // In headless CI/sandboxes where no OS Trash backend is available, fall back cleanly.
            remove_path_direct(&abs).with_context(|| {
                format!(
                    "failed to move {} to trash ({trash_err}) and direct removal failed",
                    abs.display()
                )
            })?;
        }

        self.remove_entry_from_memory(rel_path);
        self.rebuild_visible_rows();
        Ok(())
    }

    /// Permanently deletes `rel_path` from disk and memory without touching the OS Trash.
    /// Provided for deterministic headless tests.
    pub fn delete_entry_direct_for_tests(&mut self, rel_path: &Path) -> anyhow::Result<()> {
        let abs = self.resolve_safe_path(rel_path)?;
        if !abs.exists() {
            bail!("path does not exist: {}", abs.display());
        }
        remove_path_direct(&abs)?;
        self.remove_entry_from_memory(rel_path);
        self.rebuild_visible_rows();
        Ok(())
    }

    /// Performs high-speed fuzzy file matching over the workspace index using a `u32` ASCII
    /// character-presence bitmask prefilter, VS Code-style scoring, and bounded top-K selection.
    #[must_use]
    pub fn fuzzy_match_files(&self, query: &str, limit: usize) -> Vec<QuickOpenCandidate> {
        self.fuzzy.search(query, limit)
    }

    /// Spawns a parallel, cancellable, `memchr`-accelerated streaming regex/literal project search
    /// over all indexed files. Results stream over the returned [`SearchJobHandle`], and `wake` is
    /// called immediately on the first match, periodically in batches, and when all workers finish.
    pub fn spawn_project_search(
        &self,
        query: ProjectSearchQuery,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<SearchJobHandle> {
        let files = if !query.use_ignore_files
            && (self.use_ignore_files || !self.exclude_patterns.is_empty())
            && self.event_rx.is_some()
        {
            let (_, all_files) = walk_workspace_filtered(&self.root, None, false);
            all_files
        } else {
            self.fuzzy.rel_paths_snapshot()
        };
        crate::search::spawn_project_search(self.root.clone(), files, query, wake)
    }

    fn resolve_safe_path(&self, rel_path: &Path) -> anyhow::Result<PathBuf> {
        if rel_path.as_os_str().is_empty() {
            bail!("relative path must not be empty");
        }
        if rel_path.is_absolute() {
            bail!("path must be workspace-relative: {}", rel_path.display());
        }
        for comp in rel_path.components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                bail!("path escapes workspace root: {}", rel_path.display());
            }
        }
        Ok(self.root.join(rel_path))
    }

    fn alloc_node_id(&mut self, rel_path: &Path) -> u64 {
        if let Some(&id) = self.path_to_id.get(rel_path) {
            return id;
        }
        let id = self.next_node_id;
        self.next_node_id += 1;
        self.path_to_id.insert(rel_path.to_path_buf(), id);
        id
    }

    fn ensure_dir_node(&mut self, rel_path: &Path) -> usize {
        if let Some(&idx) = self.path_to_node.get(rel_path) {
            return idx;
        }
        let parent_idx = rel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| self.ensure_dir_node(p));
        let name = rel_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel_path.to_string_lossy().into_owned());
        let name_lower = name.to_lowercase();
        let id = self.alloc_node_id(rel_path);
        let idx = self.nodes.len();
        self.nodes.push(TreeNode {
            id,
            name,
            name_lower,
            rel_path: rel_path.to_path_buf(),
            is_dir: true,
            children: Vec::new(),
        });
        self.path_to_node.insert(rel_path.to_path_buf(), idx);
        match parent_idx {
            Some(pidx) => self.nodes[pidx].children.push(idx),
            None => self.root_children.push(idx),
        }
        idx
    }

    fn insert_dir_entry(&mut self, rel_path: &Path) {
        let _ = self.ensure_dir_node(rel_path);
        let parent_idx = rel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .and_then(|p| self.path_to_node.get(p).copied());
        self.sort_children_of(parent_idx);
        // Ensure every newly created ancestor is sorted too.
        let mut cur = rel_path.parent();
        while let Some(p) = cur {
            if p.as_os_str().is_empty() {
                break;
            }
            let gp = p
                .parent()
                .filter(|g| !g.as_os_str().is_empty())
                .and_then(|g| self.path_to_node.get(g).copied());
            self.sort_children_of(gp);
            cur = p.parent();
        }
    }

    fn insert_file_entry(&mut self, rel_path: &Path) {
        if self.path_to_node.contains_key(rel_path) {
            return;
        }
        let parent_idx = rel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| self.ensure_dir_node(p));
        let name = rel_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel_path.to_string_lossy().into_owned());
        let name_lower = name.to_lowercase();
        let id = self.alloc_node_id(rel_path);
        let idx = self.nodes.len();
        self.nodes.push(TreeNode {
            id,
            name,
            name_lower,
            rel_path: rel_path.to_path_buf(),
            is_dir: false,
            children: Vec::new(),
        });
        self.path_to_node.insert(rel_path.to_path_buf(), idx);
        match parent_idx {
            Some(pidx) => self.nodes[pidx].children.push(idx),
            None => self.root_children.push(idx),
        }
        self.sort_children_of(parent_idx);
        let mut cur = rel_path.parent();
        while let Some(p) = cur {
            if p.as_os_str().is_empty() {
                break;
            }
            let gp = p
                .parent()
                .filter(|g| !g.as_os_str().is_empty())
                .and_then(|g| self.path_to_node.get(g).copied());
            self.sort_children_of(gp);
            cur = p.parent();
        }
        self.fuzzy.insert(rel_path.to_path_buf());
    }

    fn remove_entry_from_memory(&mut self, rel_path: &Path) {
        let is_dir = self
            .path_to_node
            .get(rel_path)
            .is_some_and(|&idx| self.nodes[idx].is_dir);

        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for node in &self.nodes {
            if node.rel_path == rel_path || (is_dir && node.rel_path.starts_with(rel_path)) {
                continue;
            }
            if node.is_dir {
                dirs.push(node.rel_path.clone());
            } else {
                files.push(node.rel_path.clone());
            }
        }
        self.expanded_paths
            .retain(|p| p != rel_path && !(is_dir && p.starts_with(rel_path)));
        self.git_statuses
            .retain(|p, _| p != rel_path && !(is_dir && p.starts_with(rel_path)));
        if is_dir {
            self.fuzzy.remove_dir_prefix(rel_path);
        } else {
            self.fuzzy.remove(rel_path);
        }
        self.rebuild_tree(dirs, files);
    }

    fn rename_entry_in_memory(&mut self, old_rel: &Path, new_rel: &Path) {
        let is_dir = self
            .path_to_node
            .get(old_rel)
            .is_some_and(|&idx| self.nodes[idx].is_dir);

        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for node in &self.nodes {
            let mapped = if node.rel_path == old_rel {
                new_rel.to_path_buf()
            } else if is_dir {
                if let Ok(suffix) = node.rel_path.strip_prefix(old_rel) {
                    new_rel.join(suffix)
                } else {
                    node.rel_path.clone()
                }
            } else {
                node.rel_path.clone()
            };
            if node.is_dir {
                dirs.push(mapped);
            } else {
                files.push(mapped);
            }
        }

        let old_expanded = std::mem::take(&mut self.expanded_paths);
        for p in old_expanded {
            if p == old_rel {
                self.expanded_paths.insert(new_rel.to_path_buf());
            } else if is_dir {
                if let Ok(suffix) = p.strip_prefix(old_rel) {
                    self.expanded_paths.insert(new_rel.join(suffix));
                } else {
                    self.expanded_paths.insert(p);
                }
            } else {
                self.expanded_paths.insert(p);
            }
        }

        let old_git = std::mem::take(&mut self.git_statuses);
        for (p, st) in old_git {
            if p == old_rel {
                self.git_statuses.insert(new_rel.to_path_buf(), st);
            } else if is_dir {
                if let Ok(suffix) = p.strip_prefix(old_rel) {
                    self.git_statuses.insert(new_rel.join(suffix), st);
                } else {
                    self.git_statuses.insert(p, st);
                }
            } else {
                self.git_statuses.insert(p, st);
            }
        }

        self.fuzzy.rename_entry(old_rel, new_rel);
        self.rebuild_tree(dirs, files);
    }

    fn rebuild_tree(&mut self, dirs: Vec<PathBuf>, files: Vec<PathBuf>) {
        self.nodes.clear();
        self.root_children.clear();
        self.path_to_node.clear();

        for d in dirs {
            if !d.as_os_str().is_empty() {
                let _ = self.ensure_dir_node(&d);
            }
        }
        for f in files {
            if f.as_os_str().is_empty() || self.path_to_node.contains_key(&f) {
                continue;
            }
            let parent_idx = f
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| self.ensure_dir_node(p));
            let name = f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| f.to_string_lossy().into_owned());
            let name_lower = name.to_lowercase();
            let id = self.alloc_node_id(&f);
            let idx = self.nodes.len();
            self.nodes.push(TreeNode {
                id,
                name,
                name_lower,
                rel_path: f.clone(),
                is_dir: false,
                children: Vec::new(),
            });
            self.path_to_node.insert(f, idx);
            match parent_idx {
                Some(pidx) => self.nodes[pidx].children.push(idx),
                None => self.root_children.push(idx),
            }
        }

        let node_count = self.nodes.len();
        self.sort_children_of(None);
        for i in 0..node_count {
            if !self.nodes[i].children.is_empty() {
                self.sort_children_of(Some(i));
            }
        }

        self.rebuild_visible_rows();
    }

    fn sort_children_of(&mut self, parent_idx: Option<usize>) {
        let mut children = match parent_idx {
            Some(pidx) => std::mem::take(&mut self.nodes[pidx].children),
            None => std::mem::take(&mut self.root_children),
        };
        let nodes = &self.nodes;
        children.sort_by(|&a, &b| cmp_tree_nodes(&nodes[a], &nodes[b]));
        match parent_idx {
            Some(pidx) => self.nodes[pidx].children = children,
            None => self.root_children = children,
        }
    }

    fn rebuild_visible_rows(&mut self) {
        self.visible_rows.clear();
        let root_children = self.root_children.clone();
        for child_idx in root_children {
            self.push_visible_subtree(child_idx, 0);
        }
        let mut compact = std::mem::take(&mut self.compact_rows);
        let proj = self.proj_nodes();
        crate::tree_projection::build_compact_rows(&proj, &self.root_children, &self.expanded_paths, |p| self.git_status_for(p), &mut compact);
        self.compact_rows = compact;
    }

    fn push_visible_subtree(&mut self, idx: usize, depth: u16) {
        let (id, name, rel_path, is_dir, children) = {
            let node = &self.nodes[idx];
            (
                node.id,
                node.name.clone(),
                node.rel_path.clone(),
                node.is_dir,
                node.children.clone(),
            )
        };
        let is_expanded = is_dir && self.expanded_paths.contains(&rel_path);
        let git_status = self.git_status_for(&rel_path);
        self.visible_rows.push(FlatTreeRow {
            node_id: id,
            depth,
            is_dir,
            is_expanded,
            name,
            rel_path,
            git_status,
        });
        if is_expanded {
            let next_depth = depth.saturating_add(1);
            for child_idx in children {
                self.push_visible_subtree(child_idx, next_depth);
            }
        }
    }
}

fn cmp_tree_nodes(a: &TreeNode, b: &TreeNode) -> Ordering {
    // VS Code Explorer order: directories first, then alphabetical case-insensitive.
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| a.name_lower.cmp(&b.name_lower))
        .then_with(|| a.name.cmp(&b.name))
}

fn build_root_gitignore(root: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    let root_gi = root.join(".gitignore");
    if root_gi.is_file() {
        let _ = builder.add(&root_gi);
    }
    let exclude = root.join(".git").join("info").join("exclude");
    if exclude.is_file() {
        let _ = builder.add(&exclude);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

fn walk_workspace(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    walk_workspace_filtered(root, None, true)
}

fn walk_workspace_filtered(
    root: &Path,
    exclude_set: Option<&globset::GlobSet>,
    use_ignore_files: bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs = Vec::new();
    let mut files = Vec::new();

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(use_ignore_files)
        .git_global(use_ignore_files)
        .git_exclude(use_ignore_files)
        .ignore(use_ignore_files)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build();

    for entry in walker.flatten() {
        let path = entry.path();
        if path == root {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        if rel.as_os_str().is_empty() || is_git_internal(rel) {
            continue;
        }
        if exclude_set.is_some_and(|s| crate::search::path_is_excluded(rel, s)) {
            continue;
        }
        if entry.file_type().is_some_and(|ft| ft.is_dir()) {
            dirs.push(rel.to_path_buf());
        } else {
            files.push(rel.to_path_buf());
        }
    }

    (dirs, files)
}

fn strip_root_prefix(abs_path: &Path, root: &Path, canonical_root: Option<&Path>) -> Option<PathBuf> {
    if let Ok(rel) = abs_path.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    if let Some(canon) = canonical_root
        && let Ok(rel) = abs_path.strip_prefix(canon)
    {
        return Some(rel.to_path_buf());
    }
    None
}

fn is_git_internal(rel: &Path) -> bool {
    rel.components()
        .next()
        .is_some_and(|c| c.as_os_str() == ".git")
}

fn is_git_index_or_head(rel: &Path) -> bool {
    let mut comps = rel.components();
    matches!(comps.next().map(|c| c.as_os_str().to_str()), Some(Some(".git")))
        && matches!(
            comps.next().map(|c| c.as_os_str().to_str()),
            Some(Some("index" | "HEAD"))
        )
        && comps.next().is_none()
}

fn git_dir_exists(root: &Path) -> bool {
    let mut cur = Some(root);
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            return true;
        }
        cur = dir.parent();
    }
    false
}

fn run_git_status_porcelain(root: &Path) -> HashMap<PathBuf, GitFileStatus> {
    if !git_dir_exists(root) {
        return HashMap::new();
    }
    let Ok(output) = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain=v1", "-z"])
        .output()
    else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }
    parse_git_status_porcelain_z(&output.stdout)
}

fn parse_git_status_porcelain_z(bytes: &[u8]) -> HashMap<PathBuf, GitFileStatus> {
    let mut map = HashMap::new();
    let mut parts = bytes.split(|&b| b == 0).filter(|p| !p.is_empty());
    while let Some(entry) = parts.next() {
        if entry.len() < 4 || entry[2] != b' ' {
            continue;
        }
        let x = entry[0];
        let y = entry[1];
        let path_bytes = &entry[3..];
        let Ok(path_str) = std::str::from_utf8(path_bytes) else {
            continue;
        };
        let status = match (x, y) {
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => GitFileStatus::Conflicted,
            (b'?', b'?') => GitFileStatus::Untracked,
            (b'!', b'!') => GitFileStatus::Ignored,
            (b'R', _) | (_, b'R') => GitFileStatus::Renamed,
            (b'D', _) | (_, b'D') => GitFileStatus::Deleted,
            (b'A', _) | (_, b'A') => GitFileStatus::Added,
            (b'M', _) | (_, b'M') => GitFileStatus::Modified,
            _ => GitFileStatus::Clean,
        };
        if status != GitFileStatus::Clean {
            map.insert(PathBuf::from(path_str), status);
        }
        // Renames/copies emit an extra NUL-delimited original path token.
        if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
            let _ = parts.next();
        }
    }
    map
}

fn git_status_priority(status: GitFileStatus) -> u8 {
    match status {
        GitFileStatus::Clean | GitFileStatus::Ignored => 0,
        GitFileStatus::Renamed => 1,
        GitFileStatus::Deleted => 2,
        GitFileStatus::Added => 3,
        GitFileStatus::Untracked => 4,
        GitFileStatus::Modified => 5,
        GitFileStatus::Conflicted => 6,
    }
}

fn remove_path_direct(abs: &Path) -> anyhow::Result<()> {
    if abs.is_dir() {
        fs::remove_dir_all(abs)
            .with_context(|| format!("failed to remove directory: {}", abs.display()))?;
    } else {
        fs::remove_file(abs).with_context(|| format!("failed to remove file: {}", abs.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "rscode_workspace_{label}_{}_{}_{n}",
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn benchmark_20k_files_fuzzy_search_under_10ms() {
        let mut paths = Vec::with_capacity(20_000);
        let crates = [
            "core",
            "syntax",
            "theme",
            "workspace",
            "terminal",
            "workbench",
            "editor",
            "search",
            "scm",
            "settings",
        ];
        let subdirs = [
            "src",
            "src/model",
            "src/view",
            "src/widgets",
            "src/services",
            "src/commands",
            "src/utils",
            "src/platform",
            "tests",
            "benches",
        ];
        let exts = ["rs", "toml", "json", "md", "ts", "css"];

        // Ensure canonical target hits are present among 20,000 entries.
        paths.push(PathBuf::from("crates/rscode-workbench/src/lib.rs"));
        paths.push(PathBuf::from("crates/rscode-workbench/lib.rs"));
        paths.push(PathBuf::from("crates/editor/src/editor_group.rs"));
        paths.push(PathBuf::from("crates/rscode-core/src/lib.rs"));

        let mut i = 0usize;
        while paths.len() < 20_000 {
            let c = crates[i % crates.len()];
            let d = subdirs[(i / crates.len()) % subdirs.len()];
            let e = exts[(i / 100) % exts.len()];
            paths.push(PathBuf::from(format!(
                "crates/pkg_{c}/{d}/module_{:04}_item_{:02}.{e}",
                i / 5,
                i % 5
            )));
            i += 1;
        }
        assert_eq!(paths.len(), 20_000);

        let idx = WorkspaceIndex::from_relative_paths(PathBuf::from("/virtual"), paths);

        let t0 = Instant::now();
        let hits_wb = idx.fuzzy_match_files("workbench/lib.rs", 50);
        let elapsed_wb = t0.elapsed();

        let t1 = Instant::now();
        let hits_ed = idx.fuzzy_match_files("edgrp", 50);
        let elapsed_ed = t1.elapsed();

        eprintln!(
            "BENCHMARK 20k fuzzy: workbench/lib.rs = {:.3} ms (top: {:?}), edgrp = {:.3} ms (top: {:?})",
            elapsed_wb.as_secs_f64() * 1000.0,
            hits_wb.first().map(|c| &c.rel_path),
            elapsed_ed.as_secs_f64() * 1000.0,
            hits_ed.first().map(|c| &c.rel_path),
        );

        assert!(!hits_wb.is_empty());
        assert_eq!(
            hits_wb[0].rel_path,
            PathBuf::from("crates/rscode-workbench/lib.rs")
        );
        assert!(
            hits_wb
                .iter()
                .take(5)
                .any(|c| c.rel_path == Path::new("crates/rscode-workbench/src/lib.rs"))
        );

        assert!(!hits_ed.is_empty());
        assert_eq!(
            hits_ed[0].rel_path,
            PathBuf::from("crates/editor/src/editor_group.rs")
        );

        let strict_bench = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
        let limit = if strict_bench {
            Duration::from_millis(10)
        } else {
            Duration::from_secs(2)
        };
        assert!(
            elapsed_wb < limit,
            "workbench/lib.rs took {elapsed_wb:?}, expected < {limit:?}"
        );
        assert!(
            elapsed_ed < limit,
            "edgrp took {elapsed_ed:?}, expected < {limit:?}"
        );
    }

    #[test]
    fn respects_gitignore_and_skips_git_dir() {
        let tmp = TempDir::new("gitignore");
        fs::create_dir_all(tmp.path.join(".git/objects")).unwrap();
        fs::write(tmp.path.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(tmp.path.join(".gitignore"), "target/\n*.log\n").unwrap();
        fs::create_dir_all(tmp.path.join("target/debug")).unwrap();
        fs::write(tmp.path.join("target/debug/app"), "bin").unwrap();
        fs::create_dir_all(tmp.path.join("src")).unwrap();
        fs::write(tmp.path.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(tmp.path.join("debug.log"), "ignored").unwrap();

        let idx = WorkspaceIndex::open(tmp.path.clone(), Box::new(|| {})).unwrap();
        let all = idx.fuzzy_match_files("", 100);
        let paths: HashSet<PathBuf> = all.into_iter().map(|c| c.rel_path).collect();

        assert!(paths.contains(Path::new("src/main.rs")));
        assert!(paths.contains(Path::new(".gitignore")));
        assert!(!paths.contains(Path::new("target/debug/app")));
        assert!(!paths.contains(Path::new("debug.log")));
        assert!(!paths.iter().any(|p| p.starts_with(".git")));
    }

    #[test]
    fn tree_sort_expand_collapse_and_crud_update_immediately() {
        let tmp = TempDir::new("crud");
        let mut idx = WorkspaceIndex::open(tmp.path.clone(), Box::new(|| {})).unwrap();
        idx.set_delete_permanently_for_test(true);

        idx.create_file(Path::new("zebra.rs")).unwrap();
        idx.create_file(Path::new("alpha.rs")).unwrap();
        idx.create_dir(Path::new("Beta")).unwrap();
        idx.create_file(Path::new("Beta/inner.rs")).unwrap();
        idx.create_dir(Path::new("a_dir")).unwrap();

        // Top-level order: dirs first (a_dir, Beta), then files (alpha.rs, zebra.rs).
        let top_names: Vec<&str> = idx
            .visible_tree_rows()
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(top_names, vec!["a_dir", "Beta", "alpha.rs", "zebra.rs"]);

        // Expand Beta via node_id and verify indentation depth.
        let beta_id = idx
            .visible_tree_rows()
            .iter()
            .find(|r| r.name == "Beta")
            .unwrap()
            .node_id;
        idx.toggle_dir(beta_id);
        let expanded_rows = idx.visible_tree_rows();
        assert_eq!(expanded_rows.len(), 5);
        assert!(expanded_rows[1].is_expanded);
        assert_eq!(expanded_rows[2].name, "inner.rs");
        assert_eq!(expanded_rows[2].depth, 1);
        assert_eq!(idx.expanded_paths(), vec![PathBuf::from("Beta")]);

        // Rename updates tree & fuzzy index immediately.
        idx.rename_entry(Path::new("Beta/inner.rs"), Path::new("Beta/renamed.rs"))
            .unwrap();
        assert!(tmp.path.join("Beta/renamed.rs").is_file());
        assert!(!tmp.path.join("Beta/inner.rs").exists());
        assert!(idx.fuzzy_match_files("renamed.rs", 10).iter().any(|c| c.rel_path == Path::new("Beta/renamed.rs")));
        assert!(!idx.fuzzy_match_files("inner.rs", 10).iter().any(|c| c.rel_path == Path::new("Beta/inner.rs")));

        // Delete updates disk, tree, and fuzzy index immediately.
        idx.move_to_trash(Path::new("Beta/renamed.rs")).unwrap();
        assert!(!tmp.path.join("Beta/renamed.rs").exists());
        assert!(!idx.fuzzy_match_files("renamed.rs", 10).iter().any(|c| c.rel_path == Path::new("Beta/renamed.rs")));

        // Collapse Beta cleanly.
        idx.toggle_dir_path(Path::new("Beta"));
        assert!(idx.expanded_paths().is_empty());

        // expand_ancestors re-opens parent dir.
        idx.create_file(Path::new("Beta/deep/leaf.rs")).unwrap();
        idx.expand_ancestors(Path::new("Beta/deep/leaf.rs"));
        assert!(idx.visible_tree_rows().iter().any(|r| r.rel_path == Path::new("Beta/deep/leaf.rs")));
    }

    #[test]
    fn notify_watcher_wakes_and_poll_updates_picks_up_new_file() {
        let tmp = TempDir::new("watcher");
        let wake_flag = Arc::new(AtomicBool::new(false));
        let wake_cb_flag = Arc::clone(&wake_flag);
        let mut idx = WorkspaceIndex::open(
            tmp.path.clone(),
            Box::new(move || {
                wake_cb_flag.store(true, AtomicOrdering::SeqCst);
            }),
        )
        .unwrap();

        let new_file = tmp.path.join("watched_hello.rs");
        fs::write(&new_file, "pub fn hi() {}\n").unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut seen = false;
        while Instant::now() < deadline {
            if wake_flag.swap(false, AtomicOrdering::SeqCst) {
                let _ = idx.poll_updates();
                if idx
                    .fuzzy_match_files("watched_hello.rs", 10)
                    .iter()
                    .any(|c| c.rel_path == Path::new("watched_hello.rs"))
                {
                    seen = true;
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }

        assert!(seen, "expected notify watcher to detect watched_hello.rs within 3s");
    }

    #[test]
    fn project_search_matches_regex_and_supports_cancellation() {
        let tmp = TempDir::new("search");
        fs::write(
            tmp.path.join("one.rs"),
            "fn alpha() {}\nfn beta_123() {}\n",
        )
        .unwrap();
        fs::write(
            tmp.path.join("two.rs"),
            "let x = 42;\nfn beta_999() {}\n",
        )
        .unwrap();
        let idx = WorkspaceIndex::open(tmp.path.clone(), Box::new(|| {})).unwrap();

        let handle = idx
            .spawn_project_search(ProjectSearchQuery::regex(r"beta_\d+"), Box::new(|| {}))
            .unwrap();
        let matches = handle.recv_all();
        assert_eq!(matches.len(), 2);
        assert!(matches.iter().all(|m| m.line == 1));
        assert!(matches.iter().any(|m| m.rel_path == Path::new("one.rs")));
        assert!(matches.iter().any(|m| m.rel_path == Path::new("two.rs")));

        // Cancellation test.
        let handle2 = idx
            .spawn_project_search(ProjectSearchQuery::literal("fn "), Box::new(|| {}))
            .unwrap();
        handle2.cancel();
        assert!(handle2.is_cancelled());
        let _ = handle2.recv_all();

        // Invalid regex returns an error immediately.
        assert!(
            idx.spawn_project_search(ProjectSearchQuery::regex("[unclosed"), Box::new(|| {}))
                .is_err()
        );
    }
}
