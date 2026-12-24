//! Off-thread settings file watcher publishing immutable [`ResolvedSettings`] snapshots
//! over a bounded channel (`std::sync::mpsc::sync_channel`) with zero UI-thread disk I/O
//! and clean drop-before-join shutdown.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use super::SettingsError;
use super::cascade::ResolvedSettings;

/// Bounded capacity for resolved settings snapshots emitted by [`SettingsWatcher`].
const SNAPSHOT_CHANNEL_CAP: usize = 4;
/// Debounce window coalescing rapid multi-write bursts on `settings.json`.
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(60);

/// Event delivered by [`SettingsWatcher::poll`] without blocking the UI thread.
#[derive(Clone, Debug)]
pub enum SettingsWatchEvent {
    /// Successfully reloaded immutable settings snapshot.
    Reloaded(ResolvedSettings),
    /// Parse or I/O error encountered while reloading (previous snapshot stays active).
    Error(String),
}

enum WatchCmd {
    Reload,
    Shutdown,
}

/// Off-thread watcher monitoring User `settings.json` and `<workspace>/.vscode/settings.json`.
///
/// All filesystem reads, `canonicalize`, JSONC parsing, and `notify` registration run strictly
/// on the background thread. Call [`Self::poll`] in `poll_background_updates()` to drain the
/// latest snapshot in `O(1)`. Dropping sends `Shutdown`, drops the sender, and joins cleanly.
pub struct SettingsWatcher {
    rx: mpsc::Receiver<SettingsWatchEvent>,
    cmd_tx: Option<mpsc::Sender<WatchCmd>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl SettingsWatcher {
    /// Spawns a background watcher thread without performing any filesystem syscalls on the
    /// caller thread.
    pub fn spawn(
        user_path: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (snap_tx, snap_rx) = mpsc::sync_channel::<SettingsWatchEvent>(SNAPSHOT_CHANNEL_CAP);
        let (cmd_tx, cmd_rx) = mpsc::channel::<WatchCmd>();
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);
        let watcher_cmd_tx = cmd_tx.clone();

        let worker = thread::Builder::new()
            .name("rscode-settings-watch".to_owned())
            .spawn(move || {
                // Initialize OS filesystem watcher off-thread (zero UI-thread syscalls).
                let watcher = init_notify_watcher(
                    user_path.clone(),
                    workspace_root.clone(),
                    watcher_cmd_tx,
                );
                while let Ok(WatchCmd::Reload) = cmd_rx.recv() {
                    let mut shutdown = false;
                    while let Ok(next) = cmd_rx.recv_timeout(DEBOUNCE_WINDOW) {
                        if matches!(next, WatchCmd::Shutdown) {
                            shutdown = true;
                            break;
                        }
                    }
                    if shutdown {
                        break;
                    }
                    let evt = match load_snapshot(user_path.as_deref(), workspace_root.as_deref()) {
                        Ok(resolved) => SettingsWatchEvent::Reloaded(resolved),
                        Err(err) => SettingsWatchEvent::Error(err.to_string()),
                    };
                    if snap_tx.try_send(evt.clone()).is_err() {
                        let _ = snap_tx.try_send(evt);
                    }
                    (wake_arc)();
                }
                // Drop OS watcher explicitly before exiting thread so callbacks stop immediately.
                drop(watcher);
            })
            .ok();

        Self {
            rx: snap_rx,
            cmd_tx: Some(cmd_tx),
            worker,
        }
    }

    /// Requests an asynchronous reload on the background watcher thread (non-blocking).
    pub fn trigger_reload(&self) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(WatchCmd::Reload);
        }
    }

    /// Non-blocking drain returning the most recent event, if any arrived since last poll.
    /// Zero allocations and zero locks when idle.
    #[must_use]
    pub fn poll(&self) -> Option<SettingsWatchEvent> {
        let mut latest = None;
        while let Ok(evt) = self.rx.try_recv() {
            latest = Some(evt);
        }
        latest
    }
}

impl Drop for SettingsWatcher {
    fn drop(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(WatchCmd::Shutdown);
            drop(tx);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn load_snapshot(
    user_path: Option<&Path>,
    workspace_root: Option<&Path>,
) -> Result<ResolvedSettings, SettingsError> {
    ResolvedSettings::load_from_paths(user_path, workspace_root)
}

fn init_notify_watcher(
    user_path: Option<PathBuf>,
    workspace_root: Option<PathBuf>,
    cmd_tx: mpsc::Sender<WatchCmd>,
) -> Option<RecommendedWatcher> {
    let ws_settings = workspace_root.map(|r| r.join(".vscode").join("settings.json"));
    let mut watched_files: HashSet<PathBuf> = HashSet::new();
    let mut watch_dirs: HashSet<PathBuf> = HashSet::new();

    for file in [&user_path, &ws_settings].into_iter().flatten() {
        watched_files.insert(file.clone());
        if let Ok(canon) = std::fs::canonicalize(file) {
            watched_files.insert(canon);
        }
        if let Some(parent) = file.parent() {
            if parent.is_dir() {
                watch_dirs.insert(parent.to_path_buf());
            } else if let Some(grand) = parent.parent()
                && grand.is_dir()
            {
                watch_dirs.insert(grand.to_path_buf());
            }
        }
    }

    if watch_dirs.is_empty() {
        return None;
    }

    let watch_files_cb = watched_files;
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(event) = res else {
            return;
        };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let matches_target = event.paths.iter().any(|p| {
            if watch_files_cb.contains(p) {
                return true;
            }
            p.file_name().is_some_and(|n| n == "settings.json")
                && watch_files_cb
                    .iter()
                    .any(|target| target.parent() == p.parent())
        });
        if matches_target {
            let _ = cmd_tx.send(WatchCmd::Reload);
        }
    })
    .ok()?;

    for dir in watch_dirs {
        let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
    }
    Some(watcher)
}
