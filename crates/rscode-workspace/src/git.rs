//! Headless Git SCM engine built on `git --porcelain=v2 -z` with zero `libgit2` or `unsafe` code.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use thiserror::Error;

use crate::GitFileStatus;

const WATCHER_DEBOUNCE: Duration = Duration::from_millis(60);

/// Errors returned by headless Git SCM operations.
#[derive(Debug, Error)]
pub enum GitError {
    /// The target directory is not inside a Git repository.
    #[error("not a git repository: {0}")]
    NotARepository(PathBuf),
    /// A relative path was empty, absolute, or escaped the repository root.
    #[error("invalid repository-relative path: {0}")]
    InvalidPath(PathBuf),
    /// A commit was attempted with an empty or whitespace-only message.
    #[error("commit message must not be empty")]
    EmptyCommitMessage,
    /// Spawning or communicating with the `git` executable failed.
    #[error("git I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// A `git` subcommand exited with a non-zero status.
    #[error("git {args} failed: {stderr}")]
    CommandFailed {
        /// Space-joined command arguments (without sensitive content).
        args: String,
        /// Trimmed stderr output reported by `git`.
        stderr: String,
    },
    /// Initializing the `.git` filesystem watcher failed.
    #[error("git watcher error: {0}")]
    Watcher(#[from] notify::Error),
}

/// A single staged or working-tree entry reported by Git SCM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScmFileEntry {
    /// Repository-relative path (new path for renames/copies).
    pub rel_path: PathBuf,
    /// Original repository-relative path for renames/copies, if any.
    pub old_path: Option<PathBuf>,
    /// Git status classification for this side (staged or working tree).
    pub status: GitFileStatus,
    /// `true` if this entry belongs to the staged index; `false` for working tree.
    pub staged: bool,
}

/// Complete snapshot of repository branch, divergence, staged changes, and working-tree changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitScmSnapshot {
    /// Current branch name, or `None` when `HEAD` is detached or unavailable.
    pub branch: Option<String>,
    /// Commits ahead of upstream tracking branch.
    pub ahead: u32,
    /// Commits behind upstream tracking branch.
    pub behind: u32,
    /// Files with staged changes in the Git index.
    pub staged: Vec<ScmFileEntry>,
    /// Files with unstaged, untracked, or conflicted changes in the working tree.
    pub working_tree: Vec<ScmFileEntry>,
}

/// Parses `git status --porcelain=v2 --branch -z` NUL-delimited output into a [`GitScmSnapshot`].
///
/// Correctly handles paths with spaces, CJK/UTF-8 characters, renames/copies (consuming the extra
/// NUL-delimited original path record), untracked files, merge conflicts, ahead/behind counts,
/// detached `HEAD`, and unborn branches.
#[must_use]
pub fn parse_porcelain_v2_z(bytes: &[u8]) -> GitScmSnapshot {
    let mut snapshot = GitScmSnapshot::default();
    let mut records = bytes.split(|&b| b == 0);

    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        match record[0] {
            b'#' => parse_header_record(record, &mut snapshot),
            b'1' => parse_ordinary_record(record, &mut snapshot),
            b'2' => {
                let orig_path = records.next().filter(|p| !p.is_empty()).map(bytes_to_pathbuf);
                parse_rename_record(record, orig_path, &mut snapshot);
            }
            b'u' => parse_unmerged_record(record, &mut snapshot),
            b'?' => {
                if let Some(path_bytes) = record.strip_prefix(b"? ") {
                    snapshot.working_tree.push(ScmFileEntry {
                        rel_path: bytes_to_pathbuf(path_bytes),
                        old_path: None,
                        status: GitFileStatus::Untracked,
                        staged: false,
                    });
                }
            }
            _ => {}
        }
    }

    snapshot
}

fn parse_header_record(record: &[u8], snapshot: &mut GitScmSnapshot) {
    let text = String::from_utf8_lossy(record);
    if let Some(head) = text.strip_prefix("# branch.head ") {
        let head = head.trim();
        snapshot.branch = if head.is_empty() || head == "(detached)" {
            None
        } else {
            Some(head.to_owned())
        };
    } else if let Some(ab) = text.strip_prefix("# branch.ab ") {
        for token in ab.split_whitespace() {
            if let Some(n) = token.strip_prefix('+') {
                snapshot.ahead = n.parse().unwrap_or(0);
            } else if let Some(n) = token.strip_prefix('-') {
                snapshot.behind = n.parse().unwrap_or(0);
            }
        }
    }
}

