//! Safe import of local `file://` recent folders/workspaces and user layout preferences.
//!
//! Strictly reads non-secret JSON storage (`globalStorage/storage.json`); NEVER touches
//! `state.vscdb`, cookies, credentials, or remote SSH/tunnel URIs.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::import::AssetReport;
use crate::tasks::strip_windows_verbatim_prefix;

/// User-level workbench layout & theme preferences extracted from filtered `settings.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutPreferences {
    /// `workbench.sideBar.location` (`"left"` / `"right"`).
    pub side_bar_location: Option<String>,
    /// `workbench.panel.defaultLocation` (`"bottom"` / `"left"` / `"right"`).
    pub panel_location: Option<String>,
    /// `workbench.statusBar.visible`.
    pub status_bar_visible: Option<bool>,
    /// `workbench.activityBar.location` (`"default"` / `"top"` / `"hidden"` / `"bottom"`).
    pub activity_bar_location: Option<String>,
    /// `workbench.colorTheme`.
    pub color_theme: Option<String>,
    /// `workbench.iconTheme`.
    pub icon_theme: Option<String>,
}

impl LayoutPreferences {
    /// Extracts layout preferences from an already-filtered settings map.
    #[must_use]
    pub fn from_settings_map(map: &Map<String, Value>) -> Self {
        Self {
            side_bar_location: get_non_empty_str(map, "workbench.sideBar.location"),
            panel_location: get_non_empty_str(map, "workbench.panel.defaultLocation"),
            status_bar_visible: map.get("workbench.statusBar.visible").and_then(Value::as_bool),
            activity_bar_location: get_non_empty_str(map, "workbench.activityBar.location"),
            color_theme: get_non_empty_str(map, "workbench.colorTheme"),
            icon_theme: get_non_empty_str(map, "workbench.iconTheme"),
        }
    }

    /// Returns `true` if no layout preferences were present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.side_bar_location.is_none()
            && self.panel_location.is_none()
            && self.status_bar_visible.is_none()
            && self.activity_bar_location.is_none()
            && self.color_theme.is_none()
            && self.icon_theme.is_none()
    }
}

/// Result of importing local `file://` recent folders/workspaces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentsMergeOutput {
    /// Combined recent paths with newly imported entries appended *after* existing ones.
    pub merged_recents: Vec<PathBuf>,
    /// Newly imported paths only (subset appended to `existing`).
    pub newly_added: Vec<PathBuf>,
    /// Summary counts.
    pub report: AssetReport,
}

/// Reads safe non-secret recent folder/workspace URIs from `storage_json_path`, keeps only
/// local `file://` paths without remote secrets, and appends unseen entries after `existing`.
#[must_use]
pub fn import_recents_from_storage_json(
    storage_json_path: &Path,
    existing: &[PathBuf],
) -> RecentsMergeOutput {
    let Ok(raw) = fs::read_to_string(storage_json_path) else {
        return RecentsMergeOutput {
            merged_recents: existing.to_vec(),
            newly_added: Vec::new(),
            report: AssetReport::default(),
        };
    };
    merge_recents_from_storage_str(&raw, existing)
}

/// Parses `storage.json` content in memory and merges local `file://` recents after `existing`.
#[must_use]
pub fn merge_recents_from_storage_str(raw: &str, existing: &[PathBuf]) -> RecentsMergeOutput {
    let mut merged_recents = existing.to_vec();
    let mut seen: HashSet<PathBuf> = existing.iter().cloned().collect();
    let mut newly_added = Vec::new();
    let mut report = AssetReport::default();

    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return RecentsMergeOutput {
            merged_recents,
            newly_added,
            report,
        };
    };

    let mut raw_uris = Vec::new();
    collect_recent_uris(&root, &mut raw_uris);

    let mut dropped_non_file = 0usize;
    let mut duplicates = 0usize;

    for uri in raw_uris {
        let Some(path) = parse_local_file_uri(&uri) else {
            dropped_non_file += 1;
            report.skipped += 1;
            continue;
        };
        if !seen.insert(path.clone()) {
            duplicates += 1;
            report.skipped += 1;
            continue;
        }
        newly_added.push(path.clone());
        merged_recents.push(path);
        report.imported += 1;
    }

    if dropped_non_file > 0 {
        report
            .details
            .push(format!("Skipped {dropped_non_file} non-local/remote URI(s)"));
    }
    if duplicates > 0 {
        report
            .details
            .push(format!("Skipped {duplicates} duplicate recent(s)"));
    }

    RecentsMergeOutput {
        merged_recents,
        newly_added,
        report,
    }
}

/// Parses strictly local `file://` URIs into filesystem paths.
///
/// Rejects `vscode-remote://`, `ssh://`, `http://`, `https://`, `untitled://`, query strings,
/// fragments, and any authority containing `@` userinfo or non-localhost remote host.
#[must_use]
pub fn parse_local_file_uri(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    let rest = trimmed
        .strip_prefix("file://")
        .or_else(|| trimmed.strip_prefix("FILE://"))?;
    // Reject query strings, fragments, and embedded credentials.
    if rest.contains('?') || rest.contains('#') || rest.contains('@') {
        return None;
    }
    let path_part = if let Some(after_local) = rest.strip_prefix("localhost/") {
        format!("/{after_local}")
    } else if rest.starts_with('/') {
        rest.to_owned()
    } else {
        // Reject remote UNC/host authorities like `file://server/share`.
        return None;
    };

    let decoded = percent_decode(&path_part)?;
    if decoded.is_empty() || decoded.contains('\0') {
        return None;
    }

    // Handle Windows drive URI `/C:/work/...` or `/c:/...`.
    let normalized = if decoded.len() >= 3
        && decoded.as_bytes()[0] == b'/'
        && decoded.as_bytes()[1].is_ascii_alphabetic()
        && decoded.as_bytes()[2] == b':'
    {
        decoded[1..].to_owned()
    } else {
        decoded
    };

    Some(strip_windows_verbatim_prefix(Path::new(&normalized)))
}

fn collect_recent_uris(root: &Value, out: &mut Vec<String>) {
    if let Some(entries) = root
        .get("openedPathsList")
        .and_then(|v| v.get("entries"))
        .and_then(Value::as_array)
    {
        for entry in entries {
            if let Some(uri) = entry
                .get("folderUri")
                .or_else(|| entry.get("fileUri"))
                .or_else(|| entry.get("workspace").and_then(|w| w.get("configPath")))
                .and_then(Value::as_str)
            {
                out.push(uri.to_owned());
            }
        }
    }

    if let Some(workspaces) = root
        .get("openedPathsList")
        .and_then(|v| v.get("workspaces3"))
        .and_then(Value::as_array)
    {
        for item in workspaces {
            if let Some(s) = item.as_str() {
                out.push(s.to_owned());
            }
        }
    }

    if let Some(map) = root
        .get("profileAssociations")
        .and_then(|v| v.get("workspaces"))
        .and_then(Value::as_object)
    {
        for key in map.keys() {
            out.push(key.clone());
        }
    }

    if let Some(folders) = root
        .get("backupWorkspaces")
        .and_then(|v| v.get("folders"))
        .and_then(Value::as_array)
    {
        for entry in folders {
            if let Some(uri) = entry.get("folderUri").and_then(Value::as_str) {
                out.push(uri.to_owned());
            }
        }
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn get_non_empty_str(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}
