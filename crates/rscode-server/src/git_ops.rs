//! Git SCM subprocess handlers (`git/status`, `git/diff`, `git/stage`, `git/unstage`).

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::fs_ops::{normalize_workspace_root, relative_slash_path, resolve_workspace_path};

/// Single entry from `git status --porcelain=v2`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusEntry {
    /// Two-character porcelain XY status code (or `"??"` for untracked).
    pub xy: String,
    /// Workspace-relative file path.
    pub path: String,
    /// Whether the entry has staged changes.
    pub staged: bool,
    /// Whether the entry has unstaged or untracked changes.
    pub unstaged: bool,
}

/// Snapshot returned by `git/status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusSnapshot {
    /// Current branch name, if available.
    pub branch: Option<String>,
    /// Changed/untracked file entries.
    pub entries: Vec<GitStatusEntry>,
}

fn run_git(workspace_root: &Path, args: &[&str]) -> Result<String, String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let output = Command::new("git")
        .arg("-C")
        .arg(&root_clean)
        .args(args)
        .output()
        .map_err(|e| format!("failed to spawn git: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let msg = if stderr.is_empty() {
            format!("git exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(msg);
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Runs `git status --porcelain=v2 --branch` and parses changed entries.
pub fn git_status(workspace_root: &Path) -> Result<GitStatusSnapshot, String> {
    let stdout = run_git(workspace_root, &["status", "--porcelain=v2", "--branch"])?;
    let mut branch = None;
    let mut entries = Vec::new();

    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("# branch.head ") {
            if rest != "(detached)" {
                branch = Some(rest.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("1 ") {
            let mut parts = rest.splitn(8, ' ');
            let Some(xy) = parts.next() else { continue };
            let Some(path) = parts.nth(6) else { continue };
            let bytes = xy.as_bytes();
            let staged = bytes.first().is_some_and(|&b| b != b'.');
            let unstaged = bytes.get(1).is_some_and(|&b| b != b'.');
            entries.push(GitStatusEntry {
                xy: xy.to_owned(),
                path: path.to_owned(),
                staged,
                unstaged,
            });
        } else if let Some(rest) = line.strip_prefix("2 ") {
            let mut parts = rest.splitn(9, ' ');
            let Some(xy) = parts.next() else { continue };
            let Some(paths) = parts.nth(7) else { continue };
            let path = paths.split('\t').next().unwrap_or(paths);
            let bytes = xy.as_bytes();
            entries.push(GitStatusEntry {
                xy: xy.to_owned(),
                path: path.to_owned(),
                staged: bytes.first().is_some_and(|&b| b != b'.'),
                unstaged: bytes.get(1).is_some_and(|&b| b != b'.'),
            });
        } else if let Some(path) = line.strip_prefix("? ") {
            entries.push(GitStatusEntry {
                xy: "??".to_owned(),
                path: path.to_owned(),
                staged: false,
                unstaged: true,
            });
        } else if let Some(rest) = line.strip_prefix("u ") {
            let mut parts = rest.splitn(10, ' ');
            let Some(xy) = parts.next() else { continue };
            let Some(path) = parts.nth(8) else { continue };
            entries.push(GitStatusEntry {
                xy: xy.to_owned(),
                path: path.to_owned(),
                staged: true,
                unstaged: true,
            });
        }
    }

    Ok(GitStatusSnapshot { branch, entries })
}

/// Runs `git diff` (optionally `--cached` and/or scoped to a workspace path).
pub fn git_diff(workspace_root: &Path, raw_path: Option<&str>, staged: bool) -> Result<String, String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let mut args = vec!["diff"];
    if staged {
        args.push("--cached");
    }
    let rel_buf;
    if let Some(p) = raw_path {
        let resolved = resolve_workspace_path(&root_clean, p)?;
        rel_buf = relative_slash_path(&root_clean, &resolved);
        args.push("--");
        args.push(&rel_buf);
    }
    run_git(&root_clean, &args)
}

/// Stages a workspace-contained path via `git add -- <path>`.
pub fn git_stage(workspace_root: &Path, raw_path: &str) -> Result<String, String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let resolved = resolve_workspace_path(&root_clean, raw_path)?;
    let rel = relative_slash_path(&root_clean, &resolved);
    run_git(&root_clean, &["add", "--", &rel])?;
    Ok(rel)
}

/// Unstages a workspace-contained path via `git restore --staged -- <path>`.
pub fn git_unstage(workspace_root: &Path, raw_path: &str) -> Result<String, String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let resolved = resolve_workspace_path(&root_clean, raw_path)?;
    let rel = relative_slash_path(&root_clean, &resolved);
    run_git(&root_clean, &["restore", "--staged", "--", &rel])?;
    Ok(rel)
}
