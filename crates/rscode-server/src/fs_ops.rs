//! Path-traversal-safe filesystem, fuzzy Quick Open, and regex search handlers.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ignore::WalkBuilder;
use regex::RegexBuilder;
use rscode_core::{BufferId, LineEnding, TextBuffer};
use serde::{Deserialize, Serialize};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Strips Windows verbatim prefixes (`\\?\` and `\\?\UNC\`) from path strings
/// before returning paths or passing them to child subprocesses.
#[must_use]
pub fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

/// Normalizes a workspace root path by canonicalizing (when present) and
/// stripping Windows verbatim prefixes.
pub fn normalize_workspace_root(root: &Path) -> Result<PathBuf, String> {
    let canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    Ok(strip_windows_verbatim_prefix(&canon))
}

/// Validates and resolves a client-supplied path strictly within `workspace_root`.
///
/// Rejects lexical `..` escapes, absolute paths outside `workspace_root`, and
/// canonical symlink escapes outside the workspace root.
pub fn resolve_workspace_path(workspace_root: &Path, raw_path: &str) -> Result<PathBuf, String> {
    if raw_path.is_empty() {
        return Err("path must not be empty".to_owned());
    }
    let root_canon = fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let root_clean = strip_windows_verbatim_prefix(&root_canon);

    let candidate_raw = Path::new(raw_path);
    let candidate = if candidate_raw.is_absolute() {
        strip_windows_verbatim_prefix(candidate_raw)
    } else {
        let mut out = root_clean.clone();
        for comp in candidate_raw.components() {
            match comp {
                Component::CurDir => {}
                Component::Normal(seg) => out.push(seg),
                Component::ParentDir => {
                    return Err(format!("path traversal rejected: `{raw_path}`"));
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("unexpected absolute prefix in `{raw_path}`"));
                }
            }
        }
        out
    };

    // For existing paths, verify canonical target remains under canonical root.
    if candidate.exists() {
        let target_canon = strip_windows_verbatim_prefix(
            &fs::canonicalize(&candidate).map_err(|e| format!("failed to resolve path: {e}"))?,
        );
        if !target_canon.starts_with(&root_clean) {
            return Err(format!("path escapes workspace root: `{raw_path}`"));
        }
        return Ok(target_canon);
    }

    // For non-existent targets (e.g. new file writes), verify nearest existing parent.
    let mut probe = candidate.as_path();
    let mut tail = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            return Err(format!("path escapes workspace root: `{raw_path}`"));
        };
        tail.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            return Err(format!("path escapes workspace root: `{raw_path}`"));
        };
        probe = parent;
    }
    let parent_canon = strip_windows_verbatim_prefix(
        &fs::canonicalize(probe).map_err(|e| format!("failed to resolve parent: {e}"))?,
    );
    if !parent_canon.starts_with(&root_clean) {
        return Err(format!("path escapes workspace root: `{raw_path}`"));
    }
    let mut resolved = parent_canon;
    for seg in tail.into_iter().rev() {
        resolved.push(seg);
    }
    Ok(resolved)
}

/// Converts a resolved absolute path under `workspace_root` into a forward-slash
/// workspace-relative display string.
#[must_use]
pub fn relative_slash_path(workspace_root: &Path, abs_path: &Path) -> String {
    let rel = abs_path.strip_prefix(workspace_root).unwrap_or(abs_path);
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Directory tree entry returned by `fs/tree`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeEntry {
    /// Workspace-relative forward-slash path.
    pub path: String,
    /// File or directory basename.
    pub name: String,
    /// Whether this entry is a directory.
    pub is_dir: bool,
    /// Nesting depth (`0` for workspace root children).
    pub depth: usize,
    /// File size in bytes (`0` for directories).
    pub size_bytes: u64,
}

/// Lists workspace entries respecting `.gitignore` and skipping `.git`/`target`/`node_modules`.
pub fn list_workspace_tree(
    workspace_root: &Path,
    max_entries: usize,
    max_depth: Option<usize>,
) -> Result<Vec<TreeEntry>, String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let mut builder = WalkBuilder::new(&root_clean);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .max_depth(max_depth)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            !matches!(name.as_ref(), ".git" | "target" | "node_modules")
        });

    let mut entries = Vec::new();
    for result in builder.build() {
        let Ok(entry) = result else { continue };
        if entry.depth() == 0 {
            continue;
        }
        let path = strip_windows_verbatim_prefix(entry.path());
        let rel = relative_slash_path(&root_clean, &path);
        if rel.is_empty() {
            continue;
        }
        let is_dir = entry.file_type().is_some_and(|ft| ft.is_dir());
        let size_bytes = if is_dir {
            0
        } else {
            entry.metadata().map(|m| m.len()).unwrap_or(0)
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(TreeEntry {
            path: rel,
            name,
            is_dir,
            depth: entry.depth().saturating_sub(1),
            size_bytes,
        });
        if entries.len() >= max_entries {
            break;
        }
    }

    entries.sort_by(|a, b| {
        let a_parent = a.path.rsplit_once('/').map_or("", |(p, _)| p);
        let b_parent = b.path.rsplit_once('/').map_or("", |(p, _)| p);
        a_parent
            .cmp(b_parent)
            .then_with(|| b.is_dir.cmp(&a.is_dir))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(entries)
}

/// File contents returned by `fs/readFile`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFileResult {
    /// Normalized workspace-relative path.
    pub path: String,
    /// UTF-8 decoded file text.
    pub content: String,
    /// Line count computed with `rscode-core` `cr_lines` semantics.
    pub line_count: usize,
    /// Detected line ending (`"LF"` or `"CRLF"`).
    pub line_ending: String,
    /// Size of the file on disk in bytes.
    pub size_bytes: u64,
}

/// Reads a UTF-8 file strictly inside `workspace_root`.
pub fn read_workspace_file(workspace_root: &Path, raw_path: &str) -> Result<ReadFileResult, String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let target = resolve_workspace_path(&root_clean, raw_path)?;
    let bytes = fs::read(&target).map_err(|e| format!("failed to read `{raw_path}`: {e}"))?;
    let size_bytes = bytes.len() as u64;
    let content =
        String::from_utf8(bytes).map_err(|e| format!("file `{raw_path}` is not UTF-8: {e}"))?;
    let buf = TextBuffer::from_str(BufferId(0), &content);
    let line_ending = match buf.line_ending() {
        LineEnding::CrLf => "CRLF",
        LineEnding::Lf => "LF",
    };
    Ok(ReadFileResult {
        path: relative_slash_path(&root_clean, &target),
        line_count: buf.line_count() as usize,
        line_ending: line_ending.to_owned(),
        size_bytes,
        content,
    })
}

/// Atomically writes `content` to a workspace file via same-directory tempfile + `sync_all` + `rename`.
pub fn write_workspace_file(
    workspace_root: &Path,
    raw_path: &str,
    content: &str,
) -> Result<(String, usize), String> {
    let root_clean = normalize_workspace_root(workspace_root)?;
    let target = resolve_workspace_path(&root_clean, raw_path)?;
    let parent = target
        .parent()
        .ok_or_else(|| format!("invalid target parent for `{raw_path}`"))?;
    fs::create_dir_all(parent).map_err(|e| format!("failed to create parent directory: {e}"))?;

    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp_path = parent.join(format!(".{file_name}.rscode-tmp-{}-{seq}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("failed to write temp file for `{raw_path}`: {err}"));
    }

    if let Err(err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("atomic rename failed for `{raw_path}`: {err}"));
    }

    Ok((relative_slash_path(&root_clean, &target), content.len()))
}

/// Fuzzy match entry returned by `search/quickOpen`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickOpenHit {
    /// Workspace-relative forward-slash path.
    pub path: String,
    /// Match relevance score (higher is better).
    pub score: i64,
}

fn fuzzy_score(haystack: &str, needle: &str) -> Option<i64> {
    if needle.is_empty() {
        return Some(0);
    }
    let h = haystack.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    let mut hi = 0usize;
    let hb = h.as_bytes();
    let mut score = 0i64;
    let mut prev_match = None;

    for nb in n.bytes() {
        let mut found = None;
        while hi < hb.len() {
            if hb[hi] == nb {
                found = Some(hi);
                hi += 1;
                break;
            }
            hi += 1;
        }
        let pos = found?;
        score += 10;
        if prev_match.is_some_and(|p| pos == p + 1) {
            score += 8;
        }
        if pos == 0 || matches!(hb[pos - 1], b'/' | b'_' | b'-' | b'.') {
            score += 6;
        }
        prev_match = Some(pos);
    }
    score -= (haystack.len() as i64) / 4;
    Some(score)
}

/// Fuzzy-searches workspace file paths for Quick Open.
pub fn search_quick_open(
    workspace_root: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<QuickOpenHit>, String> {
    let entries = list_workspace_tree(workspace_root, 10_000, None)?;
    let mut hits = Vec::new();
    for entry in entries {
        if entry.is_dir {
            continue;
        }
        if let Some(score) = fuzzy_score(&entry.path, query) {
            hits.push(QuickOpenHit {
                path: entry.path,
                score,
            });
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    hits.truncate(limit);
    Ok(hits)
}

/// Regex match entry returned by `search/grep`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrepHit {
    /// Workspace-relative forward-slash path.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// 0-based UTF-8 byte column of the match start.
    pub column: usize,
    /// Preview text of the matching line (trimmed to max 240 chars).
    pub preview: String,
}

/// Runs a regex workspace grep respecting `.gitignore` and skipping binary files.
pub fn search_grep(
    workspace_root: &Path,
    pattern: &str,
    case_sensitive: bool,
    limit: usize,
) -> Result<Vec<GrepHit>, String> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let root_clean = normalize_workspace_root(workspace_root)?;
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .build()
        .map_err(|e| format!("invalid regex `{pattern}`: {e}"))?;

    let mut builder = WalkBuilder::new(&root_clean);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            !matches!(name.as_ref(), ".git" | "target" | "node_modules")
        });

    let mut hits = Vec::new();
    for result in builder.build() {
        let Ok(entry) = result else { continue };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            continue;
        }
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        if bytes.len() > 4 * 1024 * 1024 || bytes.contains(&0) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let path_clean = strip_windows_verbatim_prefix(entry.path());
        let rel = relative_slash_path(&root_clean, &path_clean);
        for (idx, line) in text.lines().enumerate() {
            if let Some(m) = regex.find(line) {
                let preview = if line.len() > 240 {
                    let end = line
                        .char_indices()
                        .map(|(i, _)| i)
                        .take_while(|&i| i <= 240)
                        .last()
                        .unwrap_or(0);
                    line[..end].to_owned()
                } else {
                    line.to_owned()
                };
                hits.push(GrepHit {
                    path: rel.clone(),
                    line: idx + 1,
                    column: m.start(),
                    preview,
                });
                if hits.len() >= limit {
                    return Ok(hits);
                }
            }
        }
    }
    Ok(hits)
}
