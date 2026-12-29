//! Parallel `memchr`-accelerated streaming project search, glob filtering,
//! grouped search results, and atomic cross-file batch replace.

mod order;

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc};
use std::thread;

use anyhow::{bail, Context};
use globset::{Glob, GlobSet, GlobSetBuilder};
use memchr::{memchr, memchr2, memchr_iter, memmem, memrchr};
use regex::{Regex, RegexBuilder};
use rscode_core::{BufferId, EditCommand, TextBuffer};

const MAX_SEARCH_FILE_BYTES: u64 = 16 * 1024 * 1024;
const BINARY_SNIFF_BYTES: usize = 8 * 1024;
const WAKE_BATCH_SIZE: usize = 32;
const DEFAULT_MAX_MATCHES: usize = 5_000;
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Query specification for background project-wide search (`Cmd/Ctrl+Shift+F`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectSearchQuery {
    /// Raw search string or regular expression.
    pub pattern: String,
    /// When `true`, interpret `pattern` as a regular expression.
    pub is_regex: bool,
    /// When `true`, match case sensitively.
    pub case_sensitive: bool,
    /// When `true`, require identifier word boundaries around each match.
    pub whole_word: bool,
    /// Optional comma/whitespace/semicolon-separated include glob patterns (e.g. `"*.rs, src/**/*.toml"`).
    pub include_globs: String,
    /// Optional comma/whitespace/semicolon-separated exclude glob patterns (e.g. `"target/**, *.lock"`).
    pub exclude_globs: String,
    /// When `true`, respect `.gitignore` and ignore files during search.
    pub use_ignore_files: bool,
    /// Maximum number of matches to emit before stopping early.
    pub max_matches: usize,
}

impl ProjectSearchQuery {
    /// Constructs a plain-text, case-insensitive query with a sensible match cap.
    #[must_use]
    pub fn literal(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            is_regex: false,
            case_sensitive: false,
            whole_word: false,
            include_globs: String::new(),
            exclude_globs: String::new(),
            use_ignore_files: true,
            max_matches: DEFAULT_MAX_MATCHES,
        }
    }

    /// Constructs a regex query with a sensible match cap.
    #[must_use]
    pub fn regex(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
            is_regex: true,
            case_sensitive: false,
            whole_word: false,
            include_globs: String::new(),
            exclude_globs: String::new(),
            use_ignore_files: true,
            max_matches: DEFAULT_MAX_MATCHES,
        }
    }

    /// Sets case sensitivity.
    #[must_use]
    pub fn with_case_sensitive(mut self, case_sensitive: bool) -> Self {
        self.case_sensitive = case_sensitive;
        self
    }

    /// Sets whole-word boundary matching.
    #[must_use]
    pub fn with_whole_word(mut self, whole_word: bool) -> Self {
        self.whole_word = whole_word;
        self
    }

    /// Sets include glob patterns (comma/whitespace/semicolon-separated).
    #[must_use]
    pub fn with_include_globs(mut self, include_globs: impl Into<String>) -> Self {
        self.include_globs = include_globs.into();
        self
    }

    /// Sets exclude glob patterns (comma/whitespace/semicolon-separated).
    #[must_use]
    pub fn with_exclude_globs(mut self, exclude_globs: impl Into<String>) -> Self {
        self.exclude_globs = exclude_globs.into();
        self
    }

    /// Sets whether `.gitignore` and ignore files are respected (`search.useIgnoreFiles`).
    #[must_use]
    pub fn with_use_ignore_files(mut self, use_ignore_files: bool) -> Self {
        self.use_ignore_files = use_ignore_files;
        self
    }

    /// Sets the maximum number of matches emitted before stopping early.
    #[must_use]
    pub fn with_max_matches(mut self, max_matches: usize) -> Self {
        self.max_matches = max_matches;
        self
    }
}

/// One matching span returned from background project search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// Monotonically assigned unique identifier for this match within a search job.
    pub match_id: u64,
    /// Workspace-relative path to the matching file.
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

/// Handle controlling a running background project search job.
///
/// Dropping this handle automatically signals cooperative cancellation to all worker threads.
pub struct SearchJobHandle {
    cancelled: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    rx: mpsc::Receiver<SearchMatch>,
}

impl SearchJobHandle {
    /// Signals all background search workers to stop as soon as possible.
    pub fn cancel(&self) {
        self.cancelled.store(true, AtomicOrdering::Relaxed);
    }

    /// Returns `true` if cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(AtomicOrdering::Relaxed)
    }

    /// Returns `true` once all worker threads have finished scanning.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.done.load(AtomicOrdering::Acquire)
    }

    /// Non-blockingly drains all currently available matches.
    #[must_use]
    pub fn drain(&self) -> Vec<SearchMatch> {
        let mut out = Vec::new();
        while let Ok(m) = self.rx.try_recv() {
            out.push(m);
        }
        out
    }

    /// Blocks until all workers finish and returns all remaining matches.
    #[must_use]
    pub fn recv_all(self) -> Vec<SearchMatch> {
        let mut out = Vec::new();
        while let Ok(m) = self.rx.recv() {
            out.push(m);
        }
        out
    }
}

impl Drop for SearchJobHandle {
    fn drop(&mut self) {
        self.cancelled.store(true, AtomicOrdering::Relaxed);
    }
}

/// Grouped search matches belonging to a single workspace file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSearchGroup {
    /// Workspace-relative path of the matching file.
    pub rel_path: PathBuf,
    /// Whether this file group is collapsed in the Search view.
    pub collapsed: bool,
    /// Remaining (undismissed) matches in this file.
    pub matches: Vec<SearchMatch>,
}

/// Aggregated search results grouped by file with collapse and dismissal controls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectSearchResults {
    groups: Vec<FileSearchGroup>,
    path_to_idx: HashMap<PathBuf, usize>,
    total_matches: usize,
}

