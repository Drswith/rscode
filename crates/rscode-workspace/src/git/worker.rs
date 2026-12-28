use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::{
    DEFAULT_HISTORY_LIMIT, GitCommitDetails, GitError, GitHistorySnapshot, GitScmSnapshot,
    WORKER_GIT_PROGRAM, commit, discard_changes, read_commit_blob, read_commit_details, read_git_history,
    read_status, resolve_git_dir, revert_hunk_patch, stage_all, stage_file, stage_hunk_patch,
    unstage_all, unstage_file,
};

const WATCHER_DEBOUNCE: Duration = Duration::from_millis(60);

/// Both sides of a read-only Graph diff, loaded off the UI thread.
pub struct GitCommitDiff {
    /// Selected revision.
    pub commit_hash: String,
    /// Repository-relative path.
    pub rel_path: PathBuf,
    /// First-parent contents.
    pub left_bytes: Vec<u8>,
    /// Selected revision contents.
    pub right_bytes: Vec<u8>,
}

enum WorkerCmd {
    Refresh,
    SetGitProgram(Option<PathBuf>),
    SetAutorefresh(bool),
    StageFile(PathBuf),
    StageAll,
    UnstageFile(PathBuf),
    UnstageAll,
    DiscardChanges(PathBuf),
    StageHunkPatch(String),
    RevertHunkPatch(String),
    Commit(String),
    LoadCommitDetails(String),
    LoadCommitDiff(String, PathBuf, mpsc::SyncSender<GitCommitDiff>),
    Shutdown,
}

/// Non-blocking background Git SCM worker that watches `.git/index` and `.git/HEAD`, executes
/// SCM actions off the UI thread, and wakes the caller whenever a fresh snapshot arrives.
pub struct GitScmWorker {
    root: PathBuf,
    cmd_tx: mpsc::Sender<WorkerCmd>,
    snapshot_rx: mpsc::Receiver<(GitScmSnapshot, bool)>,
    history_rx: mpsc::Receiver<GitHistorySnapshot>,
    diff_rx: Option<mpsc::Receiver<GitCommitDiff>>,
    details_rx: mpsc::Receiver<GitCommitDetails>,
    error_rx: mpsc::Receiver<GitError>,
    latest: Option<GitScmSnapshot>,
    latest_history: Option<GitHistorySnapshot>,
    resolved_upstream: bool,
    last_error: Option<String>,
    _watcher: Option<RecommendedWatcher>,
    thread: Option<thread::JoinHandle<()>>,
}

