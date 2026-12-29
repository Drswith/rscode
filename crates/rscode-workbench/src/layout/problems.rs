//! Problems view and its panel title actions.

use crate::explorer::row::ROW_HEIGHT;
use cpui::{CursorIcon, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, WhenContext};

use crate::menus::ProblemContextAction;
use crate::menus::builders::render_problem_context_menu;
use crate::vsc_ui::{VscBadge, VscBadgeTone, VscTextInput};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

use super::{DiagnosticsStore, ProblemJumpTarget, severity_style};

pub(super) fn matches_filter(text: &str, query: &str) -> bool {
    query.is_empty()
        || text
            .as_bytes()
            .windows(query.len())
            .any(|part| part.eq_ignore_ascii_case(query.as_bytes()))
}

#[test]
fn problem_filter_matches_ascii_case_without_folding_unicode() {
    assert!(matches_filter("诊断/Main.rs", "main.RS"));
    assert!(matches_filter("", ""));
    assert!(!matches_filter("Résumé", "RESUME"));
}

/// Renders the inline `PROBLEMS` filter input and Collapse/Expand All controls inside the
/// top Panel header row (`08_06_bottom_panel_problems_and_output_toolbar.png`, `markersViewActions.css`).
pub fn render_problems_header_actions(
    ui: &mut Ui<'_>,
    store: &mut DiagnosticsStore,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let _scope = crate::vsc_ui::tooltip::enter_hover_group(crate::vsc_ui::HoverGroup::PanelActions);
    let icon_fg = to_cpui_color(theme.colors.icon_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let has_groups = !store.file_groups.is_empty();
    let all_collapsed = has_groups && store.collapsed_files.len() >= store.file_groups.len();
    let mut collapse_all_clicked = false;
    let mut expand_all_clicked = false;

    ui.row().gap(4).items_center().children(|ui| {
        // views.css gives the light theme an extra pixel of filter height.
        let height = if theme.is_dark { 24.0 } else { 25.0 };
        ui.container(Style::row().w(200).h(24).items_center())
            .children(|ui| {
                let input = VscTextInput::show_panel_filter(
                    ui,
                    &mut store.filter_text,
                    "Filter (e.g. text, **/*.ts, !**/n...",
                    height,
                    to_cpui_color(theme.colors.panel_input_border),
                );
                // views.css: a 16px glyph with 2px padding and Classic action spacing.
                let action_size = if crate::vsc_ui::VscPalette::current().modern_ui {
                    20
                } else {
                    24
                };
                let (_, filter) = ui
                    .container(
                        Style::row()
                            .absolute()
                            .right(0.0)
                            .top(0)
                            .bottom(0)
                            .w(action_size)
                            .center(),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "filter", "⏷", 16.0, icon_fg);
                    });
                if filter.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                } else {
                    crate::vsc_ui::action::bind(
                        ui,
                        &input.response,
                        "",
                        "Filter (e.g. text, **/*.ts, !**/node_modules/**, @source:ts)",
                    );
                }
                crate::vsc_ui::action::bind(ui, &filter, "", "More Filters...");
                // markers.contribution.ts: ViewFilterSubmenu.
                let mut routes = [None; 5];
                let selected = crate::vsc_ui::vsc_dropdown_menu_on_press(ui, &filter, |menu| {
                    for (slot, (label, checked)) in [
                        ("Show Errors", !store.hidden_severities[0]),
                        ("Show Warnings", !store.hidden_severities[1]),
                        ("Show Infos", !store.hidden_severities[2]),
                        ("Show Active File Only", store.active_only),
                        ("Show Excluded Files", !store.hide_excluded),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if slot == 3 {
                            menu.separator();
                        }
                        routes[slot] = Some(menu.item(label).checked(checked).id());
                    }
                });
                if selected.is_some() {
                    match routes.iter().position(|id| *id == selected) {
                        Some(i @ 0..=2) => store.hidden_severities[i] ^= true,
                        Some(3) => store.active_only ^= true,
                        Some(4) => store.hide_excluded ^= true,
                        _ => {}
                    }
                }
            });
        let query = store.filter_text.trim();
        if !query.is_empty() {
            let matched = store
                .rows
                .iter()
                .filter(|r| store.row_matches_filter(r))
                .count();
            let mut buf = [0u8; 20];
            let txt = fmt_usize(matched, &mut buf);
            let _ = VscBadge::new(txt).tone(VscBadgeTone::Neutral).show(ui);
        }
        if !store.table {
            let (icon, fallback) = if all_collapsed {
                ("expand-all", "⊞")
            } else {
                ("collapse-all", "⊟")
            };
            let (_, btn_resp) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, icon_fg);
                });
            crate::vsc_ui::action::bind(
                ui,
                &btn_resp,
                "workbench.actions.treeView.workbench.panel.markers.view.collapseAll",
                if all_collapsed {
                    "Expand All"
                } else {
                    "Collapse All"
                },
            );
            if btn_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if btn_resp.clicked() && has_groups {
                if all_collapsed {
                    expand_all_clicked = true;
                } else {
                    collapse_all_clicked = true;
                }
            }
        }
        let (view_icon, command, title) = if store.table {
            (
                "list-tree",
                "workbench.actions.table.workbench.panel.markers.view.viewAsTree",
                "View as Tree",
            )
        } else {
            (
                "list-flat",
                "workbench.actions.table.workbench.panel.markers.view.viewAsTable",
                "View as Table",
            )
        };
        let (_, tbl_resp) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, view_icon, "☰", 16.0, icon_fg);
            });
        crate::vsc_ui::action::bind(ui, &tbl_resp, command, title);
        if tbl_resp.clicked() {
            store.table ^= true;
        }
        if tbl_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
    });

    if collapse_all_clicked {
        store.collapse_all_files();
    } else if expand_all_clicked {
        store.expand_all_files();
    }
}

