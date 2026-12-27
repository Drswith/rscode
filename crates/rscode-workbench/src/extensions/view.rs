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

use cpui::{Bitmap, CursorIcon, Key, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_vsix::ExtensionId;

use crate::extensions::{
    ExtensionRecord, ExtensionsAction, ExtensionsState, LIST_ICON_SIZE, MarketplaceRow,
};
use crate::vsc_ui::{
    VscButton, VscPalette, VscScrollArea, VscTextInput, vsc_dropdown_menu,
};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

const FILTER_PRESETS: [(&str, &str); 5] = [
    ("@installed", "Installed"),
    ("@enabled", "Enabled"),
    ("@disabled", "Disabled"),
    ("@builtin", "Built-in"),
    ("@category:themes", "Category: Themes"),
];

/// Exact upstream `EXTENSION_LIST_ELEMENT_HEIGHT` from `extensionsList.ts`.
const EXTENSION_LIST_ROW_HEIGHT: f32 = 72.0;
/// Exact upstream `.extension-icon .icon` right margin from `extensionsWidgets.css`.
const EXTENSION_ICON_MARGIN_RIGHT: f32 = 16.0;
/// Exact upstream `.icon-container` width (`36px` icon + `16px` margin-right).
const EXTENSION_ICON_CONTAINER_WIDTH: f32 = LIST_ICON_SIZE as f32 + EXTENSION_ICON_MARGIN_RIGHT;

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
    let badge_bg = to_cpui_color(Rgba8::rgb(0x4D3A16));
    let badge_fg = to_cpui_color(Rgba8::rgb(0xF5C26B));
    let count_bg = pal.badge_bg;
    let count_fg = pal.badge_fg;
    let accent_bg = to_cpui_color(theme.colors.focus_border);
    let err_fg = to_cpui_color(theme.colors.editor_error_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let installed_label = if modern { "Installed" } else { "INSTALLED" };
    let popular_label = if modern { "Popular" } else { "POPULAR" };
    let header_h = if modern { 28.0 } else { 22.0 };
    let list_pad_l = if modern { 5.0 } else { 0.0 };
    let list_pad_r = if modern { 6.0 } else { 1.0 };
    let search_header_h = if modern { 42.0 } else { 41.0 };
    let search_pl = if modern { 9.0 } else { 20.0 };
    let search_pr = if modern { 10.0 } else { 12.0 };
    let search_pt = if modern { 6.0 } else { 5.0 };
    let search_pb = if modern { 5.0 } else { 6.0 };
    let clear_disabled_alpha = if modern {
        if pal.is_dark { 0.53 } else { 0.40 }
    } else {
        0.66
    };
    let chevron_fg = if modern { muted } else { fg };
    let gear_fg = if modern { desc_fg } else { fg };

    let mut action = ExtensionsAction::None;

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

    let query_lower = state.search_query.trim().to_ascii_lowercase();
    let filter_installed_only = query_lower.contains("@installed");
    let filter_enabled_only = query_lower.contains("@enabled");
    let filter_disabled_only = query_lower.contains("@disabled");
    let filter_themes_only = query_lower.contains("@category:themes");
    let filter_builtin_only = query_lower.contains("@builtin");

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
                    "Search Extensions in Open VSX",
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
                            if has_query && clr_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if has_query && clr_r.clicked() {
                                clear_clicked = true;
                            }

                            let active_filter = has_query && query_lower.starts_with('@');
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
                            if funnel_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            let mut routes = [(0_usize, ""); FILTER_PRESETS.len()];
                            let chosen = vsc_dropdown_menu(ui, &funnel_r, |menu| {
                                for (i, (token, label)) in FILTER_PRESETS.iter().enumerate() {
                                    let is_active = query_lower == *token;
                                    let id = menu.item(*label).checked(is_active).id();
                                    routes[i] = (id, *token);
                                }
                            });
                            if let Some(target_id) = chosen {
                                for (id, token) in routes {
                                    if id == target_id {
                                        selected_filter = Some(token);
                                        break;
                                    }
                                }
                            }
                        });
                    },
                )
                .response;
                if let Some(token) = selected_filter {
                    state.search_query = token.to_owned();
                    state.filter_menu_open = false;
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

            let show_installed = !filter_builtin_only;
            let show_popular = !filter_installed_only
                && !filter_enabled_only
                && !filter_disabled_only
                && !filter_builtin_only;

            let pin_popular_bottom = show_popular && state.marketplace_rows.is_empty();
            ui.container(Style::column().fill().overflow_hidden())
                .children(|ui| {
                    VscScrollArea::new()
                        .fill()
                        .overflow_hidden()
                        .children(ui, |ui| {
                            ui.column()
                                .w_fill()
                                .pl(list_pad_l)
                                .pr(list_pad_r)
                                .children(|ui| {
                                    // Accordion 1: Installed
                                    if show_installed {
                                        let visible_installed: Vec<usize> = state
                                            .installed
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, rec)| {
                                                if filter_enabled_only && rec.disabled {
                                                    return false;
                                                }
                                                if filter_disabled_only && !rec.disabled {
                                                    return false;
                                                }
                                                if filter_themes_only && rec.theme_ids.is_empty() {
                                                    return false;
                                                }
                                                true
                                            })
                                            .map(|(i, _)| i)
                                            .collect();

                                        if accordion_header(
                                            ui,
                                            installed_label,
                                            visible_installed.len(),
                                            state.installed_expanded,
                                            header_h,
                                            modern,
                                            icons,
                                            font_kinds,
                                            fg,
                                            chevron_fg,
                                            count_bg,
                                            count_fg,
                                        ) {
                                            state.installed_expanded = !state.installed_expanded;
                                        }

                                        if state.installed_expanded {
                                            if visible_installed.is_empty() {
                                                ui.container(
                                                    Style::row().w_fill().pl(20.0).pr(12.0).py(6.0),
                                                )
                                                .children(|ui| {
                                                    ui.text("No extensions installed")
                                                        .text_size(11)
                                                        .text_color(muted);
                                                });
                                            } else {
                                                for idx in visible_installed {
                                                    let rec = &state.installed[idx];
                                                    let dir_key = rec.pkg.id.dir_key();
                                                    let icon_bmp =
                                                        state.icon_cache.get_list_icon(&dir_key);
                                                    let description = state
                                                        .descriptions
                                                        .get(&dir_key)
                                                        .map(String::as_str)
                                                        .unwrap_or(rec.meta_line.as_str());
                                                    let row_action = ui.key(idx, |ui| {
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
                                            }
                                        }
                                    }

                                    // Inline Popular section when search hits are loaded.
                                    if show_popular && !pin_popular_bottom {
                                        ui.container(Style::row().w_fill().h(1).bg(border))
                                            .children(|_| {});
                                        if accordion_header(
                                            ui,
                                            popular_label,
                                            state.marketplace_rows.len(),
                                            state.popular_expanded,
                                            header_h,
                                            modern,
                                            icons,
                                            font_kinds,
                                            fg,
                                            chevron_fg,
                                            count_bg,
                                            count_fg,
                                        ) {
                                            state.popular_expanded = !state.popular_expanded;
                                        }

                                        if state.popular_expanded {
                                            for (idx, row) in
                                                state.marketplace_rows.iter().enumerate()
                                            {
                                                let installed =
                                                    state.installed_keys.contains(&row.dir_key);
                                                let icon_bmp =
                                                    state.icon_cache.get_list_icon(&row.dir_key);
                                                let row_action = ui.key(10_000 + idx, |ui| {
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

                    // Anchor empty Popular/Recommended header to the bottom of the sidebar
                    // (matches live Electron `fw_19` & `08_03`).
                    if pin_popular_bottom {
                        ui.container(
                            Style::column()
                                .w_fill()
                                .pl(list_pad_l)
                                .pr(list_pad_r),
                        )
                        .children(|ui| {
                            ui.container(Style::row().w_fill().h(1).bg(border))
                                .children(|_| {});
                            if accordion_header(
                                ui,
                                popular_label,
                                0,
                                state.popular_expanded,
                                header_h,
                                modern,
                                icons,
                                font_kinds,
                                fg,
                                chevron_fg,
                                count_bg,
                                count_fg,
                            ) {
                                state.popular_expanded = !state.popular_expanded;
                            }
                        });
                    }
                });
        });

    action
}

#[allow(clippy::too_many_arguments)]
fn accordion_header(
    ui: &mut Ui<'_>,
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
) -> bool {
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
                    .text_size(11)
                    .font_bold()
                    .text_color(fg);
            });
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
    resp.clicked()
}

/// Renders one `72px` `.extension-list-item` card matching `extension.css` & `extensionsWidgets.css`.
#[allow(clippy::too_many_arguments)]
fn render_card_shell<F: FnOnce(&mut Ui<'_>)>(
    ui: &mut Ui<'_>,
    icon_bmp: Option<&Bitmap>,
    disabled: bool,
    title: &str,
    title_fg: cpui::Color,
    description: &str,
    desc_fg: cpui::Color,
    publisher: &str,
    muted: cpui::Color,
    hover_bg: cpui::Color,
    badge: Option<(&str, cpui::Color, cpui::Color)>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    trailing: F,
) -> bool {
    let mut open_detail = false;
    ui.container(
        Style::row()
            .w_fill()
            .h(EXTENSION_LIST_ROW_HEIGHT)
            .pl(16.0)
            .overflow_hidden()
            .items_center(),
    )
    .hover(|s| s.bg(hover_bg))
    .children(|ui| {
        // `.icon-container` (`52×72` with `36×36` `rounded(2)` icon and `16px` margin-right).
        let (_, icon_resp) = ui
            .container(
                Style::row()
                    .w(EXTENSION_ICON_CONTAINER_WIDTH)
                    .min_w(EXTENSION_ICON_CONTAINER_WIDTH)
                    .h(EXTENSION_LIST_ROW_HEIGHT)
                    .items_center(),
            )
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .size(LIST_ICON_SIZE as f32, LIST_ICON_SIZE as f32)
                        .rounded(2.0)
                        .overflow_hidden()
                        .center(),
                )
                .children(|ui| {
                    if let Some(bmp) = icon_bmp {
                        ui.image(bmp)
                            .size(LIST_ICON_SIZE as f32, LIST_ICON_SIZE as f32)
                            .alt(title);
                    } else {
                        render_codicon(
                            ui,
                            icons,
                            font_kinds,
                            "extensions",
                            "X",
                            LIST_ICON_SIZE as f32,
                            muted,
                        );
                    }
                });
            });
        if icon_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if icon_resp.clicked() {
            open_detail = true;
        }

        // `.details`: flex column centered vertically (`header-container`, `description`, `footer`).
        ui.container(
            Style::column()
                .w_fill()
                .min_w(0.0)
                .h(EXTENSION_LIST_ROW_HEIGHT)
                .justify_center()
                .overflow_hidden(),
        )
        .children(|ui| {
            let (_, body_resp) = ui
                .container(Style::column().w_fill().min_w(0.0))
                .children_with_response(|ui| {
                    // `.header-container`: height 20px, padding-right 10px.
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(20.0)
                            .pr(10.0)
                            .gap(4.0)
                            .items_center()
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.text(title)
                            .text_size(13)
                            .font_semibold()
                            .truncate()
                            .text_color(if disabled { muted } else { title_fg });
                        if let Some((btxt, bbg, bfg)) = badge {
                            ui.container(
                                Style::row()
                                    .px(4.0)
                                    .h(14.0)
                                    .rounded(3.0)
                                    .bg(bbg)
                                    .center(),
                            )
                            .children(|ui| {
                                ui.text(btxt).text_size(9).text_color(bfg);
                            });
                        }
                    });

            // `.description.ellipsis`: padding-right 8px, descriptionForeground.
            ui.container(
                Style::row()
                    .w_fill()
                    .min_w(0.0)
                    .pr(8.0)
                    .items_center()
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.text(description)
                    .text_size(13)
                    .truncate()
                    .w_fill()
                    .text_color(if disabled { muted } else { desc_fg });
            });
        });
        if body_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if body_resp.clicked() {
            open_detail = true;
        }

        // `.footer`: height 24px, padding-top 2px, padding-right 6px (2px + 4px actionbar margin).
        ui.container(
            Style::row()
                .w_fill()
                .h(24.0)
                .pt(2.0)
                .pr(6.0)
                .items_center()
                .justify_between()
                .overflow_hidden(),
        )
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .min_w(0.0)
                        .gap(3.0)
                        .items_center()
                        .overflow_hidden(),
                )
                .children(|ui| {
                    ui.text(publisher)
                        .text_size(11)
                        .font_semibold()
                        .truncate()
                        .text_color(if disabled { muted } else { desc_fg });
                });
                trailing(ui);
            });
        });
    });
    open_detail
}