fn parse_ordinary_record(record: &[u8], snapshot: &mut GitScmSnapshot) {
    // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
    let mut fields = record.splitn(9, |&b| b == b' ');
    let _tag = fields.next();
    let Some(xy) = fields.next() else {
        return;
    };
    for _ in 0..6 {
        if fields.next().is_none() {
            return;
        }
    }
    let Some(path_bytes) = fields.next() else {
        return;
    };
    if xy.len() < 2 {
        return;
    }
    let rel_path = bytes_to_pathbuf(path_bytes);
    push_xy_entries(xy[0], xy[1], rel_path, None, snapshot);
}

fn parse_rename_record(
    record: &[u8],
    old_path: Option<PathBuf>,
    snapshot: &mut GitScmSnapshot,
) {
    // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>\0<origPath>
    let mut fields = record.splitn(10, |&b| b == b' ');
    let _tag = fields.next();
    let Some(xy) = fields.next() else {
        return;
    };
    for _ in 0..7 {
        if fields.next().is_none() {
            return;
        }
    }
    let Some(path_bytes) = fields.next() else {
        return;
    };
    if xy.len() < 2 {
        return;
    }
    let rel_path = bytes_to_pathbuf(path_bytes);
    push_xy_entries(xy[0], xy[1], rel_path, old_path, snapshot);
}

fn parse_unmerged_record(record: &[u8], snapshot: &mut GitScmSnapshot) {
    // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
    let mut fields = record.splitn(11, |&b| b == b' ');
    for _ in 0..10 {
        if fields.next().is_none() {
            return;
        }
    }
    let Some(path_bytes) = fields.next() else {
        return;
    };
    snapshot.working_tree.push(ScmFileEntry {
        rel_path: bytes_to_pathbuf(path_bytes),
        old_path: None,
        status: GitFileStatus::Conflicted,
        staged: false,
    });
}

fn push_xy_entries(
    x: u8,
    y: u8,
    rel_path: PathBuf,
    old_path: Option<PathBuf>,
    snapshot: &mut GitScmSnapshot,
) {
    if x != b'.' {
        let status = map_porcelain_code(x);
        if status != GitFileStatus::Clean {
            snapshot.staged.push(ScmFileEntry {
                rel_path: rel_path.clone(),
                old_path: old_path.clone(),
                status,
                staged: true,
            });
        }
    }
    if y != b'.' {
        let status = map_porcelain_code(y);
        if status != GitFileStatus::Clean {
            snapshot.working_tree.push(ScmFileEntry {
                rel_path,
                old_path,
                status,
                staged: false,
            });
        }
    }
}

const fn map_porcelain_code(code: u8) -> GitFileStatus {
    match code {
        b'M' | b'T' => GitFileStatus::Modified,
        b'A' | b'C' => GitFileStatus::Added,
        b'D' => GitFileStatus::Deleted,
        b'R' => GitFileStatus::Renamed,
        b'U' => GitFileStatus::Conflicted,
        b'?' => GitFileStatus::Untracked,
        b'!' => GitFileStatus::Ignored,
        _ => GitFileStatus::Clean,
    }
}

fn bytes_to_pathbuf(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Resolves the `.git` directory for `root`, following `gitdir:` indirection files used by
/// Git worktrees and submodules.
#[must_use]
pub fn resolve_git_dir(root: &Path) -> Option<PathBuf> {
    let mut cur = Some(root);
    while let Some(dir) = cur {
        let dot_git = dir.join(".git");
        if dot_git.is_dir() {
            return Some(dot_git);
        }
        if dot_git.is_file() {
            let content = fs::read_to_string(&dot_git).ok()?;
            let raw = content.trim().strip_prefix("gitdir:")?.trim();
            if raw.is_empty() {
                return None;
            }
            let target = PathBuf::from(raw);
            return Some(if target.is_absolute() {
                target
            } else {
                dir.join(target)
            });
        }
        cur = dir.parent();
    }
    None
}

/// Reads the current Git SCM snapshot using `git status --porcelain=v2 --branch -z`.
pub fn read_scm_snapshot(root: &Path) -> Result<GitScmSnapshot, GitError> {
    if resolve_git_dir(root).is_none() {
        return Err(GitError::NotARepository(root.to_path_buf()));
    }
    let output = run_git(
        root,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ],
    )?;
    Ok(parse_porcelain_v2_z(&output))
}

/// Reads the raw bytes of `rel_path` from the Git index (`git show :<rel_path>`).
pub fn read_index_blob(root: &Path, rel_path: &Path) -> Result<Vec<u8>, GitError> {
    validate_rel_path(rel_path)?;
    let spec = format!(":{}", format_git_path(rel_path));
    run_git(root, &["show", &spec])
}

/// Reads the raw bytes of `rel_path` from `HEAD` (`git show HEAD:<rel_path>`).
///
/// Returns `Ok(Vec::new())` cleanly when `HEAD` is unborn or `rel_path` does not exist in `HEAD`.
fn git_cmd() -> Command {
    WORKER_GIT_PROGRAM.with(|slot| {
        let guard = slot.borrow();
        match guard.as_deref() {
            Some(prog) if !prog.as_os_str().is_empty() => Command::new(prog),
            _ => Command::new("git"),
        }
    })
}