impl GitScmWorker {
    /// Starts a background SCM worker for `root`, invoking `wake` whenever a new snapshot or
    /// error is ready to be polled.
    pub fn open(root: PathBuf, wake: Box<dyn Fn() + Send + Sync>) -> Result<Self, GitError> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let (snapshot_tx, snapshot_rx) = mpsc::channel();
        let (history_tx, history_rx) = mpsc::channel();
        let (details_tx, details_rx) = mpsc::channel();
        let (error_tx, error_rx) = mpsc::channel::<GitError>();
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);

        let watcher = if let Some(git_dir) = resolve_git_dir(&root) {
            let watch_tx = cmd_tx.clone();
            let mut w = notify::recommended_watcher(move |res: notify::Result<Event>| {
                let Ok(event) = res else {
                    return;
                };
                // Linux inotify emits `Access` events when `git status` reads `.git/index` or `HEAD`.
                if matches!(event.kind, EventKind::Access(_)) {
                    return;
                }
                if event.paths.iter().any(|p| is_watched_git_metadata(p)) {
                    let _ = watch_tx.send(WorkerCmd::Refresh);
                }
            })?;
            w.watch(&git_dir, RecursiveMode::NonRecursive)?;
            Some(w)
        } else {
            None
        };

        let worker_root = root.clone();
        let worker_wake = Arc::clone(&wake_arc);
        let thread = thread::Builder::new()
            .name("rscode-git-scm".to_owned())
            .spawn(move || {
                run_worker_loop(
                    &worker_root,
                    cmd_rx,
                    snapshot_tx,
                    history_tx,
                    details_tx,
                    error_tx,
                    worker_wake,
                );
            })?;

        // Kick off initial async snapshot load.
        let _ = cmd_tx.send(WorkerCmd::Refresh);

        Ok(Self {
            root,
            cmd_tx,
            snapshot_rx,
            history_rx,
            details_rx,
            diff_rx: None,
            error_rx,
            latest: None,
            latest_history: None,
            resolved_upstream: false,
            last_error: None,
            _watcher: watcher,
            thread: Some(thread),
        })
    }

    /// Returns the workspace root directory managed by this worker.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Requests an asynchronous SCM status refresh.
    pub fn refresh(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::Refresh);
    }

    /// Configures a custom `git` executable path (from `Application`-scoped `git.path`).
    pub fn set_git_program(&self, program: Option<PathBuf>) {
        let _ = self.cmd_tx.send(WorkerCmd::SetGitProgram(program));
    }

    /// Enables or disables automatic refresh on `.git` watcher events (`git.autorefresh`).
    pub fn set_autorefresh(&self, enabled: bool) {
        let _ = self.cmd_tx.send(WorkerCmd::SetAutorefresh(enabled));
    }

    /// Non-blockingly drains queued snapshots, returning the newest one if any arrived.
    pub fn poll_snapshot(&mut self) -> Option<GitScmSnapshot> {
        let mut newest = None;
        while let Ok((snap, upstream)) = self.snapshot_rx.try_recv() {
            self.resolved_upstream = upstream;
            newest = Some(snap);
        }
        if let Some(ref snap) = newest {
            self.latest = Some(snap.clone());
        }
        newest
    }

    /// Whether the last polled branch has a resolved tracking ref, if a branch is known.
    #[must_use]
    pub fn branch_has_upstream(&self) -> Option<bool> {
        self.latest.as_ref()?.branch.as_ref()?;
        Some(self.resolved_upstream)
    }

    /// Returns the most recently polled snapshot, if available.
    #[must_use]
    pub fn latest_snapshot(&self) -> Option<&GitScmSnapshot> {
        self.latest.as_ref()
    }

    /// Non-blockingly drains queued commit-history snapshots, returning the newest one if any arrived.
    pub fn poll_history(&mut self) -> Option<GitHistorySnapshot> {
        let mut newest = None;
        while let Ok(hist) = self.history_rx.try_recv() {
            newest = Some(hist);
        }
        if let Some(ref hist) = newest {
            self.latest_history = Some(hist.clone());
        }
        newest
    }

    /// Returns the most recently polled commit-history snapshot, if available.
    #[must_use]
    pub fn latest_history(&self) -> Option<&GitHistorySnapshot> {
        self.latest_history.as_ref()
    }

    /// Supersede any pending preview when another file is selected.
    pub fn request_commit_diff(&mut self, hash: String, path: PathBuf) {
        let (tx, rx) = mpsc::sync_channel(1);
        self.diff_rx = Some(rx);
        let _ = self.cmd_tx.send(WorkerCmd::LoadCommitDiff(hash, path, tx));
    }

    /// Take a completed preview without waiting for Git.
    pub fn poll_commit_diff(&mut self) -> Option<GitCommitDiff> {
        let result = self.diff_rx.as_ref()?.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        self.diff_rx = None;
        result.ok()
    }

    /// Requests asynchronous loading of changed files for commit `hash`.
    pub fn request_commit_details(&self, hash: String) {
        let _ = self.cmd_tx.send(WorkerCmd::LoadCommitDetails(hash));
    }

    /// Non-blockingly drains queued commit details, returning the newest one if any arrived.
    pub fn poll_commit_details(&mut self) -> Option<GitCommitDetails> {
        let mut newest = None;
        while let Ok(details) = self.details_rx.try_recv() {
            newest = Some(details);
        }
        newest
    }

    /// Non-blockingly drains queued action/refresh errors, returning the newest one if any arrived.
    pub fn poll_error(&mut self) -> Option<GitError> {
        let mut newest = None;
        while let Ok(err) = self.error_rx.try_recv() {
            newest = Some(err);
        }
        if let Some(ref err) = newest {
            self.last_error = Some(err.to_string());
        }
        newest
    }

    /// Returns the most recently drained error message, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Dispatches staging of a single file on the worker thread and triggers a refresh.
    pub fn stage_file(&self, rel_path: PathBuf) {
        let _ = self.cmd_tx.send(WorkerCmd::StageFile(rel_path));
    }

    /// Dispatches staging of all files on the worker thread and triggers a refresh.
    pub fn stage_all(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::StageAll);
    }

    /// Dispatches unstaging of a single file on the worker thread and triggers a refresh.
    pub fn unstage_file(&self, rel_path: PathBuf) {
        let _ = self.cmd_tx.send(WorkerCmd::UnstageFile(rel_path));
    }

    /// Dispatches unstaging of all files on the worker thread and triggers a refresh.
    pub fn unstage_all(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::UnstageAll);
    }

    /// Dispatches discarding changes for a single file on the worker thread and triggers a refresh.
    pub fn discard_changes(&self, rel_path: PathBuf) {
        let _ = self.cmd_tx.send(WorkerCmd::DiscardChanges(rel_path));
    }

    /// Dispatches staging a single hunk patch on the worker thread and triggers a refresh.
    pub fn stage_hunk_patch(&self, patch: String) {
        let _ = self.cmd_tx.send(WorkerCmd::StageHunkPatch(patch));
    }

    /// Dispatches reverting a single hunk patch on the worker thread and triggers a refresh.
    pub fn revert_hunk_patch(&self, patch: String) {
        let _ = self.cmd_tx.send(WorkerCmd::RevertHunkPatch(patch));
    }

    /// Dispatches a commit on the worker thread and triggers a refresh.
    pub fn commit(&self, message: String) {
        let _ = self.cmd_tx.send(WorkerCmd::Commit(message));
    }
}

