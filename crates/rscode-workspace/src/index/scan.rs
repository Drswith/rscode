use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use ignore::WalkBuilder;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::GitFileStatus;

pub(super) fn build_root_gitignore(root: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    let root_gi = root.join(".gitignore");
    if root_gi.is_file() {
        let _ = builder.add(&root_gi);
    }
    let exclude = root.join(".git").join("info").join("exclude");
    if exclude.is_file() {
        let _ = builder.add(&exclude);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

pub(super) fn walk_workspace(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    walk_workspace_filtered(root, None, true)
}

pub(super) fn walk_workspace_filtered(
    root: &Path,
    exclude_set: Option<&globset::GlobSet>,
    use_ignore_files: bool,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs = Vec::new();
    let mut files = Vec::new();

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(use_ignore_files)
        .git_global(use_ignore_files)
        .git_exclude(use_ignore_files)
        .ignore(use_ignore_files)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build();

    for entry in walker.flatten() {
        let path = entry.path();
        if path == root {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        if rel.as_os_str().is_empty() || is_git_internal(rel) {
            continue;
        }
        if exclude_set.is_some_and(|s| crate::search::path_is_excluded(rel, s)) {
            continue;
        }
        if entry.file_type().is_some_and(|ft| ft.is_dir()) {
            dirs.push(rel.to_path_buf());
        } else {
            files.push(rel.to_path_buf());
        }
    }

    (dirs, files)
}

pub(super) fn strip_root_prefix(
    abs_path: &Path,
    root: &Path,
    canonical_root: Option<&Path>,
) -> Option<PathBuf> {
    if let Ok(rel) = abs_path.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    if let Some(canon) = canonical_root
        && let Ok(rel) = abs_path.strip_prefix(canon)
    {
        return Some(rel.to_path_buf());
    }
    None
}

pub(super) fn is_git_internal(rel: &Path) -> bool {
    rel.components()
        .next()
        .is_some_and(|c| c.as_os_str() == ".git")
}

pub(super) fn is_git_index_or_head(rel: &Path) -> bool {
    let mut comps = rel.components();
    matches!(
        comps.next().map(|c| c.as_os_str().to_str()),
        Some(Some(".git"))
    ) && matches!(
        comps.next().map(|c| c.as_os_str().to_str()),
        Some(Some("index" | "HEAD"))
    ) && comps.next().is_none()
}

pub(super) fn git_dir_exists(root: &Path) -> bool {
    let mut cur = Some(root);
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            return true;
        }
        cur = dir.parent();
    }
    false
}

pub(super) fn run_git_status_porcelain(root: &Path) -> HashMap<PathBuf, GitFileStatus> {
    if !git_dir_exists(root) {
        return HashMap::new();
    }
    let Ok(output) = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain=v1", "-z"])
        .output()
    else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }
    parse_git_status_porcelain_z(&output.stdout)
}

fn parse_git_status_porcelain_z(bytes: &[u8]) -> HashMap<PathBuf, GitFileStatus> {
    let mut map = HashMap::new();
    let mut parts = bytes.split(|&b| b == 0).filter(|p| !p.is_empty());
    while let Some(entry) = parts.next() {
        if entry.len() < 4 || entry[2] != b' ' {
            continue;
        }
        let x = entry[0];
        let y = entry[1];
        let path_bytes = &entry[3..];
        let Ok(path_str) = std::str::from_utf8(path_bytes) else {
            continue;
        };
        let status = match (x, y) {
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => GitFileStatus::Conflicted,
            (b'?', b'?') => GitFileStatus::Untracked,
            (b'!', b'!') => GitFileStatus::Ignored,
            (b'R', _) | (_, b'R') => GitFileStatus::Renamed,
            (b'D', _) | (_, b'D') => GitFileStatus::Deleted,
            (b'A', _) | (_, b'A') => GitFileStatus::Added,
            (b'M', _) | (_, b'M') => GitFileStatus::Modified,
            _ => GitFileStatus::Clean,
        };
        if status != GitFileStatus::Clean {
            map.insert(PathBuf::from(path_str), status);
        }
        // Renames/copies emit an extra NUL-delimited original path token.
        if matches!(x, b'R' | b'C') || matches!(y, b'R' | b'C') {
            let _ = parts.next();
        }
    }
    map
}
