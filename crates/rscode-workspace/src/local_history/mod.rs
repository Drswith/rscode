//! Pure-Rust background `Local History` snapshot engine (`ADR-0007` Decision D / `DRS-339`).
//!
//! Writes VS Code-compatible `User/History/<uri-hash>/entries.json` manifests plus immutable
//! timestamped snapshot files on a dedicated `std::thread` worker (zero main-thread disk I/O
//! inside `App::ui()`).

mod store;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use store::{
    delete_history_entry, list_history_entries, read_history_entry_bytes, record_rename_history,
    record_snapshot, rename_history_entry_source, uri_hash_dir_name,
};

/// Runtime settings controlling automatic `Local History` snapshots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalHistoryConfig {
    /// `workbench.localHistory.enabled` (default `true`).
    pub enabled: bool,
    /// `workbench.localHistory.mergeWindow` in seconds (default `10`).
    pub merge_window_secs: u64,
    /// `workbench.localHistory.maxFileEntries` per file (default `50`).
    pub max_file_entries: usize,
    /// `workbench.localHistory.maxFileSize` in bytes (default `256 * 1024`).
    pub max_file_size_bytes: usize,
    /// Enabled glob patterns from `workbench.localHistory.exclude`.
    pub exclude_globs: Vec<String>,
}

impl Default for LocalHistoryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            merge_window_secs: 10,
            max_file_entries: 50,
            max_file_size_bytes: 256 * 1024,
            exclude_globs: vec![
                "**/.git/objects/**".to_owned(),
                "**/.git/subtree-cache/**".to_owned(),
                "**/node_modules/*/**".to_owned(),
                "**/.hg/store/**".to_owned(),
                "**/target/**".to_owned(),
            ],
        }
    }
}

impl LocalHistoryConfig {
    /// Builds a [`LocalHistoryConfig`] from an immutable [`crate::ResolvedSettings`] snapshot.
    #[must_use]
    pub fn from_resolved(resolved: &crate::ResolvedSettings) -> Self {
        let exclude_map = resolved.local_history_exclude();
        let exclude_globs = exclude_map
            .into_iter()
            .filter_map(|(k, v)| match v {
                Value::Bool(true) => Some(k),
                _ => None,
            })
            .collect();
        let max_kb = resolved.local_history_max_file_size().max(1) as usize;
        Self {
            enabled: resolved.local_history_enabled(),
            merge_window_secs: resolved.local_history_merge_window().max(0) as u64,
            max_file_entries: resolved.local_history_max_file_entries().max(1) as usize,
            max_file_size_bytes: max_kb.saturating_mul(1024),
            exclude_globs,
        }
    }
}

/// One persisted snapshot record inside `User/History/<uri-hash>/entries.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHistoryEntry {
    /// Snapshot filename inside the resource's history directory.
    pub id: String,
    /// UNIX epoch timestamp in milliseconds.
    pub timestamp: u64,
    /// Human-readable source label (e.g. `"File Saved"`, `"Renamed from a.rs"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Disk manifest format compatible with VS Code `User/History/<uri-hash>/entries.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHistoryManifest {
    /// Schema version (`1`).
    pub version: u32,
    /// Normalized file URI or path string.
    pub resource: String,
    /// Ordered oldest-to-newest snapshot entries.
    pub entries: Vec<LocalHistoryEntry>,
}

/// Event delivered from background `Local History` workers to the UI thread.
#[derive(Clone, Debug)]
pub enum LocalHistoryEvent {
    /// Updated newest-first snapshot list for `target_path`.
    Entries {
        /// Monotonic request ID used to discard stale responses.
        request_id: u64,
        /// Target file path (absolute or normalized key).
        target_path: PathBuf,
        /// Ordered newest-first snapshot entries.
        entries: Vec<LocalHistoryEntry>,
        /// Optional diagnostic error.
        error: Option<String>,
    },
    /// Loaded snapshot bytes for opening a dual-pane Diff or restoring contents.
    SnapshotBytes {
        /// Target file path.
        target_path: PathBuf,
        /// Selected entry ID.
        entry_id: String,
        /// Entry metadata label.
        source: Option<String>,
        /// Snapshot timestamp in ms.
        timestamp: u64,
        /// Optional previous snapshot bytes (for `Compare with Previous`).
        previous_bytes: Option<Vec<u8>>,
        /// Selected snapshot raw bytes.
        bytes: Vec<u8>,
        /// Whether the caller intends to immediately restore (`true`) or open Diff (`false`).
        restore: bool,
        /// Optional previous entry label when `previous_bytes` is present.
        previous_label: Option<String>,
        /// Optional error.
        error: Option<String>,
    },
    /// Snapshot write/rename/delete completed (triggers refresh if path is active).
    Mutated {
        /// Path whose history changed.
        target_path: PathBuf,
        /// Optional error.
        error: Option<String>,
    },
}

/// Returns the default OS-specific `User/History` directory for `rscode`.
#[must_use]
pub fn default_local_history_root() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/rscode/User/History");
        }
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("rscode/User/History");
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("rscode/User/History");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config/rscode/User/History");
        }
    }
    std::env::temp_dir().join("rscode/User/History")
}