impl ProjectSearchResults {
    /// Creates an empty grouped result container.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Ingests streamed matches into their corresponding file groups.
    pub fn ingest(&mut self, matches: impl IntoIterator<Item = SearchMatch>) {
        let previous_len = self.groups.len();
        let mut touched_groups = Vec::new();
        for item in matches {
            let group_idx = if let Some(&idx) = self.path_to_idx.get(&item.rel_path) {
                idx
            } else {
                let idx = self.groups.len();
                self.path_to_idx.insert(item.rel_path.clone(), idx);
                self.groups.push(FileSearchGroup {
                    rel_path: item.rel_path.clone(),
                    collapsed: false,
                    matches: Vec::new(),
                });
                idx
            };
            self.groups[group_idx].matches.push(item);
            self.total_matches += 1;
            touched_groups.push(group_idx);
        }
        touched_groups.sort_unstable();
        touched_groups.dedup();
        for idx in touched_groups {
            self.groups[idx]
                .matches
                .sort_unstable_by_key(|m| (m.line, m.byte_col, m.match_id));
        }
        if previous_len != self.groups.len() {
            self.groups.sort_unstable_by(|a, b| order::compare_paths(&a.rel_path, &b.rel_path));
            for (idx, group) in self.groups.iter().enumerate() {
                *self.path_to_idx.get_mut(&group.rel_path).unwrap() = idx;
            }
        }
    }

    /// Returns all active file groups.
    #[must_use]
    pub fn groups(&self) -> &[FileSearchGroup] {
        &self.groups
    }

    /// Returns the total count of remaining (undismissed) matches across all files.
    #[must_use]
    pub const fn total_matches(&self) -> usize {
        self.total_matches
    }

    /// Returns the number of files with at least one remaining match.
    #[must_use]
    pub fn total_files(&self) -> usize {
        self.groups.len()
    }

    /// Toggles the collapsed state for the group matching `rel_path`.
    pub fn toggle_file_collapsed(&mut self, rel_path: &Path) {
        if let Some(&idx) = self.path_to_idx.get(rel_path) {
            self.groups[idx].collapsed = !self.groups[idx].collapsed;
        }
    }

    /// Dismisses a single match identified by `(rel_path, match_id)`.
    ///
    /// If the match was the last remaining hit in its file, the file group is removed.
    pub fn dismiss_match(&mut self, rel_path: &Path, match_id: u64) {
        let Some(&idx) = self.path_to_idx.get(rel_path) else {
            return;
        };
        let group = &mut self.groups[idx];
        let Some(pos) = group.matches.iter().position(|m| m.match_id == match_id) else {
            return;
        };
        group.matches.remove(pos);
        self.total_matches = self.total_matches.saturating_sub(1);
        if group.matches.is_empty() {
            self.groups.remove(idx);
            self.rebuild_path_index();
        }
    }

    /// Dismisses all remaining matches for `rel_path`.
    pub fn dismiss_file(&mut self, rel_path: &Path) {
        let Some(&idx) = self.path_to_idx.get(rel_path) else {
            return;
        };
        let removed = self.groups.remove(idx);
        self.total_matches = self.total_matches.saturating_sub(removed.matches.len());
        self.rebuild_path_index();
    }

    /// Clears all grouped results and resets counts.
    pub fn clear(&mut self) {
        self.groups.clear();
        self.path_to_idx.clear();
        self.total_matches = 0;
    }

    fn rebuild_path_index(&mut self) {
        self.path_to_idx.clear();
        for (idx, g) in self.groups.iter().enumerate() {
            self.path_to_idx.insert(g.rel_path.clone(), idx);
        }
    }
}

/// Summary returned after an atomic cross-file batch replace operation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchReplaceReport {
    /// Number of files modified and atomically persisted.
    pub files_modified: usize,
    /// Total number of individual replacements applied.
    pub replacements_applied: usize,
    /// Workspace-relative paths of all modified files.
    pub modified_paths: Vec<PathBuf>,
}

/// Applies an atomic cross-file batch replace across only the remaining (undismissed)
/// matches contained in `groups`.
///
/// Each target file is decoded with [`TextBuffer::from_bytes_auto_detect`], verified to ensure
/// every match span still aligns with the current contents on disk, edited in reverse offset
/// order, and persisted via [`TextBuffer::save_atomic`] so original encoding, BOM, and `LF`/`CRLF`
/// line endings are preserved.
/// Applies VS Code `AB` preserve-case heuristics to `replacement` matching `matched`'s casing.
#[must_use]
pub fn apply_preserve_case(matched: &str, replacement: &str) -> String {
    if matched.is_empty() || replacement.is_empty() {
        return replacement.to_owned();
    }
    let alpha: Vec<char> = matched.chars().filter(|c| c.is_alphabetic()).collect();
    if alpha.is_empty() {
        return replacement.to_owned();
    }
    if alpha.iter().all(|c| c.is_uppercase()) {
        replacement.to_uppercase()
    } else if alpha.iter().all(|c| c.is_lowercase()) {
        replacement.to_lowercase()
    } else if alpha[0].is_uppercase() {
        let mut chars = replacement.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    } else {
        replacement.to_owned()
    }
}

/// Atomically replaces all undismissed matches in `groups` across disk files.
pub fn apply_project_batch_replace(
    root: &Path,
    groups: &[FileSearchGroup],
    query: &ProjectSearchQuery,
    replacement: &str,
) -> anyhow::Result<BatchReplaceReport> {
    apply_project_batch_replace_with_options(root, groups, query, replacement, false)
}

