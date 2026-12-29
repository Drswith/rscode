//! Cross-root `Cmd+P` fuzzy matching and `./<folderName>/**`-scoped streaming regex search.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rscode_syntax::LanguageId;

use super::{MultiRootWorkspace, RootId};
use crate::fuzzy::QuickOpenCandidate;
use crate::search::{ProjectSearchQuery, SearchJobHandle, SearchMatch};

/// Ranked Quick Open (`Cmd/Ctrl+P`) candidate tagged with its owning workspace root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiRootQuickOpenCandidate {
    /// Owning workspace root identifier.
    pub root_id: RootId,
    /// Disambiguated root display label.
    pub display_name: String,
    /// Workspace-root-relative file path.
    pub rel_path: PathBuf,
    /// File basename.
    pub name: String,
    /// Relevance score (higher is better).
    pub score: i32,
    /// Matched character indices within the normalized relative path string.
    pub match_positions: Vec<usize>,
    /// Detected language ID for icon and syntax hints.
    pub language: LanguageId,
}

impl MultiRootQuickOpenCandidate {
    pub(crate) fn from_single(
        root_id: RootId,
        display_name: String,
        c: QuickOpenCandidate,
    ) -> Self {
        Self {
            root_id,
            display_name,
            rel_path: c.rel_path,
            name: c.name,
            score: c.score,
            match_positions: c.match_positions,
            language: c.language,
        }
    }
}

/// Streaming project search match tagged with its owning workspace root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiRootSearchMatch {
    /// Owning workspace root identifier.
    pub root_id: RootId,
    /// Disambiguated root display label.
    pub display_name: String,
    /// Globally unique match ID across all roots in the search job.
    pub match_id: u64,
    /// Root-relative path to the matching file.
    pub rel_path: PathBuf,
    /// Zero-based line number within the file.
    pub line: u32,
    /// UTF-8 byte column offset of the match start within `line_text`.
    pub byte_col: usize,
    /// Match length in UTF-8 bytes.
    pub match_len: usize,
    /// Trimmed-newline line contents where the match occurred.
    pub line_text: String,
}

impl MultiRootSearchMatch {
    fn from_single(
        root_id: RootId,
        display_name: String,
        match_id: u64,
        m: SearchMatch,
    ) -> Self {
        Self {
            root_id,
            display_name,
            match_id,
            rel_path: m.rel_path,
            line: m.line,
            byte_col: m.byte_col,
            match_len: m.match_len,
            line_text: m.line_text,
        }
    }
}

/// Per-root include glob assignment computed from `ProjectSearchQuery::include_globs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootIncludeScope {
    /// Target workspace root ID.
    pub root_id: RootId,
    /// Effective comma-separated include globs relative to that root (empty = all files).
    pub include_globs: String,
}