/// `72px` card for an installed extension; clicking opens `Extension Detail`.
#[allow(clippy::too_many_arguments)]
fn render_installed_card(
    ui: &mut Ui<'_>,
    rec: &ExtensionRecord,
    icon_bmp: Option<&Bitmap>,
    description: &str,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    desc_fg: cpui::Color,
    muted: cpui::Color,
    gear_fg: cpui::Color,
    badge_bg: cpui::Color,
    badge_fg: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    let badge = rec
        .pkg
        .has_ignored_js_entrypoint
        .then_some(("JS ignored", badge_bg, badge_fg));
    let open = render_card_shell(
        ui,
        icon_bmp,
        rec.disabled,
        rec.pkg.display_name.as_str(),
        fg,
        description,
        desc_fg,
        rec.pkg.id.publisher.as_str(),
        muted,
        hover_bg,
        badge,
        icons,
        font_kinds,
        |ui| {
            let (_, gear_r) = ui
                .container(Style::row().size(22.0, 22.0).rounded(4.0).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "settings-gear", "⚙", 16.0, gear_fg);
                });
            if gear_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            let mut id_enable = 0_usize;
            let mut id_disable = 0_usize;
            let mut id_uninstall = 0_usize;
            let mut id_copy = 0_usize;
            let mut id_copy_id = 0_usize;
            let chosen = vsc_dropdown_menu(ui, &gear_r, |menu| {
                // Match live Electron `1.151.1` Extensions manage menu (`fw_21`);
                // unimplemented actions stay honestly `.disabled(true)`.
                id_enable = menu.item("Enable").disabled(!rec.disabled).id();
                menu.item("Enable (Workspace)").disabled(true);
                menu.separator();
                id_disable = menu.item("Disable").disabled(rec.disabled).id();
                menu.item("Disable (Workspace)").disabled(true);
                menu.separator();
                menu.item("Auto Update").disabled(true);
                menu.item("Auto Update All (From Publisher)").checked(true).disabled(true);
                menu.separator();
                menu.item("Install Specific Version...").disabled(true);
                id_uninstall = menu.item("Uninstall").danger().id();
                menu.separator();
                id_copy = menu.item("Copy").id();
                id_copy_id = menu.item("Copy Extension ID").id();
                menu.separator();
                menu.item("Apply Extension to all Profiles").disabled(true);
                menu.separator();
                menu.item("Add to Workspace Recommendations").disabled(true);
            });
            if let Some(id) = chosen {
                if id == id_enable && rec.disabled {
                    action = ExtensionsAction::SetDisabled {
                        id: rec.pkg.id.clone(),
                        disabled: false,
                    };
                } else if id == id_disable && !rec.disabled {
                    action = ExtensionsAction::SetDisabled {
                        id: rec.pkg.id.clone(),
                        disabled: true,
                    };
                } else if id == id_uninstall {
                    action = ExtensionsAction::Uninstall(rec.pkg.id.clone());
                } else if id == id_copy {
                    ui.copy_text(format!("{} ({})", rec.pkg.display_name, rec.pkg.id));
                } else if id == id_copy_id {
                    ui.copy_text(rec.pkg.id.to_string());
                }
            }
        },
    );
    if open && action == ExtensionsAction::None {
        action = ExtensionsAction::OpenDetail {
            id: rec.pkg.id.clone(),
            display_name: rec.pkg.display_name.clone(),
            version: rec.pkg.version.clone(),
            description: description.to_owned(),
        };
    }
    action
}

