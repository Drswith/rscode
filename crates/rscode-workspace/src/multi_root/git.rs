//! Multi-repository Git SCM aggregator maintaining independent [`GitScmWorker`] instances
//! per `.git`-bearing [`super::WorkspaceRoot`] off the UI thread.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use super::{MultiRootWorkspace, RootId};
use crate::git::{GitScmSnapshot, GitScmWorker, resolve_git_dir};
use crate::tasks::strip_windows_verbatim_prefix;

/// Per-root Git repository state stored on [`super::WorkspaceRoot::git_state`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitRepoState {
    /// Resolved `.git` directory path (supports worktrees and submodules via `gitdir:`).
    pub git_dir: Option<PathBuf>,
    /// Most recent snapshot received from the root's background [`GitScmWorker`].
    pub snapshot: Option<GitScmSnapshot>,
    /// Most recent error message emitted by the root's worker, if any.
    pub last_error: Option<String>,
}

/// Manages one background [`GitScmWorker`] per `.git`-bearing root in a [`MultiRootWorkspace`].
pub struct MultiRootGitAggregator {
    workers: BTreeMap<RootId, GitScmWorker>,
    wake: Arc<dyn Fn() + Send + Sync>,
    git_program: Option<PathBuf>,
    autorefresh: bool,
}

impl MultiRootGitAggregator {
    /// Creates an empty aggregator; call [`Self::sync_roots`] to attach workers for a workspace.
    pub fn new(wake: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            workers: BTreeMap::new(),
            wake: Arc::from(wake),
            git_program: None,
            autorefresh: true,
        }
    }

    /// Reconciles active workers with `workspace.roots()`:
    /// - Drops workers for removed roots (stopping their threads cleanly).
    /// - Spawns independent workers for newly added `.git`-bearing roots.
    /// - Leaves non-git roots with `git_state = None`.
    pub fn sync_roots(&mut self, workspace: &mut MultiRootWorkspace) {
        let active_ids: HashSet<RootId> = workspace.roots().iter().map(|r| r.id).collect();
        self.workers.retain(|id, _| active_ids.contains(id));

        for root in workspace.roots_mut() {
            let clean_path = strip_windows_verbatim_prefix(&root.root_path);
            let Some(git_dir) = resolve_git_dir(&clean_path) else {
                self.workers.remove(&root.id);
                root.git_state = None;
                continue;
            };

            if root.git_state.is_none() {
                root.git_state = Some(GitRepoState {
                    git_dir: Some(git_dir.clone()),
                    snapshot: None,
                    last_error: None,
                });
            } else if let Some(state) = root.git_state.as_mut() {
                state.git_dir = Some(git_dir);
            }

            if !self.workers.contains_key(&root.id) {
                let w = Arc::clone(&self.wake);
                match GitScmWorker::open(clean_path, Box::new(move || w())) {
                    Ok(worker) => {
                        if let Some(ref prog) = self.git_program {
                            worker.set_git_program(Some(prog.clone()));
                        }
                        worker.set_autorefresh(self.autorefresh);
                        self.workers.insert(root.id, worker);
                    }
                    Err(err) => {
                        if let Some(state) = root.git_state.as_mut() {
                            state.last_error = Some(err.to_string());
                        }
                    }
                }
            }
        }
    }

    /// Propagates an `Application`-scoped custom `git` executable path to all workers.
    pub fn set_git_program(&mut self, program: Option<PathBuf>) {
        self.git_program = program.filter(|p| !p.as_os_str().is_empty());
        for worker in self.workers.values() {
            worker.set_git_program(self.git_program.clone());
        }
    }

    /// Enables or disables automatic `.git` watcher refresh across all workers.
    pub fn set_autorefresh(&mut self, enabled: bool) {
        self.autorefresh = enabled;
        for worker in self.workers.values() {
            worker.set_autorefresh(enabled);
        }
    }

    /// Triggers an asynchronous status refresh across every active repository worker.
    pub fn refresh_all(&self) {
        for worker in self.workers.values() {
            worker.refresh();
        }
    }

    /// Triggers an asynchronous status refresh for a single repository root.
    pub fn refresh_root(&self, root_id: RootId) {
        if let Some(worker) = self.workers.get(&root_id) {
            worker.refresh();
        }
    }

    /// Non-blockingly polls every active worker, updating matching `WorkspaceRoot::git_state`
    /// entries and returning the IDs of roots whose state changed.
    pub fn poll(&mut self, workspace: &mut MultiRootWorkspace) -> Vec<RootId> {
        let mut changed = Vec::new();
        for (root_id, worker) in &mut self.workers {
            let new_snap = worker.poll_snapshot();
            let new_err = worker.poll_error();
            if new_snap.is_none() && new_err.is_none() {
                continue;
            }
            if let Some(root) = workspace.root_mut(*root_id) {
                let state = root.git_state.get_or_insert_with(GitRepoState::default);
                if let Some(snap) = new_snap {
                    state.snapshot = Some(snap);
                }
                if let Some(err) = new_err {
                    state.last_error = Some(err.to_string());
                }
            }
            changed.push(*root_id);
        }
        changed
    }

    /// Returns the number of active `.git`-bearing root workers.
    #[must_use]
    pub fn repo_count(&self) -> usize {
        self.workers.len()
    }

    /// Returns the sorted list of [`RootId`]s with active Git workers.
    #[must_use]
    pub fn repo_root_ids(&self) -> Vec<RootId> {
        self.workers.keys().copied().collect()
    }

    /// Returns the worker for `root_id`, if that root is a Git repository.
    #[must_use]
    pub fn worker(&self, root_id: RootId) -> Option<&GitScmWorker> {
        self.workers.get(&root_id)
    }

    /// Returns a mutable reference to the worker for `root_id`, if that root is a Git repository.
    pub fn worker_mut(&mut self, root_id: RootId) -> Option<&mut GitScmWorker> {
        self.workers.get_mut(&root_id)
    }

    /// Sums staged and working-tree change counts across the latest snapshot of every repo.
    #[must_use]
    pub fn total_changes(&self) -> usize {
        self.workers
            .values()
            .filter_map(|w| w.latest_snapshot())
            .map(|s| s.staged.len() + s.working_tree.len())
            .sum()
    }
}
