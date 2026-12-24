//! Global Search & Replace sidebar view (`Cmd/Ctrl+Shift+F` / `Cmd/Ctrl+Shift+H`).

use std::collections::HashMap;
use std::path::PathBuf;

use cpui::{CursorIcon, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{ProjectSearchQuery, ProjectSearchResults, SearchJobHandle, SearchMatch};

use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

/// Actions emitted by the Search sidebar view during `App::ui()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchViewAction {
    /// No user action this frame.
    None,
    /// Query text, flags (`Aa`, `ab`, `.*`), or include/exclude globs changed.
    QueryChanged,
    /// User clicked `Replace All`.
    ReplaceAll,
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
#[derive(Default)]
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
    /// Whether `files to include` / `files to exclude` glob inputs are visible.
    pub filters_expanded: bool,
    /// Comma/whitespace-separated include glob patterns.
    pub include_globs: String,
    /// Comma/whitespace-separated exclude glob patterns.
    pub exclude_globs: String,
    /// Grouped streaming search results.
    pub results: ProjectSearchResults,
    /// Last search or replace error message.
    pub error: Option<String>,
    /// Status feedback after `Replace All`.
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
            // Drain any tail matches emitted right before `done` flipped.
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

    /// Renders the Search sidebar viewlet using zero steady-frame allocations when idle.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ui: &mut Ui<'_>,
        theme: &ThemePackage,
        icons: &VsCodeIconTheme,
        icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
        font_kinds: WorkbenchFontKinds,
    ) -> SearchViewAction {
        let colors = &theme.colors;
        let fg = to_cpui_color(colors.side_bar_fg);
        let muted = to_cpui_color(colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(colors.list_hover_bg);
        let active_toggle_bg = to_cpui_color(colors.activity_bar_active_border).alpha(0.32);
        let active_toggle_border = to_cpui_color(colors.activity_bar_active_border);
        let err_color = to_cpui_color(colors.editor_error_fg);
        let badge_bg = to_cpui_color(colors.list_active_selection_bg);

        let mut action = SearchViewAction::None;
        let mut any_focused = false;

        ui.column().fill().px(8).gap(6).children(|ui| {
            // Row 1: Replace chevron + Search input + Aa / ab / .* toggles
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let (_, rep_toggle) = ui
                    .container(Style::row().size(18, 24).rounded(3).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui,
                            icons,
                            font_kinds,
                            if self.replace_expanded {
                                "chevron-down"
                            } else {
                                "chevron-right"
                            },
                            if self.replace_expanded { "▾" } else { "▸" },
                            12.0,
                            muted,
                        );
                    });
                if rep_toggle.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if rep_toggle.clicked() {
                    self.replace_expanded = !self.replace_expanded;
                }

                let mut query_input = ui
                    .text_input(&mut self.query)
                    .placeholder("Search")
                    .w_fill()
                    .small();
                if self.focus_query_pending {
                    query_input = query_input.autofocus();
                    self.focus_query_pending = false;
                }
                let q_resp = query_input.response();
                if q_resp.focused() {
                    any_focused = true;
                }
                if q_resp.changed() {
                    action = SearchViewAction::QueryChanged;
                }
            });

            // Option toggles row (`Aa`, `ab`, `.*`, `...` glob filters)
            ui.row().w_fill().items_center().justify_between().children(|ui| {
                ui.row().gap(4).items_center().children(|ui| {
                    for (label, flag) in [
                        ("Aa", &mut self.case_sensitive),
                        ("ab", &mut self.whole_word),
                        (".*", &mut self.is_regex),
                    ] {
                        let active = *flag;
                        let (_, r) = ui
                            .container(
                                Style::row()
                                    .size(24, 20)
                                    .rounded(3)
                                    .center()
                                    .bg(if active { active_toggle_bg } else { transparent() })
                                    .border(
                                        1,
                                        if active {
                                            active_toggle_border
                                        } else {
                                            transparent()
                                        },
                                    ),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.text(label)
                                    .text_size(11)
                                    .text_color(if active { fg } else { muted });
                            });
                        if r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if r.clicked() {
                            *flag = !*flag;
                            action = SearchViewAction::QueryChanged;
                        }
                    }
                });

                let (_, filt_r) = ui
                    .container(
                        Style::row()
                            .size(22, 20)
                            .rounded(3)
                            .center()
                            .bg(if self.filters_expanded {
                                active_toggle_bg
                            } else {
                                transparent()
                            }),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "ellipsis", "…", 13.0, muted);
                    });
                if filt_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if filt_r.clicked() {
                    self.filters_expanded = !self.filters_expanded;
                }
            });

            // Optional Replace row
            if self.replace_expanded {
                ui.row().w_fill().gap(4).items_center().children(|ui| {
                    let mut rep_input = ui
                        .text_input(&mut self.replace_text)
                        .placeholder("Replace")
                        .w_fill()
                        .small();
                    if self.focus_replace_pending {
                        rep_input = rep_input.autofocus();
                        self.focus_replace_pending = false;
                    }
                    if rep_input.response().focused() {
                        any_focused = true;
                    }
                    if ui.button("Replace All").ghost().small().clicked() {
                        action = SearchViewAction::ReplaceAll;
                    }
                });
            }

            // Collapsible include/exclude glob filter inputs
            if self.filters_expanded {
                ui.column().w_fill().gap(4).children(|ui| {
                    let inc_r = ui
                        .text_input(&mut self.include_globs)
                        .placeholder("files to include (e.g. *.rs)")
                        .w_fill()
                        .small()
                        .response();
                    if inc_r.focused() {
                        any_focused = true;
                    }
                    if inc_r.changed() {
                        action = SearchViewAction::QueryChanged;
                    }
                    let exc_r = ui
                        .text_input(&mut self.exclude_globs)
                        .placeholder("files to exclude (e.g. target/**)")
                        .w_fill()
                        .small()
                        .response();
                    if exc_r.focused() {
                        any_focused = true;
                    }
                    if exc_r.changed() {
                        action = SearchViewAction::QueryChanged;
                    }
                });
            }

            // Summary / error line (zero alloc!)
            if let Some(err) = &self.error {
                ui.text(err.as_str()).text_size(11).text_color(err_color);
            } else if let Some(status) = &self.status_message {
                ui.text(status.as_str()).text_size(11).text_color(muted);
            } else if !self.query.is_empty() {
                let matches = self.results.total_matches();
                let files = self.results.total_files();
                if self.is_searching() {
                    ui.text(format_args!("Searching... {matches} results in {files} files"))
                        .text_size(11)
                        .text_color(muted);
                } else {
                    ui.text(format_args!("{matches} results in {files} files"))
                        .text_size(11)
                        .text_color(muted);
                }
            }

            // Scrolled grouped result tree
            let groups = self.results.groups();
            ui.scroll().fill().children(|ui| {
                ui.column().w_fill().children(|ui| {
                    for (g_idx, group) in groups.iter().enumerate() {
                        let file_name = group
                            .rel_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file");
                        let lang = LanguageId::from_path(&group.rel_path);
                        let icon = file_icon_for_path(icons, &group.rel_path, lang);

                        let (_, file_resp) = ui.key(g_idx, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .px(4)
                                    .gap(4)
                                    .items_center()
                                    .justify_between(),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.container(
                                    Style::row().w_fill().gap(4).items_center().overflow_hidden(),
                                )
                                .children(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        if group.collapsed {
                                            "chevron-right"
                                        } else {
                                            "chevron-down"
                                        },
                                        if group.collapsed { "▸" } else { "▾" },
                                        12.0,
                                        muted,
                                    );
                                    render_resolved_icon(ui, icon, font_kinds, icon_bitmaps, 14.0);
                                    ui.text(file_name)
                                        .text_sm()
                                        .truncate()
                                        .w_fill()
                                        .text_color(fg);
                                });
                                ui.row().gap(4).items_center().children(|ui| {
                                    ui.container(
                                        Style::row()
                                            .px(5)
                                            .h(16)
                                            .rounded(8)
                                            .bg(badge_bg)
                                            .center(),
                                    )
                                    .children(|ui| {
                                        ui.text(group.matches.len())
                                            .text_size(10)
                                            .text_color(fg);
                                    });
                                    let (_, dismiss_r) = ui
                                        .container(Style::row().size(16, 16).rounded(3).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui, icons, font_kinds, "close", "×", 11.0, muted,
                                            );
                                        });
                                    if dismiss_r.clicked() {
                                        action = SearchViewAction::DismissFile {
                                            rel_path: group.rel_path.clone(),
                                        };
                                    }
                                });
                            })
                        });
                        if file_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if file_resp.clicked() && action == SearchViewAction::None {
                            action = SearchViewAction::ToggleFile {
                                rel_path: group.rel_path.clone(),
                            };
                        }

                        if group.collapsed {
                            continue;
                        }

                        for m in &group.matches {
                            let snippet = m.line_text.trim();
                            let (_, m_resp) = ui.key(m.match_id, |ui| {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h(20)
                                        .pl(24)
                                        .pr(4)
                                        .gap(4)
                                        .items_center()
                                        .justify_between(),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .gap(4)
                                            .items_center()
                                            .overflow_hidden(),
                                    )
                                    .children(|ui| {
                                        ui.text(format_args!("{}: {snippet}", m.line + 1))
                                            .mono()
                                            .text_size(11)
                                            .truncate()
                                            .w_fill()
                                            .text_color(fg);
                                    });
                                    let (_, dm_r) = ui
                                        .container(Style::row().size(16, 16).rounded(3).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui, icons, font_kinds, "close", "×", 10.0, muted,
                                            );
                                        });
                                    if dm_r.clicked() {
                                        action = SearchViewAction::DismissMatch {
                                            rel_path: m.rel_path.clone(),
                                            match_id: m.match_id,
                                        };
                                    }
                                })
                            });
                            if m_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if m_resp.clicked() && action == SearchViewAction::None {
                                action = SearchViewAction::OpenMatch {
                                    rel_path: m.rel_path.clone(),
                                    line: m.line,
                                    byte_col: m.byte_col,
                                    match_len: m.match_len,
                                };
                            }
                        }
                    }
                });
            });
        });

        self.input_focused = any_focused;
        action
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