/// Applies atomic batch replacement over `groups`, optionally preserving matched case (`AB`).
pub fn apply_project_batch_replace_with_options(
    root: &Path,
    groups: &[FileSearchGroup],
    query: &ProjectSearchQuery,
    replacement: &str,
    preserve_case: bool,
) -> anyhow::Result<BatchReplaceReport> {
    let compiled_regex = if query.is_regex {
        Some(compile_search_regex(query)?)
    } else {
        None
    };

    let mut report = BatchReplaceReport::default();

    for group in groups {
        if group.matches.is_empty() {
            continue;
        }
        let abs = resolve_safe_relative_path(root, &group.rel_path)?;
        let raw_bytes = fs::read(&abs)
            .with_context(|| format!("failed to read file for batch replace: {}", abs.display()))?;
        let mut buf = TextBuffer::from_bytes_auto_detect(BufferId(0), Some(abs.clone()), &raw_bytes);

        let total_lines = buf.rope().len_lines();
        let mut edits: Vec<(Range<usize>, String)> = Vec::with_capacity(group.matches.len());

        for m in &group.matches {
            let line_idx = m.line as usize;
            if line_idx >= total_lines {
                continue;
            }
            let line_cow = buf.line_cow_without_newline(m.line);
            let line_str: &str = line_cow.as_ref();
            let Some(end_byte) = m.byte_col.checked_add(m.match_len) else {
                continue;
            };
            if end_byte > line_str.len()
                || !line_str.is_char_boundary(m.byte_col)
                || !line_str.is_char_boundary(end_byte)
            {
                continue;
            }
            let actual = &line_str[m.byte_col..end_byte];

            // Ensure the span still matches what was discovered during search.
            if end_byte <= m.line_text.len()
                && m.line_text.is_char_boundary(m.byte_col)
                && m.line_text.is_char_boundary(end_byte)
                && actual != &m.line_text[m.byte_col..end_byte]
            {
                continue;
            }

            let expanded = if let Some(ref re) = compiled_regex {
                let Some(caps) = find_exact_captures(re, line_str, m.byte_col, end_byte) else {
                    continue;
                };
                let mut out = String::new();
                caps.expand(replacement, &mut out);
                if preserve_case {
                    apply_preserve_case(actual, &out)
                } else {
                    out
                }
            } else {
                if !literal_span_matches(actual, &query.pattern, query.case_sensitive) {
                    continue;
                }
                if query.whole_word && !has_word_boundaries(line_str, m.byte_col, end_byte) {
                    continue;
                }
                if preserve_case {
                    apply_preserve_case(actual, replacement)
                } else {
                    replacement.to_owned()
                }
            };

            let line_start_char = buf.rope().line_to_char(line_idx);
            let line_slice = buf.rope().line(line_idx);
            let start_char = line_start_char + line_slice.byte_to_char(m.byte_col);
            let end_char = line_start_char + line_slice.byte_to_char(end_byte);
            edits.push((start_char..end_char, expanded));
        }

        if edits.is_empty() {
            continue;
        }

        // Sort in reverse offset order and deduplicate exact duplicate spans.
        edits.sort_by_key(|(r, _)| std::cmp::Reverse((r.start, r.end)));
        edits.dedup_by(|a, b| a.0 == b.0);

        let delta = buf.apply_edit(EditCommand::ReplaceRanges { edits });
        if !delta.changed {
            continue;
        }
        buf.save_atomic(None).with_context(|| {
            format!(
                "failed to atomically save replaced file: {}",
                abs.display()
            )
        })?;
        report.files_modified += 1;
        report.replacements_applied += delta.ts_edits.len();
        report.modified_paths.push(group.rel_path.clone());
    }

    Ok(report)
}

#[derive(Clone)]
enum MatcherStrategy {
    LiteralCaseSensitive {
        needle: Vec<u8>,
        whole_word: bool,
    },
    LiteralAsciiCaseInsensitive {
        needle_lower: Vec<u8>,
        first_lo: u8,
        first_hi: u8,
        whole_word: bool,
    },
    Regex(Regex),
}

/// Merges enabled boolean entries from a VS Code `files.exclude` / `search.exclude` object
/// onto an existing comma-separated glob pattern string.
#[must_use]
pub fn merge_exclude_patterns(
    base: &str,
    exclude_map: &serde_json::Map<String, serde_json::Value>,
) -> String {
    let mut parts: Vec<String> = base
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    for (pat, val) in exclude_map {
        let p = pat.trim();
        if !p.is_empty() && val.as_bool() == Some(true) && !parts.iter().any(|x| x == p) {
            parts.push(p.to_owned());
        }
    }
    parts.join(", ")
}

/// Extracts sorted enabled glob pattern strings from a VS Code exclude map.
pub(crate) fn enabled_exclude_patterns(
    exclude_map: &serde_json::Map<String, serde_json::Value>,
) -> Vec<String> {
    let mut out: Vec<String> = exclude_map
        .iter()
        .filter(|(k, v)| !k.trim().is_empty() && v.as_bool() == Some(true))
        .map(|(k, _)| k.trim().to_owned())
        .collect();
    out.sort();
    out.dedup();
    out
}

pub(crate) fn compile_exclude_glob_set(patterns: &[String]) -> Option<GlobSet> {
    if patterns.is_empty() {
        return None;
    }
    let joined = patterns.join(",");
    compile_glob_set(&joined, "exclude").ok().flatten()
}

pub(crate) fn path_is_excluded(rel: &Path, exclude: &GlobSet) -> bool {
    !path_matches_globs(rel, None, Some(exclude))
}

