//! Global Search & Replace sidebar state & helpers (`Cmd/Ctrl+Shift+F` / `Cmd/Ctrl+Shift+H`).
//!
//! Matches Vanilla `Code - OSS 1.151.1` layout (`DRS-322`, `ADR-0004` Decision G):
//! left 2-row collapse chevron, inline `Aa`/`ab`/`.*` inside Search input, inline `AB` inside
//! Replace input + `Replace All` icon outside, `...` details drawer with embedded
//! `Use Exclude Settings and Ignore Files` toggle, and file rows with match count + `Replace`/`Dismiss`.

mod render;

use std::path::{Path, PathBuf};

use rscode_workspace::{ProjectSearchQuery, ProjectSearchResults, SearchJobHandle, SearchMatch};

use crate::WorkbenchApp;

/// Actions emitted by the Search sidebar view during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchViewAction {
    /// No user action this frame.
    None,
    /// Query text, flags (`Aa`, `ab`, `.*`, exclude toggle), or include/exclude globs changed.
    QueryChanged,
    /// User clicked `Replace All`.
    ReplaceAll,
    /// User clicked per-file `Replace` on a file result group.
    ReplaceFile {
        /// Workspace-relative file path.
        rel_path: PathBuf,
    },
    /// User clicked a match row to jump the active editor to `(line, byte_col)`.
    OpenMatch {
        /// Workspace-relative file path.
        rel_path: PathBuf,
        /// Zero-based line index.
        line: u32,
        /// UTF-8 byte column offset within the line.
        byte_col: usize,
        /// Match length in UTF-8 bytes.
        match_len: usize,
    },
    /// Toggle collapsed state for a file result group.
    ToggleFile {
        /// Workspace-relative file path.
        rel_path: PathBuf,
    },
    /// Dismiss all matches belonging to a file group.
    DismissFile {
        /// Workspace-relative file path.
        rel_path: PathBuf,
    },
    /// Dismiss one individual match.
    DismissMatch {
        /// Workspace-relative file path.
        rel_path: PathBuf,
        /// Unique match ID within the search job.
        match_id: u64,
    },
}

/// State backing the `ActivityView::Search` global project search & replace sidebar.
pub struct SearchViewState {
    /// Search pattern input text.
    pub query: String,
    /// Replacement input text.
    pub replace_text: String,
    /// Whether the Replace row is expanded.
    pub replace_expanded: bool,
    /// `Aa` match case toggle.
    pub case_sensitive: bool,
    /// `ab` whole word toggle.
    pub whole_word: bool,
    /// `.*` regular expression toggle.
    pub is_regex: bool,
    /// `AB` preserve case toggle inside the Replace input box.
    pub preserve_case: bool,
    /// Whether `files to include` / `files to exclude` glob inputs are visible.
    pub filters_expanded: bool,
    /// Embedded `Use Exclude Settings and Ignore Files` toggle inside `files to exclude`.
    pub use_exclude_settings: bool,
    /// Comma/whitespace-separated include glob patterns.
    pub include_globs: String,
    /// Comma/whitespace-separated exclude glob patterns.
    pub exclude_globs: String,
    /// Grouped streaming search results.
    pub results: ProjectSearchResults,
    /// Last search or replace error message.
    pub error: Option<String>,
    /// Status feedback after `Replace All` or per-file `Replace`.
    pub status_message: Option<String>,
    /// Requests autofocus on the Search query input next frame.
    pub focus_query_pending: bool,
    /// Requests autofocus on the Replace input next frame.
    pub focus_replace_pending: bool,
    /// Tracks whether any Search sidebar text input currently owns focus.
    pub input_focused: bool,
    /// Active background streaming search job handle (dropped on cancel/replace).
    active_job: Option<SearchJobHandle>,
}

impl Default for SearchViewState {
    fn default() -> Self {
        Self {
            query: String::new(),
            replace_text: String::new(),
            replace_expanded: false,
            case_sensitive: false,
            whole_word: false,
            is_regex: false,
            preserve_case: false,
            filters_expanded: false,
            use_exclude_settings: true,
            include_globs: String::new(),
            exclude_globs: String::new(),
            results: ProjectSearchResults::default(),
            error: None,
            status_message: None,
            focus_query_pending: false,
            focus_replace_pending: false,
            input_focused: false,
            active_job: None,
        }
    }
}

impl SearchViewState {
    /// Builds a [`ProjectSearchQuery`] from the current sidebar fields.
    #[must_use]
    pub fn build_query(&self) -> ProjectSearchQuery {
        let base = if self.is_regex {
            ProjectSearchQuery::regex(self.query.clone())
        } else {
            ProjectSearchQuery::literal(self.query.clone())
        };
        base.with_case_sensitive(self.case_sensitive)
            .with_whole_word(self.whole_word)
            .with_include_globs(self.include_globs.clone())
            .with_exclude_globs(self.exclude_globs.clone())
    }

    /// Cancels and drops any running background search job immediately.
    pub fn cancel_job(&mut self) {
        if let Some(job) = self.active_job.take() {
            job.cancel();
        }
    }

    /// Replaces the active background search job and clears previous results.
    pub fn set_active_job(&mut self, job: SearchJobHandle) {
        self.cancel_job();
        self.results.clear();
        self.error = None;
        self.status_message = None;
        self.active_job = Some(job);
    }

