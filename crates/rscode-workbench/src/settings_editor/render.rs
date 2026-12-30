//! Pure-CPU immediate-mode renderer for the zero-zombie-switch `Settings Editor` tab (`DRS-315`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/preferences/browser/media/settingsWidgets.css`.
//!
//! Renders pre-synced [`SettingsEditorRow`](super::SettingsEditorRow) entries with zero heap allocations on steady frames.

use cpui::{CursorIcon, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, WhenContext};

use crate::settings_editor::row_render::{
    ScopeRawMaps, localized_settings_category, render_setting_row, stable_key_hash,
};
use crate::settings_editor::{SettingsEditorAction, SettingsEditorState, SettingsScopeTab};
use crate::vsc_ui::{VscPalette, VscTextInput};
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
    let pal = VscPalette::current();
    let bg = to_cpui_color(c.editor_bg);
    let fg = to_cpui_color(c.foreground);
    let muted = to_cpui_color(c.tab_inactive_fg);
    let icon_fg = pal.icon_fg;
    let border = to_cpui_color(c.tab_border);
    let hover_bg = to_cpui_color(c.list_hover_bg);
    let active_bg = to_cpui_color(c.list_active_selection_bg);
    let accent = to_cpui_color(c.tab_active_border_top);
    let warn_fg = to_cpui_color(c.editor_warning_fg);
    let err_fg = to_cpui_color(c.editor_error_fg);
    let has_query = state.parsed_filter.has_query();
    let show_clear = !state.query.is_empty();
    let match_count = state.rows.len();
    let now = ui.elapsed();
    let reveal = ui.local_mut("settings-tree-open", || None, |at| {
        if state.focus_search_pending {
            *at = (!has_query).then_some(now);
        }
        at.map(|start| now.saturating_sub(start))
    });
    if let Some(wait) = reveal.and_then(|age| INITIAL_HOLD.checked_sub(age)) {
        ui.request_repaint_after(wait.max(std::time::Duration::from_millis(1)));
    }
    let browsing = !has_query && state.selected_category.is_none();

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // --- Top Search & Scope Header (`settingsWidgets.css`: `height: 30px`, `14px` top) ---
            ui.container(Style::column().w_fill().px(24).pt(14).pb(14).gap(10))
                .children(|ui| {
                    ui.container(Style::row().w_fill().items_center())
                        .children(|ui| {
                            let focus_search = state.focus_search_pending;
                            state.focus_search_pending = false;
                            let placeholder = if nls.is_empty() {
                                "Search settings"
                            } else {
                                nls.lookup_plain(crate::nls::keys::SETTINGS_SEARCH_PLACEHOLDER)
                            };
                            let mut clear_clicked = false;
                            let mut selected_filter = None;
                            let search_resp = VscTextInput::show_with_trailing_sized(
                                ui,
                                &mut state.query,
                                crate::vsc_ui::text_input::InputHint::EditorPlaceholder(placeholder),
                                0.0,
                                26.0,
                                focus_search,
                                |ui, _| {
                                    if has_query {
                                        ui.container(
                                            Style::row()
                                                .h(18)
                                                .px(6)
                                                .rounded(3)
                                                .items_center(),
                                        )
                                        .children(|ui| {
                                            if match_count == 1 {
                                                ui.text("1 Setting Found")
                                                    .text_size(11)
                                                    .text_color(muted);
                                            } else {
                                                ui.text(format_args!(
                                                    "{match_count} Settings Found"
                                                ))
                                                .text_size(11)
                                                .text_color(muted);
                                            }
                                        });
                                    }
                                    {
                                        // The disabled action overlays the empty field. Reserve
                                        // text space for it as soon as a query is present.
                                        let icon = Style::row().size(22, 22).rounded(3).center();
                                        let (_, clr_r) = ui
                                            .container(if show_clear { icon } else { icon.absolute().right(24).top(2) })
                                            .hover(|s| if show_clear {s.bg(hover_bg)} else {s})
                                            .children_with_response(|ui| {
                                                render_codicon(
                                                    ui, icons, font_kinds, "clear-all", "×", 16.0,
                                                    if show_clear {icon_fg} else {pal.disabled_fg},
                                                );
                                            });
                                        crate::vsc_ui::action::bind(ui, &clr_r, "settings.action.clearSearchResults", "Clear Settings Search Input");
                                        if show_clear && clr_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if show_clear && clr_r.clicked() {
                                            clear_clicked = true;
                                        }
                                    }
                                    let (_, flt_r) = ui
                                        .container(Style::row().size(22, 22).rounded(3).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui, icons, font_kinds, "filter", "∇", 16.0, icon_fg,
                                            );
                                        });
                                    selected_filter = super::actions::filter(ui, &flt_r);
                                    if flt_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                },
                            )
                            .response;
                            if let Some(filter) = selected_filter {
                                super::actions::toggle_filter(&mut state.query, filter);
                                ui.focus(&search_resp);
                                state.mark_dirty();
                            }
                            if clear_clicked {
                                ui.focus(&search_resp);
                                state.query.clear();
                            }
                            // settingsEditor2.ts SEARCH_DEBOUNCE applies only to user input.
                            if search_resp.changed() || clear_clicked {
                                state.schedule_search(ui.elapsed());
                            }
                            if let Some(due) = state.search_due {
                                if ui.elapsed() >= due {
                                    state.search_due = None;
                                    ui.request_repaint();
                                } else {
                                    ui.request_repaint_after(due - ui.elapsed());
                                }
                            }
                            if search_resp.focused() {
                                any_input_focused = true;
                            }
                        });

                    // Scope tabs (`User` / `Workspace` / optional `Folder`) + `Backup and Sync Settings`.
                    ui.container(Style::row().w_fill().items_start().justify_between())
                        .children(|ui| {
                            if !pal.modern_ui {
                                ui.container(Style::row().absolute().left(0).right(0).bottom(0).h(1)
                                    .bg(to_cpui_color(c.panel_border)));
                            }
                            ui.container(Style::row().items_center())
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
                                if pal.modern_ui {
                                    let (_, tab_r) = ui
                                        .container(
                                            Style::row()
                                                .h(22)
                                                .px(8)
                                                .rounded(4)
                                                .bg(if is_active {
                                                    to_cpui_color(c.list_inactive_selection_bg)
                                                } else {
                                                    transparent()
                                                })
                                                .items_center(),
                                        )
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            setting_text(ui, tab.label())
                                                .font_semibold()
                                                .text_color(if is_active { to_cpui_color(c.modern_tab_active_fg) } else { fg.alpha(0.9) });
                                        });
                                    crate::vsc_ui::action::bind(ui,&tab_r,"",tab.label());
                                    if tab_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if tab_r.clicked() && !is_active {
                                        action = SettingsEditorAction::SelectScope(tab);
                                    }
                                } else {
                                    // settingsEditor2.css:73–76,140–155: label padding and both bottom borders.
                                    let tab_h = crate::vsc_ui::system_font::system_font().size * 1.4 + 7.0 + 6.5;
                                    let (_, tab_r) = ui
                                        .container(Style::column().h(tab_h + 2.0))
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().h(tab_h).px(8).items_center())
                                                .children(|ui| {
                                                    setting_text(ui, tab.label())
                                                        .text_color(if is_active { pal.settings_header_fg } else { fg.alpha(0.9) });
                                                });
                                            ui.container(Style::row().w_fill().h(1).bg(
                                                if is_active { pal.settings_header_fg } else { border },
                                            ))
                                            .children(|_| {});
                                        });
                                    crate::vsc_ui::action::bind(ui,&tab_r,"",tab.label());
                                    if tab_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if tab_r.clicked() && !is_active {
                                        action = SettingsEditorAction::SelectScope(tab);
                                    }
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
                                                .bg(if selected {
                                                    active_bg
                                                } else {
                                                    border.alpha(0.25)
                                                })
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
                            // Right-aligned primary action matching live Electron `06_03` (`x=836..1001, h=26`).
                            let (_, sync_r) = ui
                                .container(
                                    Style::row()
                                        .h(26.0)
                                        .px(7.0)
                                        .rounded(crate::vsc_ui::CORNER_RADIUS_SMALL)
                                        .bg(pal.btn_bg)
                                        .center(),
                                )
                                .hover(|s| s.bg(pal.btn_hover_bg))
                                .children_with_response(|ui| {
                                    ui.text("Backup and Sync Settings")
                                        .text_size(12)
                                        .font_semibold()
                                        .text_color(pal.btn_fg);
                                });
                            crate::vsc_ui::action::bind(ui, &sync_r, "", "Backup and Sync Settings");
                            if sync_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                        });
                });

            // Status / error banner (e.g. validation, save, import confirmation).
            if let Some((is_err, msg)) = state.status_banner.as_ref() {
                let tone = if *is_err { err_fg } else { accent };
                ui.container(Style::row().w_fill().px(24).py(6).bg(tone.alpha(0.14)))
                    .children(|ui| {
                        ui.text(msg.as_str()).text_size(11).text_color(fg);
                    });
                ui.container(Style::row().w_fill().h(1).bg(tone.alpha(0.4)))
                    .children(|_| {});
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
                ui.container(Style::row().w_fill().h(1).bg(warn_fg.alpha(0.35)))
                    .children(|_| {});
            }

            // --- Split Body: Inset Category TOC Rail (w=200) + Borderless Settings List ---
            ui.container(Style::row().fill().overflow_hidden())
                .children(|ui| {
                    ui.container(
                        Style::column()
                            .w(200)
                            .h_fill()
                            .bg(bg)
                            .pl(24)
                            .pr(8)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        if has_query && !state.rows.is_empty() {
                            // Filtered TOC rail (`06_03` golden: `v Text Editor (1)` / `Minimap (1)`).
                            let first_cat = localized_settings_category(
                                super::filter::toc_group(
                                    state.rows[0].category.as_str(),
                                    state.rows[0].key.as_str(),
                                ),
                                nls,
                            );
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .pl(11)
                                    .pr(8)
                                    .gap(3)
                                    .rounded(4)
                                    .items_center(),
                            )
                            .children(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    "chevron-down",
                                    "▾",
                                    16.0,
                                    if pal.is_dark { fg.alpha(0.9) } else { crate::vsc_ui::codicon_ink(fg.alpha(0.9)) },
                                );
                                render_toc_label(ui, first_cat, fg, match_count);
                            });
                            if state.rows.len() == 1
                                && let Some((_, subgroup)) = state.rows[0].display_category.rsplit_once(" › ")
                            {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .h(22)
                                        // abstractTree.ts TreeRenderer adds 8px per level.
                                        .pl(30 + 8)
                                        .gap(3)
                                        .pr(8)
                                        .rounded(4)
                                        .items_center(),
                                )
                                .children(|ui| {
                                    render_toc_label(ui, subgroup, fg, match_count);
                                });
                            }
                            return;
                        }

                        let all_active = state.selected_category.is_none();
                        let (label, all_r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .pl(11)
                                    .pr(8)
                                    .gap(3)
                                    .rounded(4)
                                    .items_center()
                                    .bg(transparent()),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.container(Style::row().w(16).h(16)).children(|_| {});
                                category_title(ui, localized_settings_category("Commonly Used", nls), all_active, fg)
                            });
                        if all_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if all_r.clicked() || label.clicked() {
                            action = SettingsEditorAction::SelectCategory(None);
                        }

                        for cat in &state.categories {
                            let is_active = state.selected_category.as_deref() == Some(cat.as_str());
                            let cat_label = localized_settings_category(cat.as_str(), nls);
                            let (label, cat_r) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(22)
                                        .pl(11)
                                        .pr(8)
                                        .gap(3)
                                        .rounded(4)
                                        .items_center()
                                        .bg(transparent()),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        "chevron-right",
                                        "▸",
                                        16.0,
                                        if is_active { fg } else { fg.alpha(0.9) },
                                    );
                                    category_title(ui, cat_label, is_active, fg)
                                });
                            if cat_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if cat_r.clicked() || label.clicked() {
                                action = SettingsEditorAction::SelectCategory(Some(cat.clone()));
                            }
                        }
                    });

                    // settingsEditor2.css draws the sash over the split, outside the row layout.
                    ui.container(Style::column().absolute().left(200).top(0).bottom(0).w(1)
                        .bg(to_cpui_color(c.panel_border)));

                    let scope = state.scope_tab;
                    let lang_ref = state.parsed_filter.lang_filter.as_deref();
                    let raw_maps = ScopeRawMaps {
                        user: &state.user_raw,
                        workspace: &state.workspace_raw,
                        folder: &state.folder_raw,
                    };
                    crate::vsc_ui::VscScrollArea::new()
                        .fill()
                        .settings_tree(has_query && match_count != 0)
                        .resume_fade(reveal.and_then(initial_thumb_opacity))
                        .px(24.0)
                        .children(ui, |ui| {
                            ui.container(Style::column().w_fill())
                                .children(|ui| {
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
                                    let mut common = browsing;
                                    if common {
                                        let title = localized_settings_category("Commonly Used", nls);
                                        group_heading(ui, title, pal.settings_header_fg);
                                    }
                                    for row in &mut state.rows {
                                        if common && super::filter::common_rank(&row.key) == usize::MAX {
                                            group_heading(ui, "All Settings", pal.settings_header_fg);
                                            common = false;
                                        }
                                        let row_id = stable_key_hash(&row.key);
                                        ui.key(row_id, |ui| {
                                            let row_act = render_setting_row(
                                                ui,
                                                row,
                                                icons,
                                                font_kinds,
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
        });

    state.input_focused = any_input_focused;
    action
}

// settingsTree.ts attaches the hover to the title, leaving the twistie and
// space beyond the text available to the enclosing tree row.
fn category_title(ui: &mut Ui<'_>, title: &str, active: bool, fg: cpui::Color) -> cpui::Response {
    let (_, response) = ui.container(Style::row().items_center()).children_with_response(|ui| {
        let label = setting_text(ui, title).truncate().text_color(if active { fg } else { fg.alpha(0.9) });
        if active { label.font_bold(); }
    });
    crate::vsc_ui::VscHoverTooltip::show_element_label(ui, &response, title);
    response
}

// workbench/browser/media/style.css:12 — settings inherit the workbench system font.
pub(super) fn setting_text<'u, 'a>(
    ui: &'u mut Ui<'a>, text: impl std::fmt::Display,
) -> cpui::Element<'u, 'a, cpui::Text> {
    let font = crate::vsc_ui::system_font::system_font();
    ui.text(text).font(font.kind).letter_spacing(font.letter_spacing).text_size(font.size)
}

// settingsTree.ts estimateHeight and settingsEditor2.css .settings-group-level-1.
fn group_heading(ui: &mut Ui<'_>, title: &str, color: cpui::Color) {
    ui.container(Style::row().w_fill().h(42).pl(15).items_center()).children(|ui| {
        ui.text(title).font(crate::vsc_ui::system_font::system_font().kind)
            .text_size(26).font_semibold().text_color(color).truncate();
    });
}

// settingsEditor2.css:312–324 keeps the count separate, with a 3px gap.
fn render_toc_label(ui: &mut Ui<'_>, label: &str, fg: cpui::Color, count: usize) {
    let font = crate::layout::sidebar_font(ui, fg);
    // Center the CSS ascent/descent box instead of cpui's capital height.
    let m = ui.font_system().metrics(font);
    let offset = m.ascent.round() - m.descent.round() - m.cap_height;
    let width = crate::vsc_ui::floating_menu::text_width(ui, label).round();
    let natural = ui.font_system().measure(font, label).ceil();
    ui.container(Style::row().w(width).h(22).items_center()).children(|ui| {
        setting_text(ui, label).font_weight(font.weight).mt(offset).w(natural).truncate().text_color(fg.alpha(0.9))
            .aria_label(format_args!("{label} ({count})"));
    });
    // The label already announces the count.
    setting_text(ui, format_args!("({count})")).font_weight(font.weight).mt(offset).text_color(fg.alpha(0.72)).aria_label("");
}

// scrollableElement.ts:694 and scrollbars.css:13–27. The first laid-out
// viewport starts fully revealed, after the 100ms entry transition.
const INITIAL_HOLD: std::time::Duration = crate::vsc_ui::SCROLLBAR_HIDE_DELAY
    .saturating_sub(std::time::Duration::from_millis(100));

fn initial_thumb_opacity(elapsed: std::time::Duration) -> Option<f32> {
    let fade = elapsed.saturating_sub(INITIAL_HOLD).as_secs_f32() / 0.8;
    (fade < 1.0).then_some(1.0 - fade)
}

#[test]
fn settings_thumb_fades_to_hidden() {
    use std::time::Duration;
    assert_eq!(initial_thumb_opacity(Duration::ZERO), Some(1.0));
    assert_eq!(initial_thumb_opacity(Duration::from_millis(800)), Some(0.5));
    assert_eq!(initial_thumb_opacity(Duration::from_millis(1200)), None);
}
