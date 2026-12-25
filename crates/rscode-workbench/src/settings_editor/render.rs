//! Pure-CPU immediate-mode renderer for the zero-zombie-switch `Settings Editor` tab (`DRS-315`).
//!
//! Renders pre-synced [`SettingsEditorRow`] entries with zero heap allocations on steady frames.

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, SettingSupportTier, WhenContext};

use crate::settings_editor::{
    SettingsEditorAction, SettingsEditorRow, SettingsEditorState, SettingsScopeTab,
};
use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Renders the `Settings Editor` inside the active editor group pane.
#[allow(clippy::too_many_arguments)]
pub fn render_settings_editor(
    ui: &mut Ui<'_>,
    state: &mut SettingsEditorState,
    theme: &ThemePackage,
    nls: &rscode_workspace::nls::NlsCatalog,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> SettingsEditorAction {
    let mut action = SettingsEditorAction::None;
    let mut any_input_focused = false;
    let c = &theme.colors;
    let bg = to_cpui_color(c.editor_bg);
    let fg = to_cpui_color(c.editor_fg);
    let muted = to_cpui_color(c.tab_inactive_fg);
    let border = to_cpui_color(c.tab_border);
    let sidebar_bg = to_cpui_color(c.side_bar_bg);
    let hover_bg = to_cpui_color(c.list_hover_bg);
    let active_bg = to_cpui_color(c.list_active_selection_bg);
    let accent = to_cpui_color(c.tab_active_border_top);
    let warn_fg = to_cpui_color(c.editor_warning_fg);
    let err_fg = to_cpui_color(c.editor_error_fg);

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // --- Top Search & Scope Header ---
            ui.container(
                Style::column()
                    .w_fill()
                    .px(18)
                    .pt(12)
                    .pb(8)
                    .gap(8),
            )
            .children(|ui| {
                ui.container(Style::row().w_fill().gap(8).items_center())
                    .children(|ui| {
                        let focus_search = state.focus_search_pending;
                        state.focus_search_pending = false;
                        let placeholder = if nls.is_empty() {
                            "Search settings (@modified, @ext:, @lang:, @unsupported)"
                        } else {
                            nls.lookup_plain(crate::nls::keys::SETTINGS_SEARCH_PLACEHOLDER)
                        };
                        let search_resp = crate::vsc_ui::VscTextInput::show_clearable(
                            ui,
                            &mut state.query,
                            placeholder,
                            0.0,
                            focus_search,
                        )
                        .response;
                        if search_resp.focused() {
                            any_input_focused = true;
                        }

                        let (_, json_btn) = ui
                            .container(Style::row().size(28, 26).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "go-to-file", "{}", 15.0, fg);
                            });
                        if json_btn.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(
                            ui,
                            &json_btn,
                            "Open Settings (JSON)",
                            None,
                            Side::Bottom,
                            keymap,
                            when_ctx,
                        );
                        if json_btn.clicked() {
                            action = SettingsEditorAction::OpenSettingsJson(state.scope_tab);
                        }

                        if crate::vsc_ui::VscButton::show(
                            ui,
                            "Import VS Code",
                            crate::vsc_ui::VscButtonKind::Secondary,
                            true,
                        )
                        .clicked()
                        {
                            action = SettingsEditorAction::ImportVsCodeSettings;
                        }
                    });

                // Scope tabs (`User` / `Workspace` / optional `Folder`) + active `@lang:` badge.
                ui.container(Style::row().w_fill().gap(4).items_center())
                    .children(|ui| {
                        let tabs: &[SettingsScopeTab] = if state.multi_root_mode {
                            &[
                                SettingsScopeTab::User,
                                SettingsScopeTab::Workspace,
                                SettingsScopeTab::Folder,
                            ]
                        } else {
                            &[SettingsScopeTab::User, SettingsScopeTab::Workspace]
                        };
                        for &tab in tabs {
                            let is_active = state.scope_tab == tab;
                            let (_, tab_r) = ui
                                .container(Style::column().h(26).px(12).justify_between())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    ui.container(Style::row().h(24).items_center())
                                        .children(|ui| {
                                            ui.text(tab.label())
                                                .text_sm()
                                                .text_color(if is_active { fg } else { muted });
                                        });
                                    ui.container(Style::row().w_fill().h(2).bg(if is_active {
                                        accent
                                    } else {
                                        border.alpha(0.0)
                                    }))
                                    .children(|_| {});
                                });
                            if tab_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if tab_r.clicked() && !is_active {
                                action = SettingsEditorAction::SelectScope(tab);
                            }
                        }
                        if state.scope_tab == SettingsScopeTab::Folder
                            && state.folder_choices.len() >= 2
                        {
                            for (rid, label) in &state.folder_choices {
                                let selected = state.active_folder_root == Some(*rid);
                                let (_, chip_r) = ui
                                    .container(
                                        Style::row()
                                            .h(20)
                                            .px(8)
                                            .rounded(3)
                                            .bg(if selected { active_bg } else { border.alpha(0.25) })
                                            .items_center(),
                                    )
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        ui.text(label.as_str())
                                            .text_size(11)
                                            .text_color(if selected { fg } else { muted });
                                    });
                                if chip_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if chip_r.clicked() {
                                    action = SettingsEditorAction::SelectFolderRoot(*rid);
                                }
                            }
                        }
                        if let Some(lang) = state.parsed_filter.lang_filter.as_deref() {
                            crate::vsc_ui::VscBadge::new(lang)
                                .tone(crate::vsc_ui::VscBadgeTone::Accent)
                                .show(ui);
                        }
                        if state.parsed_filter.modified_only {
                            crate::vsc_ui::VscBadge::new("@modified")
                                .tone(crate::vsc_ui::VscBadgeTone::Accent)
                                .show(ui);
                        }
                        if state.parsed_filter.include_unsupported {
                            crate::vsc_ui::VscBadge::new("@unsupported")
                                .tone(crate::vsc_ui::VscBadgeTone::Warning)
                                .show(ui);
                        }
                    });
            });
            ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});

            // Status / error banner (e.g. validation, save, import confirmation).
            if let Some((is_err, msg)) = state.status_banner.as_ref() {
                let tone = if *is_err { err_fg } else { accent };
                ui.container(
                    Style::row()
                        .w_fill()
                        .px(18)
                        .py(6)
                        .bg(tone.alpha(0.14)),
                )
                .children(|ui| {
                    ui.text(msg.as_str()).text_size(11).text_color(fg);
                });
                ui.container(Style::row().w_fill().h(1).bg(tone.alpha(0.4))).children(|_| {});
            }

            // Security warnings banner inside `Workspace` tab.
            if state.scope_tab == SettingsScopeTab::Workspace
                && !state.security_banner_lines.is_empty()
            {
                ui.container(
                    Style::column()
                        .w_fill()
                        .px(18)
                        .py(6)
                        .gap(2)
                        .bg(warn_fg.alpha(0.12)),
                )
                .children(|ui| {
                    for line in &state.security_banner_lines {
                        ui.text(line.as_str()).text_size(11).text_color(warn_fg);
                    }
                });
                ui.container(Style::row().w_fill().h(1).bg(warn_fg.alpha(0.35))).children(|_| {});
            }

            // --- Split Body: Category Rail + Settings List ---
            ui.container(Style::row().fill().overflow_hidden())
                .children(|ui| {
                    // Left category rail.
                    ui.container(
                        Style::column()
                            .w(176)
                            .h_fill()
                            .bg(sidebar_bg)
                            .py(8)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        let all_active = state.selected_category.is_none();
                        let (_, all_r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(26)
                                    .px(14)
                                    .items_center()
                                    .bg(if all_active { active_bg } else { sidebar_bg }),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.text("All Settings")
                                    .text_sm()
                                    .text_color(if all_active { fg } else { muted });
                            });
                        if all_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if all_r.clicked() {
                            action = SettingsEditorAction::SelectCategory(None);
                        }

                        for cat in &state.categories {
                            let is_active = state.selected_category.as_deref() == Some(cat.as_str());
                            let cat_label = localized_settings_category(cat.as_str(), nls);
                            let (_, cat_r) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(26)
                                        .px(14)
                                        .items_center()
                                        .bg(if is_active { active_bg } else { sidebar_bg }),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    ui.text(cat_label)
                                        .text_sm()
                                        .truncate()
                                        .text_color(if is_active { fg } else { muted });
                                });
                            if cat_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if cat_r.clicked() {
                                action = SettingsEditorAction::SelectCategory(Some(cat.clone()));
                            }
                        }
                    });
                    ui.container(Style::column().w(1).h_fill().bg(border)).children(|_| {});

                    // Right scrollable setting rows.
                    let scope = state.scope_tab;
                    let lang_ref = state.parsed_filter.lang_filter.as_deref();
                    crate::vsc_ui::VscScrollArea::new()
                        .fill()
                        .px(20.0)
                        .py(12.0)
                        .children(ui, |ui| {
                        if state.rows.is_empty() {
                            ui.container(Style::column().w_fill().py(28).center().gap(6))
                                .children(|ui| {
                                    ui.text("No matching settings")
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(muted);
                                    ui.text("Try @modified, @lang:rust, @ext:, or @unsupported")
                                        .text_size(11)
                                        .text_color(muted);
                                });
                            return;
                        }
                        for row in &mut state.rows {
                            let row_id = stable_key_hash(&row.key);
                            ui.key(row_id, |ui| {
                                let row_act = render_setting_row(
                                    ui,
                                    row,
                                    scope,
                                    lang_ref,
                                    fg,
                                    muted,
                                    border,
                                    accent,
                                    warn_fg,
                                    err_fg,
                                    &mut any_input_focused,
                                );
                                if row_act != SettingsEditorAction::None {
                                    action = row_act;
                                }
                            });
                        }
                    });
                });
        });

    state.input_focused = any_input_focused;
    action
}

