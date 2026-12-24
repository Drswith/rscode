//! Pure-CPU sidebar view for `ActivityView::Extensions` (`Cmd/Ctrl+Shift+X`, M7).
//!
//! Renders pre-formatted row strings so settled frames perform zero heap allocations.

use cpui::{CursorIcon, Key, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_vsix::ExtensionId;

use crate::extensions::{ExtensionRecord, ExtensionsAction, ExtensionsState, MarketplaceRow};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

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
    let badge_bg = to_cpui_color(Rgba8::rgb(0x4D3A16));
    let badge_fg = to_cpui_color(Rgba8::rgb(0xF5C26B));
    let accent_bg = to_cpui_color(theme.colors.activity_bar_active_border);
    let btn_fg = to_cpui_color(Rgba8::rgb(0xFFFFFF));
    let err_fg = to_cpui_color(theme.colors.editor_error_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let mut action = ExtensionsAction::None;

    ui.container(Style::column().fill().px(8).gap(6).overflow_hidden())
        .children(|ui| {
            // Search input row + Install VSIX... / Refresh buttons.
            ui.container(Style::row().w_fill().gap(4).items_center())
                .children(|ui| {
                    let mut input = ui
                        .text_input(&mut state.search_query)
                        .placeholder("Search Open VSX Extensions...")
                        .w_fill();
                    if state.focus_search_pending {
                        input = input.autofocus();
                        state.focus_search_pending = false;
                    }
                    let resp = input.response();
                    if resp.changed() || (resp.focused() && ui.take_key(Key::Enter)) {
                        action = ExtensionsAction::Search(state.search_query.clone());
                    }
                });

            ui.container(Style::row().w_fill().gap(4).items_center())
                .children(|ui| {
                    let (_, vsix_resp) = ui
                        .container(
                            Style::row()
                                .px(8)
                                .h(22)
                                .rounded(3)
                                .bg(accent_bg)
                                .items_center()
                                .gap(4),
                        )
                        .children_with_response(|ui| {
                            ui.text("Install VSIX...")
                                .text_size(11)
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
                                .h(22)
                                .rounded(3)
                                .border(1, border)
                                .items_center(),
                        )
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "refresh", "R", 12.0, fg);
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

            ui.scroll().fill().overflow_hidden().children(|ui| {
                ui.column().w_fill().gap(6).children(|ui| {
                    // Section 1: Installed extensions.
                    ui.text(state.installed_header.as_str())
                        .text_size(11)
                        .font_semibold()
                        .text_color(muted);

                    if state.installed.is_empty() {
                        ui.text("No extensions installed")
                            .text_size(11)
                            .text_color(muted);
                    } else {
                        for (idx, rec) in state.installed.iter().enumerate() {
                            let row_action = ui.key(idx, |ui| {
                                render_installed_row(
                                    ui,
                                    rec,
                                    icons,
                                    font_kinds,
                                    fg,
                                    muted,
                                    border,
                                    input_bg,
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

                    // Section 2: Marketplace (Open VSX).
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                    ui.text(state.marketplace_header.as_str())
                        .text_size(11)
                        .font_semibold()
                        .text_color(muted);

                    if state.marketplace_rows.is_empty() {
                        ui.text("Type to search Open VSX")
                            .text_size(11)
                            .text_color(muted);
                    } else {
                        for (idx, row) in state.marketplace_rows.iter().enumerate() {
                            let installed = state.installed_keys.contains(&row.dir_key);
                            let row_action = ui.key(10_000 + idx, |ui| {
                                render_marketplace_row(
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
                });
            });
        });

    action
}

#[allow(clippy::too_many_arguments)]
fn render_installed_row(
    ui: &mut Ui<'_>,
    rec: &ExtensionRecord,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: cpui::Color,
    muted: cpui::Color,
    border: cpui::Color,
    input_bg: cpui::Color,
    badge_bg: cpui::Color,
    badge_fg: cpui::Color,
    hover_bg: cpui::Color,
) -> ExtensionsAction {
    let mut action = ExtensionsAction::None;
    ui.container(
        Style::column()
            .w_fill()
            .p(6)
            .gap(4)
            .rounded(4)
            .border(1, border)
            .bg(input_bg),
    )
    .children(|ui| {
        ui.container(Style::row().w_fill().gap(6).items_center())
            .children(|ui| {
                render_codicon(ui, icons, font_kinds, "extensions", "X", 16.0, fg);
                ui.container(Style::column().w_fill().overflow_hidden())
                    .children(|ui| {
                        ui.container(Style::row().w_fill().gap(4).items_center())
                            .children(|ui| {
                                ui.text(rec.pkg.display_name.as_str())
                                    .text_sm()
                                    .font_semibold()
                                    .truncate()
                                    .text_color(if rec.disabled { muted } else { fg });
                                if rec.pkg.has_ignored_js_entrypoint {
                                    ui.container(
                                        Style::row().px(4).h(14).rounded(3).bg(badge_bg).center(),
                                    )
                                    .children(|ui| {
                                        ui.text("JS ignored")
                                            .text_size(9)
                                            .text_color(badge_fg);
                                    });
                                }
                            });
                        ui.text(rec.meta_line.as_str())
                            .text_size(10)
                            .truncate()
                            .text_color(muted);
                    });
            });

        ui.container(Style::row().w_fill().gap(4).items_center())
            .children(|ui| {
                let toggle_label = if rec.disabled { "Enable" } else { "Disable" };
                if small_btn(ui, toggle_label, fg, border, hover_bg) {
                    action = ExtensionsAction::SetDisabled {
                        id: rec.pkg.id.clone(),
                        disabled: !rec.disabled,
                    };
                }
                if small_btn(ui, "Uninstall", fg, border, hover_bg) {
                    action = ExtensionsAction::Uninstall(rec.pkg.id.clone());
                }
                if !rec.disabled
                    && let Some(theme_id) = rec.theme_ids.first()
                    && small_btn(ui, "Use Theme", fg, border, hover_bg)
                {
                    action = ExtensionsAction::ApplyTheme(theme_id.clone());
                }
            });
    });
    action
}

#[allow(clippy::too_many_arguments)]
fn render_marketplace_row(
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
    ui.container(Style::column().w_fill().p(6).gap(3).rounded(4))
        .hover(|s| s.bg(hover_bg))
        .children(|ui| {
            ui.container(Style::row().w_fill().gap(6).items_center())
                .children(|ui| {
                    render_codicon(ui, icons, font_kinds, "extensions", "X", 16.0, muted);
                    ui.container(Style::column().w_fill().overflow_hidden())
                        .children(|ui| {
                            ui.text(row.title.as_str())
                                .text_sm()
                                .font_semibold()
                                .truncate()
                                .text_color(fg);
                            ui.text(row.meta_line.as_str())
                                .text_size(10)
                                .truncate()
                                .text_color(muted);
                        });
                    if installed {
                        ui.text("Installed").text_size(10).text_color(muted);
                    } else {
                        let (_, resp) = ui
                            .container(
                                Style::row()
                                    .px(8)
                                    .h(20)
                                    .rounded(3)
                                    .bg(accent_bg)
                                    .center(),
                            )
                            .children_with_response(|ui| {
                                ui.text("Install").text_size(10).text_color(btn_fg);
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            action = ExtensionsAction::InstallMarketplace {
                                id: ExtensionId::new(&row.namespace, &row.name),
                                version: row.version.clone(),
                            };
                        }
                    }
                });
            if !row.description.is_empty() {
                ui.text(row.description.as_str())
                    .text_size(10)
                    .truncate()
                    .text_color(muted);
            }
        });
    action
}

fn small_btn(
    ui: &mut Ui<'_>,
    label: &str,
    fg: cpui::Color,
    border: cpui::Color,
    hover_bg: cpui::Color,
) -> bool {
    let (_, resp) = ui
        .container(
            Style::row()
                .px(6)
                .h(18)
                .rounded(3)
                .border(1, border)
                .center(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.text(label).text_size(10).text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}
