//! Pure-CPU Vanilla `Code - OSS 1.151.1` sidebar view for `ActivityView::Extensions`
//! (`Cmd/Ctrl+Shift+X`, `DRS-322`, `ADR-0004` Decision G, `ADR-0009` Decision D, `ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/extensions/browser/media/extension.css`
//! - `src/vs/workbench/contrib/extensions/browser/media/extensionsViewlet.css`
//! - `src/vs/workbench/contrib/extensions/browser/media/extensionsWidgets.css`
//! - `src/vs/workbench/contrib/extensions/browser/extensionsList.ts`
//! - `src/vs/workbench/contrib/extensions/browser/extensionsViewlet.ts`
//!
//! Geometry matches live Electron `08_03_extensions_list_item_real_icon`:
//! - `.extensions-viewlet > .header`: `height: 41px`, `padding: 5px 12px 6px 20px`.
//! - `.extension-list-item`: `height: 72px`, `padding-left: 16px`, `flex row`.
//! - `.icon-container`: `width: 52px` (`36px` icon + `16px` right margin), `height: 72px`.
//! - `.extension-icon .icon`: `36×36`, `border-radius: 2px` (real off-thread `cpui::Bitmap`).

use cpui::{CursorIcon, Key, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::extensions::{ExtensionsAction, ExtensionsState};
use crate::vsc_ui::{VscPalette, VscTextInput, vsc_dropdown_menu};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

mod cards;
mod sections;
use sections::Section;
use cards::{EXTENSION_LIST_ROW_HEIGHT, render_installed_card, render_marketplace_card};
use crate::explorer::row::RowViewport;

/// Renders the Extensions sidebar panel and returns any user-triggered action.
pub fn render_extensions_sidebar(
    state: &mut ExtensionsState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ExtensionsAction {
    let pal = VscPalette::current();
    let modern = pal.modern_ui;
    let fg = to_cpui_color(theme.colors.side_bar_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let desc_fg = muted;
    let border = to_cpui_color(theme.colors.side_bar_border);
    let badge_bg = pal.badge_bg;
    let badge_fg = pal.badge_fg;
    let count_bg = pal.badge_bg;
    let count_fg = pal.badge_fg;
    let accent_bg = to_cpui_color(theme.colors.focus_border);
    let err_fg = to_cpui_color(theme.colors.editor_error_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let installed_label = if modern { "Installed" } else { "INSTALLED" };
    // extensionsViewlet.ts:263-290 registers separate Popular and Recommended views.
    let default_view = state.search_query.trim().is_empty();
    let recommended = default_view && !state.recommended_hidden;
    let popular_label = if modern { "Popular" } else { "POPULAR" };
    let header_h = if modern { crate::vsc_ui::PANE_HEADER_MODERN_HEIGHT } else { crate::vsc_ui::PANE_HEADER_HEIGHT };
    // paneview.css:25-35 uses border-box, including the divider in the header height.
    let divided_header_h = header_h - crate::vsc_ui::STROKE_THICKNESS;
    let list_pad_l = if modern { 5.0 } else { 0.0 };
    let list_pad_r = if modern { 6.0 } else { 1.0 };
    let search_header_h = if modern { 42.0 } else { 41.0 };
    let search_pl = if modern { 9.0 } else { 20.0 };
    let search_pr = if modern { 10.0 } else { 12.0 };
    let search_pt = 5.0;
    let search_pb = 6.0;
    let clear_disabled_alpha = if modern {
        if pal.is_dark { 0.53 } else { 0.40 }
    } else {
        0.66
    };
    let chevron_fg = if modern { muted } else { fg };
    let gear_fg = if modern { desc_fg } else { fg };

    let mut action = ExtensionsAction::None;
    let mut pending_toggle = None;
    // Keyboard activation focuses the search box. Wait for a pointer event over the new list.
    let pointer = ui.pointer();
    let pointer_action = ui.input().pressed || ui.input().scroll != 0.0;
    let hover_enabled = ui.local_mut("extensions.pointer", || None, |start| {
        if state.focus_search_pending {
            *start = pointer;
        } else if pointer_action || *start != pointer {
            *start = None;
        }
        start.is_none()
    });

    // Auto-trigger off-thread Open VSX `POPULAR` fetch once on first open with empty query
    // (strictly `open-vsx.org` only, never blocks `ui()`).
    if !state.popular_fetched
        && !state.searching
        && state.search_query.trim().is_empty()
        && state.marketplace_rows.is_empty()
    {
        state.popular_fetched = true;
        action = ExtensionsAction::Search(String::new());
    }

    let query = state.search_query.trim();
    let active_filter = query.starts_with('@');
    let has_filter = |token| contains_filter(query, token);
    let filter_installed_only = has_filter("@installed");
    let filter_enabled_only = has_filter("@enabled");
    let filter_disabled_only = has_filter("@disabled");
    let filter_themes_only = has_filter("@category:themes") || has_filter("@category:\"themes\"");
    let filter_builtin_only = has_filter("@builtin");
    let filter_popular = has_filter("@popular");

    ui.container(Style::column().fill().overflow_hidden())
        .children(|ui| {
            // `.extensions-viewlet > .header` (Modern synced to live Electron `08_03`, Classic to `extensionsViewlet.css`).
            ui.container(
                Style::column()
                    .w_fill()
                    .h(search_header_h)
                    .pl(search_pl)
                    .pr(search_pr)
                    .pt(search_pt)
                    .pb(search_pb)
                    .justify_between(),
            )
            .children(|ui| {
                let focus_search = state.focus_search_pending;
                state.focus_search_pending = false;
                let has_query = !state.search_query.is_empty();
                let mut clear_clicked = false;
                let mut selected_filter: Option<&'static str> = None;
                let resp = VscTextInput::show_with_trailing(
                    ui,
                    &mut state.search_query,
                    "Search Extensions in Marketplace",
                    0.0,
                    focus_search,
                    |ui, _| {
                        // Upstream `extensions-search-actions-container`: two flush `22×22` actions (`16px` codicon).
                        ui.row().gap(0.0).items_center().children(|ui| {
                            let (_, clr_r) = ui
                                .container(Style::row().size(22, 22).rounded(3).center())
                                .hover(|s| {
                                    if has_query {
                                        s.bg(hover_bg)
                                    } else {
                                        s
                                    }
                                })
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        "clear-all",
                                        "×",
                                        16.0,
                                        if has_query {
                                            fg
                                        } else {
                                            muted.alpha(clear_disabled_alpha)
                                        },
                                    );
                                });
                            if has_query {
                                crate::vsc_ui::action::bind(ui, &clr_r,
                                    "workbench.extensions.action.clearExtensionsSearchResults", "Clear Extensions Search Results");
                            }
                            if has_query && clr_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if crate::vsc_ui::action::button(ui, &clr_r, "extensions.filter", has_query) {
                                clear_clicked = true;
                            }

                            let (_, funnel_r) = ui
                                .container(
                                    Style::row()
                                        .size(22, 22)
                                        .rounded(3)
                                        .center()
                                        .bg(if active_filter {
                                            accent_bg.alpha(0.28)
                                        } else {
                                            transparent()
                                        }),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        "filter",
                                        "▽",
                                        16.0,
                                        if active_filter { fg } else { muted },
                                    );
                                });
                            crate::vsc_ui::action::bind(ui, &funnel_r, "", "Filter Extensions...");
                            crate::vsc_ui::action::button(ui, &funnel_r, "extensions.filter", true);
                            if funnel_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            // extensions.contribution.ts:1024–1257. Keep unsupported gallery
                            // capabilities disabled, as in the extension management menu.
                            let mut routes = [(0, ""); 6];
                            let chosen = vsc_dropdown_menu(ui, &funnel_r, |menu| {
                                menu.item("Featured").disabled(true);
                                routes[0] = (menu.item("Most Popular").checked(filter_popular).id(), "@popular");
                                menu.item("Recently Published").disabled(true);
                                menu.item("Recommended").disabled(true);
                                menu.separator();
                                menu.submenu("Category", |sub| {
                                    routes[1] = (sub.item("Themes").checked(filter_themes_only).id(), "@category:themes");
                                });
                                menu.separator();
                                routes[2] = (menu.item("Installed").checked(filter_installed_only).id(), "@installed");
                                menu.item("Updates").disabled(true);
                                routes[3] = (menu.item("Built-in").checked(filter_builtin_only).id(), "@builtin");
                                routes[4] = (menu.item("Enabled").checked(filter_enabled_only).id(), "@enabled");
                                routes[5] = (menu.item("Disabled").checked(filter_disabled_only).id(), "@disabled");
                                menu.item("Workspace Unsupported").disabled(true);
                                menu.separator();
                                menu.submenu("Sort By", |sub| {
                                    for label in ["Install Count", "Rating", "Name", "Published Date", "Updated Date"] {
                                        sub.item(label).disabled(true);
                                    }
                                });
                            });
                            if let Some(id) = chosen {
                                selected_filter = routes.into_iter().find(|r| r.0 == id).map(|r| r.1);
                            }
                        });
                    },
                )
                .response;
                if let Some(token) = selected_filter {
                    state.search_query = token.to_owned();
                    state.filter_menu_open = false;
                    if token == "@popular" {
                        state.popular_expanded = true;
                        action = ExtensionsAction::Search(String::new());
                    }
                } else if clear_clicked {
                    state.search_query.clear();
                    action = ExtensionsAction::Search(String::new());
                } else if resp.changed() || (resp.focused() && ui.take_key(Key::Enter)) {
                    let q = state.search_query.clone();
                    if !q.trim_start().starts_with('@') {
                        action = ExtensionsAction::Search(q);
                    }
                }

                // Fixed 2px progress-bar slot so list rows never shift vertically during user searches.
                // Silent empty-query Popular pre-fetch avoids flashing a progress bar on idle views.
                let loading_phase = (state.searching && !state.search_query.is_empty())
                    .then(|| crate::scm_view::ScmViewState::loading_bar_phase(ui.elapsed()));
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(2)
                        .overflow_hidden()
                        .bg(if loading_phase.is_some() {
                            hover_bg
                        } else {
                            transparent()
                        }),
                )
                .children(|ui| {
                    if let Some(phase) = loading_phase {
                        let left_pct = (phase * 100.0).min(70.0);
                        ui.container(
                            Style::row()
                                .absolute()
                                .left(left_pct * 2.6)
                                .top(0.0)
                                .w(72.0)
                                .h(2.0)
                                .bg(accent_bg),
                        )
                        .children(|_| {});
                    }
                });
            });

            if let Some(err) = &state.error_message {
                ui.container(Style::row().w_fill().pl(20.0).pr(9.0).py(4.0))
                    .children(|ui| {
                        ui.text(err.as_str())
                            .text_size(11)
                            .truncate()
                            .text_color(err_fg);
                    });
            } else if let Some(status) = &state.status_message {
                ui.container(Style::row().w_fill().pl(20.0).pr(9.0).py(4.0))
                    .children(|ui| {
                        ui.text(status.as_str())
                            .text_size(11)
                            .truncate()
                            .text_color(muted);
                    });
            }

            let show_installed = !filter_builtin_only && !filter_popular
                && (!default_view || !state.installed_hidden);
            let hover_bg = if !hover_enabled || crate::vsc_ui::floating_menu::active_menu_rect().is_some() {
                transparent()
            } else {
                hover_bg
            };
            let show_popular = (!default_view || state.installed.is_empty())
                && !filter_installed_only
                && !filter_enabled_only
                && !filter_disabled_only
                && !filter_themes_only
                && !filter_builtin_only;

            ui.container(Style::column().fill().overflow_hidden())
                .children(|ui| {
                    RowViewport::scroll(ui, "extensions.viewport", |ui, viewport| {
                        let mut top = 0.;
                        ui.column()
                            .w_fill()
                            .pl(list_pad_l)
                            .pr(list_pad_r)
                            .children(|ui| {
                                // Accordion 1: Installed
                                if show_installed {
                                    let visible_installed = state.installed.iter().filter(|rec| {
                                        !(filter_enabled_only && rec.disabled
                                            || filter_disabled_only && !rec.disabled
                                            || filter_themes_only && rec.theme_ids.is_empty())
                                    });
                                    let count = visible_installed.clone().count();

                                    let (clicked, toggle) = accordion_header(
                                        ui, Section::Installed,
                                        installed_label,
                                        count,
                                        state.installed_expanded,
                                        header_h,
                                        modern,
                                        icons,
                                        font_kinds,
                                        fg,
                                        chevron_fg,
                                        count_bg,
                                        count_fg, state,
                                    );
                                    pending_toggle = toggle;
                                    if clicked {
                                        state.installed_expanded = !state.installed_expanded;
                                    }

                                    top += header_h;
                                    if state.installed_expanded {
                                        if count == 0 && !default_view {
                                            ui.container(
                                                Style::row().w_fill().pl(20.0).pr(12.0).py(6.0),
                                            )
                                            .children(|ui| {
                                                ui.text("No extensions installed")
                                                    .text_size(11)
                                                    .text_color(muted);
                                            });
                                        } else {
                                            viewport.rows(ui, top, EXTENSION_LIST_ROW_HEIGHT, count, |ui, range| {
                                                for rec in visible_installed.skip(range.start).take(range.len()) {
                                                    // Reuse the normalized ExtensionId key across settled frames.
                                                    let (icon_bmp, description) = ui.local_mut(
                                                        "installed-extension-key", String::new, |key| {
                                                            key.clear();
                                                            key.push_str(&rec.pkg.id.publisher);
                                                            key.push('.');
                                                            key.push_str(&rec.pkg.id.name);
                                                            key.make_ascii_lowercase();
                                                            (state.icon_cache.get_list_icon(key),
                                                             state.descriptions.get(key.as_str()).map(String::as_str)
                                                                .unwrap_or(&rec.meta_line))
                                                        });
                                                    let row_action = ui.key((&rec.pkg.id.publisher, &rec.pkg.id.name), |ui| {
                                                        render_installed_card(
                                                            ui,
                                                            rec,
                                                            icon_bmp,
                                                            description,
                                                            icons,
                                                            font_kinds,
                                                            fg,
                                                            desc_fg,
                                                            muted,
                                                            gear_fg,
                                                            badge_bg,
                                                            badge_fg,
                                                            hover_bg,
                                                        )
                                                    });
                                                    if row_action != ExtensionsAction::None {
                                                        action = row_action;
                                                    }
                                                }
                                            });
                                            top += count as f32 * EXTENSION_LIST_ROW_HEIGHT;
                                        }
                                    }
                                }

                                // Inline Popular section when search hits are loaded.
                                if show_popular {
                                    ui.container(Style::row().w_fill().h(1).bg(border))
                                        .children(|_| {});
                                    let (clicked, toggle) = accordion_header(
                                        ui, Section::Popular,
                                        popular_label,
                                        state.marketplace_rows.len(),
                                        state.popular_expanded,
                                        divided_header_h,
                                        modern,
                                        icons,
                                        font_kinds,
                                        fg,
                                        chevron_fg,
                                        count_bg,
                                        count_fg, state,
                                    );
                                    pending_toggle = pending_toggle.or(toggle);
                                    if clicked {
                                        state.popular_expanded = !state.popular_expanded;
                                    }

                                    if state.popular_expanded {
                                        viewport.rows(ui, top + header_h, EXTENSION_LIST_ROW_HEIGHT, state.marketplace_rows.len(), |ui, range| {
                                            for row in &state.marketplace_rows[range] {
                                                let installed =
                                                    state.installed_keys.contains(&row.dir_key);
                                                let icon_bmp =
                                                    state.icon_cache.get_list_icon(&row.dir_key);
                                                let row_action = ui.key(&row.dir_key, |ui| {
                                                    render_marketplace_card(
                                                        ui,
                                                        row,
                                                        icon_bmp,
                                                        installed,
                                                        icons,
                                                        font_kinds,
                                                        fg,
                                                        desc_fg,
                                                        muted,
                                                        hover_bg,
                                                    )
                                                });
                                                if row_action != ExtensionsAction::None {
                                                    action = row_action;
                                                }
                                            }
                                        });
                                    }
                                }

                                if filter_builtin_only {
                                    ui.container(
                                        Style::row().w_fill().pl(20.0).pr(12.0).py(6.0),
                                    )
                                    .children(|ui| {
                                        ui.text(
                                            "Built-in themes & grammars are bundled in pure Rust.",
                                        )
                                        .text_size(11)
                                        .text_color(muted);
                                    });
                                }
                            });
                    });

                    // The flexible recommendations pane is outside the scroll clip.
                    if recommended {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .pl(list_pad_l)
                                .pr(list_pad_r),
                        )
                        .children(|ui| {
                            ui.container(Style::row().w_fill().h(1).bg(border))
                                .children(|_| {});
                            let (clicked, toggle) = accordion_header(
                                ui, Section::Recommended,
                                if modern { "Recommended" } else { "RECOMMENDED" },
                                0, state.recommended_expanded, divided_header_h,
                                modern, icons, font_kinds, fg, chevron_fg, count_bg, count_fg, state,
                            );
                            pending_toggle = pending_toggle.or(toggle);
                            if clicked {
                                state.recommended_expanded = !state.recommended_expanded;
                            }
                        });
                    }
                });
        });

    if let Some(section) = pending_toggle {
        state.toggle_section(section);
        ui.request_repaint();
    }
    action
}

