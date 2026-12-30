//! Pure-CPU Vanilla `Code - OSS 1.151.1` Global Search & Replace sidebar renderer.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/search/browser/media/searchview.css`
//! - `src/vs/workbench/contrib/search/browser/searchWidget.ts`

use std::collections::HashMap;

use cpui::{CursorIcon, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::vsc_ui::{VscInputOptionToggle, VscTextInput};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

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
        self.render_with_keymap(ui, theme, icons, icon_bitmaps, font_kinds, None)
    }

    pub(crate) fn render_with_keymap(
        &mut self,
        ui: &mut Ui<'_>,
        theme: &ThemePackage,
        icons: &VsCodeIconTheme,
        icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
        font_kinds: WorkbenchFontKinds,
        keymap: Option<&rscode_workspace::KeychordMachine>,
    ) -> SearchViewAction {
        let colors = &theme.colors;
        let modern = crate::vsc_ui::VscPalette::current().modern_ui;
        let fg = to_cpui_color(colors.side_bar_fg);
        let muted = to_cpui_color(colors.tab_inactive_fg);
        let hover_bg = to_cpui_color(colors.list_hover_bg);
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
                    // Use the full 18px input inset as the hit area for the 16px toggle.
                    ui.container(Style::row().w_fill().items_stretch())
                        .children(|ui| {
                            let (_, rep_toggle) = ui
                                .container(Style::column().w(18).pr(2).h_fill().rounded(4).center())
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
                            crate::vsc_ui::action::bind(ui, &rep_toggle, "", "Toggle Replace");
                            if rep_toggle.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if crate::vsc_ui::action::button(ui, &rep_toggle, "search.filter", true) {
                                self.replace_expanded = !self.replace_expanded;
                            }

                            // `searchview.css:89`: `replace-container { margin-top: 6px; }`
                            ui.column().w_fill().gap(6).children(|ui| {
                                let focus_query = self.focus_query_pending;
                                self.focus_query_pending = false;
                                let query_opts = [
                                    VscInputOptionToggle::codicon(
                                        "case-sensitive",
                                        "Aa",
                                        "Match Case",
                                        self.case_sensitive,
                                    ),
                                    VscInputOptionToggle::codicon(
                                        "whole-word",
                                        "ab",
                                        "Match Whole Word",
                                        self.whole_word,
                                    ),
                                    VscInputOptionToggle::codicon(
                                        "regex",
                                        ".*",
                                        "Use Regular Expression",
                                        self.is_regex,
                                    ),
                                ];
                                let q_out = VscTextInput::show_with_options(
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
                                        let rep_opts = [VscInputOptionToggle::codicon(
                                            "preserve-case",
                                            "AB",
                                            "Preserve Case",
                                            self.preserve_case,
                                        )];
                                        let r_out = VscTextInput::show_with_options(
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

                                        // searchview.css:113 centers the 22px action in a 25px bar
                                        // beside a 26px input. Classic reserves a 20px slot.
                                        let rep_all_fg = if self.query.is_empty()
                                            || self.results.total_matches() == 0
                                        {
                                            to_cpui_color(colors.disabled_fg)
                                        } else {
                                            to_cpui_color(colors.icon_fg)
                                        };
                                        let (_, rep_all_r) = ui
                                            .container(Style::row().size(22, 22)
                                                .mr(if modern { 0 } else { -2 }).mb(1).rounded(4).center())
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
                                        let enabled = !self.query.is_empty() && self.results.total_matches() > 0;
                                        crate::vsc_ui::action::bind(ui, &rep_all_r, "search.action.replaceAll",
                                            if enabled { "Replace All" } else { "Replace All (Submit Search to Enable)" });
                                        if rep_all_r.hovered() && enabled {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if crate::vsc_ui::action::button(ui, &rep_all_r, "search.filter", enabled) {
                                            action = SearchViewAction::ReplaceAll;
                                        }
                                    });
                                }
                            });
                        });

                    let mut focus_include = false;
                    // `searchview.css:118-132`: right-aligned `25x16` `codicon-ellipsis` toggle.
                    ui.row()
                        .w_fill()
                        // 1em min-height, 6px container padding and -5px message margin.
                        .h(if self.filters_expanded { 18 + 4 } else { 13 + 6 - 5 })
                        .pl(18)
                        .items_center()
                        .justify_end()
                        .children(|ui| {
                            if self.filters_expanded {
                                ui.row().w_fill().pt(4).items_center().children(|ui| {
                                    ui.text("files to include").text_size(11).text_color(fg);
                                });
                            }
                            let (_, filt_r) = ui
                                .container(
                                    Style::row()
                                        .absolute().top(0).right(-2.0).size(25, 16)
                                        .rounded(3)
                                        .center()
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui, icons, font_kinds, "ellipsis", "…",
                                        16.0, crate::vsc_ui::codicon_ink(fg),
                                    );
                                });
                            crate::vsc_ui::action::bind(
                                ui,
                                &filt_r,
                                "workbench.action.search.toggleQueryDetails",
                                "Toggle Search Details",
                            );
                            if filt_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if crate::vsc_ui::action::button(ui, &filt_r, "search.filter", true) {
                                self.filters_expanded = !self.filters_expanded;
                                focus_include = self.filters_expanded;
                                self.focus_query_pending = !self.filters_expanded;
                            }
                        });

                    // Absolute .more shares the first h4 line. searchview.css adds 4px
                    // below the last field and 6px before the -5px messages margin.
                    if self.filters_expanded {
                        ui.column().w_fill().pl(18).pb(4 + 6 - 5).children(|ui| {
                            for (value, placeholder, icon, fallback, tip, active, include) in [
                                (&mut self.include_globs, "e.g. *.ts, src/**/include",
                                 "book", "▤", "Search only in Open Editors", &mut self.only_open_editors, true),
                                (&mut self.exclude_globs, "e.g. *.ts, src/**/exclude",
                                 "exclude", "⊘", "Use Exclude Settings and Ignore Files", &mut self.use_exclude_settings, false),
                            ] {
                                // style.css inherits the workbench's 1.4em (18px) line height.
                                if !include {
                                    ui.row().h(18 + 4).pt(4).items_center().children(|ui| {
                                        ui.text("files to exclude").text_size(11).text_color(fg);
                                    });
                                }
                                let input = VscTextInput::show_with_options(
                                    ui, value, placeholder, 0.0, include && focus_include,
                                    &[VscInputOptionToggle::codicon(icon, fallback, tip, *active)],
                                );
                                any_focused |= input.response.focused();
                                if input.toggled_option.is_some() {
                                    *active = !*active;
                                    ui.focus(&input.response);
                                }
                                if input.response.changed() || input.toggled_option.is_some() {
                                    action = SearchViewAction::QueryChanged;
                                }
                            }
                        });
                    }

                    // Summary line (`searchview.css:168`: `padding: 0 22px 8px`).
                    ui.row().w_fill().pl(20).pb(8).min_h(18 + 8).items_center().children(|ui| {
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
                            // searchView.ts:2125-2162 presents the count and action as one inline message.
                            let mut buf = [0; 64];
                            let label = result_count(&mut buf, matches, files);
                            let font = crate::layout::sidebar_font(ui, info_fg);
                            // Include the trailing space in layout and keep long counts clear of the link.
                            let width = crate::vsc_ui::floating_menu::text_width(ui, label)
                                .max(ui.font_system().measure(font, label.trim_end()).ceil());
                            ui.text(label).w(width).font(font.kind).font_weight(font.weight)
                                .letter_spacing(font.letter_spacing)
                                .text_size(font.size).text_color(info_fg);
                            if files > 0 {
                                ui.text("Open in editor").font(font.kind)
                                    .letter_spacing(font.letter_spacing)
                                    .text_size(font.size).text_color(link_fg);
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
                keymap,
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

// searchView.ts:2255-2264. Two 64-bit counts plus the longest labels fit on the stack.
fn result_count(buf: &mut [u8; 64], matches: usize, files: usize) -> &str {
    use std::io::Write;
    let results = if matches == 1 { "result" } else { "results" };
    let unit = if files == 1 { "file" } else { "files" };
    let mut out = std::io::Cursor::new(buf.as_mut_slice());
    let separator = if files > 0 { " - " } else { "" };
    write!(out, "{matches} {results} in {files} {unit}{separator}").expect("fixed-size search summary");
    let len = out.position() as usize;
    std::str::from_utf8(&buf[..len]).expect("ASCII counts")
}

#[test]
fn result_count_pluralizes_independently_and_fits_maximum_counts() {
    let mut buf = [0; 64];
    assert_eq!(result_count(&mut buf, 1, 1), "1 result in 1 file - ");
    assert_eq!(result_count(&mut buf, 2, 1), "2 results in 1 file - ");
    assert_eq!(result_count(&mut buf, 0, 0), "0 results in 0 files");
    assert!(result_count(&mut buf, usize::MAX, usize::MAX).ends_with(" files - "));
}
