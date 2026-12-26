//! Pure-CPU immediate-mode renderer for the zero-zombie-switch `Settings Editor` tab (`DRS-315`).
//!
//! Renders pre-synced [`SettingsEditorRow`] entries with zero heap allocations on steady frames.

use std::fmt::Write as _;

use cpui::{CursorIcon, Key, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, SettingSupportTier, WhenContext};
use serde_json::{Map, Value};

use crate::settings_editor::{
    RowWidgetState, SettingsEditorAction, SettingsEditorRow, SettingsEditorState, SettingsScopeTab,
};
use crate::vsc_ui::{VscButton, VscButtonKind, VscTextInput};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Renders the `Settings Editor` inside the active editor group pane.
#[allow(clippy::too_many_arguments)]
pub fn render_settings_editor(
    ui: &mut Ui<'_>,
    state: &mut SettingsEditorState,
    theme: &ThemePackage,
    nls: &rscode_workspace::nls::NlsCatalog,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    _keymap: &KeychordMachine,
    _when_ctx: WhenContext,
) -> SettingsEditorAction {
    let mut action = SettingsEditorAction::None;
    let mut any_input_focused = false;
    let c = &theme.colors;
    let bg = to_cpui_color(c.editor_bg);
    let fg = to_cpui_color(c.editor_fg);
    let muted = to_cpui_color(c.tab_inactive_fg);
    let border = to_cpui_color(c.tab_border);
    let hover_bg = to_cpui_color(c.list_hover_bg);
    let active_bg = to_cpui_color(c.list_active_selection_bg);
    let accent = to_cpui_color(c.tab_active_border_top);
    let warn_fg = to_cpui_color(c.editor_warning_fg);
    let err_fg = to_cpui_color(c.editor_error_fg);

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // --- Top Search & Scope Header (24px horizontal margins, full-width search) ---
            ui.container(
                Style::column()
                    .w_fill()
                    .px(24)
                    .pt(11)
                    .pb(6)
                    .gap(8),
            )
            .children(|ui| {
                ui.container(Style::row().w_fill().items_center())
                    .children(|ui| {
                        let focus_search = state.focus_search_pending;
                        state.focus_search_pending = false;
                        let placeholder = if nls.is_empty() {
                            "Search settings (@modified, @ext:, @lang:, @unsupported)"
                        } else {
                            nls.lookup_plain(crate::nls::keys::SETTINGS_SEARCH_PLACEHOLDER)
                        };
                        let search_resp = VscTextInput::show_clearable(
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
                                        transparent()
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

            // Status / error banner (e.g. validation, save, import confirmation).
            if let Some((is_err, msg)) = state.status_banner.as_ref() {
                let tone = if *is_err { err_fg } else { accent };
                ui.container(
                    Style::row()
                        .w_fill()
                        .px(24)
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
                        .px(24)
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

            // --- Split Body: Inset Rounded Category TOC Rail (w=200) + Borderless Settings List ---
            ui.container(Style::row().fill().overflow_hidden())
                .children(|ui| {
                    // Left category TOC rail (`w(200)` matching ref-dom-boxes.json, rounded inset pills).
                    ui.container(
                        Style::column()
                            .w(200)
                            .h_fill()
                            .bg(bg)
                            .pl(16)
                            .pr(8)
                            .py(8)
                            .gap(2)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        let all_active = state.selected_category.is_none();
                        let (_, all_r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(24)
                                    .px(8)
                                    .gap(4)
                                    .rounded(4)
                                    .items_center()
                                    .bg(if all_active { active_bg } else { transparent() }),
                            )
                            .hover(|s| {
                                if all_active {
                                    s
                                } else {
                                    s.bg(hover_bg)
                                }
                            })
                            .children_with_response(|ui| {
                                ui.container(Style::row().w(12).h(12)).children(|_| {});
                                let lbl = ui
                                    .text("All Settings")
                                    .text_size(13)
                                    .text_color(if all_active { fg } else { muted });
                                if all_active {
                                    lbl.font_semibold();
                                }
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
                                        .h(24)
                                        .px(8)
                                        .gap(4)
                                        .rounded(4)
                                        .items_center()
                                        .bg(if is_active { active_bg } else { transparent() }),
                                )
                                .hover(|s| {
                                    if is_active {
                                        s
                                    } else {
                                        s.bg(hover_bg)
                                    }
                                })
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        "chevron-right",
                                        "▸",
                                        12.0,
                                        if is_active { fg } else { muted },
                                    );
                                    let lbl = ui
                                        .text(cat_label)
                                        .text_size(13)
                                        .truncate()
                                        .text_color(if is_active { fg } else { muted });
                                    if is_active {
                                        lbl.font_semibold();
                                    }
                                });
                            if cat_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if cat_r.clicked() {
                                action = SettingsEditorAction::SelectCategory(Some(cat.clone()));
                            }
                        }
                    });
                    // Subtle vertically inset 1px TOC divider.
                    ui.container(Style::column().h_fill().py(8))
                        .children(|ui| {
                            ui.container(Style::column().w(1).h_fill().bg(border.alpha(0.6)))
                                .children(|_| {});
                        });

                    // Right scrollable setting rows (0px flush scrollbar, 24px content margins).
                    let scope = state.scope_tab;
                    let lang_ref = state.parsed_filter.lang_filter.as_deref();
                    let raw_maps = ScopeRawMaps {
                        user: &state.user_raw,
                        workspace: &state.workspace_raw,
                        folder: &state.folder_raw,
                    };
                    crate::vsc_ui::VscScrollArea::new()
                        .fill()
                        .px(24.0)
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
                                    raw_maps,
                                    nls,
                                    fg,
                                    muted,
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

#[derive(Clone, Copy)]
struct ScopeRawMaps<'a> {
    user: &'a Map<String, Value>,
    workspace: &'a Map<String, Value>,
    folder: &'a Map<String, Value>,
}

#[allow(clippy::too_many_arguments)]
fn render_setting_row(
    ui: &mut Ui<'_>,
    row: &mut SettingsEditorRow,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    raw_maps: ScopeRawMaps<'_>,
    nls: &rscode_workspace::nls::NlsCatalog,
    fg: cpui::Color,
    muted: cpui::Color,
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
        transparent()
    };
    let card_bg = if row.highlighted {
        accent.alpha(0.10)
    } else {
        transparent()
    };

    ui.container(Style::column().w_fill().mb(20).bg(card_bg))
        .children(|ui| {
            ui.container(Style::row().w_fill()).children(|ui| {
                // VS Code vertical left modified indicator bar.
                ui.container(Style::column().w(3).h_fill().bg(bar_color))
                    .children(|_| {});

                ui.container(Style::column().fill().pl(10).pr(4).gap(4))
                    .children(|ui| {
                        // Single-line `Category: Title` header + modified-only `Reset Setting`.
                        let cat_label = localized_settings_category(row.category.as_str(), nls);
                        ui.container(Style::row().w_fill().gap(8).items_center().justify_between())
                            .children(|ui| {
                                ui.container(Style::row().fill().gap(6).items_center().overflow_hidden())
                                    .children(|ui| {
                                        ui.container(Style::row().items_center().overflow_hidden())
                                            .children(|ui| {
                                                if let Some(lang_id) = lang {
                                                    ui.text("[").text_size(13).text_color(muted);
                                                    ui.text(lang_id).text_size(13).text_color(muted);
                                                    ui.text("] ").text_size(13).text_color(muted);
                                                }
                                                ui.text(cat_label).text_size(13).text_color(muted);
                                                ui.text(": ").text_size(13).text_color(muted);
                                                ui.text(row.title.as_str())
                                                    .text_size(13)
                                                    .font_semibold()
                                                    .truncate()
                                                    .text_color(if is_muted { muted } else { fg });
                                            });
                                        if let Some(badge) = row.unsupported_badge() {
                                            crate::vsc_ui::VscBadge::new(badge).warning().show(ui);
                                        }
                                    });
                                if row.modified_in_active_scope
                                    && !row.blocked_application_scope
                                    && !row.blocked_folder_scope
                                    && row.tier == SettingSupportTier::WiredAndTested
                                    && VscButton::show(
                                        ui,
                                        "Reset Setting",
                                        VscButtonKind::Secondary,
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
                                if VscButton::show(
                                    ui,
                                    "Open in User Settings",
                                    VscButtonKind::Secondary,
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

                        let widget_act = match &mut row.widget {
                            RowWidgetState::Int { .. }
                            | RowWidgetState::Float { .. }
                            | RowWidgetState::String { .. } => render_scalar_input_widget(
                                ui,
                                &row.key,
                                &mut row.widget,
                                raw_maps,
                                scope,
                                lang,
                                err_fg,
                                any_input_focused,
                            ),
                            _ => super::widgets::render_interactive_widget(
                                ui,
                                &row.key,
                                &mut row.widget,
                                scope,
                                lang,
                                muted,
                                err_fg,
                                any_input_focused,
                            ),
                        };
                        if widget_act != SettingsEditorAction::None {
                            action = widget_act;
                        }
                    });
            });
        });

    action
}

/// Renders scalar text/number widgets with dirty-only `[Apply]` button and `Enter`-to-commit.
#[allow(clippy::too_many_arguments)]
fn render_scalar_input_widget(
    ui: &mut Ui<'_>,
    key: &str,
    widget: &mut RowWidgetState,
    raw_maps: ScopeRawMaps<'_>,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    err_fg: cpui::Color,
    any_input_focused: &mut bool,
) -> SettingsEditorAction {
    let saved = lookup_saved_value(raw_maps, scope, lang, key);
    let default_json = rscode_workspace::find_descriptor(key).map(|d| d.default_json);
    match widget {
        RowWidgetState::Int {
            draft,
            min,
            max,
            error,
        } => {
            let saved_int = saved
                .and_then(Value::as_i64)
                .or_else(|| default_json.and_then(|s| s.trim().parse::<i64>().ok()))
                .unwrap_or(0);
            let mut buf = StackBuf::<32>::new();
            let _ = write!(buf, "{saved_int}");
            let is_dirty = draft.as_str() != buf.as_str();
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 140.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted() || (resp.focused() && ui.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    if is_dirty && VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if let Some(err) = error.as_deref() {
                ui.text(err).text_size(11).text_color(err_fg);
            }
            if !commit {
                return SettingsEditorAction::None;
            }
            match parse_validated_int(draft, *min, *max) {
                Ok(n) => {
                    *error = None;
                    SettingsEditorAction::SetValue {
                        scope,
                        lang: lang.map(ToOwned::to_owned),
                        key: key.to_owned(),
                        value: Value::Number(n.into()),
                    }
                }
                Err(msg) => {
                    *error = Some(msg);
                    SettingsEditorAction::None
                }
            }
        }
        RowWidgetState::Float {
            draft,
            min,
            max,
            error,
        } => {
            let saved_float = saved
                .and_then(Value::as_f64)
                .or_else(|| default_json.and_then(|s| s.trim().parse::<f64>().ok()))
                .unwrap_or(0.0);
            let mut buf = StackBuf::<64>::new();
            if saved_float.fract() == 0.0 {
                let _ = write!(buf, "{saved_float:.0}");
            } else {
                let _ = write!(buf, "{saved_float}");
            }
            let is_dirty = draft.as_str() != buf.as_str();
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 140.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted() || (resp.focused() && ui.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    if is_dirty && VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if let Some(err) = error.as_deref() {
                ui.text(err).text_size(11).text_color(err_fg);
            }
            if !commit {
                return SettingsEditorAction::None;
            }
            match parse_validated_float(draft, *min, *max) {
                Ok(n) => match serde_json::Number::from_f64(n) {
                    Some(num) => {
                        *error = None;
                        SettingsEditorAction::SetValue {
                            scope,
                            lang: lang.map(ToOwned::to_owned),
                            key: key.to_owned(),
                            value: Value::Number(num),
                        }
                    }
                    None => {
                        *error = Some("Number must be finite".to_owned());
                        SettingsEditorAction::None
                    }
                },
                Err(msg) => {
                    *error = Some(msg);
                    SettingsEditorAction::None
                }
            }
        }
        RowWidgetState::String { draft } => {
            let is_dirty = if let Some(s) = saved.and_then(Value::as_str) {
                draft.as_str() != s
            } else if let Some(raw) = default_json {
                let trimmed = raw.trim();
                if let Some(inner) = trimmed.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
                    if inner.contains('\\') {
                        serde_json::from_str::<String>(trimmed)
                            .is_ok_and(|unesc| draft.as_str() != unesc.as_str())
                    } else {
                        draft.as_str() != inner
                    }
                } else {
                    !draft.is_empty()
                }
            } else {
                !draft.is_empty()
            };
            let mut commit = false;
            ui.container(Style::row().gap(6).items_center())
                .children(|ui| {
                    let resp = VscTextInput::show(ui, draft, "", 320.0, false).response;
                    if resp.focused() {
                        *any_input_focused = true;
                    }
                    if resp.submitted() || (resp.focused() && ui.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    if is_dirty && VscButton::show(ui, "Apply", VscButtonKind::Secondary, true).clicked()
                    {
                        commit = true;
                    }
                });
            if commit {
                SettingsEditorAction::SetValue {
                    scope,
                    lang: lang.map(ToOwned::to_owned),
                    key: key.to_owned(),
                    value: Value::String(draft.clone()),
                }
            } else {
                SettingsEditorAction::None
            }
        }
        _ => SettingsEditorAction::None,
    }
}

fn lookup_saved_value<'a>(
    raw_maps: ScopeRawMaps<'a>,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    key: &str,
) -> Option<&'a Value> {
    let lookup_in = |map: &'a Map<String, Value>| -> Option<&'a Value> {
        if let Some(l) = lang {
            let mut sec = StackBuf::<64>::new();
            let _ = write!(sec, "[{l}]");
            if let Some(v) = map
                .get(sec.as_str())
                .and_then(Value::as_object)
                .and_then(|o| o.get(key))
            {
                return Some(v);
            }
        }
        map.get(key)
    };
    match scope {
        SettingsScopeTab::Folder => lookup_in(raw_maps.folder)
            .or_else(|| lookup_in(raw_maps.workspace))
            .or_else(|| lookup_in(raw_maps.user)),
        SettingsScopeTab::Workspace => {
            lookup_in(raw_maps.workspace).or_else(|| lookup_in(raw_maps.user))
        }
        SettingsScopeTab::User => lookup_in(raw_maps.user),
    }
}

struct StackBuf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> std::fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let src = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let n = src.len().min(avail);
        self.bytes[self.len..self.len + n].copy_from_slice(&src[..n]);
        self.len += n;
        Ok(())
    }
}

fn parse_validated_int(raw: &str, min: Option<i64>, max: Option<i64>) -> Result<i64, String> {
    let val = raw
        .trim()
        .parse::<i64>()
        .map_err(|_| "Enter a valid integer".to_owned())?;
    if let Some(lo) = min
        && val < lo
    {
        return Err(format!("Value must be >= {lo}"));
    }
    if let Some(hi) = max
        && val > hi
    {
        return Err(format!("Value must be <= {hi}"));
    }
    Ok(val)
}

fn parse_validated_float(raw: &str, min: Option<f64>, max: Option<f64>) -> Result<f64, String> {
    let val = raw
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter a valid number".to_owned())?;
    if !val.is_finite() {
        return Err("Number must be finite".to_owned());
    }
    if let Some(lo) = min
        && val < lo
    {
        return Err(format!("Value must be >= {lo}"));
    }
    if let Some(hi) = max
        && val > hi
    {
        return Err(format!("Value must be <= {hi}"));
    }
    Ok(val)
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