/// Formats a compact human-readable label for a snapshot timestamp in milliseconds.
#[must_use]
pub fn format_history_timestamp(ts_ms: u64) -> String {
    let now_ms = current_unix_ms();
    let diff_secs = now_ms.saturating_sub(ts_ms) / 1000;
    if diff_secs < 5 {
        "just now".to_owned()
    } else if diff_secs < 60 {
        format!("{diff_secs}s ago")
    } else if diff_secs < 3600 {
        format!("{}m ago", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{}h ago", diff_secs / 3600)
    } else {
        format!("{}d ago", diff_secs / 86_400)
    }
}

pub(crate) fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Non-blocking worker dispatching `Local History` I/O onto background threads.
pub struct LocalHistoryWorker {
    tx: SyncSender<LocalHistoryEvent>,
    rx: Receiver<LocalHistoryEvent>,
    next_req_id: u64,
}

impl Default for LocalHistoryWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalHistoryWorker {
    /// Creates a new `LocalHistoryWorker` backed by a bounded `sync_channel(32)`.
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(32);
        Self {
            tx,
            rx,
            next_req_id: 1,
        }
    }

    /// Allocates a new monotonic request ID for list refreshes.
    pub fn alloc_request_id(&mut self) -> u64 {
        let id = self.next_req_id;
        self.next_req_id = self.next_req_id.wrapping_add(1).max(1);
        id
    }

    /// Spawns a background snapshot save.
    pub fn spawn_record_save(
        &self,
        history_root: PathBuf,
        target_path: PathBuf,
        bytes: Vec<u8>,
        config: LocalHistoryConfig,
        source: Option<String>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        if !config.enabled {
            return;
        }
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("rscode-local-history-save".to_owned())
            .spawn(move || {
                let ts_ms = current_unix_ms();
                let res = record_snapshot(
                    &history_root,
                    &target_path,
                    &bytes,
                    &config,
                    ts_ms,
                    source.as_deref(),
                );
                let error = res.err().map(|e| e.to_string());
                let _ = tx.try_send(LocalHistoryEvent::Mutated { target_path, error });
                wake();
            });
    }

    /// Spawns a background rename/move migration of history metadata.
    pub fn spawn_record_rename(
        &self,
        history_root: PathBuf,
        old_path: PathBuf,
        new_path: PathBuf,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("rscode-local-history-rename".to_owned())
            .spawn(move || {
                let res = record_rename_history(&history_root, &old_path, &new_path, current_unix_ms());
                let error = res.err().map(|e| e.to_string());
                let _ = tx.try_send(LocalHistoryEvent::Mutated {
                    target_path: new_path,
                    error,
                });
                wake();
            });
    }

    /// Spawns a background load of newest-first entries for `target_path`.
    pub fn spawn_list(
        &mut self,
        history_root: PathBuf,
        target_path: PathBuf,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> u64 {
        let request_id = self.alloc_request_id();
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("rscode-local-history-list".to_owned())
            .spawn(move || {
                let (entries, error) = match list_history_entries(&history_root, &target_path) {
                    Ok(list) => (list, None),
                    Err(e) => (Vec::new(), Some(e.to_string())),
                };
                let _ = tx.try_send(LocalHistoryEvent::Entries {
                    request_id,
                    target_path,
                    entries,
                    error,
                });
                wake();
            });
        request_id
    }

    /// Spawns a background load of a snapshot (and optional previous snapshot) for diff or restore.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_load_entry(
        &self,
        history_root: PathBuf,
        target_path: PathBuf,
        entry: LocalHistoryEntry,
        previous_entry: Option<LocalHistoryEntry>,
        restore: bool,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("rscode-local-history-read".to_owned())
            .spawn(move || {
                let (bytes, error) = match read_history_entry_bytes(&history_root, &target_path, &entry.id) {
                    Ok(b) => (b, None),
                    Err(e) => (Vec::new(), Some(e.to_string())),
                };
                let (previous_bytes, previous_label) = match previous_entry {
                    Some(prev) if error.is_none() => {
                        match read_history_entry_bytes(&history_root, &target_path, &prev.id) {
                            Ok(pb) => (
                                Some(pb),
                                Some(prev.source.unwrap_or_else(|| format_history_timestamp(prev.timestamp))),
                            ),
                            Err(_) => (None, None),
                        }
                    }
                    _ => (None, None),
                };
                let _ = tx.try_send(LocalHistoryEvent::SnapshotBytes {
                    target_path,
                    entry_id: entry.id,
                    source: entry.source,
                    timestamp: entry.timestamp,
                    previous_bytes,
                    bytes,
                    restore,
                    previous_label,
                    error,
                });
                wake();
            });
    }

    /// Spawns a background deletion of one snapshot entry.
    pub fn spawn_delete_entry(
        &self,
        history_root: PathBuf,
        target_path: PathBuf,
        entry_id: String,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        let tx = self.tx.clone();
        let _ = thread::Builder::new()
            .name("rscode-local-history-delete".to_owned())
            .spawn(move || {
                let res = delete_history_entry(&history_root, &target_path, &entry_id);
                let error = res.err().map(|e| e.to_string());
                let _ = tx.try_send(LocalHistoryEvent::Mutated { target_path, error });
                wake();
            });
    }

    /// Drains all completed events without blocking.
    pub fn drain_events(&self, out: &mut Vec<LocalHistoryEvent>) {
        out.clear();
        while let Ok(evt) = self.rx.try_recv() {
            out.push(evt);
        }
    }
}

/// Normalizes a filesystem path into a deterministic cross-platform resource key.
#[must_use]
pub fn normalize_resource_key(path: &Path) -> String {
    let cleaned = crate::strip_windows_verbatim_prefix(path);
    cleaned.to_string_lossy().replace('\\', "/")
}
