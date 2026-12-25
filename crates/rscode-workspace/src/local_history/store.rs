//! Disk persistence helpers for VS Code-compatible `User/History/<uri-hash>/` snapshots.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};

use super::{
    LocalHistoryConfig, LocalHistoryEntry, LocalHistoryManifest, normalize_resource_key,
};

const MANIFEST_FILE: &str = "entries.json";

/// Computes a stable 16-hex-character directory hash for a resource path (pure-Rust FNV-1a 64-bit).
#[must_use]
pub fn uri_hash_dir_name(path: &Path) -> String {
    let key = normalize_resource_key(path);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn entry_dir(history_root: &Path, target_path: &Path) -> PathBuf {
    history_root.join(uri_hash_dir_name(target_path))
}

fn manifest_path(dir: &Path) -> PathBuf {
    dir.join(MANIFEST_FILE)
}

fn compile_exclude(globs: &[String]) -> Option<GlobSet> {
    if globs.is_empty() {
        return None;
    }
    let mut builder = GlobSetBuilder::new();
    let mut added = 0usize;
    for pat in globs {
        if let Ok(g) = Glob::new(pat) {
            builder.add(g);
            added += 1;
        }
    }
    if added == 0 {
        None
    } else {
        builder.build().ok()
    }
}

fn is_excluded(target_path: &Path, globs: &[String]) -> bool {
    let Some(set) = compile_exclude(globs) else {
        return false;
    };
    let norm = normalize_resource_key(target_path);
    set.is_match(&norm)
}

fn read_manifest(dir: &Path) -> Result<Option<LocalHistoryManifest>> {
    let path = manifest_path(dir);
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)
        .with_context(|| format!("failed to read local history manifest `{}`", path.display()))?;
    let parsed: LocalHistoryManifest = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse local history manifest `{}`", path.display()))?;
    Ok(Some(parsed))
}

fn write_manifest(dir: &Path, manifest: &LocalHistoryManifest) -> Result<()> {
    fs::create_dir_all(dir)
        .with_context(|| format!("failed to create local history dir `{}`", dir.display()))?;
    let path = manifest_path(dir);
    let tmp = dir.join("entries.json.tmp");
    let json = serde_json::to_string_pretty(manifest)?;
    fs::write(&tmp, json)
        .with_context(|| format!("failed to write temp manifest `{}`", tmp.display()))?;
    fs::rename(&tmp, &path)
        .with_context(|| format!("failed to replace manifest `{}`", path.display()))?;
    Ok(())
}

fn make_entry_id(ts_ms: u64, seq: usize, ext: &str) -> String {
    if ext.is_empty() {
        format!("{ts_ms}_{seq:02}")
    } else {
        format!("{ts_ms}_{seq:02}.{ext}")
    }
}

/// Records a snapshot for `target_path` obeying `enabled`, `max_file_size`, `exclude`,
/// `merge_window_secs`, and `max_file_entries`. Returns `Ok(Some(entry))` when a snapshot was
/// written or merged, or `Ok(None)` when skipped by policy.
pub fn record_snapshot(
    history_root: &Path,
    target_path: &Path,
    bytes: &[u8],
    config: &LocalHistoryConfig,
    timestamp_ms: u64,
    source: Option<&str>,
) -> Result<Option<LocalHistoryEntry>> {
    if !config.enabled {
        return Ok(None);
    }
    if bytes.len() > config.max_file_size_bytes {
        return Ok(None);
    }
    if is_excluded(target_path, &config.exclude_globs) {
        return Ok(None);
    }

    let dir = entry_dir(history_root, target_path);
    fs::create_dir_all(&dir)
        .with_context(|| format!("failed to create history dir `{}`", dir.display()))?;

    let resource = normalize_resource_key(target_path);
    let mut manifest = read_manifest(&dir)?.unwrap_or_else(|| LocalHistoryManifest {
        version: 1,
        resource: resource.clone(),
        entries: Vec::new(),
    });
    manifest.resource = resource;

    // Avoid duplicating byte-identical consecutive snapshots when source matches.
    if let Some(last) = manifest.entries.last() {
        let last_file = dir.join(&last.id);
        if let Ok(existing_bytes) = fs::read(&last_file)
            && existing_bytes == bytes
            && source.is_none_or(|s| last.source.as_deref() == Some(s))
        {
            return Ok(Some(last.clone()));
        }
    }

    // Coalesce within `merge_window_secs` unless an explicit non-default source label was requested.
    let merge_window_ms = config.merge_window_secs.saturating_mul(1000);
    let can_merge = source.is_none_or(|s| s == "File Saved")
        && manifest.entries.last().is_some_and(|last| {
            let within = timestamp_ms.saturating_sub(last.timestamp) <= merge_window_ms;
            let same_kind = last.source.is_none() || last.source.as_deref() == Some("File Saved");
            within && same_kind
        });

    let written_entry = if can_merge {
        let last = manifest.entries.last_mut().expect("checked");
        let snap_path = dir.join(&last.id);
        fs::write(&snap_path, bytes)
            .with_context(|| format!("failed to update snapshot `{}`", snap_path.display()))?;
        last.timestamp = timestamp_ms;
        if let Some(src) = source {
            last.source = Some(src.to_owned());
        }
        last.clone()
    } else {
        let ext = target_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        let mut seq = 0usize;
        let mut id = make_entry_id(timestamp_ms, seq, ext);
        while manifest.entries.iter().any(|e| e.id == id) || dir.join(&id).exists() {
            seq += 1;
            id = make_entry_id(timestamp_ms, seq, ext);
        }
        let snap_path = dir.join(&id);
        fs::write(&snap_path, bytes)
            .with_context(|| format!("failed to write snapshot `{}`", snap_path.display()))?;
        let entry = LocalHistoryEntry {
            id,
            timestamp: timestamp_ms,
            source: source.map(ToOwned::to_owned),
        };
        manifest.entries.push(entry.clone());
        entry
    };

    // Enforce `max_file_entries` retention cap (oldest entries pruned first).
    while manifest.entries.len() > config.max_file_entries.max(1) {
        let oldest = manifest.entries.remove(0);
        let old_path = dir.join(&oldest.id);
        if old_path.is_file() {
            let _ = fs::remove_file(&old_path);
        }
    }

    write_manifest(&dir, &manifest)?;
    Ok(Some(written_entry))
}

