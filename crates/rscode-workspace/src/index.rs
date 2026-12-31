//! Headless workspace file index, virtual tree model, file watcher, git status refresher,
//! CRUD/trash operations, and cancellable background project search.

mod scan;
#[cfg(test)]
mod tests;
mod tree;

use scan::{
    build_root_gitignore, git_dir_exists, is_git_index_or_head, is_git_internal,
    run_git_status_porcelain, strip_root_prefix, walk_workspace, walk_workspace_filtered,
};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use anyhow::{bail, Context};
use ignore::gitignore::Gitignore;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use crate::fuzzy::FuzzyIndex;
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
        let new_abs = Self::rename_entry_on_disk(&self.root, old_rel, new_rel)?;
        self.rename_entry_in_memory(old_rel, new_rel);
        Ok(new_abs)
    }

    /// Disk half of [`Self::rename_entry`] for Explorer's background worker.
    pub fn rename_entry_on_disk(
        root: &Path,
        old_rel: &Path,
        new_rel: &Path,
    ) -> anyhow::Result<PathBuf> {
        let old_abs = Self::checked_path(root, old_rel)?;
        let new_abs = Self::checked_path(root, new_rel)?;
        if !old_abs.try_exists()? {
            bail!("source path does not exist: {}", old_abs.display());
        }
        // Check both parents before creating directories. A workspace link must not
        // turn a relative rename into a write outside the workspace.
        let base = root.canonicalize()?;
        for path in [&old_abs, &new_abs] {
            let mut parent = path.parent().context("cannot rename a workspace root")?;
            while !parent.try_exists()? {
                parent = parent.parent().context("missing workspace root")?;
            }
            if !parent.canonicalize()?.starts_with(&base) {
                bail!("path escapes workspace root: {}", path.display());
            }
        }
        if let Some(parent) = new_abs.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create parent directory: {}", parent.display()))?;
        }
        if new_abs != old_abs {
            // A dangling symlink occupies the destination too.
            match fs::symlink_metadata(&new_abs) {
                Ok(_) => bail!("destination path already exists: {}", new_abs.display()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        fs::rename(&old_abs, &new_abs).with_context(|| {
            format!(
                "failed to rename {} to {}",
                old_abs.display(),
                new_abs.display()
            )
        })?;

        Ok(new_abs)
    }

    /// Moves `rel_path` to the OS Trash. Only the explicit headless test flag
    /// allows direct removal. A failed Trash operation leaves the index intact.
    pub fn move_to_trash(&mut self, rel_path: &Path) -> anyhow::Result<()> {
        let abs = self.resolve_safe_path(rel_path)?;
        if !abs.exists() {
            bail!("path does not exist: {}", abs.display());
        }

        if self.delete_permanently_for_test {
            remove_path_direct(&abs)?;
        } else {
            Self::trash_entry(&self.root, rel_path)?;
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

    /// Disk half of a recoverable Trash operation, also used by Explorer's worker.
    /// Watched indexes receive the change via their normal filesystem notifications.
    pub fn trash_entry(root: &Path, rel_path: &Path) -> anyhow::Result<()> {
        let abs = Self::checked_path(root, rel_path)?;
        if !rel_path.components().all(|c| matches!(c, Component::Normal(_)))
            || abs.canonicalize()? != root.canonicalize()?.join(rel_path)
        {
            bail!("refusing to trash a root or symbolic link: {}", abs.display());
        }
        #[cfg(target_os = "macos")]
        {
            use trash::macos::{DeleteMethod, TrashContextExtMacos};
            let mut context = trash::TrashContext::new();
            context.set_delete_method(DeleteMethod::NsFileManager);
            context.delete(&abs)?;
        }
        #[cfg(not(target_os = "macos"))]
        trash::delete(&abs)?;
        Ok(())
    }

    fn resolve_safe_path(&self, rel_path: &Path) -> anyhow::Result<PathBuf> {
        Self::checked_path(&self.root, rel_path)
    }

    fn checked_path(root: &Path, rel_path: &Path) -> anyhow::Result<PathBuf> {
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
        Ok(root.join(rel_path))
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

#[test]
fn deferred_rename_checks_destination_and_tolerates_early_watcher_updates() {
    let root = std::env::temp_dir().join(format!("rscode-rename-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let old = Path::new("a.txt");
    let new = Path::new("c.txt");
    fs::write(root.join(old), "source").unwrap();
    let mut index = WorkspaceIndex::from_relative_paths(root.clone(), vec![old.into()]);
    fs::write(root.join(new), "other").unwrap();
    assert!(index.rename_entry(old, new).is_err());
    assert_eq!(fs::read_to_string(root.join(new)).unwrap(), "other");
    fs::remove_file(root.join(new)).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("missing", root.join(new)).unwrap();
        assert!(WorkspaceIndex::rename_entry_on_disk(&root, old, new).is_err());
        assert!(root.join(new).is_symlink());
        fs::remove_file(root.join(new)).unwrap();
    }
    WorkspaceIndex::rename_entry_on_disk(&root, old, new).unwrap();
    assert_eq!(fs::read_to_string(root.join(new)).unwrap(), "source");
    assert_eq!(index.visible_tree_rows()[0].rel_path, old);
    index.insert_file_entry(new);
    index.rename_entry_in_memory(old, new);
    assert_eq!(index.visible_tree_rows().len(), 1);
    assert_eq!(index.visible_tree_rows()[0].rel_path, new);
    assert_eq!(index.file_count(), 1);
    fs::remove_dir_all(root).unwrap();
}