/// Parses `./<folderName>/**` root-scoped tokens inside `include_globs` and resolves which roots
/// participate in a multi-root search and what root-relative include globs each receives.
///
/// Rules:
/// - Tokens starting with `./` whose first segment matches a root's `display_name` (or its
///   unambiguous folder basename) scope the search to that root with the prefix stripped.
/// - When at least one `./<folderName>` token is present and no global tokens exist, unmentioned
///   roots are excluded from the search.
/// - When no `./<folderName>` token matches any root, all roots receive the original `include_globs`.
#[must_use]
pub fn resolve_root_include_scopes(
    workspace: &MultiRootWorkspace,
    include_globs: &str,
) -> Vec<RootIncludeScope> {
    // Match an Explorer root before tokenizing globs. Display names can contain spaces.
    if let Some(name) = include_globs.strip_prefix("./").and_then(|s| s.strip_suffix("/**"))
        && let Some(root) = workspace.roots().iter().find(|r| r.display_name == name)
    {
        return vec![RootIncludeScope { root_id: root.id, include_globs: String::new() }];
    }
    let tokens: Vec<String> = include_globs
        .split(|c: char| c == ',' || c == ';' || c.is_ascii_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.replace('\\', "/"))
        .collect();

    if tokens.is_empty() {
        return workspace
            .roots()
            .iter()
            .map(|r| RootIncludeScope {
                root_id: r.id,
                include_globs: String::new(),
            })
            .collect();
    }

    let basename_counts = count_unambiguous_basenames(workspace);
    let mut scoped: HashMap<RootId, Vec<String>> = HashMap::new();
    let mut global_tokens: Vec<String> = Vec::new();
    let mut saw_root_prefix = false;
    let mut matched_any_root = false;

    for tok in tokens {
        if let Some(rest) = tok.strip_prefix("./") {
            let (seg, remainder) = match rest.split_once('/') {
                Some((s, rem)) => (s, rem),
                None => (rest, ""),
            };
            if let Some(root_id) = match_root_segment(workspace, &basename_counts, seg) {
                saw_root_prefix = true;
                matched_any_root = true;
                let normalized_rem = if remainder.is_empty() || remainder == "**" {
                    String::new()
                } else {
                    remainder.to_owned()
                };
                scoped.entry(root_id).or_default().push(normalized_rem);
                continue;
            }
            if !seg.is_empty() && remainder == "**" && looks_like_root_scope_only(&tok) {
                saw_root_prefix = true;
                continue;
            }
        }
        global_tokens.push(tok);
    }

    if !saw_root_prefix {
        let joined = global_tokens.join(", ");
        return workspace
            .roots()
            .iter()
            .map(|r| RootIncludeScope {
                root_id: r.id,
                include_globs: joined.clone(),
            })
            .collect();
    }

    if !matched_any_root && global_tokens.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for root in workspace.roots() {
        let mut root_parts: Vec<String> = Vec::new();
        let has_explicit_root = scoped.contains_key(&root.id);
        let mut match_all_root = false;

        if let Some(parts) = scoped.get(&root.id) {
            for p in parts {
                if p.is_empty() {
                    match_all_root = true;
                } else {
                    root_parts.push(p.clone());
                }
            }
        } else if global_tokens.is_empty() {
            continue;
        }

        if has_explicit_root {
            if match_all_root {
                out.push(RootIncludeScope {
                    root_id: root.id,
                    include_globs: String::new(),
                });
            } else {
                for g in &global_tokens {
                    root_parts.push(g.clone());
                }
                out.push(RootIncludeScope {
                    root_id: root.id,
                    include_globs: root_parts.join(", "),
                });
            }
        } else if !global_tokens.is_empty() {
            out.push(RootIncludeScope {
                root_id: root.id,
                include_globs: global_tokens.join(", "),
            });
        }
    }
    out
}

/// Handle controlling concurrent per-root background search jobs.
pub struct MultiRootSearchJobHandle {
    handles: Vec<(RootId, String, SearchJobHandle)>,
    next_global_id: Arc<AtomicU64>,
}

impl MultiRootSearchJobHandle {
    pub(crate) fn new(handles: Vec<(RootId, String, SearchJobHandle)>) -> Self {
        Self {
            handles,
            next_global_id: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Signals cancellation across all per-root search jobs.
    pub fn cancel(&self) {
        for (_, _, h) in &self.handles {
            h.cancel();
        }
    }

    /// Returns `true` when all underlying jobs have been cancelled.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        !self.handles.is_empty() && self.handles.iter().all(|(_, _, h)| h.is_cancelled())
    }

    /// Returns `true` once all per-root search jobs have finished.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.handles.iter().all(|(_, _, h)| h.is_finished())
    }

    /// Non-blockingly drains all currently available matches across all roots.
    #[must_use]
    pub fn drain(&self) -> Vec<MultiRootSearchMatch> {
        let mut out = Vec::new();
        for (root_id, display_name, handle) in &self.handles {
            for m in handle.drain() {
                let id = self.next_global_id.fetch_add(1, Ordering::Relaxed);
                out.push(MultiRootSearchMatch::from_single(
                    *root_id,
                    display_name.clone(),
                    id,
                    m,
                ));
            }
        }
        out
    }