/// Renders the pure-CPU `PROBLEMS` bottom panel body (filter & toolbar live inline in the
/// top Panel header per `markersViewActions.css` / live Electron `08_06`).
#[allow(clippy::too_many_arguments)]
pub fn render_problems_panel(
    ui: &mut Ui<'_>,
    store: &mut DiagnosticsStore,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> (
    Option<ProblemJumpTarget>,
    Option<(usize, ProblemContextAction)>,
) {
    render_in_workspace(
        None, None, ui, store, theme, icons, font_kinds, keymap, when_ctx, nls,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_in_workspace(
    active: Option<&std::path::Path>,
    index: Option<&rscode_workspace::WorkspaceIndex>,
    ui: &mut Ui<'_>,
    store: &mut DiagnosticsStore,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> (
    Option<ProblemJumpTarget>,
    Option<(usize, ProblemContextAction)>,
) {
    let fg = to_cpui_color(theme.colors.panel_title_active_fg);
    let muted = to_cpui_color(theme.colors.panel_title_inactive_fg);
    let border = to_cpui_color(theme.colors.focus_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let mut jump = None;
    let mut ctx_action = None;
    let mut toggle_group: Option<String> = None;

    ui.container(Style::column().fill().overflow_hidden())
        .children(|ui| {
            if store.rows.is_empty() {
                ui.container(
                    Style::column()
                        .fill()
                        .border(1, border)
                        .pl(20)
                        .pr(10)
                        .pt(2)
                        .pb(6),
                )
                .children(|ui| {
                    ui.text("No problems have been detected in the workspace.")
                        .text_size(13)
                        .text_color(to_cpui_color(theme.colors.side_bar_fg));
                });
                return;
            }
            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});

            let mut any_visible = false;

            crate::vsc_ui::VscScrollArea::new()
                .fill()
                .children(ui, |ui| {
                    ui.column().w_fill().py(4).children(|ui| {
                        for (g_idx, group) in store.file_groups.iter().enumerate() {
                            let path = std::path::Path::new(&group.display_path);
                            if (store.active_only && active != Some(path))
                                || (store.hide_excluded
                                    && index.is_some_and(|ws| {
                                        !ws.children(
                                            path.parent().unwrap_or(std::path::Path::new("")),
                                        )
                                        .any(|(_, child, _)| child == path)
                                    }))
                                || !group
                                    .row_indices
                                    .iter()
                                    .any(|&ri| store.row_matches_filter(&store.rows[ri]))
                            {
                                continue;
                            }
                            any_visible = true;
                            if !store.table {
                                let collapsed = store.collapsed_files.contains(&group.display_path);
                                let (sev_icon, sev_fallback, sev_color) =
                                    severity_style(group.max_severity, theme);
                                let file_key = 0x5000_0000_u64 + g_idx as u64;

                                // Level 1: collapsible file header row with count VscBadge.
                                let mut hit = crate::explorer::row::RowInteraction::default();
                                let (hdr_resp, _) = ui.key(file_key, |ui| {
                                    ui.container(Style::row().w_fill().px(4))
                                        .children_with_response(|ui| {
                                            let (_, resp) = ui
                                                .container(
                                                    Style::row()
                                                        .w_fill()
                                                        .h(ROW_HEIGHT)
                                                        .px(8)
                                                        .gap(6)
                                                        .rounded(4)
                                                        .items_center()
                                                        .justify_between()
                                                        .overflow_hidden()
                                                        .bg(transparent()),
                                                )
                                                .hover(|s| s.bg(hover_bg))
                                                .children_with_response(|ui| {
                                                    ui.container(
                                                        Style::row()
                                                            .fill()
                                                            .gap(5)
                                                            .items_center()
                                                            .overflow_hidden(),
                                                    )
                                                    .children(|ui| {
                                                        render_codicon(
                                                            ui,
                                                            icons,
                                                            font_kinds,
                                                            if collapsed {
                                                                "chevron-right"
                                                            } else {
                                                                "chevron-down"
                                                            },
                                                            if collapsed { "▸" } else { "▾" },
                                                            12.0,
                                                            muted,
                                                        );
                                                        render_codicon(
                                                            ui,
                                                            icons,
                                                            font_kinds,
                                                            sev_icon,
                                                            sev_fallback,
                                                            13.0,
                                                            to_cpui_color(sev_color),
                                                        );
                                                        ui.text(group.file_name.as_str())
                                                            .text_sm()
                                                            .font_medium()
                                                            .text_color(fg);
                                                        if !group.parent_dir.is_empty() {
                                                            ui.text(group.parent_dir.as_str())
                                                                .text_size(11)
                                                                .truncate()
                                                                .text_color(muted);
                                                        }
                                                    });
                                                    let (_, badge) =
                                                        VscBadge::new(group.count_label.as_str())
                                                            .tone(VscBadgeTone::Neutral)
                                                            .show_with_response(ui);
                                                    hit.decoration(badge);
                                                });
                                            resp
                                        })
                                });
                                let hdr_resp = hit.target(hdr_resp);
                                if hdr_resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if hdr_resp.clicked() {
                                    toggle_group = Some(group.display_path.clone());
                                }

                                if collapsed {
                                    continue;
                                }
                            }

                            // Level 2: indented diagnostic rows.
                            for &idx in &group.row_indices {
                                let row = &store.rows[idx];
                                if !store.row_matches_filter(row) {
                                    continue;
                                }
                                let (icon_name, fallback, color) =
                                    severity_style(row.severity, theme);
                                let (resp, _) = ui.key(idx as u64, |ui| {
                                    ui.container(Style::row().w_fill().px(4))
                                        .children_with_response(|ui| {
                                            let (_, resp) = ui
                                                .container(
                                                    Style::row()
                                                        .w_fill()
                                                        .h(ROW_HEIGHT)
                                                        .pl(28)
                                                        .pr(12)
                                                        .gap(8)
                                                        .rounded(4)
                                                        .items_center()
                                                        .justify_between()
                                                        .overflow_hidden()
                                                        .bg(transparent()),
                                                )
                                                .hover(|s| s.bg(hover_bg))
                                                .children_with_response(|ui| {
                                                    ui.container(
                                                        Style::row()
                                                            .fill()
                                                            .gap(6)
                                                            .items_center()
                                                            .overflow_hidden(),
                                                    )
                                                    .children(|ui| {
                                                        render_codicon(
                                                            ui,
                                                            icons,
                                                            font_kinds,
                                                            icon_name,
                                                            fallback,
                                                            13.0,
                                                            to_cpui_color(color),
                                                        );
                                                        ui.text(row.message.as_str())
                                                            .text_sm()
                                                            .truncate()
                                                            .w_fill()
                                                            .text_color(fg);
                                                    });
                                                    if store.table {
                                                        ui.text(row.display_path.as_str())
                                                            .text_size(11)
                                                            .text_color(muted);
                                                    }
                                                    ui.text(format_args!(
                                                        "[{}, {}]",
                                                        row.line_1, row.col_1
                                                    ))
                                                    .text_size(11)
                                                    .text_color(muted);
                                                });
                                            resp
                                        })
                                });
                                if resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if resp.clicked() {
                                    jump = Some(ProblemJumpTarget {
                                        path: row.open_path.clone(),
                                        line_0: row.line_0,
                                        col_utf16: row.col_utf16,
                                    });
                                }
                                let menu_act =
                                    render_problem_context_menu(ui, &resp, keymap, when_ctx, nls);
                                if menu_act != ProblemContextAction::None {
                                    ctx_action = Some((idx, menu_act));
                                }
                            }
                        }
                        if !any_visible {
                            ui.container(Style::column().w_fill().px(14).py(8))
                                .children(|ui| {
                                    ui.text("No results found with provided filter criteria.")
                                        .text_sm()
                                        .text_color(muted);
                                });
                        }
                    });
                });
        });

    if let Some(path) = toggle_group {
        store.toggle_file_collapsed(&path);
    }

    (jump, ctx_action)
}

fn fmt_usize(mut val: usize, buf: &mut [u8; 20]) -> &str {
    if val == 0 {
        return "0";
    }
    let mut i = buf.len();
    while val > 0 {
        i -= 1;
        buf[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}