impl Drop for GitScmWorker {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(WorkerCmd::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn is_watched_git_metadata(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some(
            "index"
                | "index.lock"
                | "HEAD"
                | "HEAD.lock"
                | "MERGE_HEAD"
                | "REBASE_HEAD"
                | "CHERRY_PICK_HEAD"
                | "packed-refs"
        )
    )
}

fn run_worker_loop(
    root: &Path,
    cmd_rx: mpsc::Receiver<WorkerCmd>,
    snapshot_tx: mpsc::Sender<(GitScmSnapshot, bool)>,
    history_tx: mpsc::Sender<GitHistorySnapshot>,
    details_tx: mpsc::Sender<GitCommitDetails>,
    error_tx: mpsc::Sender<GitError>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut pending_refresh = false;
    let mut autorefresh = true;
    while let Ok(cmd) = cmd_rx.recv() {
        let mut current = Some(cmd);
        let mut debounce_deadline: Option<Instant> = None;
        while let Some(c) = current.take() {
            let action_res = match c {
                WorkerCmd::Refresh => {
                    if autorefresh {
                        pending_refresh = true;
                    }
                    Ok(())
                }
                WorkerCmd::SetGitProgram(program) => {
                    WORKER_GIT_PROGRAM.with(|slot| {
                        *slot.borrow_mut() = program.filter(|p| !p.as_os_str().is_empty());
                    });
                    if autorefresh {
                        pending_refresh = true;
                    }
                    Ok(())
                }
                WorkerCmd::SetAutorefresh(enabled) => {
                    autorefresh = enabled;
                    Ok(())
                }
                WorkerCmd::StageFile(p) => {
                    pending_refresh = true;
                    stage_file(root, &p)
                }
                WorkerCmd::StageAll => {
                    pending_refresh = true;
                    stage_all(root)
                }
                WorkerCmd::UnstageFile(p) => {
                    pending_refresh = true;
                    unstage_file(root, &p)
                }
                WorkerCmd::UnstageAll => {
                    pending_refresh = true;
                    unstage_all(root)
                }
                WorkerCmd::DiscardChanges(p) => {
                    pending_refresh = true;
                    discard_changes(root, &p)
                }
                WorkerCmd::StageHunkPatch(patch) => {
                    pending_refresh = true;
                    stage_hunk_patch(root, &patch)
                }
                WorkerCmd::RevertHunkPatch(patch) => {
                    pending_refresh = true;
                    revert_hunk_patch(root, &patch)
                }
                WorkerCmd::Commit(msg) => {
                    pending_refresh = true;
                    commit(root, &msg)
                }
                WorkerCmd::LoadCommitDetails(hash) => {
                    match read_commit_details(root, &hash) {
                        Ok(details) => {
                            let _ = details_tx.send(details);
                            (wake)();
                        }
                        Err(err) => {
                            let _ = error_tx.send(err);
                            (wake)();
                        }
                    }
                    Ok(())
                }
                WorkerCmd::LoadCommitDiff(commit_hash, rel_path, tx) => {
                    read_commit_blob(root, &format!("{commit_hash}^"), &rel_path).and_then(|left_bytes| {
                        let right_bytes = read_commit_blob(root, &commit_hash, &rel_path)?;
                        if tx.send(GitCommitDiff { commit_hash, rel_path, left_bytes, right_bytes }).is_ok() {
                            (wake)();
                        }
                        Ok(())
                    })
                }
                WorkerCmd::Shutdown => return,
            };

            if let Err(err) = action_res {
                let _ = error_tx.send(err);
                (wake)();
            }

            // Coalesce rapid refresh bursts from filesystem watchers with a bounded deadline
            // so continuous watcher traffic cannot starve snapshot publishing.
            if pending_refresh {
                let deadline = *debounce_deadline
                    .get_or_insert_with(|| Instant::now() + WATCHER_DEBOUNCE);
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                match cmd_rx.recv_timeout(remaining) {
                    Ok(next) => current = Some(next),
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        }

        if pending_refresh {
            pending_refresh = false;
            if resolve_git_dir(root).is_some() {
                match read_status(root) {
                    Ok(snap) => {
                        if snapshot_tx.send(snap).is_err() {
                            return;
                        }
                        if let Ok(hist) = read_git_history(root, DEFAULT_HISTORY_LIMIT) {
                            let _ = history_tx.send(hist);
                        }
                        (wake)();
                    }
                    Err(err) => {
                        let _ = error_tx.send(err);
                        (wake)();
                    }
                }
            }
        }
    }
}