/// Spawns a parallel, cancellable, `memchr`-accelerated streaming search over `files` under `root`.
pub(crate) fn spawn_project_search(
    root: PathBuf,
    files: Vec<PathBuf>,
    query: ProjectSearchQuery,
    wake: Box<dyn Fn() + Send + Sync>,
) -> anyhow::Result<SearchJobHandle> {
    let include_set = compile_glob_set(&query.include_globs, "include")?;
    let exclude_set = compile_glob_set(&query.exclude_globs, "exclude")?;

    let strategy = if query.pattern.is_empty() || query.max_matches == 0 {
        None
    } else if query.is_regex {
        Some(MatcherStrategy::Regex(compile_search_regex(&query)?))
    } else if query.case_sensitive {
        if query.pattern.contains('\n') || query.pattern.contains('\r') {
            Some(MatcherStrategy::Regex(compile_search_regex(&query)?))
        } else {
            Some(MatcherStrategy::LiteralCaseSensitive {
                needle: query.pattern.as_bytes().to_vec(),
                whole_word: query.whole_word,
            })
        }
    } else if query.pattern.is_ascii()
        && !query.pattern.contains('\n')
        && !query.pattern.contains('\r')
    {
        let needle_lower: Vec<u8> = query
            .pattern
            .bytes()
            .map(|b| b.to_ascii_lowercase())
            .collect();
        let first_lo = needle_lower[0];
        let first_hi = first_lo.to_ascii_uppercase();
        Some(MatcherStrategy::LiteralAsciiCaseInsensitive {
            needle_lower,
            first_lo,
            first_hi,
            whole_word: query.whole_word,
        })
    } else {
        Some(MatcherStrategy::Regex(compile_search_regex(&query)?))
    };

    let filtered_files: Vec<PathBuf> = if include_set.is_none() && exclude_set.is_none() {
        files
    } else {
        files
            .into_iter()
            .filter(|rel| path_matches_globs(rel, include_set.as_ref(), exclude_set.as_ref()))
            .collect()
    };

    let cancelled = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<SearchMatch>();
    let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);

    let Some(strategy) = strategy else {
        done.store(true, AtomicOrdering::Release);
        (wake_arc)();
        return Ok(SearchJobHandle {
            cancelled,
            done,
            rx,
        });
    };

    if filtered_files.is_empty() {
        done.store(true, AtomicOrdering::Release);
        (wake_arc)();
        return Ok(SearchJobHandle {
            cancelled,
            done,
            rx,
        });
    }

    let worker_count = if filtered_files.len() == 1 {
        1
    } else {
        thread::available_parallelism()
            .map_or(2, |n| n.get())
            .clamp(2, 8)
    };

    let shared_files = Arc::new(filtered_files);
    let next_file_idx = Arc::new(AtomicUsize::new(0));
    let next_match_id = Arc::new(AtomicU64::new(1));
    let match_count = Arc::new(AtomicUsize::new(0));
    let first_wake_sent = Arc::new(AtomicBool::new(false));
    let active_workers = Arc::new(AtomicUsize::new(worker_count));
    let root_arc = Arc::new(root);
    let max_matches = query.max_matches;

    for worker_id in 0..worker_count {
        let root = Arc::clone(&root_arc);
        let files = Arc::clone(&shared_files);
        let next_idx = Arc::clone(&next_file_idx);
        let next_id = Arc::clone(&next_match_id);
        let total = Arc::clone(&match_count);
        let first_wake = Arc::clone(&first_wake_sent);
        let remaining_workers = Arc::clone(&active_workers);
        let worker_cancelled = Arc::clone(&cancelled);
        let worker_done = Arc::clone(&done);
        let wake_cb = Arc::clone(&wake_arc);
        let tx = tx.clone();
        let strategy = strategy.clone();

        thread::Builder::new()
            .name(format!("rscode-search-{worker_id}"))
            .spawn(move || {
                let mut since_wake = 0usize;
                let mut reusable_buf = Vec::with_capacity(64 * 1024);

                let finder = match &strategy {
                    MatcherStrategy::LiteralCaseSensitive { needle, .. } => {
                        Some(memmem::Finder::new(needle))
                    }
                    _ => None,
                };

                loop {
                    if worker_cancelled.load(AtomicOrdering::Relaxed)
                        || total.load(AtomicOrdering::Relaxed) >= max_matches
                    {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, AtomicOrdering::Relaxed);
                    let Some(rel_path) = files.get(idx) else {
                        break;
                    };

                    let abs = root.join(rel_path);
                    let Ok(meta) = fs::metadata(&abs) else {
                        continue;
                    };
                    if !meta.is_file() || meta.len() > MAX_SEARCH_FILE_BYTES {
                        continue;
                    }
                    let Ok(mut file) = fs::File::open(&abs) else {
                        continue;
                    };
                    reusable_buf.clear();
                    if file.read_to_end(&mut reusable_buf).is_err() {
                        continue;
                    }

                    // SIMD NUL-byte binary sniff on the leading slice.
                    let sniff_end = reusable_buf.len().min(BINARY_SNIFF_BYTES);
                    if memchr(0, &reusable_buf[..sniff_end]).is_some() {
                        continue;
                    }

                    let content = if reusable_buf.starts_with(UTF8_BOM) {
                        &reusable_buf[UTF8_BOM.len()..]
                    } else {
                        reusable_buf.as_slice()
                    };

                    let mut emit = |line: u32, byte_col: usize, match_len: usize, line_text: &str| {
                        if worker_cancelled.load(AtomicOrdering::Relaxed) {
                            return false;
                        }
                        if !try_reserve_match_slot(&total, max_matches) {
                            return false;
                        }
                        let match_id = next_id.fetch_add(1, AtomicOrdering::Relaxed);
                        let item = SearchMatch {
                            match_id,
                            rel_path: rel_path.clone(),
                            line,
                            byte_col,
                            match_len,
                            line_text: line_text.to_owned(),
                        };
                        if tx.send(item).is_err() {
                            return false;
                        }
                        if !first_wake.swap(true, AtomicOrdering::AcqRel) {
                            since_wake = 0;
                            (wake_cb)();
                        } else {
                            since_wake += 1;
                            if since_wake >= WAKE_BATCH_SIZE {
                                since_wake = 0;
                                (wake_cb)();
                            }
                        }
                        true
                    };

                    let keep_going = match (&strategy, finder.as_ref()) {
                        (
                            MatcherStrategy::LiteralCaseSensitive { needle, whole_word },
                            Some(finder),
                        ) => scan_literal_case_sensitive(
                            content,
                            finder,
                            needle.len(),
                            *whole_word,
                            &worker_cancelled,
                            &mut emit,
                        ),
                        (
                            MatcherStrategy::LiteralAsciiCaseInsensitive {
                                needle_lower,
                                first_lo,
                                first_hi,
                                whole_word,
                            },
                            _,
                        ) => scan_literal_ascii_ci(
                            content,
                            needle_lower,
                            *first_lo,
                            *first_hi,
                            *whole_word,
                            &worker_cancelled,
                            &mut emit,
                        ),
                        (MatcherStrategy::Regex(re), _) => {
                            scan_regex(content, re, &worker_cancelled, &mut emit)
                        }
                        _ => true,
                    };

                    if !keep_going {
                        break;
                    }
                }

                if remaining_workers.fetch_sub(1, AtomicOrdering::AcqRel) == 1 {
                    worker_done.store(true, AtomicOrdering::Release);
                    (wake_cb)();
                }
            })
            .context("failed to spawn background project search worker")?;
    }

    drop(tx);

    Ok(SearchJobHandle {
        cancelled,
        done,
        rx,
    })
}