    /// Returns `true` if a background streaming search job is still active.
    #[must_use]
    pub fn is_searching(&self) -> bool {
        self.active_job.as_ref().is_some_and(|j| !j.is_finished())
    }

    /// Non-blockingly drains available matches from the running search job.
    ///
    /// Returns `true` if any matches were ingested or the job transitioned to finished.
    pub fn poll_job(&mut self) -> bool {
        let Some(job) = self.active_job.as_ref() else {
            return false;
        };
        let batch = job.drain();
        let had_batch = !batch.is_empty();
        if had_batch {
            self.results.ingest(batch);
        }
        let finished = job.is_finished();
        if finished {
            let tail = job.drain();
            let had_tail = !tail.is_empty();
            if had_tail {
                self.results.ingest(tail);
            }
            self.active_job = None;
            return had_batch || had_tail || true;
        }
        had_batch
    }
}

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

impl WorkbenchApp {
    /// Replaces all matches inside a single file result group (`Replace` hover icon in Search).
    pub(crate) fn execute_project_replace_file(&mut self, rel_path: &Path) -> Result<usize, String> {
        let query = self.search_view.build_query();
        if query.pattern.is_empty() {
            return Ok(0);
        }
        let pat = if query.is_regex {
            if query.whole_word {
                format!(r"\b(?:{})\b", query.pattern)
            } else {
                query.pattern.clone()
            }
        } else if query.whole_word {
            format!(r"\b(?:{})\b", regex::escape(&query.pattern))
        } else {
            regex::escape(&query.pattern)
        };
        let re = regex::RegexBuilder::new(&pat)
            .case_insensitive(!query.case_sensitive)
            .build()
            .map_err(|err| err.to_string())?;
        let preserve = self.search_view.preserve_case;
        let replacement = self.search_view.replace_text.clone();
        let do_replace = |src: &str| -> (String, usize) {
            let mut count = 0_usize;
            let out = re.replace_all(src, |caps: &regex::Captures<'_>| {
                count += 1;
                if preserve {
                    apply_preserve_case(&caps[0], &replacement)
                } else {
                    replacement.clone()
                }
            });
            (out.into_owned(), count)
        };

        let mut total = 0_usize;
        if let Some(buf_id) = self.path_to_buffer.get(rel_path).copied()
            && let Some(entry) = self.buffers.get_mut(&buf_id)
        {
            let text = entry.buffer.rope().to_string();
            let (next, count) = do_replace(&text);
            if count > 0 {
                let len = entry.buffer.rope().len_chars();
                entry.buffer.apply_edit(rscode_core::EditCommand::ReplaceRanges {
                    edits: vec![(0..len, next)],
                });
                entry.refresh_gutter_diff();
                total = count;
            }
        } else if let Some(root) = self.workspace_index.as_ref().map(|i| i.root().to_path_buf()) {
            let abs = root.join(rel_path);
            if let Ok(text) = std::fs::read_to_string(&abs) {
                let (next, count) = do_replace(&text);
                if count > 0 {
                    std::fs::write(&abs, next).map_err(|e| e.to_string())?;
                    total = count;
                }
            }
        } else if let Some(file) = self
            .workspace_files
            .iter_mut()
            .find(|f| f.rel_path == rel_path)
        {
            for span_line in &mut file.lines {
                for span in span_line {
                    let (next, count) = do_replace(&span.text);
                    if count > 0 {
                        span.text = next;
                        total += count;
                    }
                }
            }
        }
        self.search_view.results.dismiss_file(rel_path);
        self.search_view.status_message = Some(format!(
            "Replaced {total} occurrence(s) in {}",
            rel_path.display()
        ));
        Ok(total)
    }
}

/// Runs a synchronous in-memory fallback search over seeded `sources` when no disk
/// `WorkspaceIndex` is open.
pub fn search_in_memory_sources(
    query: &ProjectSearchQuery,
    sources: &[(PathBuf, String)],
) -> Result<Vec<SearchMatch>, String> {
    if query.pattern.is_empty() {
        return Ok(Vec::new());
    }
    let pattern = if query.is_regex {
        if query.whole_word {
            format!(r"\b(?:{})\b", query.pattern)
        } else {
            query.pattern.clone()
        }
    } else if query.whole_word {
        format!(r"\b(?:{})\b", regex::escape(&query.pattern))
    } else {
        regex::escape(&query.pattern)
    };
    let re = regex::RegexBuilder::new(&pattern)
        .case_insensitive(!query.case_sensitive)
        .build()
        .map_err(|err| err.to_string())?;

    let mut matches = Vec::new();
    let mut next_id = 1_u64;
    for (rel_path, text) in sources {
        for (line_idx, line_text) in text.lines().enumerate() {
            for m in re.find_iter(line_text) {
                matches.push(SearchMatch {
                    match_id: next_id,
                    rel_path: rel_path.clone(),
                    line: line_idx as u32,
                    byte_col: m.start(),
                    match_len: m.len(),
                    line_text: line_text.to_owned(),
                });
                next_id += 1;
                if matches.len() >= query.max_matches {
                    return Ok(matches);
                }
            }
        }
    }
    Ok(matches)
}