thread_local! {
    static WORKER_GIT_PROGRAM: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn read_head_blob_inner(root: &Path, rel_path: &Path) -> Result<Vec<u8>, GitError> {
    validate_rel_path(rel_path)?;
    if !has_head_commit(root) {
        return Ok(Vec::new());
    }
    let spec = format!("HEAD:{}", format_git_path(rel_path));
    let clean_root = crate::tasks::strip_windows_verbatim_prefix(root);
    let output = git_cmd()
        .arg("-C")
        .arg(&clean_root)
        .args(["show", &spec])
        .output()?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if is_missing_in_head_error(&stderr) {
        return Ok(Vec::new());
    }
    Err(GitError::CommandFailed {
        args: format!("show {spec}"),
        stderr,
    })
}

/// Stages a single file (including modifications, additions, and deletions).
pub fn stage_file(root: &Path, rel_path: &Path) -> Result<(), GitError> {
    validate_rel_path(rel_path)?;
    let path_str = format_git_path(rel_path);
    run_git(root, &["add", "-A", "--", &path_str]).map(|_| ())
}

/// Stages all working-tree changes across the repository.
pub fn stage_all(root: &Path) -> Result<(), GitError> {
    run_git(root, &["add", "-A"]).map(|_| ())
}

/// Unstages a single file, handling unborn `HEAD` repositories cleanly without deleting the file
/// from the working tree.
pub fn unstage_file(root: &Path, rel_path: &Path) -> Result<(), GitError> {
    validate_rel_path(rel_path)?;
    let path_str = format_git_path(rel_path);
    if !has_head_commit(root) {
        // On an unborn branch, `git restore --staged` and `git reset HEAD` fail because HEAD
        // does not exist yet; `git rm --cached -f` cleanly unstages without touching disk.
        return run_git(root, &["rm", "--cached", "-f", "--", &path_str]).map(|_| ());
    }
    if run_git(root, &["restore", "--staged", "--", &path_str]).is_ok() {
        return Ok(());
    }
    run_git(root, &["reset", "-q", "HEAD", "--", &path_str]).map(|_| ())
}

/// Unstages all staged files, handling unborn `HEAD` repositories cleanly.
pub fn unstage_all(root: &Path) -> Result<(), GitError> {
    if !has_head_commit(root) {
        return run_git(root, &["read-tree", "--empty"]).map(|_| ());
    }
    if run_git(root, &["restore", "--staged", "--", "."]).is_ok() {
        return Ok(());
    }
    run_git(root, &["reset", "-q", "HEAD"]).map(|_| ())
}

/// Discards working-tree changes for `rel_path` (`git checkout --` for tracked files, removal
/// from disk for untracked files).
pub fn discard_changes(root: &Path, rel_path: &Path) -> Result<(), GitError> {
    validate_rel_path(rel_path)?;
    let path_str = format_git_path(rel_path);
    let clean_root = crate::tasks::strip_windows_verbatim_prefix(root);
    let is_tracked = git_cmd()
        .arg("-C")
        .arg(&clean_root)
        .args(["ls-files", "--error-unmatch", "--", &path_str])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();

    if is_tracked {
        run_git(root, &["checkout", "--", &path_str]).map(|_| ())
    } else {
        let canonical_root = fs::canonicalize(root)?;
        let abs = root.join(rel_path);
        // Verify the nearest existing parent stays inside the canonical repository root so
        // intermediate symlink components can never escape the workspace.
        let mut ancestor = abs.parent();
        while let Some(dir) = ancestor {
            if dir.exists() {
                let canon_dir = fs::canonicalize(dir)?;
                if !canon_dir.starts_with(&canonical_root) {
                    return Err(GitError::InvalidPath(rel_path.to_path_buf()));
                }
                break;
            }
            ancestor = dir.parent();
        }
        match fs::symlink_metadata(&abs) {
            Ok(meta) => {
                let ft = meta.file_type();
                if ft.is_symlink() || ft.is_file() {
                    fs::remove_file(&abs)?;
                } else if ft.is_dir() {
                    fs::remove_dir_all(&abs)?;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(GitError::Io(err)),
        }
        Ok(())
    }
}

/// Applies a single unified hunk patch to the Git index (`git apply --cached --unidiff-zero -`).
pub fn stage_hunk_patch(root: &Path, patch: &str) -> Result<(), GitError> {
    run_git_with_stdin(
        root,
        &["apply", "--cached", "--unidiff-zero", "-"],
        patch.as_bytes(),
    )
    .map(|_| ())
}

/// Reverts a single unified hunk patch from the working tree (`git apply -R --unidiff-zero -`).
pub fn revert_hunk_patch(root: &Path, patch: &str) -> Result<(), GitError> {
    run_git_with_stdin(
        root,
        &["apply", "-R", "--unidiff-zero", "-"],
        patch.as_bytes(),
    )
    .map(|_| ())
}

/// Creates a Git commit piping `message` (including multi-line messages) through stdin (`-F -`).
pub fn commit(root: &Path, message: &str) -> Result<(), GitError> {
    if message.trim().is_empty() {
        return Err(GitError::EmptyCommitMessage);
    }
    run_git_with_stdin(root, &["commit", "-F", "-"], message.as_bytes()).map(|_| ())
}

fn has_head_commit(root: &Path) -> bool {
    let clean_root = crate::tasks::strip_windows_verbatim_prefix(root);
    git_cmd()
        .arg("-C")
        .arg(&clean_root)
        .args(["rev-parse", "--verify", "HEAD"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn is_missing_in_head_error(stderr: &str) -> bool {
    stderr.contains("does not exist in 'HEAD'")
        || stderr.contains("exists on disk, but not in 'HEAD'")
        || stderr.contains("bad revision 'HEAD'")
        || stderr.contains("invalid object name 'HEAD'")
}

fn validate_rel_path(rel_path: &Path) -> Result<(), GitError> {
    if rel_path.as_os_str().is_empty() || rel_path.is_absolute() {
        return Err(GitError::InvalidPath(rel_path.to_path_buf()));
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(GitError::InvalidPath(rel_path.to_path_buf()));
        }
    }
    Ok(())
}

fn format_git_path(rel_path: &Path) -> String {
    let raw = rel_path.to_string_lossy();
    #[cfg(windows)]
    {
        raw.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    let clean_root = crate::tasks::strip_windows_verbatim_prefix(root);
    let output = git_cmd()
        .arg("-C")
        .arg(&clean_root)
        .args(args)
        .output()?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(GitError::CommandFailed {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }
}

fn run_git_with_stdin(root: &Path, args: &[&str], stdin_bytes: &[u8]) -> Result<Vec<u8>, GitError> {
    let clean_root = crate::tasks::strip_windows_verbatim_prefix(root);
    let mut child = git_cmd()
        .arg("-C")
        .arg(&clean_root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_bytes)?;
    }
    let output = child.wait_with_output()?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(GitError::CommandFailed {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }
}

/// Reads the raw bytes of `rel_path` from `HEAD` (`git show HEAD:<rel_path>`).
///
/// Returns `Ok(Vec::new())` cleanly when `HEAD` is unborn or `rel_path` does not exist in `HEAD`.
pub fn read_head_blob(root: &Path, rel_path: &Path) -> Result<Vec<u8>, GitError> {
    read_head_blob_inner(root, rel_path)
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
    Shutdown,
}

/// Non-blocking background Git SCM worker that watches `.git/index` and `.git/HEAD`, executes
/// SCM actions off the UI thread, and wakes the caller whenever a fresh snapshot arrives.
pub struct GitScmWorker {
    root: PathBuf,
    cmd_tx: mpsc::Sender<WorkerCmd>,
    snapshot_rx: mpsc::Receiver<GitScmSnapshot>,
    error_rx: mpsc::Receiver<GitError>,
    latest: Option<GitScmSnapshot>,
    last_error: Option<String>,
    _watcher: Option<RecommendedWatcher>,
    thread: Option<thread::JoinHandle<()>>,
}

impl GitScmWorker {
    /// Starts a background SCM worker for `root`, invoking `wake` whenever a new snapshot or
    /// error is ready to be polled.
    pub fn open(root: PathBuf, wake: Box<dyn Fn() + Send + Sync>) -> Result<Self, GitError> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCmd>();
        let (snapshot_tx, snapshot_rx) = mpsc::channel::<GitScmSnapshot>();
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
                run_worker_loop(&worker_root, cmd_rx, snapshot_tx, error_tx, worker_wake);
            })?;

        // Kick off initial async snapshot load.
        let _ = cmd_tx.send(WorkerCmd::Refresh);

        Ok(Self {
            root,
            cmd_tx,
            snapshot_rx,
            error_rx,
            latest: None,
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
        while let Ok(snap) = self.snapshot_rx.try_recv() {
            newest = Some(snap);
        }
        if let Some(ref snap) = newest {
            self.latest = Some(snap.clone());
        }
        newest
    }

    /// Returns the most recently polled snapshot, if available.
    #[must_use]
    pub fn latest_snapshot(&self) -> Option<&GitScmSnapshot> {
        self.latest.as_ref()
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
    snapshot_tx: mpsc::Sender<GitScmSnapshot>,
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
                match read_scm_snapshot(root) {
                    Ok(snap) => {
                        if snapshot_tx.send(snap).is_err() {
                            return;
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