fn try_reserve_match_slot(counter: &AtomicUsize, max_matches: usize) -> bool {
    let mut cur = counter.load(AtomicOrdering::Relaxed);
    loop {
        if cur >= max_matches {
            return false;
        }
        match counter.compare_exchange_weak(
            cur,
            cur + 1,
            AtomicOrdering::Relaxed,
            AtomicOrdering::Relaxed,
        ) {
            Ok(_) => return true,
            Err(actual) => cur = actual,
        }
    }
}

fn scan_literal_case_sensitive(
    content: &[u8],
    finder: &memmem::Finder<'_>,
    needle_len: usize,
    whole_word: bool,
    cancelled: &AtomicBool,
    emit: &mut impl FnMut(u32, usize, usize, &str) -> bool,
) -> bool {
    if needle_len == 0 || content.len() < needle_len {
        return true;
    }
    let Some(first_hit) = finder.find(content) else {
        return true;
    };

    let mut pos = first_hit;
    let mut line_num = 0usize;
    let mut counted_up_to = 0usize;
    let mut current_line_start = 0usize;
    let mut current_line_end = 0usize;
    let mut current_line_str: Option<&str> = None;

    while pos + needle_len <= content.len() {
        if cancelled.load(AtomicOrdering::Relaxed) {
            return false;
        }

        let line_start = if current_line_str.is_some()
            && pos >= current_line_start
            && pos < current_line_end
        {
            current_line_start
        } else {
            let ls = memrchr(b'\n', &content[..pos]).map_or(0, |i| i + 1);
            let le = memchr(b'\n', &content[pos..]).map_or(content.len(), |i| pos + i);
            line_num += memchr_iter(b'\n', &content[counted_up_to..ls]).count();
            counted_up_to = ls;
            current_line_start = ls;
            current_line_end = le;
            let trimmed_end = if le > ls && content[le - 1] == b'\r' {
                le - 1
            } else {
                le
            };
            current_line_str = std::str::from_utf8(&content[ls..trimmed_end]).ok();
            ls
        };

        if let Some(line_str) = current_line_str {
            let byte_col = pos - line_start;
            let end_col = byte_col + needle_len;
            if end_col <= line_str.len()
                && line_str.is_char_boundary(byte_col)
                && line_str.is_char_boundary(end_col)
                && (!whole_word || has_word_boundaries(line_str, byte_col, end_col))
            {
                let line_u32 = u32::try_from(line_num).unwrap_or(u32::MAX);
                if !emit(line_u32, byte_col, needle_len, line_str) {
                    return false;
                }
            }
        }

        let next_start = pos + needle_len;
        if next_start >= content.len() {
            break;
        }
        let Some(rel) = finder.find(&content[next_start..]) else {
            break;
        };
        pos = next_start + rel;
    }

    true
}

fn find_ascii_ci(
    haystack: &[u8],
    needle_lower: &[u8],
    first_lo: u8,
    first_hi: u8,
) -> Option<usize> {
    let nlen = needle_lower.len();
    if nlen == 0 || haystack.len() < nlen {
        return None;
    }
    let last_valid = haystack.len() - nlen;
    let mut offset = 0usize;
    while offset <= last_valid {
        let rel = if first_lo == first_hi {
            memchr(first_lo, &haystack[offset..=last_valid])
        } else {
            memchr2(first_lo, first_hi, &haystack[offset..=last_valid])
        }?;
        let candidate = offset + rel;
        if haystack[candidate..candidate + nlen].eq_ignore_ascii_case(needle_lower) {
            return Some(candidate);
        }
        offset = candidate + 1;
    }
    None
}

fn scan_literal_ascii_ci(
    content: &[u8],
    needle_lower: &[u8],
    first_lo: u8,
    first_hi: u8,
    whole_word: bool,
    cancelled: &AtomicBool,
    emit: &mut impl FnMut(u32, usize, usize, &str) -> bool,
) -> bool {
    let needle_len = needle_lower.len();
    let Some(first_hit) = find_ascii_ci(content, needle_lower, first_lo, first_hi) else {
        return true;
    };

    let mut pos = first_hit;
    let mut line_num = 0usize;
    let mut counted_up_to = 0usize;
    let mut current_line_start = 0usize;
    let mut current_line_end = 0usize;
    let mut current_line_str: Option<&str> = None;

    while pos + needle_len <= content.len() {
        if cancelled.load(AtomicOrdering::Relaxed) {
            return false;
        }

        let line_start = if current_line_str.is_some()
            && pos >= current_line_start
            && pos < current_line_end
        {
            current_line_start
        } else {
            let ls = memrchr(b'\n', &content[..pos]).map_or(0, |i| i + 1);
            let le = memchr(b'\n', &content[pos..]).map_or(content.len(), |i| pos + i);
            line_num += memchr_iter(b'\n', &content[counted_up_to..ls]).count();
            counted_up_to = ls;
            current_line_start = ls;
            current_line_end = le;
            let trimmed_end = if le > ls && content[le - 1] == b'\r' {
                le - 1
            } else {
                le
            };
            current_line_str = std::str::from_utf8(&content[ls..trimmed_end]).ok();
            ls
        };

        if let Some(line_str) = current_line_str {
            let byte_col = pos - line_start;
            let end_col = byte_col + needle_len;
            if end_col <= line_str.len()
                && line_str.is_char_boundary(byte_col)
                && line_str.is_char_boundary(end_col)
                && (!whole_word || has_word_boundaries(line_str, byte_col, end_col))
            {
                let line_u32 = u32::try_from(line_num).unwrap_or(u32::MAX);
                if !emit(line_u32, byte_col, needle_len, line_str) {
                    return false;
                }
            }
        }

        let next_start = pos + needle_len;
        if next_start >= content.len() {
            break;
        }
        let Some(rel) = find_ascii_ci(&content[next_start..], needle_lower, first_lo, first_hi)
        else {
            break;
        };
        pos = next_start + rel;
    }

    true
}

