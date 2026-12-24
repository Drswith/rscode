//! Pure-CPU Vanilla `Code - OSS 1.151.1` sidebar view for `ActivityView::Extensions`
//! (`Cmd/Ctrl+Shift+X`, `DRS-322`, `ADR-0004` Decision G).
//!
//! Features embedded `Filter Extensions` funnel (`@installed`, `@enabled`, `@builtin`,
//! `@category:themes`), embedded `Clear` icon, collapsible `INSTALLED` and `POPULAR`
//! accordions with count badges, compact 2.5-line extension cards, and click-to-open
//! `TabKind::ExtensionDetail` main-editor tabs.

use cpui::{CursorIcon, Key, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_vsix::ExtensionId;

use crate::extensions::{ExtensionRecord, ExtensionsAction, ExtensionsState, MarketplaceRow};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

const FILTER_PRESETS: [(&str, &str); 4] = [
    ("@installed", "Installed"),
    ("@enabled", "Enabled"),
    ("@builtin", "Built-in"),
    ("@category:themes", "Category: Themes"),
];

/// Renders the Extensions sidebar panel and returns any user-triggered action.
pub fn render_extensions_sidebar(
    state: &mut ExtensionsState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ExtensionsAction {
    let fg = to_cpui_color(theme.colors.side_bar_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.side_bar_border);
    let input_bg = to_cpui_color(theme.colors.input_bg);
    let card_border = to_cpui_color(theme.colors.card_border);
    let badge_bg = to_cpui_color(Rgba8::rgb(0x4D3A16));
    let badge_fg = to_cpui_color(Rgba8::rgb(0xF5C26B));
    let count_bg = to_cpui_color(theme.colors.list_active_selection_bg);
    let accent_bg = to_cpui_color(theme.colors.focus_border);
    let btn_fg = to_cpui_color(Rgba8::rgb(0xFFFFFF));
    let err_fg = to_cpui_color(theme.colors.editor_error_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let mut action = ExtensionsAction::None;
    let query_lower = state.search_query.trim().to_ascii_lowercase();
    let filter_installed_only = query_lower.contains("@installed");
    let filter_enabled_only = query_lower.contains("@enabled");
    let filter_themes_only = query_lower.contains("@category:themes");
    let filter_builtin_only = query_lower.contains("@builtin");

    ui.container(Style::column().fill().px(8).gap(5).overflow_hidden())
        .children(|ui| {
            // Search input box with embedded Clear (`×`) and Filter Extensions funnel button.
            ui.container(
                Style::row()
                    .w_fill()
                    .h(26)
                    .pl(2)
                    .pr(3)
                    .gap(2)
                    .rounded(4)
                    .items_center()
                    .bg(input_bg)
                    .border(1, card_border),
            )
            .children(|ui| {
                let mut input = ui
                    .text_input(&mut state.search_query)
                    .placeholder("Search Extensions in Open VSX")
                    .w_fill()
                    .small();
                if state.focus_search_pending {
                    input = input.autofocus();
                    state.focus_search_pending = false;
                }
                let resp = input.response();
                if resp.changed() || (resp.focused() && ui.take_key(Key::Enter)) {
                    let q = state.search_query.clone();
                    if !q.trim_start().starts_with('@') {
                        action = ExtensionsAction::Search(q);
                    }
                }

                if !state.search_query.is_empty() {
                    let (_, clr_r) = ui
                        .container(Style::row().size(18, 18).rounded(3).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "close", "×", 11.0, muted);
                        });
                    if clr_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if clr_r.clicked() {
                        state.search_query.clear();
                        action = ExtensionsAction::Search(String::new());
                    }
                }

                let (_, funnel_r) = ui
                    .container(
                        Style::row()
                            .size(20, 20)
                            .rounded(3)
                            .center()
                            .bg(if state.filter_menu_open {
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
                            11.0,
                            if state.filter_menu_open { fg } else { muted },
                        );
                    });
                if funnel_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if funnel_r.clicked() {
                    state.filter_menu_open = !state.filter_menu_open;
                }
            });

            // Filter Extensions preset dropdown menu.
            if state.filter_menu_open {
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(4)
                        .gap(2)
                        .rounded(4)
                        .border(1, card_border)
                        .bg(input_bg),
                )
                .children(|ui| {
                    for (token, label) in FILTER_PRESETS {
                        let (_, r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(20)
                                    .px(6)
                                    .rounded(3)
                                    .items_center()
                                    .justify_between(),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.text(label).text_size(11).text_color(fg);
                                ui.text(token).mono().text_size(10).text_color(muted);
                            });
                        if r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if r.clicked() {
                            state.search_query = token.to_owned();
                            state.filter_menu_open = false;
                        }
                    }
                });
            }

            // Compact action strip: Install VSIX... & Refresh.
            ui.container(Style::row().w_fill().gap(4).items_center())
                .children(|ui| {
                    let (_, vsix_resp) = ui
                        .container(
                            Style::row()
                                .px(8)
                                .h(20)
                                .rounded(3)
                                .bg(accent_bg)
                                .items_center()
                                .gap(4),
                        )
                        .children_with_response(|ui| {
                            ui.text("Install VSIX...")
                                .text_size(10)
                                .text_color(btn_fg);
                        });
                    if vsix_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if vsix_resp.clicked() {
                        action = ExtensionsAction::PromptInstallVsix;
                    }

                    let (_, refresh_resp) = ui
                        .container(
                            Style::row()
                                .px(6)
                                .h(20)
                                .rounded(3)
                                .border(1, border)
                                .items_center(),
                        )
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "refresh", "R", 11.0, fg);
                        });
                    if refresh_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if refresh_resp.clicked() {
                        action = ExtensionsAction::Refresh;
                    }
                });

            if state.searching {
                ui.text("Searching open-vsx.org...")
                    .text_size(11)
                    .text_color(muted);
            } else if let Some(err) = &state.error_message {
                ui.text(err.as_str())
                    .text_size(11)
                    .truncate()
                    .text_color(err_fg);
            } else if let Some(status) = &state.status_message {
                ui.text(status.as_str())
                    .text_size(11)
                    .truncate()
                    .text_color(muted);
            }

            let show_installed = !filter_builtin_only;
            let show_popular = !filter_installed_only && !filter_enabled_only && !filter_builtin_only;

            ui.scroll().fill().overflow_hidden().children(|ui| {
                ui.column().w_fill().gap(4).children(|ui| {
                    // Accordion 1: INSTALLED
                    if show_installed {
                        let visible_installed: Vec<usize> = state
                            .installed
                            .iter()
                            .enumerate()
                            .filter(|(_, rec)| {
                                if filter_enabled_only && rec.disabled {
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
                            "INSTALLED",
                            visible_installed.len(),
                            state.installed_expanded,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            count_bg,
                            hover_bg,
                        ) {
                            state.installed_expanded = !state.installed_expanded;
                        }

                        if state.installed_expanded {
                            if visible_installed.is_empty() {
                                ui.text("No extensions installed")
                                    .text_size(11)
                                    .text_color(muted);
                            } else {
                                for idx in visible_installed {
                                    let rec = &state.installed[idx];
                                    let row_action = ui.key(idx, |ui| {
                                        render_installed_card(
                                            ui,
                                            rec,
                                            icons,
                                            font_kinds,
                                            fg,
                                            muted,
                                            accent_bg,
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

                    // Accordion 2: POPULAR (Open VSX search hits)
                    if show_popular {
                        ui.container(Style::row().w_fill().h(1).bg(border))
                            .children(|_| {});
                        if accordion_header(
                            ui,
                            "POPULAR",
                            state.marketplace_rows.len(),
                            state.popular_expanded,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            count_bg,
                            hover_bg,
                        ) {
                            state.popular_expanded = !state.popular_expanded;
                        }

                        if state.popular_expanded {
                            if state.marketplace_rows.is_empty() {
                                ui.text("Type to search Open VSX")
                                    .text_size(11)
                                    .text_color(muted);
                            } else {
                                for (idx, row) in state.marketplace_rows.iter().enumerate() {
                                    let installed = state.installed_keys.contains(&row.dir_key);
                                    let row_action = ui.key(10_000 + idx, |ui| {
                                        render_marketplace_card(
                                            ui,
                                            row,
                                            installed,
                                            icons,
                                            font_kinds,
                                            fg,
                                            muted,
                                            accent_bg,
                                            btn_fg,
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

                    if filter_builtin_only {
                        ui.text("Built-in themes & grammars are bundled in pure Rust.")
                            .text_size(11)
                            .text_color(muted);
                    }
                });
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
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    muted: cpui::Color,
    count_bg: cpui::Color,
    hover_bg: cpui::Color,
) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .w_fill()
                .h(22)
                .px(2)
                .gap(4)
                .rounded(3)
                .items_center()
                .justify_between(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.row().gap(4).items_center().children(|ui| {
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
                    11.0,
                    muted,
                );
                ui.text(title)
                    .text_size(11)
                    .font_semibold()
                    .text_color(fg);
            });
            ui.container(Style::row().px(5).h(15).rounded(7).bg(count_bg).center())
                .children(|ui| {
                    ui.text(count).text_size(10).text_color(fg);
                });
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn render_card_shell<F: FnOnce(&mut Ui<'_>)>(
    ui: &mut Ui<'_>,
    icon_bg: cpui::Color,
    icon_fg: cpui::Color,
    title: &str,
    title_fg: cpui::Color,
    subtitle: &str,
    publisher: &str,
    muted: cpui::Color,
    hover_bg: cpui::Color,
    badge: Option<(&str, cpui::Color, cpui::Color)>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    trailing: F,
) -> bool {
    let mut open_detail = false;
    ui.container(Style::row().w_fill().px(6).py(5).gap(6).rounded(4).items_center())
        .hover(|s| s.bg(hover_bg))
        .children(|ui| {
            let (_, body_resp) = ui
                .container(Style::row().w_fill().gap(8).items_center())
                .children_with_response(|ui| {
                    ui.container(Style::row().size(28, 28).rounded(6).bg(icon_bg).center())
                        .children(|ui| {
                            render_codicon(ui, icons, font_kinds, "extensions", "X", 15.0, icon_fg);
                        });
                    ui.container(Style::column().w_fill().gap(1)).children(|ui| {
                        ui.container(Style::row().w_fill().gap(4).items_center()).children(|ui| {
                            ui.text(title).text_size(12).font_semibold().truncate().text_color(title_fg);
                            if let Some((btxt, bbg, bfg)) = badge {
                                ui.container(Style::row().px(4).h(13).rounded(3).bg(bbg).center())
                                    .children(|ui| { ui.text(btxt).text_size(9).text_color(bfg); });
                            }
                        });
                        ui.text(subtitle).text_size(10).truncate().text_color(muted);
                        ui.text(publisher).text_size(10).truncate().text_color(muted);
                    });
                });
            if body_resp.hovered() { ui.set_cursor(CursorIcon::Pointer); }
            if body_resp.clicked() { open_detail = true; }
            trailing(ui);
        });
    open_detail
}

/// Compact 2.5-line card for an installed extension; clicking opens `Extension Detail`.
#[allow(clippy::too_many_arguments)]
fn render_installed_card(
    ui: &mut Ui<'_>,
    rec: &ExtensionRecord,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    muted: cpui::Color,
    accent_bg: cpui::Color,
    badge_bg: cpui::Color,
    badge_fg: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    let badge = rec.pkg.has_ignored_js_entrypoint.then_some(("JS ignored", badge_bg, badge_fg));
    let open = render_card_shell(
        ui,
        accent_bg.alpha(0.18),
        if rec.disabled { muted } else { accent_bg },
        rec.pkg.display_name.as_str(),
        if rec.disabled { muted } else { fg },
        rec.meta_line.as_str(),
        rec.pkg.id.publisher.as_str(),
        muted,
        hover_bg,
        badge,
        icons,
        font_kinds,
        |ui| {
            let (_, gear_r) = ui
                .container(Style::row().size(18, 18).rounded(3).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, "settings-gear", "⚙", 12.0, muted);
                });
            if gear_r.hovered() { ui.set_cursor(CursorIcon::Pointer); }
            if gear_r.clicked() {
                action = ExtensionsAction::SetDisabled { id: rec.pkg.id.clone(), disabled: !rec.disabled };
            }
        },
    );
    if open && action == ExtensionsAction::None {
        action = ExtensionsAction::OpenDetail {
            id: rec.pkg.id.clone(),
            display_name: rec.pkg.display_name.clone(),
            version: rec.pkg.version.clone(),
            description: String::new(),
        };
    }
    action
}

/// Compact 2.5-line card for a marketplace extension; clicking opens `Extension Detail`.
#[allow(clippy::too_many_arguments)]
fn render_marketplace_card(
    ui: &mut Ui<'_>,
    row: &MarketplaceRow,
    installed: bool,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    muted: cpui::Color,
    accent_bg: cpui::Color,
    btn_fg: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    let summary = if row.description.is_empty() { row.meta_line.as_str() } else { row.description.as_str() };
    let open = render_card_shell(
        ui, hover_bg, muted, row.title.as_str(), fg, summary, row.namespace.as_str(),
        muted, hover_bg, None, icons, font_kinds,
        |ui| {
            if installed {
                ui.text("Installed").text_size(10).text_color(muted);
            } else {
                let (_, resp) = ui
                    .container(Style::row().px(7).h(18).rounded(3).bg(accent_bg).center())
                    .children_with_response(|ui| {
                        ui.text("Install").text_size(10).text_color(btn_fg);
                    });
                if resp.hovered() { ui.set_cursor(CursorIcon::Pointer); }
                if resp.clicked() {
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
