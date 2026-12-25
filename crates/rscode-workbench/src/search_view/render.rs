//! Pure-CPU Vanilla `Code - OSS 1.151.1` Global Search & Replace sidebar renderer.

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

        let mut action = SearchViewAction::None;
        let mut any_focused = false;

        ui.column().fill().px(8).gap(5).children(|ui| {
            // Right-side Search header toolbar (`refresh`, `clear-all`, `new-file`, `list-tree`, `collapse-all`).
            ui.row()
                .w_fill()
                .h(22)
                .items_center()
                .justify_end()
                .gap(2)
                .children(|ui| {
                    for (icon, fallback) in [
                        ("refresh", "↻"),
                        ("clear-all", "✕"),
                        ("new-file", "+"),
                        ("list-tree", "☰"),
                        ("collapse-all", "⊟"),
                    ] {
                        let (_, tb_r) = ui
                            .container(Style::row().size(22, 22).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, icon, fallback, 13.0, muted);
                            });
                        if tb_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if tb_r.clicked() && icon == "refresh" && !self.query.is_empty() {
                            action = SearchViewAction::QueryChanged;
                        } else if tb_r.clicked() && icon == "clear-all" {
                            self.query.clear();
                            self.replace_text.clear();
                            action = SearchViewAction::QueryChanged;
                        }
                    }
                });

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
                            crate::vsc_ui::VscInputOptionToggle::new(
                                "Aa",
                                "Match Case",
                                self.case_sensitive,
                            ),
                            crate::vsc_ui::VscInputOptionToggle::new(
                                "ab",
                                "Match Whole Word",
                                self.whole_word,
                            ),
                            crate::vsc_ui::VscInputOptionToggle::new(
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
                                let rep_opts = [crate::vsc_ui::VscInputOptionToggle::new(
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
                    let inc_r = crate::vsc_ui::VscTextInput::show(
                        ui,
                        &mut self.include_globs,
                        "e.g. *.rs, src/**",
                        0.0,
                        false,
                    )
                    .response;
                    if inc_r.focused() {
                        any_focused = true;
                    }
                    if inc_r.changed() {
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
                                        "settings-gear",
                                        "⚙",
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

            // Scrolled grouped result tree.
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
                                            .w_fill()
                                            .text_color(fg);
                                    }
                                });
                                ui.row().gap(3).items_center().children(|ui| {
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
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if dismiss_r.clicked() {
                                        action = SearchViewAction::DismissFile {
                                            rel_path: group.rel_path.clone(),
                                        };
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
                                    if dm_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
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