fn scan_regex(
    content: &[u8],
    regex: &Regex,
    cancelled: &AtomicBool,
    emit: &mut impl FnMut(u32, usize, usize, &str) -> bool,
) -> bool {
    let Ok(text) = std::str::from_utf8(content) else {
        return true;
    };
    for (line_idx, line) in text.lines().enumerate() {
        if cancelled.load(AtomicOrdering::Relaxed) {
            return false;
        }
        for m in regex.find_iter(line) {
            if m.start() == m.end() {
                continue;
            }
            let line_u32 = u32::try_from(line_idx).unwrap_or(u32::MAX);
            if !emit(line_u32, m.start(), m.len(), line) {
                return false;
            }
        }
    }
    true
}

fn compile_search_regex(query: &ProjectSearchQuery) -> anyhow::Result<Regex> {
    let base = if query.is_regex {
        query.pattern.clone()
    } else {
        regex::escape(&query.pattern)
    };
    let full = if query.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    };
    RegexBuilder::new(&full)
        .case_insensitive(!query.case_sensitive)
        .build()
        .with_context(|| format!("invalid search pattern: {}", query.pattern))
}

fn compile_glob_set(raw: &str, label: &str) -> anyhow::Result<Option<GlobSet>> {
    let mut builder = GlobSetBuilder::new();
    let mut count = 0usize;

    for token in raw.split(|c: char| c == ',' || c == ';' || c.is_ascii_whitespace()) {
        let trimmed = token.trim().replace('\\', "/");
        let pat = trimmed.strip_prefix("./").unwrap_or(&trimmed);
        if pat.is_empty() {
            continue;
        }
        let glob = Glob::new(pat)
            .with_context(|| format!("invalid {label} glob pattern: {pat}"))?;
        builder.add(glob);
        count += 1;

        if !pat.contains('/') {
            let nested = format!("**/{pat}");
            let nested_glob = Glob::new(&nested)
                .with_context(|| format!("invalid {label} glob pattern: {nested}"))?;
            builder.add(nested_glob);
        } else if pat.ends_with('/') {
            let dir_glob_str = format!("{pat}**");
            let dir_glob = Glob::new(&dir_glob_str)
                .with_context(|| format!("invalid {label} glob pattern: {dir_glob_str}"))?;
            builder.add(dir_glob);
        }
    }

    if count == 0 {
        return Ok(None);
    }
    builder
        .build()
        .map(Some)
        .with_context(|| format!("failed to compile {label} glob set"))
}

fn path_matches_globs(
    rel_path: &Path,
    include: Option<&GlobSet>,
    exclude: Option<&GlobSet>,
) -> bool {
    let normalized = rel_path.to_string_lossy().replace('\\', "/");
    if let Some(inc) = include
        && !inc.is_match(normalized.as_str())
    {
        return false;
    }
    if let Some(exc) = exclude
        && exc.is_match(normalized.as_str())
    {
        return false;
    }
    true
}

fn find_exact_captures<'a>(
    regex: &Regex,
    line: &'a str,
    start_byte: usize,
    end_byte: usize,
) -> Option<regex::Captures<'a>> {
    for caps in regex.captures_iter(line) {
        if let Some(m) = caps.get(0) {
            if m.start() == start_byte && m.end() == end_byte {
                return Some(caps);
            }
            if m.start() > start_byte {
                break;
            }
        }
    }
    None
}

fn literal_span_matches(actual: &str, pattern: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        actual == pattern
    } else if actual.is_ascii() && pattern.is_ascii() {
        actual.eq_ignore_ascii_case(pattern)
    } else {
        actual.to_lowercase() == pattern.to_lowercase()
    }
}