#[allow(clippy::too_many_arguments)]
fn accordion_header(
    ui: &mut Ui<'_>,
    section: Section,
    title: &str,
    count: usize,
    expanded: bool,
    height: f32,
    modern: bool,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    muted: cpui::Color,
    count_bg: cpui::Color,
    count_fg: cpui::Color,
    state: &ExtensionsState,
) -> (bool, Option<Section>) {
    let radius = if modern { 4.0 } else { 0.0 };
    let pl = if modern { 6.0 } else { 2.0 };
    let pr = if modern { 5.0 } else { 11.0 };
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(height)
                .pl(pl)
                .pr(pr)
                .rounded(radius)
                .items_center()
                .justify_between(),
        )
        .children_with_response(|ui| {
            ui.row().gap(2.0).items_center().children(|ui| {
                render_codicon(
                    ui,
                    icons,
                    font_kinds,
                    if expanded {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    if expanded { "▾" } else { "▸" },
                    16.0,
                    muted,
                );
                ui.text(title)
                    .text_size(if modern { 12 } else { 11 })
                    .font_semibold()
                    .text_color(fg);
            });
            if section == Section::Popular && state.search_query.trim().is_empty() {
                return;
            }
            let badge_sz = if modern { 19.0 } else { 18.0 };
            let badge_px = if modern { 6.0 } else { 5.0 };
            ui.container(
                Style::row()
                    .min_w(badge_sz)
                    .h(badge_sz)
                    .px(badge_px)
                    .rounded(badge_sz * 0.5)
                    .bg(count_bg)
                    .center(),
            )
            .children(|ui| {
                ui.text(count).text_size(11).text_color(count_fg);
            });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    let mut routes = Vec::new();
    let toggle = crate::vsc_ui::vsc_context_menu(ui, &resp, |menu| {
        if state.search_query.trim().is_empty() {
            state.section_menu(menu, Some(section), &mut routes);
        }
    }).and_then(|id| routes.into_iter().find_map(|(i, s)| (i == id).then_some(s)));
    (resp.clicked(), toggle)
}

fn contains_filter(query: &str, token: &str) -> bool {
    query.split_ascii_whitespace().any(|s| s.eq_ignore_ascii_case(token))
}

#[test]
fn gallery_filters_match_whole_tokens() {
    assert!(contains_filter("  @POPULAR themes", "@popular"));
    assert!(!contains_filter("@installedExtra", "@installed"));
    assert!(contains_filter("rust @enabled", "@enabled"));
}
