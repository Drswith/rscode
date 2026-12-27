//! Pure-CPU Vanilla `Code - OSS 1.151.1` Global Search & Replace sidebar renderer.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/search/browser/media/searchview.css`
//! - `src/vs/workbench/contrib/search/browser/searchWidget.ts`

use std::collections::HashMap;

use cpui::{CursorIcon, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

use super::results::render_search_results;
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
        let modern = crate::vsc_ui::VscPalette::current().modern_ui;
        let fg = to_cpui_color(colors.side_bar_fg);
        let muted = to_cpui_color(colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(colors.list_hover_bg);
        let active_toggle_bg = to_cpui_color(colors.activity_bar_active_border).alpha(0.28);
        let active_toggle_border = to_cpui_color(colors.activity_bar_active_border);
        let link_fg = to_cpui_color(colors.text_link_fg);
        // searchColors.ts: search.resultsInfoForeground.
        let info_fg = to_cpui_color(colors.foreground);
        let info_fg = if theme.is_dark { info_fg.alpha(0.65) } else { info_fg };
        let err_color = to_cpui_color(colors.editor_error_fg);
        let match_hl_bg = to_cpui_color(colors.editor_find_match_highlight_bg);

        self.query_rect = None;
        self.replace_rect = None;
        let mut action = SearchViewAction::None;
        let mut any_focused = false;

        ui.column().fill().children(|ui| {
            // `searchview.css:19-23`: `margin: 0px 12px 0 2px; padding-top: 6px; padding-bottom: 6px;`
            ui.column()
                .w_fill()
                .pl(if modern { 3 } else { 2 })
                .pr(if modern { 9 } else { 12 })
                .pt(if modern { 7 } else { 6 })
                .gap(0)
                .children(|ui| {
                    // Top composite block: left `16px` full-height `.toggle-replace-button` chevron + stacked inputs.
                    ui.container(Style::row().w_fill().gap(2).items_stretch())
                        .children(|ui| {
                            let (_, rep_toggle) = ui
                                .container(Style::column().w(16).h_fill().rounded(4).center())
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
                                        16.0,
                                        fg,
                                    );
                                });
                            if rep_toggle.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if rep_toggle.clicked() {
                                self.replace_expanded = !self.replace_expanded;
                            }

                            // `searchview.css:89`: `replace-container { margin-top: 6px; }`
                            ui.column().w_fill().gap(6).children(|ui| {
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
                                self.query_rect = Some(q_out.outer_rect);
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

                                if self.replace_expanded {
                                    // searchWidget.ts setWidth reserves 28px for the action bar.
                                    ui.row().w_fill().gap(4).pr(if modern { 2 } else { 0 }).items_center().children(|ui| {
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
                                        self.replace_rect = Some(r_out.outer_rect);
                                        if r_out.toggled_option == Some(0) {
                                            self.preserve_case = !self.preserve_case;
                                        }
                                        if r_out.response.focused() {
                                            any_focused = true;
                                        }

                                        // Outer `22x22` `codicon-replace-all` icon button (`searchview.css:113`).
                                        let rep_all_fg = if self.query.is_empty()
                                            || self.results.total_matches() == 0
                                        {
                                            to_cpui_color(colors.disabled_fg)
                                        } else {
                                            to_cpui_color(colors.icon_fg)
                                        };
                                        let (_, rep_all_r) = ui
                                            .container(Style::row().size(if modern { 22 } else { 20 }, 22).rounded(4).center())
                                            .hover(|s| s.bg(hover_bg))
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui,
                                                    icons,
                                                    font_kinds,
                                                    "replace-all",
                                                    "⇄",
                                                    16.0,
                                                    rep_all_fg,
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

                    // `searchview.css:118-132`: right-aligned `25x16` `codicon-ellipsis` toggle.
                    ui.row()
                        .w_fill()
                        // 1em min-height, 6px container padding and -5px message margin.
                        .h(if modern { 13 + 6 - 5 } else { 16 })
                        .pl(18)
                        .items_center()
                        .justify_end()
                        .children(|ui| {
                            let (_, filt_r) = ui
                                .container(
                                    Style::row()
                                        .absolute().top(0).right(-2.0).size(25, 16)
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
                                    render_codicon(
                                        ui, icons, font_kinds, "ellipsis", "…",
                                        if modern { 14.0 } else { 16.0 }, fg,
                                    );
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
                        ui.column().w_fill().pl(18).gap(4).children(|ui| {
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

                    // Summary line (`searchview.css:168`: `padding: 0 22px 8px`).
                    ui.row().w_fill().pl(20).pb(8).min_h(if modern { 18 + 8 } else { 0 }).items_center().children(|ui| {
                        if let Some(err) = &self.error {
                            ui.text(err.as_str())
                                .text_size(13)
                                .truncate()
                                .text_color(err_color);
                        } else if let Some(status) = &self.status_message {
                            ui.text(status.as_str())
                                .text_size(13)
                                .truncate()
                                .text_color(info_fg);
                        } else if !self.query.is_empty() {
                            let matches = self.results.total_matches();
                            let files = self.results.total_files();
                            if self.is_searching() {
                                ui.text(format_args!(
                                    "Searching... {matches} results in {files} files"
                                ))
                                .text_size(13)
                                .text_color(info_fg);
                            } else {
                                let separator = match (matches, modern) {
                                    (0, _) => "",
                                    (_, true) => " -",
                                    (_, false) => " - ",
                                };
                                ui.text(format_args!("{matches} results in {files} files{separator}"))
                                    .text_size(13)
                                    .text_color(info_fg);
                                if matches > 0 {
                                    if modern {
                                        ui.container(Style::row().w(2));
                                    }
                                    ui.text("Open in editor").text_size(13).text_color(link_fg);
                                }
                            }
                        }
                    });
                });

            let res_act = render_search_results(
                self,
                ui,
                theme,
                icons,
                icon_bitmaps,
                font_kinds,
                fg,
                muted,
                hover_bg,
                match_hl_bg,
            );
            if res_act != SearchViewAction::None {
                action = res_act;
            }
        });

        self.input_focused = any_focused;
        action
    }
}