    /// Blocks until all per-root search jobs finish and returns all remaining matches.
    #[must_use]
    pub fn recv_all(self) -> Vec<MultiRootSearchMatch> {
        let mut out = Vec::new();
        for (root_id, display_name, handle) in self.handles {
            for m in handle.recv_all() {
                let id = self.next_global_id.fetch_add(1, Ordering::Relaxed);
                out.push(MultiRootSearchMatch::from_single(
                    root_id,
                    display_name.clone(),
                    id,
                    m,
                ));
            }
        }
        out
    }
}

pub(crate) fn fuzzy_match_multi_root(
    workspace: &MultiRootWorkspace,
    query: &str,
    limit: usize,
) -> Vec<MultiRootQuickOpenCandidate> {
    if limit == 0 {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    for root in workspace.roots() {
        let Some(index) = root.index.as_ref() else {
            continue;
        };
        for c in index.fuzzy_match_files(query, limit) {
            candidates.push(MultiRootQuickOpenCandidate::from_single(
                root.id,
                root.display_name.clone(),
                c,
            ));
        }
    }

    let trimmed = query.trim();
    if trimmed.is_empty() {
        candidates.sort_by(|a, b| {
            a.display_name
                .cmp(&b.display_name)
                .then_with(|| a.rel_path.cmp(&b.rel_path))
        });
    } else {
        candidates.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.rel_path.as_os_str().len().cmp(&b.rel_path.as_os_str().len()))
                .then_with(|| a.display_name.cmp(&b.display_name))
                .then_with(|| a.rel_path.cmp(&b.rel_path))
        });
    }
    candidates.truncate(limit);
    candidates
}

pub(crate) fn spawn_multi_root_search(
    workspace: &MultiRootWorkspace,
    query: ProjectSearchQuery,
    wake: Box<dyn Fn() + Send + Sync>,
) -> anyhow::Result<MultiRootSearchJobHandle> {
    let scopes = resolve_root_include_scopes(workspace, &query.include_globs);
    let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);
    let mut handles = Vec::with_capacity(scopes.len());
    let remaining = query.max_matches;

    for scope in scopes {
        let Some(root) = workspace.root(scope.root_id) else {
            continue;
        };
        let Some(index) = root.index.as_ref() else {
            continue;
        };
        let mut root_query = query.clone();
        root_query.include_globs = scope.include_globs;
        root_query.max_matches = remaining;
        let w = Arc::clone(&wake_arc);
        let handle = index.spawn_project_search(root_query, Box::new(move || w()))?;
        handles.push((root.id, root.display_name.clone(), handle));
    }

    if handles.is_empty() {
        (wake_arc)();
    }

    Ok(MultiRootSearchJobHandle::new(handles))
}

fn count_unambiguous_basenames(workspace: &MultiRootWorkspace) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for root in workspace.roots() {
        if let Some(name) = root.root_path.file_name().and_then(|n| n.to_str()) {
            *counts.entry(name.to_owned()).or_insert(0) += 1;
        }
    }
    counts
}

fn match_root_segment(
    workspace: &MultiRootWorkspace,
    basename_counts: &HashMap<String, usize>,
    seg: &str,
) -> Option<RootId> {
    if seg.is_empty() {
        return None;
    }
    if let Some(root) = workspace.roots().iter().find(|r| r.display_name == seg) {
        return Some(root.id);
    }
    if basename_counts.get(seg) == Some(&1) {
        return workspace
            .roots()
            .iter()
            .find(|r| r.root_path.file_name().and_then(|n| n.to_str()) == Some(seg))
            .map(|r| r.id);
    }
    None
}

fn looks_like_root_scope_only(tok: &str) -> bool {
    // Unknown `./foo/**` pattern (never matched any existing root) should not silently broaden
    // to every root when the user typed a root-scoped selector.
    tok.starts_with("./") && tok.ends_with("/**")
}
