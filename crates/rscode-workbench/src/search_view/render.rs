//! Pure-CPU Vanilla `Code - OSS 1.151.1` Global Search & Replace sidebar renderer.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/search/browser/searchView.ts`.

use std::collections::HashMap;

use cpui::{CursorIcon, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

use super::{SearchViewAction, SearchViewState};

impl SearchViewState {
    /// Renders the Search sidebar viewlet matching Vanilla `Code - OSS 1.151.1` layout with
    /// zero steady-frame heap allocations when idle.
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
        let active_toggle_bg = to_cpui_color(colors.activity_bar_active_border).alpha(0.28);
        let active_toggle_border = to_cpui_color(colors.activity_bar_active_border);
        let err_color = to_cpui_color(colors.editor_error_fg);
        let badge_bg = to_cpui_color(colors.list_active_selection_bg);
        let match_hl_bg = to_cpui_color(colors.editor_find_match_highlight_bg);
        let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);

        let mut action = SearchViewAction::None;
        let mut any_focused = false;

        ui.column().fill().gap(5).children(|ui| {
            ui.column().w_fill().px(12).pt(8).gap(5).children(|ui| {
                // Top composite block: left 2-row-spanning collapse chevron + stacked Search / Replace inputs.
            ui.container(Style::row().w_fill().gap(4).items_stretch())
                .children(|ui| {
                    let (_, rep_toggle) = ui
                        .container(Style::column().w(16).h_fill().rounded(3).center())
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

                    ui.column().w_fill().gap(4).children(|ui| {
                        // Row 1: Search input box with embedded `Aa` / `ab` / `.*` on right edge.
                        let focus_query = self.focus_query_pending;
                        self.focus_query_pending = false;
                        let query_opts = [
                            crate::vsc_ui::VscInputOptionToggle::codicon(
                                "case-sensitive",
                                "Aa",
                                "Match Case",
                                self.case_sensitive,
                            ),
                            crate::vsc_ui::VscInputOptionToggle::codicon(
                                "whole-word",
                                "ab",
                                "Match Whole Word",
                                self.whole_word,
                            ),
                            crate::vsc_ui::VscInputOptionToggle::codicon(
                                "regex",
                                ".*",
                                "Use Regular Expression",
                                self.is_regex,
                            ),
                        ];
                        let q_out = crate::vsc_ui::VscTextInput::show_with_options(
                            ui,
                            &mut self.query,
                            "Search",
                            0.0,
                            focus_query,
                            &query_opts,
                        );
                        if let Some(opt_idx) = q_out.toggled_option {
                            match opt_idx {
                                0 => self.case_sensitive = !self.case_sensitive,
                                1 => self.whole_word = !self.whole_word,
                                2 => self.is_regex = !self.is_regex,
                                _ => {}
                            }
                            action = SearchViewAction::QueryChanged;
                        }
                        if q_out.response.focused() {
                            any_focused = true;
                        }
                        if q_out.response.changed() {
                            action = SearchViewAction::QueryChanged;
                        }

                        // Row 2 (when expanded): Replace box with embedded `AB` + external `Replace All` icon.
                        if self.replace_expanded {
                            ui.row().w_fill().gap(4).items_center().children(|ui| {
                                let focus_rep = self.focus_replace_pending;
                                self.focus_replace_pending = false;
                                let rep_opts = [crate::vsc_ui::VscInputOptionToggle::codicon(
                                    "preserve-case",
                                    "AB",
                                    "Preserve Case",
                                    self.preserve_case,
                                )];
                                let r_out = crate::vsc_ui::VscTextInput::show_with_options(
                                    ui,
                                    &mut self.replace_text,
                                    "Replace",
                                    0.0,
                                    focus_rep,
                                    &rep_opts,
                                );
                                if r_out.toggled_option == Some(0) {
                                    self.preserve_case = !self.preserve_case;
                                }
                                if r_out.response.focused() {
                                    any_focused = true;
                                }

                                let (_, rep_all_r) = ui
                                    .container(Style::row().size(24, 24).rounded(4).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui,
                                            icons,
                                            font_kinds,
                                            "replace-all",
                                            "⇄",
                                            13.0,
                                            fg,
                                        );
                                    });
                                if rep_all_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if rep_all_r.clicked() {
                                    action = SearchViewAction::ReplaceAll;
                                }
                            });
                        }
                    });
                });

            // Summary + `...` (`Toggle Search Details`) row.
            ui.row()
                .w_fill()
                .pl(20)
                .items_center()
                .justify_between()
                .children(|ui| {
                    if let Some(err) = &self.error {
                        ui.text(err.as_str())
                            .text_size(11)
                            .truncate()
                            .text_color(err_color);
                    } else if let Some(status) = &self.status_message {
                        ui.text(status.as_str())
                            .text_size(11)
                            .truncate()
                            .text_color(muted);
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
                    } else {
                        ui.container(Style::row().w(1)).children(|_| {});
                    }

                    let (_, filt_r) = ui
                        .container(
                            Style::row()
                                .size(22, 18)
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

            // Collapsible Search Details drawer (`files to include` & `files to exclude`).
            if self.filters_expanded {
                ui.column().w_fill().pl(20).gap(4).children(|ui| {
                    ui.text("files to include").text_size(11).text_color(muted);
                    let open_only = self.only_open_editors;
                    let mut toggle_open_only = false;
                    let inc_r = crate::vsc_ui::VscTextInput::show_with_trailing(
                        ui,
                        &mut self.include_globs,
                        "e.g. *.rs, src/**",
                        0.0,
                        false,
                        |ui, _| {
                            let (_, book_r) = ui
                                .container(
                                    Style::row()
                                        .size(20, 20)
                                        .rounded(3)
                                        .center()
                                        .bg(if open_only {
                                            active_toggle_bg
                                        } else {
                                            transparent()
                                        })
                                        .border(
                                            1,
                                            if open_only {
                                                active_toggle_border
                                            } else {
                                                transparent()
                                            },
                                        ),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        "book",
                                        "▤",
                                        11.0,
                                        if open_only { fg } else { muted },
                                    );
                                });
                            if book_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if book_r.clicked() {
                                toggle_open_only = true;
                            }
                        },
                    )
                    .response;
                    if inc_r.focused() {
                        any_focused = true;
                    }
                    if inc_r.changed() || toggle_open_only {
                        if toggle_open_only {
                            self.only_open_editors = !self.only_open_editors;
                        }
                        action = SearchViewAction::QueryChanged;
                    }

                    ui.text("files to exclude").text_size(11).text_color(muted);
                    let use_exc = self.use_exclude_settings;
                    let mut toggle_exc = false;
                    let exc_r = crate::vsc_ui::VscTextInput::show_with_trailing(
                        ui,
                        &mut self.exclude_globs,
                        "e.g. target/**",
                        0.0,
                        false,
                        |ui, _| {
                            let (_, ign_r) = ui
                                .container(
                                    Style::row()
                                        .size(20, 20)
                                        .rounded(3)
                                        .center()
                                        .bg(if use_exc {
                                            active_toggle_bg
                                        } else {
                                            transparent()
                                        })
                                        .border(
                                            1,
                                            if use_exc {
                                                active_toggle_border
                                            } else {
                                                transparent()
                                            },
                                        ),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        "exclude",
                                        "⊘",
                                        11.0,
                                        if use_exc { fg } else { muted },
                                    );
                                });
                            if ign_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if ign_r.clicked() {
                                toggle_exc = true;
                            }
                        },
                    )
                    .response;
                    if exc_r.focused() {
                        any_focused = true;
                    }
                    if exc_r.changed() || toggle_exc {
                        if toggle_exc {
                            self.use_exclude_settings = !self.use_exclude_settings;
                        }
                        action = SearchViewAction::QueryChanged;
                    }
                });
            }

            });

            // Scrolled grouped result tree (`VscScrollArea` stays 0px flush; inner list is 4px inset).
            let groups = self.results.groups();
            let prev_hovered = self.hovered_match_id;
            let mut next_hovered: Option<u64> = None;
            let mut focused_row_key = self.focused_row_key;
            let view_as_tree = self.view_as_tree;
            crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                ui.column().w_fill().px(4).children(|ui| {
                    for (g_idx, group) in groups.iter().enumerate() {
                        let file_name = group
                            .rel_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file");
                        let parent_dir = group
                            .rel_path
                            .parent()
                            .and_then(|p| p.to_str())
                            .filter(|s| !s.is_empty());
                        let tree_indent = if view_as_tree {
                            group.rel_path.components().count().saturating_sub(1) as f32 * 10.0
                        } else {
                            0.0
                        };
                        let lang = LanguageId::from_path(&group.rel_path);
                        let icon = file_icon_for_path(icons, &group.rel_path, lang);
                        let file_row_key = 500_000_u64 + g_idx as u64;
                        let is_file_focused = focused_row_key == Some(file_row_key);
                        let file_visual = crate::focus_zone::row_visual_state(
                            crate::focus_zone::FocusZone::Search,
                            is_file_focused,
                            is_file_focused,
                            crate::focus_zone::ContextMenuTarget::SearchRow(file_row_key),
                        );
                        let (file_bg, file_border) = match file_visual {
                            crate::focus_zone::RowVisualState::ActiveFocused => {
                                (list_colors.active_selection_bg, list_colors.focus_border)
                            }
                            crate::focus_zone::RowVisualState::InactiveBlurred => {
                                (list_colors.inactive_selection_bg, transparent())
                            }
                            crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
                        };

                        let show_file_actions = prev_hovered == Some(file_row_key);
                        let (_, file_resp) = ui.key(g_idx, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .pl(4.0 + tree_indent)
                                    .pr(4)
                                    .gap(4)
                                    .rounded(list_colors.row_radius)
                                    .border(1, file_border)
                                    .bg(file_bg)
                                    .items_center()
                                    .justify_between(),
                            )
                            .hover(|s| {
                                if file_visual == crate::focus_zone::RowVisualState::None {
                                    s.bg(hover_bg)
                                } else {
                                    s
                                }
                            })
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
                                    if let Some(badge) = self.multi_root_labels.get(&group.rel_path) {
                                        ui.text(badge.as_str())
                                            .text_sm()
                                            .truncate()
                                            .w_fill()
                                            .text_color(fg);
                                    } else {
                                        ui.text(file_name)
                                            .text_sm()
                                            .truncate()
                                            .text_color(fg);
                                        if !view_as_tree
                                            && let Some(dir) = parent_dir
                                        {
                                            ui.text(dir)
                                                .text_size(11)
                                                .truncate()
                                                .w_fill()
                                                .text_color(muted);
                                        }
                                    }
                                });
                                ui.row().gap(3).items_center().children(|ui| {
                                    if show_file_actions {
                                        if self.replace_expanded {
                                            let (_, rep_file_r) = ui
                                                .container(Style::row().size(16, 16).rounded(3).center())
                                                .hover(|s| s.bg(hover_bg))
                                                .children_with_response(|ui| {
                                                    render_codicon(
                                                        ui,
                                                        icons,
                                                        font_kinds,
                                                        "replace-all",
                                                        "⇄",
                                                        10.0,
                                                        muted,
                                                    );
                                                });
                                            if rep_file_r.hovered() {
                                                next_hovered = Some(file_row_key);
                                                ui.set_cursor(CursorIcon::Pointer);
                                            }
                                            if rep_file_r.clicked() {
                                                action = SearchViewAction::ReplaceFile {
                                                    rel_path: group.rel_path.clone(),
                                                };
                                            }
                                        }
                                        let (_, dismiss_r) = ui
                                            .container(Style::row().size(16, 16).rounded(3).center())
                                            .hover(|s| s.bg(hover_bg))
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui, icons, font_kinds, "close", "×", 11.0, muted,
                                                );
                                            });
                                        if dismiss_r.hovered() {
                                            next_hovered = Some(file_row_key);
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if dismiss_r.clicked() {
                                            action = SearchViewAction::DismissFile {
                                                rel_path: group.rel_path.clone(),
                                            };
                                        }
                                    }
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
                                });
                            })
                        });
                        if file_resp.hovered() {
                            next_hovered = Some(file_row_key);
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if file_resp.clicked() && action == SearchViewAction::None {
                            focused_row_key = Some(file_row_key);
                            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Search);
                            action = SearchViewAction::ToggleFile {
                                rel_path: group.rel_path.clone(),
                            };
                        }

                        if group.collapsed {
                            continue;
                        }

                        for m in &group.matches {
                            let match_row_key = 1_000_000_u64 + m.match_id;
                            let is_match_focused = focused_row_key == Some(match_row_key);
                            let match_visual = crate::focus_zone::row_visual_state(
                                crate::focus_zone::FocusZone::Search,
                                is_match_focused,
                                is_match_focused,
                                crate::focus_zone::ContextMenuTarget::SearchRow(match_row_key),
                            );
                            let (match_bg, match_border) = match match_visual {
                                crate::focus_zone::RowVisualState::ActiveFocused => {
                                    (list_colors.active_selection_bg, list_colors.focus_border)
                                }
                                crate::focus_zone::RowVisualState::InactiveBlurred => {
                                    (list_colors.inactive_selection_bg, transparent())
                                }
                                crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
                            };
                            let (before, hit, after) = split_match_snippet(
                                m.line_text.as_str(),
                                m.byte_col,
                                m.match_len,
                            );
                            let show_dismiss = prev_hovered == Some(m.match_id);
                            let (_, m_resp) = ui.key(m.match_id, |ui| {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h(22)
                                        .pl(20.0 + tree_indent)
                                        .pr(4)
                                        .gap(4)
                                        .rounded(list_colors.row_radius)
                                        .border(1, match_border)
                                        .bg(match_bg)
                                        .items_center()
                                        .justify_between(),
                                )
                                .hover(|s| {
                                    if match_visual == crate::focus_zone::RowVisualState::None {
                                        s.bg(hover_bg)
                                    } else {
                                        s
                                    }
                                })
                                .children_with_response(|ui| {
                                    // Proportional UI font, NO line-number prefix, `findMatchHighlightBackground` highlight.
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .items_center()
                                            .overflow_hidden(),
                                    )
                                    .children(|ui| {
                                        if !before.is_empty() {
                                            ui.text(before)
                                                .text_size(12)
                                                .text_color(muted);
                                        }
                                        if !hit.is_empty() {
                                            ui.container(
                                                Style::row()
                                                    .rounded(2)
                                                    .bg(match_hl_bg)
                                                    .items_center(),
                                            )
                                            .children(|ui| {
                                                ui.text(hit)
                                                    .text_size(12)
                                                    .text_color(fg);
                                            });
                                        }
                                        if !after.is_empty() {
                                            ui.text(after)
                                                .text_size(12)
                                                .truncate()
                                                .w_fill()
                                                .text_color(muted);
                                        }
                                    });
                                    // Hover-only `×` dismiss icon.
                                    if show_dismiss {
                                        let (_, dm_r) = ui
                                            .container(Style::row().size(16, 16).rounded(3).center())
                                            .hover(|s| s.bg(hover_bg))
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui, icons, font_kinds, "close", "×", 10.0, muted,
                                                );
                                            });
                                        if dm_r.hovered() {
                                            next_hovered = Some(m.match_id);
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if dm_r.clicked() {
                                            action = SearchViewAction::DismissMatch {
                                                rel_path: m.rel_path.clone(),
                                                match_id: m.match_id,
                                            };
                                        }
                                    }
                                })
                            });
                            if m_resp.hovered() {
                                next_hovered = Some(m.match_id);
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if m_resp.clicked() && action == SearchViewAction::None {
                                focused_row_key = Some(match_row_key);
                                crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Search);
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
            self.focused_row_key = focused_row_key;
            if next_hovered != prev_hovered {
                self.hovered_match_id = next_hovered;
                ui.request_repaint();
            }
        });

        self.input_focused = any_focused;
        action
    }
}

/// Safely slices a match line into `(before, matched, after)` trimming leading whitespace
/// while preserving UTF-8 char boundaries for `findMatchHighlightBackground` rendering.
fn split_match_snippet(line_text: &str, byte_col: usize, match_len: usize) -> (&str, &str, &str) {
    let trimmed_start = line_text.len() - line_text.trim_start().len();
    let trimmed = line_text[trimmed_start..].trim_end();
    let rel_start = byte_col.saturating_sub(trimmed_start);
    let rel_end = rel_start.saturating_add(match_len).min(trimmed.len());
    if rel_start <= trimmed.len()
        && rel_end <= trimmed.len()
        && trimmed.is_char_boundary(rel_start)
        && trimmed.is_char_boundary(rel_end)
    {
        (
            &trimmed[..rel_start],
            &trimmed[rel_start..rel_end],
            &trimmed[rel_end..],
        )
    } else {
        (trimmed, "", "")
    }
}
