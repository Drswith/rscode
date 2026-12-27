//! Filesystem helpers shared by Settings Editor JSONC writeback.

use std::fs;
use std::path::Path;

use crate::editor_groups::{EditorGroupNode, TabKind};

pub(super) fn find_settings_editor_tab(node: &EditorGroupNode) -> Option<(u64, usize)> {
    match node {
        EditorGroupNode::Leaf(group) => group
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::SettingsEditor)
            .map(|idx| (group.id, idx)),
        EditorGroupNode::Split { first, second, .. } => {
            find_settings_editor_tab(first).or_else(|| find_settings_editor_tab(second))
        }
    }
}

pub(super) fn non_empty_or_default(src: &str) -> &str {
    if src.trim().is_empty() { "{\n}\n" } else { src }
}

pub(super) fn write_atomic_text(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    fs::write(&tmp_path, text)?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

pub(super) fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}
