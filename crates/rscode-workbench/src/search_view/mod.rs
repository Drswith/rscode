//! Global Search & Replace sidebar state & helpers (`Cmd/Ctrl+Shift+F` / `Cmd/Ctrl+Shift+H`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/search/browser/searchView.ts`.
//! Matches Vanilla `Code - OSS 1.151.1` layout (`DRS-322`, `ADR-0004` Decision G, `ADR-0009` Decision D / `DRS-350`):
//! left 2-row collapse chevron, inline `Aa`/`ab`/`.*` inside Search input, inline `AB` inside
//! Replace input + `Replace All` icon outside, `...` details drawer with `book` (`Search only in Open Editors`)
//! and `exclude` (`Use Exclude Settings and Ignore Files`) toggles, and proportional match rows with
//! `findMatchHighlightBackground` highlight and hover-only `×` dismiss.

mod context;
mod render;
mod results;

use std::path::{Path, PathBuf};

use rscode_workspace::{ProjectSearchQuery, ProjectSearchResults, SearchJobHandle, SearchMatch};

use crate::WorkbenchApp;

/// Actions emitted by the Search sidebar view during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchViewAction {
    /// No user action this frame.
    None,
    /// Focus the file in Explorer without changing the editor.
    RevealInExplorer(PathBuf),
    /// Include or exclude result files by extension.
    FilterType {
        /// Include when true, exclude otherwise.
        include: bool,
        /// File name extension without the dot.
        extension: String,
    },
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
        /// Original matched text, for checking a possibly stale result on activation.
        matched: String,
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
    /// Visible outer fields, including the trailing option buttons.
    pub query_rect: Option<cpui::Rect>,
    /// Replace field, absent when collapsed.
    pub replace_rect: Option<cpui::Rect>,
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
    /// Embedded `Search only in Open Editors` (`book`) toggle inside `files to include`.
    pub only_open_editors: bool,
    /// Embedded `Use Exclude Settings and Ignore Files` (`exclude`) toggle inside `files to exclude`.
    pub use_exclude_settings: bool,
    /// Whether search results render as nested Tree (`true`) vs flat List (`false`).
    pub view_as_tree: bool,
    /// Row key currently selected/focused in Search results for 3-state `FocusZone::Search` rendering.
    pub focused_row_key: Option<u64>,
    /// Match ID currently hovered so the trailing `×` dismiss icon renders hover-only.
    pub hovered_match_id: Option<u64>,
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
    active_query: Option<ProjectSearchQuery>,
    previous_search: Option<(ProjectSearchQuery, ProjectSearchResults)>,
    showing_previous: bool,
    workspace_root: PathBuf,
    /// Optional `abs_path -> "folder_name • rel/path"` labels populated in multi-root search.
    pub multi_root_labels: std::collections::HashMap<PathBuf, String>,
}

impl Default for SearchViewState {
    fn default() -> Self {
        Self {
            query_rect: None,
            replace_rect: None,
            query: String::new(),
            replace_text: String::new(),
            // searchView.ts restores the saved state and defaults to showing Replace.
            replace_expanded: true,
            case_sensitive: false,
            whole_word: false,
            is_regex: false,
            preserve_case: false,
            filters_expanded: false,
            only_open_editors: false,
            use_exclude_settings: true,
            view_as_tree: false,
            focused_row_key: None,
            hovered_match_id: None,
            include_globs: String::new(),
            exclude_globs: String::new(),
            results: ProjectSearchResults::default(),
            error: None,
            status_message: None,
            focus_query_pending: false,
            focus_replace_pending: false,
            input_focused: false,
            active_job: None,
            active_query: None,
            previous_search: None,
            showing_previous: false,
            workspace_root: PathBuf::new(),
            multi_root_labels: std::collections::HashMap::new(),
        }
    }
}

impl SearchViewState {
    pub(crate) fn set_workspace_root(&mut self, root: &Path) {
        if self.workspace_root != root {
            self.workspace_root = root.to_owned();
        }
    }

    pub(crate) fn filter_type(&mut self, include: bool, extension: &str) {
        let filter = if include {
            &mut self.include_globs
        } else {
            &mut self.exclude_globs
        };
        let pattern = format!("*.{extension}");
        if !filter.split(',').any(|p| p.trim() == pattern) {
            if !filter.is_empty() {
                filter.push_str(", ");
            }
            filter.push_str(&pattern);
        }
        self.filters_expanded = true;
    }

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
        self.active_job = None;
        self.active_query = None;
        self.previous_search = None;
        self.showing_previous = false;
    }

    /// Replaces the active background search job and clears previous results.
    pub fn set_active_job(&mut self, job: SearchJobHandle) {
        self.cancel_job();
        self.results.clear();
        self.error = None;
        self.status_message = None;
        self.active_job = Some(job);
    }

    /// Keep one completed result set for toggling options back while the disk scan refreshes.
    pub(crate) fn restart_job(&mut self, query: ProjectSearchQuery, job: SearchJobHandle) {
        let restored = self.previous_search.take().filter(|(old, _)| old == &query);
        if self.active_job.is_none()
            && let Some(old) = self.active_query.take()
            && old.pattern == query.pattern
            && self.results.total_matches() > 0
        {
            self.previous_search = Some((old, std::mem::take(&mut self.results)));
        }
        self.showing_previous = restored.is_some();
        self.results = restored.map(|(_, results)| results).unwrap_or_default();
        self.active_query = Some(query);
        self.active_job = Some(job);
    }

    /// Returns `true` until the last batch has been published to the view.
    #[must_use]
    pub fn is_searching(&self) -> bool {
        self.active_job.is_some()
    }

    /// Non-blockingly drains available matches from the running search job.
    ///
    /// Returns `true` if any matches were ingested or the job transitioned to finished.
    pub fn poll_job(&mut self) -> bool {
        let Some(job) = self.active_job.as_ref() else {
            return false;
        };
        // Acquire completion before draining so the last batch cannot be missed.
        let finished = job.is_finished();
        let batch = job.drain();
        if batch.is_empty() && !finished {
            return false;
        }
        if self.showing_previous {
            self.results.clear();
            self.showing_previous = false;
        }
        self.results.ingest(batch);
        if finished {
            self.active_job = None;
        }
        true
    }
}