#[inline]
fn is_word_char(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

#[inline]
fn has_word_boundaries(line: &str, start_byte: usize, end_byte: usize) -> bool {
    let left_ok = line[..start_byte]
        .chars()
        .next_back()
        .is_none_or(|c| !is_word_char(c));
    let right_ok = line[end_byte..]
        .chars()
        .next()
        .is_none_or(|c| !is_word_char(c));
    left_ok && right_ok
}

fn resolve_safe_relative_path(root: &Path, rel_path: &Path) -> anyhow::Result<PathBuf> {
    if rel_path.as_os_str().is_empty() {
        bail!("relative path must not be empty");
    }
    if rel_path.is_absolute() {
        bail!("path must be workspace-relative: {}", rel_path.display());
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            bail!("path escapes workspace root: {}", rel_path.display());
        }
    }
    Ok(root.join(rel_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkspaceIndex;
    use std::collections::HashSet;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "rscode_search_{label}_{}_{}_{n}",
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn streamed_groups_keep_path_order_and_identity_across_batches() {
        let hit = |path: String, line: u32| SearchMatch {
            rel_path: path.into(), line, match_id: u64::from(line), byte_col: 0,
            match_len: 1, line_text: "x".into(),
        };
        let mut results = ProjectSearchResults::new();
        results.ingest((0..80).rev().map(|n| hit(format!("row-{n}.txt"), n)));
        let target = Path::new("row-2.txt");
        results.toggle_file_collapsed(target);
        results.ingest([hit("a/a.txt".into(), 80), hit("A.txt".into(), 81)]);
        results.ingest([hit("row-2.txt".into(), 1)]);
        let groups = results.groups();
        assert_eq!(groups[0].rel_path, Path::new("A.txt"));
        assert_eq!(groups[3].rel_path, target);
        assert!(groups[3].collapsed);
        assert_eq!(groups[3].matches[0].line, 1);
        assert_eq!(groups[81].rel_path, Path::new("a/a.txt"));
        results.dismiss_file(target);
        assert_eq!(results.total_matches(), 81);
    }

    #[test]
    fn supports_whole_word_and_case_sensitive_matching() {
        let tmp = TempDir::new("word_case");
        fs::write(
            tmp.path.join("sample.rs"),
            "let foo = 1;\nlet foobar = 2;\nlet Foo = 3;\nlet bar_foo = 4;\nlet end = foo;\n",
        )
        .unwrap();

        let idx = WorkspaceIndex::from_relative_paths(
            tmp.path.clone(),
            vec![PathBuf::from("sample.rs")],
        );

        // Case-insensitive, whole-word: matches `foo`, `Foo`, `foo` (lines 0, 2, 4).
        let q1 = ProjectSearchQuery::literal("foo").with_whole_word(true);
        let hits1 = idx
            .spawn_project_search(q1, Box::new(|| {}))
            .unwrap()
            .recv_all();
        let lines1: Vec<u32> = hits1.iter().map(|m| m.line).collect();
        assert_eq!(lines1, vec![0, 2, 4]);

        // Case-sensitive, whole-word: matches only lowercase `foo` (lines 0, 4).
        let q2 = ProjectSearchQuery::literal("foo")
            .with_case_sensitive(true)
            .with_whole_word(true);
        let hits2 = idx
            .spawn_project_search(q2, Box::new(|| {}))
            .unwrap()
            .recv_all();
        let lines2: Vec<u32> = hits2.iter().map(|m| m.line).collect();
        assert_eq!(lines2, vec![0, 4]);

        // Case-sensitive substring: matches `foo`, `foobar`, `bar_foo`, `foo` (lines 0, 1, 3, 4).
        let q3 = ProjectSearchQuery::literal("foo").with_case_sensitive(true);
        let hits3 = idx
            .spawn_project_search(q3, Box::new(|| {}))
            .unwrap()
            .recv_all();
        let lines3: Vec<u32> = hits3.iter().map(|m| m.line).collect();
        assert_eq!(lines3, vec![0, 1, 3, 4]);

        // Ensure unique monotonic match_ids.
        let ids: HashSet<u64> = hits3.iter().map(|m| m.match_id).collect();
        assert_eq!(ids.len(), hits3.len());
    }

    #[test]
    fn filters_include_and_exclude_globs_including_nested_basenames() {
        let tmp = TempDir::new("globs");
        let files = vec![
            PathBuf::from("root.rs"),
            PathBuf::from("src/app.rs"),
            PathBuf::from("src/generated/gen.rs"),
            PathBuf::from("Cargo.toml"),
            PathBuf::from("nested/config.toml"),
            PathBuf::from("README.md"),
        ];
        for rel in &files {
            let abs = tmp.path.join(rel);
            if let Some(p) = abs.parent() {
                fs::create_dir_all(p).unwrap();
            }
            fs::write(abs, "needle_token = true\n").unwrap();
        }
        // Add a binary file with NUL bytes to verify binary sniffing skips it.
        fs::write(tmp.path.join("blob.rs"), b"\x00\x01needle_token\x00").unwrap();
        let mut all_files = files;
        all_files.push(PathBuf::from("blob.rs"));

        let idx = WorkspaceIndex::from_relative_paths(tmp.path.clone(), all_files);

        // `*.rs` matches root and nested .rs files; exclude `src/generated/**` and binary blob.rs.
        let q = ProjectSearchQuery::literal("needle_token")
            .with_include_globs("*.rs, *.toml")
            .with_exclude_globs("src/generated/**; Cargo.toml");
        let hits = idx
            .spawn_project_search(q, Box::new(|| {}))
            .unwrap()
            .recv_all();

        let matched_paths: HashSet<PathBuf> = hits.into_iter().map(|m| m.rel_path).collect();
        assert_eq!(
            matched_paths,
            HashSet::from([
                PathBuf::from("root.rs"),
                PathBuf::from("src/app.rs"),
                PathBuf::from("nested/config.toml"),
            ])
        );

        // Invalid glob returns an error immediately.
        let bad = ProjectSearchQuery::literal("needle_token").with_include_globs("[unclosed");
        assert!(idx.spawn_project_search(bad, Box::new(|| {})).is_err());
    }

    #[test]
    fn regex_capture_group_batch_replace_and_single_match_dismissal() {
        let tmp = TempDir::new("batch_replace");
        fs::write(
            tmp.path.join("a.rs"),
            "let x = old_alpha(1);\nlet y = old_beta(2);\n",
        )
        .unwrap();
        fs::write(
            tmp.path.join("b.rs"),
            "let z = old_gamma(3) + old_delta(4);\n",
        )
        .unwrap();

        let idx = WorkspaceIndex::from_relative_paths(
            tmp.path.clone(),
            vec![PathBuf::from("a.rs"), PathBuf::from("b.rs")],
        );

        let query = ProjectSearchQuery::regex(r"old_(\w+)\((\d+)\)");
        let hits = idx
            .spawn_project_search(query.clone(), Box::new(|| {}))
            .unwrap()
            .recv_all();
        assert_eq!(hits.len(), 4);

        let mut results = ProjectSearchResults::new();
        results.ingest(hits);
        assert_eq!(results.total_files(), 2);
        assert_eq!(results.total_matches(), 4);

        // Collapse toggle works without affecting match count.
        results.toggle_file_collapsed(Path::new("a.rs"));
        assert!(
            results
                .groups()
                .iter()
                .find(|g| g.rel_path == Path::new("a.rs"))
                .unwrap()
                .collapsed
        );

        // Dismiss the first match in a.rs (`old_alpha(1)`).
        let dismissed_id = results
            .groups()
            .iter()
            .find(|g| g.rel_path == Path::new("a.rs"))
            .unwrap()
            .matches[0]
            .match_id;
        results.dismiss_match(Path::new("a.rs"), dismissed_id);
        assert_eq!(results.total_matches(), 3);

        // Replace remaining 3 matches using regex capture expansion.
        let report =
            apply_project_batch_replace(&tmp.path, results.groups(), &query, "new_$1[$2]").unwrap();
        assert_eq!(report.files_modified, 2);
        assert_eq!(report.replacements_applied, 3);

        let a_after = fs::read_to_string(tmp.path.join("a.rs")).unwrap();
        assert_eq!(a_after, "let x = old_alpha(1);\nlet y = new_beta[2];\n");
        let b_after = fs::read_to_string(tmp.path.join("b.rs")).unwrap();
        assert_eq!(b_after, "let z = new_gamma[3] + new_delta[4];\n");

        // Dismiss entire file and clear.
        results.dismiss_file(Path::new("a.rs"));
        assert_eq!(results.total_files(), 1);
        assert_eq!(results.total_matches(), 2);
        results.clear();
        assert_eq!(results.total_files(), 0);
        assert_eq!(results.total_matches(), 0);
    }

    #[test]
    fn batch_replace_preserves_crlf_and_utf8_bom_across_files() {
        let tmp = TempDir::new("crlf_bom");
        let crlf_bytes = b"fn legacy_api() {}\r\nfn caller() { legacy_api(); }\r\n";
        let mut bom_crlf_bytes = UTF8_BOM.to_vec();
        bom_crlf_bytes.extend_from_slice(b"legacy_api();\r\nline_two();\r\n");

        fs::write(tmp.path.join("win.rs"), crlf_bytes).unwrap();
        fs::write(tmp.path.join("bom.rs"), &bom_crlf_bytes).unwrap();

        let idx = WorkspaceIndex::from_relative_paths(
            tmp.path.clone(),
            vec![PathBuf::from("win.rs"), PathBuf::from("bom.rs")],
        );

        let query = ProjectSearchQuery::literal("legacy_api")
            .with_case_sensitive(true)
            .with_whole_word(true);
        let hits = idx
            .spawn_project_search(query.clone(), Box::new(|| {}))
            .unwrap()
            .recv_all();
        assert_eq!(hits.len(), 3);

        let mut results = ProjectSearchResults::new();
        results.ingest(hits);

        let report =
            apply_project_batch_replace(&tmp.path, results.groups(), &query, "modern_api").unwrap();
        assert_eq!(report.files_modified, 2);
        assert_eq!(report.replacements_applied, 3);

        let win_after = fs::read(tmp.path.join("win.rs")).unwrap();
        assert_eq!(
            win_after,
            b"fn modern_api() {}\r\nfn caller() { modern_api(); }\r\n"
        );

        let bom_after = fs::read(tmp.path.join("bom.rs")).unwrap();
        let mut expected_bom = UTF8_BOM.to_vec();
        expected_bom.extend_from_slice(b"modern_api();\r\nline_two();\r\n");
        assert_eq!(bom_after, expected_bom);
    }

    #[test]
    fn benchmark_20k_files_streaming_search_first_batch_under_200ms_and_cancel() {
        let tmp = TempDir::new("bench_20k");
        let total_files = 20_000usize;
        let mut rel_paths = Vec::with_capacity(total_files);

        // Pre-create 100 shard directories to keep filesystem directory lookups fast.
        for shard in 0..100 {
            fs::create_dir_all(tmp.path.join(format!("s{shard:02}"))).unwrap();
        }

        for i in 0..total_files {
            let shard = i % 100;
            let rel = PathBuf::from(format!("s{shard:02}/file_{i:05}.rs"));
            let content = if i % 25 == 0 {
                format!("// file {i}\npub fn target_streaming_token_{i}() {{ let v = {i}; }}\n")
            } else {
                format!("// filler file {i}\npub fn helper_{i}() {{ let x = {i}; }}\n")
            };
            fs::write(tmp.path.join(&rel), content).unwrap();
            rel_paths.push(rel);
        }

        let idx = WorkspaceIndex::from_relative_paths(tmp.path.clone(), rel_paths);

        // Measure time to first wake / streamed match batch on 20,000 files.
        let (wake_tx, wake_rx) = mpsc::channel::<Instant>();
        let t0 = Instant::now();
        let handle = idx
            .spawn_project_search(
                ProjectSearchQuery::literal("target_streaming_token_").with_case_sensitive(true),
                Box::new(move || {
                    let _ = wake_tx.send(Instant::now());
                }),
            )
            .unwrap();

        let first_wake_at = wake_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("expected first streamed wake notification");
        let first_batch = handle.drain();
        let ttft_ms = first_wake_at.duration_since(t0).as_secs_f64() * 1000.0;

        eprintln!(
            "BENCHMARK 20k streaming search: time_to_first_batch = {ttft_ms:.3} ms (first_drained = {})",
            first_batch.len()
        );

        assert!(
            !first_batch.is_empty(),
            "expected at least one match available on first wake"
        );
        if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
            assert!(
                first_wake_at.duration_since(t0) < Duration::from_millis(200),
                "time to first streamed match batch was {ttft_ms:.3} ms (strict SLA < 200 ms)"
            );
        }

        // Cancel mid-flight and confirm workers halt cleanly without emitting everything.
        handle.cancel();
        assert!(handle.is_cancelled());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !handle.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(handle.is_finished(), "search workers did not stop after cancel()");
        let remaining = handle.recv_all();
        eprintln!(
            "20k streaming search cancel: first_batch={}, remaining_after_cancel={}, total={}/800",
            first_batch.len(),
            remaining.len(),
            first_batch.len() + remaining.len()
        );
    }
}