/// Lists snapshots for `target_path` ordered newest-first.
pub fn list_history_entries(
    history_root: &Path,
    target_path: &Path,
) -> Result<Vec<LocalHistoryEntry>> {
    let dir = entry_dir(history_root, target_path);
    let Some(mut manifest) = read_manifest(&dir)? else {
        return Ok(Vec::new());
    };
    manifest.entries.reverse();
    Ok(manifest.entries)
}

/// Reads the raw snapshot bytes for `(target_path, entry_id)`.
pub fn read_history_entry_bytes(
    history_root: &Path,
    target_path: &Path,
    entry_id: &str,
) -> Result<Vec<u8>> {
    let dir = entry_dir(history_root, target_path);
    let path = dir.join(entry_id);
    fs::read(&path).with_context(|| format!("failed to read snapshot `{}`", path.display()))
}

/// Deletes a single snapshot entry and its backing file from disk.
pub fn delete_history_entry(
    history_root: &Path,
    target_path: &Path,
    entry_id: &str,
) -> Result<bool> {
    let dir = entry_dir(history_root, target_path);
    let Some(mut manifest) = read_manifest(&dir)? else {
        return Ok(false);
    };
    let before = manifest.entries.len();
    manifest.entries.retain(|e| e.id != entry_id);
    let removed = manifest.entries.len() < before;
    let snap_path = dir.join(entry_id);
    if snap_path.is_file() {
        let _ = fs::remove_file(&snap_path);
    }
    if removed {
        write_manifest(&dir, &manifest)?;
    }
    Ok(removed)
}

/// Updates the `source` label (rename snapshot metadata) for an existing entry.
pub fn rename_history_entry_source(
    history_root: &Path,
    target_path: &Path,
    entry_id: &str,
    new_source: &str,
) -> Result<bool> {
    let dir = entry_dir(history_root, target_path);
    let Some(mut manifest) = read_manifest(&dir)? else {
        return Ok(false);
    };
    let Some(entry) = manifest.entries.iter_mut().find(|e| e.id == entry_id) else {
        return Ok(false);
    };
    entry.source = (!new_source.trim().is_empty()).then(|| new_source.trim().to_owned());
    write_manifest(&dir, &manifest)?;
    Ok(true)
}

/// Migrates existing history entries when a file is renamed or moved from `old_path` to `new_path`.
pub fn record_rename_history(
    history_root: &Path,
    old_path: &Path,
    new_path: &Path,
    timestamp_ms: u64,
) -> Result<bool> {
    if old_path == new_path {
        return Ok(false);
    }
    let old_dir = entry_dir(history_root, old_path);
    let Some(old_manifest) = read_manifest(&old_dir)? else {
        return Ok(false);
    };
    let new_dir = entry_dir(history_root, new_path);
    fs::create_dir_all(&new_dir)
        .with_context(|| format!("failed to create history dir `{}`", new_dir.display()))?;

    let mut target_manifest = read_manifest(&new_dir)?.unwrap_or_else(|| LocalHistoryManifest {
        version: 1,
        resource: normalize_resource_key(new_path),
        entries: Vec::new(),
    });
    target_manifest.resource = normalize_resource_key(new_path);

    let old_name = old_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("previous");
    for mut entry in old_manifest.entries {
        let src = old_dir.join(&entry.id);
        let dst = new_dir.join(&entry.id);
        if src.is_file() {
            let _ = fs::copy(&src, &dst);
        }
        if entry.source.is_none() {
            entry.source = Some(format!("Moved from {old_name}"));
        }
        if !target_manifest.entries.iter().any(|e| e.id == entry.id) {
            target_manifest.entries.push(entry);
        }
    }
    target_manifest.entries.sort_by_key(|e| e.timestamp);
    if let Some(last) = target_manifest.entries.last_mut()
        && last.timestamp <= timestamp_ms
        && last.source.as_deref() == Some("File Saved")
    {
        last.source = Some(format!("File Moved (from {old_name})"));
    }

    write_manifest(&new_dir, &target_manifest)?;
    let _ = fs::remove_dir_all(&old_dir);
    Ok(true)
}