pub use rscode_workspace::search::apply_preserve_case;

impl WorkbenchApp {
    /// Applies replacement strictly to the provided undismissed `matches` in an open buffer.
    pub(crate) fn replace_in_memory_matches(
        &mut self,
        rel_path: &Path,
        matches: &[SearchMatch],
        query: &ProjectSearchQuery,
        replacement: &str,
        preserve_case: bool,
    ) -> usize {
        if matches.is_empty() {
            return 0;
        }
        let Some(&buf_id) = self.path_to_buffer.get(rel_path) else {
            return 0;
        };
        let compiled = if query.is_regex {
            regex::RegexBuilder::new(&query.pattern)
                .case_insensitive(!query.case_sensitive)
                .build()
                .ok()
        } else {
            None
        };
        let (count, delta_opt) = {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                return 0;
            };
            let total_lines = entry.buffer.rope().len_lines();
            let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::with_capacity(matches.len());
            for m in matches {
                let line_idx = m.line as usize;
                if line_idx >= total_lines {
                    continue;
                }
                let line_cow = entry.buffer.line_cow_without_newline(m.line);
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
                let expanded = if let Some(ref re) = compiled {
                    let Some(caps) = re
                        .captures_iter(line_str)
                        .find(|c| c.get(0).is_some_and(|g| g.start() == m.byte_col && g.end() == end_byte))
                    else {
                        continue;
                    };
                    let mut out = String::new();
                    caps.expand(replacement, &mut out);
                    if preserve_case { apply_preserve_case(actual, &out) } else { out }
                } else if preserve_case {
                    apply_preserve_case(actual, replacement)
                } else {
                    replacement.to_owned()
                };
                let line_start_char = entry.buffer.rope().line_to_char(line_idx);
                let line_slice = entry.buffer.rope().line(line_idx);
                let start_char = line_start_char + line_slice.byte_to_char(m.byte_col);
                let end_char = line_start_char + line_slice.byte_to_char(end_byte);
                edits.push((start_char..end_char, expanded));
            }
            if edits.is_empty() {
                return 0;
            }
            edits.sort_by_key(|(r, _)| std::cmp::Reverse((r.start, r.end)));
            edits.dedup_by_key(|(r, _)| (r.start, r.end));
            let n = edits.len();
            let delta = entry
                .buffer
                .apply_edit(rscode_core::EditCommand::ReplaceRanges { edits });
            entry.refresh_gutter_diff();
            (n, Some(delta))
        };
        if let Some(delta) = delta_opt {
            self.submit_syntax_delta(buf_id, &delta);
        }
        count
    }

    /// Replaces only undismissed matches inside a single file result group (`Replace` icon).
    pub(crate) fn execute_project_replace_file(&mut self, rel_path: &Path) -> Result<usize, String> {
        let Some(group) = self
            .search_view
            .results
            .groups()
            .iter()
            .find(|g| g.rel_path == rel_path)
            .cloned()
        else {
            return Ok(0);
        };
        if group.matches.is_empty() {
            return Ok(0);
        }
        let mut query = self.search_view.build_query();
        self.apply_search_settings_to_query(&mut query);
        let replacement = self.search_view.replace_text.clone();
        let preserve_case = self.search_view.preserve_case;

        let total = if let Some(index) = &self.workspace_index {
            let root = index.root().to_path_buf();
            let report = rscode_workspace::search::apply_project_batch_replace_with_options(
                &root,
                std::slice::from_ref(&group),
                &query,
                &replacement,
                preserve_case,
            )
            .map_err(|e| e.to_string())?;
            for mod_rel in &report.modified_paths {
                if let Some(&buf_id) = self.path_to_buffer.get(mod_rel) {
                    let abs = root.join(mod_rel);
                    let is_clean = self.buffers.get(&buf_id).is_some_and(|e| !e.buffer.is_dirty());
                    if is_clean && let Ok(bytes) = std::fs::read(&abs) {
                        let new_buf =
                            rscode_core::TextBuffer::from_bytes_auto_detect(buf_id, Some(abs), &bytes);
                        let new_ver = new_buf.version();
                        let new_rope = new_buf.rope().clone();
                        let lang = self.buffers[&buf_id].language;
                        if let Some(entry) = self.buffers.get_mut(&buf_id) {
                            entry.buffer = new_buf;
                            entry.syntax = std::sync::Arc::new(crate::empty_syntax_snapshot(
                                buf_id, new_ver, lang,
                            ));
                            entry.refresh_gutter_diff();
                        }
                        if let Some(worker) = &self.syntax_worker {
                            worker.send(rscode_syntax::SyntaxRequest::ParseFull {
                                buffer_id: buf_id,
                                version: new_ver,
                                language: lang,
                                rope: new_rope,
                            });
                        }
                    }
                }
            }
            report.replacements_applied
        } else {
            self.replace_in_memory_matches(rel_path, &group.matches, &query, &replacement, preserve_case)
        };
        self.search_view.results.dismiss_file(rel_path);
        self.search_view.status_message = Some(format!(
            "Replaced {total} occurrence(s) in {}",
            rel_path.display()
        ));
        self.find_widget.mark_dirty();
        self.sync_active_metadata();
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
