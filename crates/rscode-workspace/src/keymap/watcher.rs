//! Off-thread `keybindings.json` watcher publishing raw JSONC snapshots over a bounded channel
//! (`std::sync::mpsc::sync_channel`) with zero UI-thread disk I/O and drop-before-join `Drop`.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

const SNAPSHOT_CHANNEL_CAP: usize = 4;
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(60);

/// Event delivered by [`KeybindingsWatcher::poll`] without blocking the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeybindingsWatchEvent {
    /// Successfully read `keybindings.json` (`None` when the file does not exist).
    Reloaded(Option<String>),
    /// I/O error encountered while reading `keybindings.json`.
    Error(String),
}

enum WatchCmd {
    Reload,
    Shutdown,
}

/// Off-thread watcher monitoring User `keybindings.json`.
///
/// Mirrors [`crate::SettingsWatcher`]: `init_notify_watcher` runs strictly on the background
/// thread, events coalesce within a 60ms debounce window, and `Drop` sends `Shutdown`, drops
/// the sender, and joins the worker cleanly.
pub struct KeybindingsWatcher {
    rx: mpsc::Receiver<KeybindingsWatchEvent>,
    cmd_tx: Option<mpsc::Sender<WatchCmd>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl KeybindingsWatcher {
    /// Spawns a background watcher thread without performing any filesystem syscalls on the
    /// caller thread.
    pub fn spawn(path: PathBuf, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let (snap_tx, snap_rx) = mpsc::sync_channel::<KeybindingsWatchEvent>(SNAPSHOT_CHANNEL_CAP);
        let (cmd_tx, cmd_rx) = mpsc::channel::<WatchCmd>();
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);
        let watcher_cmd_tx = cmd_tx.clone();

        let worker = thread::Builder::new()
            .name("rscode-keybindings-watch".to_owned())
            .spawn(move || {
                let watcher = init_notify_watcher(path.clone(), watcher_cmd_tx);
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
                    let evt = load_keybindings(&path);
                    if snap_tx.try_send(evt.clone()).is_err() {
                        let _ = snap_tx.try_send(evt);
                    }
                    (wake_arc)();
                }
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
    pub fn poll(&self) -> Option<KeybindingsWatchEvent> {
        let mut latest = None;
        while let Ok(evt) = self.rx.try_recv() {
            latest = Some(evt);
        }
        latest
    }
}

impl Drop for KeybindingsWatcher {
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

fn load_keybindings(path: &Path) -> KeybindingsWatchEvent {
    if !path.is_file() {
        return KeybindingsWatchEvent::Reloaded(None);
    }
    match fs::read_to_string(path) {
        Ok(text) => KeybindingsWatchEvent::Reloaded(Some(text)),
        Err(err) => KeybindingsWatchEvent::Error(err.to_string()),
    }
}

fn init_notify_watcher(path: PathBuf, cmd_tx: mpsc::Sender<WatchCmd>) -> Option<RecommendedWatcher> {
    let mut watched_files: HashSet<PathBuf> = HashSet::new();
    watched_files.insert(path.clone());
    if let Ok(canon) = fs::canonicalize(&path) {
        watched_files.insert(canon);
    }
    let watch_dir = if let Some(parent) = path.parent() {
        if parent.is_dir() {
            Some(parent.to_path_buf())
        } else if let Some(grand) = parent.parent()
            && grand.is_dir()
        {
            Some(grand.to_path_buf())
        } else {
            None
        }
    } else {
        None
    }?;
    let target_name = path.file_name().map(std::ffi::OsStr::to_os_string);
    let target_parent = path.parent().map(Path::to_path_buf);

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let matches_target = event.paths.iter().any(|p| {
            watched_files.contains(p)
                || (p.file_name().map(std::ffi::OsStr::to_os_string) == target_name
                    && p.parent().map(Path::to_path_buf) == target_parent)
        });
        if matches_target {
            let _ = cmd_tx.send(WatchCmd::Reload);
        }
    })
    .ok()?;

    let _ = watcher.watch(&watch_dir, RecursiveMode::NonRecursive);
    Some(watcher)
}
