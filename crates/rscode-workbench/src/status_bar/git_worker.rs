//! Off-thread `git` branch listing and checkout worker for the Status Bar BranchPicker
//! (`AGENTS.md` Redlines #1 & #4, `DRS-325`).
//!
//! Uses bounded `mpsc::sync_channel` + `Waker::wake` and always strips Windows `\\?\`
//! verbatim prefixes via `rscode_workspace::strip_windows_verbatim_prefix` before invoking `git`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;

use rscode_workspace::strip_windows_verbatim_prefix;

/// Event published back to the UI thread via bounded channel + `Waker::wake`.
#[derive(Clone, Debug)]
pub enum BranchWorkerEvent {
    /// Refreshed local branch list from `git for-each-ref`.
    Branches(Vec<String>),
    /// Outcome of `git checkout [-b] <branch>`.
    CheckedOut {
        /// Target branch name.
        branch: String,
        /// Whether `git checkout` exited successfully.
        ok: bool,
        /// Diagnostic message on failure.
        error: String,
    },
}

/// Non-blocking branch picker cache and bounded event channel owned by `WorkbenchApp`.
pub struct BranchPickerState {
    pub(super) root: Option<PathBuf>,
    cached_branches: Vec<String>,
    tx: SyncSender<BranchWorkerEvent>,
    rx: Receiver<BranchWorkerEvent>,
}

impl Default for BranchPickerState {
    fn default() -> Self {
        Self::new()
    }
}

impl BranchPickerState {
    /// Creates an empty cache with a bounded `sync_channel(8)`.
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        Self {
            root: None,
            cached_branches: Vec::new(),
            tx,
            rx,
        }
    }

    /// Cached local branch names (never blocks or spawns subprocesses).
    #[must_use]
    pub fn cached_branches(&self) -> &[String] {
        &self.cached_branches
    }

    pub(crate) fn open(&mut self, root: Option<&std::path::Path>, wake: Box<dyn Fn() + Send + Sync>) {
        if self.root.as_deref() != root {
            // Drop both cached branches and late events from the previous repository.
            *self = Self::new();
            self.root = root.map(std::path::Path::to_path_buf);
        }
        if let Some(root) = root {
            self.spawn_list(root.to_path_buf(), wake);
        }
    }

    /// Spawns a background `std::thread` running `git for-each-ref` to refresh `cached_branches`.
    pub fn spawn_list(&self, root: PathBuf, wake: Box<dyn Fn() + Send + Sync>) {
        let tx = self.tx.clone();
        let clean_root = strip_windows_verbatim_prefix(&root);
        let _ = thread::Builder::new()
            .name("rscode-git-branches".to_owned())
            .spawn(move || {
                let mut names = Vec::new();
                if let Ok(out) = Command::new("git")
                    .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
                    .current_dir(&clean_root)
                    .output()
                    && out.status.success()
                {
                    names = String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .collect();
                    names.sort();
                }
                let _ = tx.try_send(BranchWorkerEvent::Branches(names));
                wake();
            });
    }

    /// Spawns a background `std::thread` running `git checkout [-b] <branch>`.
    pub fn spawn_checkout(
        &self,
        root: PathBuf,
        branch: String,
        create: bool,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        let tx = self.tx.clone();
        let clean_root = strip_windows_verbatim_prefix(&root);
        let _ = thread::Builder::new()
            .name("rscode-git-checkout".to_owned())
            .spawn(move || {
                let mut cmd = Command::new("git");
                cmd.arg("checkout");
                if create {
                    cmd.arg("-b");
                }
                cmd.arg(&branch).current_dir(&clean_root);
                let evt = match cmd.output() {
                    Ok(out) if out.status.success() => BranchWorkerEvent::CheckedOut {
                        branch,
                        ok: true,
                        error: String::new(),
                    },
                    Ok(out) => {
                        let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                        BranchWorkerEvent::CheckedOut {
                            branch: branch.clone(),
                            ok: false,
                            error: if err.is_empty() {
                                format!("Branch checkout failed: {branch}")
                            } else {
                                err
                            },
                        }
                    }
                    Err(e) => BranchWorkerEvent::CheckedOut {
                        branch,
                        ok: false,
                        error: format!("git checkout failed: {e}"),
                    },
                };
                let _ = tx.try_send(evt);
                wake();
            });
    }

    /// Drains all ready events without blocking.
    pub fn drain(&mut self) -> Vec<BranchWorkerEvent> {
        let mut out = Vec::new();
        while let Ok(evt) = self.rx.try_recv() {
            if let BranchWorkerEvent::Branches(ref list) = evt {
                self.cached_branches = list.clone();
            }
            out.push(evt);
        }
        out
    }
}
