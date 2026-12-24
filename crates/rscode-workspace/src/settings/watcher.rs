//! Off-thread settings file watcher publishing immutable [`ResolvedSettings`] snapshots
//! over a bounded channel (`std::sync::mpsc::sync_channel`) with zero UI-thread disk I/O.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use super::cascade::ResolvedSettings;
use super::SettingsError;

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

/// Off-thread watcher monitoring User `settings.json` and `<workspace>/.vscode/settings.json`.
///
/// All filesystem reads, JSONC parsing, and `notify` registration happen off the UI thread.
/// Call [`Self::poll`] in `poll_background_updates()` to drain the latest snapshot in `O(1)`.
pub struct SettingsWatcher {
    rx: mpsc::Receiver<SettingsWatchEvent>,
    reload_tx: mpsc::Sender<()>,
    _watcher: Option<RecommendedWatcher>,
}

impl SettingsWatcher {
    /// Spawns a background watcher thread and immediately emits an initial reload when requested.
    ///
    /// Returns `Ok(SettingsWatcher)` immediately without blocking on disk I/O or `notify` setup.
    pub fn spawn(
        user_path: Option<PathBuf>,
        workspace_root: Option<PathBuf>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (snap_tx, snap_rx) = mpsc::sync_channel::<SettingsWatchEvent>(SNAPSHOT_CHANNEL_CAP);
        let (reload_tx, reload_rx) = mpsc::channel::<()>();
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);

        let watch_user = user_path.clone();
        let watch_ws = workspace_root.clone();
        let watcher_reload_tx = reload_tx.clone();
        let watcher = init_notify_watcher(watch_user, watch_ws, watcher_reload_tx);

        let _ = thread::Builder::new()
            .name("rscode-settings-watch".to_owned())
            .spawn(move || {
                while reload_rx.recv().is_ok() {
                    while reload_rx.recv_timeout(DEBOUNCE_WINDOW).is_ok() {}
                    let evt = match load_snapshot(user_path.as_deref(), workspace_root.as_deref()) {
                        Ok(resolved) => SettingsWatchEvent::Reloaded(resolved),
                        Err(err) => SettingsWatchEvent::Error(err.to_string()),
                    };
                    // Drop stale queued snapshot if channel is full so UI always sees the newest.
                    if snap_tx.try_send(evt.clone()).is_err() {
                        let _ = snap_tx.send(evt);
                    }
                    (wake_arc)();
                }
            });

        Self {
            rx: snap_rx,
            reload_tx,
            _watcher: watcher,
        }
    }

    /// Requests an asynchronous reload on the background watcher thread (non-blocking).
    pub fn trigger_reload(&self) {
        let _ = self.reload_tx.send(());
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

fn load_snapshot(
    user_path: Option<&Path>,
    workspace_root: Option<&Path>,
) -> Result<ResolvedSettings, SettingsError> {
    ResolvedSettings::load_from_paths(user_path, workspace_root)
}

fn init_notify_watcher(
    user_path: Option<PathBuf>,
    workspace_root: Option<PathBuf>,
    reload_tx: mpsc::Sender<()>,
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
                && watch_files_cb.iter().any(|target| {
                    target.parent() == p.parent()
                        || target.file_name() == p.file_name()
                })
        });
        if matches_target {
            let _ = reload_tx.send(());
        }
    })
    .ok()?;

    for dir in watch_dirs {
        let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
    }
    Some(watcher)
}