#[allow(clippy::too_many_arguments)]
fn render_setting_row(
    ui: &mut Ui<'_>,
    row: &mut SettingsEditorRow,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    fg: cpui::Color,
    muted: cpui::Color,
    border: cpui::Color,
    accent: cpui::Color,
    warn_fg: cpui::Color,
    err_fg: cpui::Color,
    any_input_focused: &mut bool,
) -> SettingsEditorAction {
    let mut action = SettingsEditorAction::None;
    let is_muted = row.tier != SettingSupportTier::WiredAndTested
        || row.blocked_application_scope
        || row.blocked_folder_scope;
    let bar_color = if row.modified_in_active_scope {
        accent
    } else {
        border.alpha(0.0)
    };
    let card_bg = if row.highlighted {
        accent.alpha(0.10)
    } else {
        border.alpha(0.0)
    };

    ui.container(Style::column().w_fill().mb(10).bg(card_bg))
        .children(|ui| {
            ui.container(Style::row().w_fill()).children(|ui| {
        // VS Code vertical left modified indicator bar.
        ui.container(Style::column().w(3).h_fill().bg(bar_color))
            .children(|_| {});

        ui.container(Style::column().fill().pl(12).pr(8).py(8).gap(4))
            .children(|ui| {
                // Header: meta label + Reset Setting action when modified.
                ui.container(Style::row().w_fill().items_center().justify_between())
                    .children(|ui| {
                        ui.container(Style::row().gap(6).items_center())
                            .children(|ui| {
                                ui.text(row.meta_label.as_str())
                                    .text_size(11)
                                    .text_color(muted);
                                if let Some(badge) = row.unsupported_badge() {
                                    crate::vsc_ui::VscBadge::new(badge).warning().show(ui);
                                }
                            });
                        if row.modified_in_active_scope
                            && !row.blocked_application_scope
                            && !row.blocked_folder_scope
                            && row.tier == SettingSupportTier::WiredAndTested
                            && crate::vsc_ui::VscButton::show(
                                ui,
                                "Reset Setting",
                                crate::vsc_ui::VscButtonKind::Secondary,
                                true,
                            )
                            .clicked()
                        {
                            action = SettingsEditorAction::ResetSetting {
                                scope,
                                lang: lang.map(ToOwned::to_owned),
                                key: row.key.clone(),
                            };
                        }
                    });

                ui.text(row.title.as_str())
                    .text_sm()
                    .font_semibold()
                    .text_color(if is_muted { muted } else { fg });
                ui.text(row.description.as_str())
                    .text_size(11)
                    .text_color(muted);

                if row.blocked_application_scope {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .mt(4)
                            .px(10)
                            .py(6)
                            .gap(8)
                            .items_center()
                            .bg(warn_fg.alpha(0.12))
                            .border(1, warn_fg.alpha(0.35))
                            .rounded(4),
                    )
                    .children(|ui| {
                        ui.text("Application-scoped setting — ignored in Workspace for security.")
                            .text_size(11)
                            .text_color(warn_fg);
                        if crate::vsc_ui::VscButton::show(
                            ui,
                            "Open in User Settings",
                            crate::vsc_ui::VscButtonKind::Secondary,
                            true,
                        )
                        .clicked()
                        {
                            action = SettingsEditorAction::OpenInUserSettings(row.key.clone());
                        }
                    });
                    return;
                }

                if row.blocked_folder_scope {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .mt(4)
                            .px(10)
                            .py(6)
                            .gap(8)
                            .items_center()
                            .bg(warn_fg.alpha(0.12))
                            .border(1, warn_fg.alpha(0.35))
                            .rounded(4),
                    )
                    .children(|ui| {
                        ui.text("Not supported in Folder scope")
                            .text_size(11)
                            .text_color(warn_fg);
                    });
                    return;
                }

                if row.tier != SettingSupportTier::WiredAndTested {
                    return;
                }

                let widget_act = super::widgets::render_interactive_widget(
                    ui,
                    &row.key,
                    &mut row.widget,
                    scope,
                    lang,
                    muted,
                    err_fg,
                    any_input_focused,
                );
                if widget_act != SettingsEditorAction::None {
                    action = widget_act;
                }
            });
            });
            ui.container(Style::row().w_fill().h(1).bg(border.alpha(0.35))).children(|_| {});
        });

    action
}


fn localized_settings_category<'a>(
    cat: &'a str,
    nls: &'a rscode_workspace::nls::NlsCatalog,
) -> &'a str {
    use crate::nls::keys as nk;
    if nls.is_empty() {
        return cat;
    }
    match cat {
        "Commonly Used" => nls.lookup_plain(nk::SETTINGS_COMMONLY_USED),
        "Text Editor" => nls.lookup_plain(nk::SETTINGS_TEXT_EDITOR),
        "Workbench" => nls.lookup_plain(nk::SETTINGS_WORKBENCH),
        "Window" => nls.lookup_plain(nk::SETTINGS_WINDOW),
        "Features" => nls.lookup_plain(nk::SETTINGS_FEATURES),
        "Application" => nls.lookup_plain(nk::SETTINGS_APPLICATION),
        "Security" => nls.lookup_plain(nk::SETTINGS_SECURITY),
        "Extensions" => nls.lookup_plain(nk::SETTINGS_EXTENSIONS),
        _ => cat,
    }
}

fn stable_key_hash(key: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