/// `72px` card for a marketplace extension; clicking opens `Extension Detail`.
#[allow(clippy::too_many_arguments)]
fn render_marketplace_card(
    ui: &mut Ui<'_>,
    row: &MarketplaceRow,
    icon_bmp: Option<&Bitmap>,
    installed: bool,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    desc_fg: cpui::Color,
    muted: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    let summary = if row.description.is_empty() {
        row.meta_line.as_str()
    } else {
        row.description.as_str()
    };
    let open = render_card_shell(
        ui,
        icon_bmp,
        false,
        row.title.as_str(),
        fg,
        summary,
        desc_fg,
        row.namespace.as_str(),
        muted,
        hover_bg,
        None,
        icons,
        font_kinds,
        |ui| {
            if installed {
                ui.text("Installed").text_size(11).text_color(muted);
            } else {
                let pal = VscPalette::current();
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .px(7.0)
                            .h(18.0)
                            .rounded(4.0)
                            .bg(pal.btn_bg)
                            .center(),
                    )
                    .hover(|s| s.bg(pal.btn_hover_bg))
                    .children_with_response(|ui| {
                        ui.text("Install").text_size(11).text_color(pal.btn_fg);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if VscButton::clicked_inside(ui, &resp, true) {
                    action = ExtensionsAction::InstallMarketplace {
                        id: ExtensionId::new(&row.namespace, &row.name),
                        version: row.version.clone(),
                    };
                }
            }
        },
    );
    if open && action == ExtensionsAction::None {
        action = ExtensionsAction::OpenDetail {
            id: ExtensionId::new(&row.namespace, &row.name),
            display_name: row.title.clone(),
            version: row.version.clone(),
            description: row.description.clone(),
        };
    }
    action
}
