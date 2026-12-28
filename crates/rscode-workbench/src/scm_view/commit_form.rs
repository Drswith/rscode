//! Single-repo Source Control commit form (`26px` autogrow input + `26px` split Commit button)
//! and `Changes` repository pane header (`ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/scm/browser/media/scm.css`
//! - `src/vs/workbench/contrib/scm/browser/scmViewPane.ts`

use std::collections::HashMap;

use cpui::{Color, CursorIcon, Key, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use super::repo_section::{render_group_header, render_scm_file_row};
use super::{ScmAction, ScmViewState};
use crate::extensions::ExtensionsState;
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{PaneDescriptor, PaneStackColors, PaneStackEvent, VscPaneStack};
use crate::vsc_ui::{VscButton, VscButtonKind, VscSplitButton, VscTextInput, vsc_dropdown_menu};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Renders the single-repository SCM panel (`Changes` pane header, `26px` autogrow commit box,
/// `9px` gap, `26px` `VscSplitButton`, inline errors/discard confirmation, and change groups).
#[allow(clippy::too_many_arguments)]
pub(super) fn render_single_repo(
    state: &mut ScmViewState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ScmAction {
    let colors = &theme.colors;
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let err_fg = to_cpui_color(colors.editor_error_fg);
    let err_bg = err_fg.alpha(0.14);
    let warn_fg = to_cpui_color(colors.editor_warning_fg);
    let warn_bg = warn_fg.alpha(0.14);
    let accent_bg = to_cpui_color(colors.button.background);
    let is_loading = state.has_git_repo && state.snapshot.is_none();
    let loading_phase = is_loading.then(|| ScmViewState::loading_bar_phase(ui.elapsed()));

    let mut action = ScmAction::None;
    let mut commit_focused = false;

    ui.column().fill().gap(0).children(|ui| {
        // Top 2px indeterminate progress bar while awaiting first async Git snapshot.
        if let Some(phase) = loading_phase {
            ui.container(Style::row().w_fill().h(2).overflow_hidden().bg(hover_bg))
                .children(|ui| {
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
                });
            ui.request_repaint();
        }

        if !state.has_git_repo && state.snapshot.is_none() {
            ui.column().fill().px(12).pt(8).gap(6).children(|ui| {
                ui.text("No Git repository open.").text_size(11).text_color(muted);
            });
            return;
        }

        // scm.contribution.ts registers Changes and Graph at equal weight.
        let modern = crate::vsc_ui::VscPalette::current().modern_ui;
        let pane = |i: usize, key, title| PaneDescriptor {
            key,
            title,
            expanded: state.pane_expanded[i],
            ratio: state.pane_weights[i],
            min_body_h: 120.0, // paneview.ts vertical minimum
        };
        let panes = [
            pane(0, "scm", if modern { "Changes" } else { "CHANGES" }),
            pane(1, "scm.history", if modern { "Graph" } else { "GRAPH" }),
        ];
        let bg = to_cpui_color(colors.side_bar_bg);
        let icon = to_cpui_color(colors.icon_fg);
        let palette = PaneStackColors {
            header_bg: bg,
            header_hover_bg: bg,
            header_fg: fg,
            chevron_fg: icon,
            header_border: to_cpui_color(colors.side_bar_border),
            sash_hover_border: to_cpui_color(colors.widget_surface.sash_hover_border),
            show_header_border: true,
        };
        let mut stack = state.panes;
        let count = if state.git_provider_active { 2 } else { 1 };
        let mut header_action = ScmAction::None;
        let mut chevron_click = None;
        let event = VscPaneStack::show(
            ui,
            state,
            &mut stack,
            &panes[..count],
            palette,
            |_, ui, idx, expanded, tint| {
                let (name, fallback) = if expanded {
                    ("chevron-down", "▾")
                } else {
                    ("chevron-right", "▸")
                };
                let (_, chev_resp) = ui
                    .container(
                        Style::row()
                            .size(if modern { 17 } else { 14 }, 16)
                            .pl(if modern { 2 } else { 0 })
                            .center(),
                    )
                    .children_with_response(|ui| {
                        // Modern Changes ink sits 2px lower in Electron. Keep the slot centered.
                        ui.row().mt(if modern && idx == 0 && expanded { 2 } else { 0 }).children(|ui| {
                            render_codicon(ui, icons, font_kinds, name, fallback, 16.0, tint);
                        });
                    });
                if chev_resp.clicked() {
                    chevron_click = Some(idx);
                }
                if idx == 1 {
                    super::graph::record_graph_chevron(chev_resp.rect());
                }
            },
            |state, ui, i, _| {
                if i == 0 {
                    ui.row().h(20).pr(if modern { 1 } else { 4 }).items_center().children(|ui| {
                        header_action =
                            render_changes_actions(ui, theme, hover_bg, icons, font_kinds, keymap, when_ctx);
                    });
                } else {
                    // scm.css:856 and extensions/git/package.json scm/history/title.
                    ui.row().h(20).gap(4).pr(if modern { 1 } else { 4 }).items_center().children(|ui| {
                        let (_, auto_resp) = ui
                            .container(Style::row().h(20).pr(4).items_center())
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "git-branch", "⑂", 16.0, icon);
                                ui.text("Auto").text_size(11).text_color(icon);
                            });
                        super::graph::record_graph_auto(auto_resp.rect());
                        // Remote operations require a Git history provider. Only refresh is local.
                        let remote = match state.branch_has_upstream {
                            Some(true) => Some(("repo-push", "Push (unavailable)")),
                            Some(false) => Some(("cloud-upload", "Publish Branch (unavailable)")),
                            None => None,
                        };
                        for (name, tip) in [
                            Some(("target", "Reveal Current Commit (unavailable)")),
                            Some(("git-fetch", "Fetch (unavailable)")),
                            Some(("repo-pull", "Pull (unavailable)")),
                            remote,
                            Some(("refresh", "Refresh")),
                            Some(("more", "More Actions (unavailable)")),
                        ].into_iter().flatten() {
                            let cmd = (name == "refresh").then_some(CommandId::GIT_REFRESH);
                            let tint = if name == "repo-pull" && state.branch_has_upstream != Some(true) {
                                to_cpui_color(colors.disabled_fg)
                            } else {
                                icon
                            };
                            let (_, btn) = ui
                                .container(Style::row().size(20, 20).rounded(4).center())
                                .hover(|s| if cmd.is_some() { s.bg(hover_bg) } else { s })
                                .children_with_response(|ui| {
                                    if name == "more" {
                                        super::render_toolbar_more(ui, icons, font_kinds, tint);
                                    } else {
                                        render_codicon(ui, icons, font_kinds, name, "", 16.0, tint);
                                    }
                                });
                            super::graph::record_graph_toolbar_button(name, btn.rect());
                            workbench_tooltip(ui, &btn, tip, cmd, Side::Bottom, keymap, when_ctx);
                            if cmd.is_some() {
                                if btn.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if btn.clicked() {
                                    header_action = ScmAction::Refresh;
                                }
                            }
                        }
                    });
                }
            },
            |_, _, i, resp| {
                if i == 1 {
                    super::graph::record_graph_header(resp.rect());
                }
            },
            |state, ui, i, _| {
                if i == 1 {
                    let graph_act =
                        super::graph::render_graph_pane(state, ui, theme, icons, font_kinds);
                    if graph_act != ScmAction::None {
                        action = graph_act;
                    }
                    return;
                }
                ui.column().fill().gap(5).children(|ui| {
                    // `scm.css:409,544`: Modern `x=61 w=273` (`pl=12, pr=12`); Classic `x=67 w=268` (`pl=19, pr=12`).
                    let modern_scm = crate::vsc_ui::VscPalette::current().modern_ui;
                    ui.column()
                        .w_fill()
                        .pl(if modern_scm { 13 } else { 19 })
                        .pr(if modern_scm { 13 } else { 12 })
                        .pt(if modern_scm { 5 } else { 4 })
                        .gap(9)
                        .children(|ui| {
                            state.focus_commit_pending = false;
                            let placeholder = state.commit_placeholder.as_str();
                            let msg_out = VscTextInput::show_autogrow(
                                ui,
                                "scm.commit_message",
                                &mut state.commit_message,
                                placeholder,
                                26.0,
                                134.0,
                                false,
                            );
                            state.commit_input_rect = Some(msg_out.outer_rect);
                            if msg_out.response.focused() {
                                commit_focused = true;
                                if ui.input().command && ui.take_key(Key::Enter) {
                                    action = ScmAction::Commit;
                                }
                            }

                            // Locked `26px` `VscSplitButton` (`[✓ Commit | ▾]`).
                            let split_act = render_split_commit_button(ui, keymap, when_ctx);
                            if split_act != ScmAction::None {
                                action = split_act;
                            }

                            if let Some(err) = &state.error_message {
                                ui.container(
                                    Style::row()
                                        .w_fill()
                                        .px(8)
                                        .py(6)
                                        .rounded(3)
                                        .bg(err_bg)
                                        .border(1, err_fg.alpha(0.45)),
                                )
                                .children(|ui| {
                                    ui.text(err.as_str())
                                        .text_size(11)
                                        .truncate()
                                        .w_fill()
                                        .text_color(err_fg);
                                });
                            } else if let Some(status) = &state.status_message {
                                ui.text(status.as_str())
                                    .text_size(11)
                                    .truncate()
                                    .w_fill()
                                    .text_color(muted);
                            }

                            if let Some(pending_path) = state.pending_discard.clone() {
                                ui.container(
                                    Style::column()
                                        .w_fill()
                                        .p(8)
                                        .gap(6)
                                        .rounded(4)
                                        .bg(warn_bg)
                                        .border(1, warn_fg.alpha(0.55)),
                                )
                                .children(|ui| {
                                    ui.text(state.pending_discard_prompt.as_str())
                                        .text_size(11)
                                        .font_semibold()
                                        .truncate()
                                        .w_fill()
                                        .text_color(fg);
                                    ui.row().w_fill().gap(6).justify_end().children(|ui| {
                                        if VscButton::show(ui, "Cancel", VscButtonKind::Secondary, true)
                                            .clicked()
                                        {
                                            action = ScmAction::CancelDiscard;
                                        }
                                        if VscButton::show(ui, "Discard", VscButtonKind::Danger, true)
                                            .clicked()
                                        {
                                            action = ScmAction::ConfirmDiscard(pending_path);
                                        }
                                    });
                                });
                            }
                        });

                    let Some(snap) = &state.snapshot else {
                        return;
                    };

                    let mut list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
                    // keyboardFocusOnly.css suppresses pointer focus rings on Modern surfaces.
                    if !ui.input().shortcuts.is_empty() {
                        state.mouse_focus = false;
                    }
                    if modern_scm && state.mouse_focus && crate::focus_zone::context_menu_target().is_none() {
                        list_colors.focus_border = crate::transparent();
                    }
                    if state.focus_only {
                        list_colors.active_selection_bg = if crate::focus_zone::context_menu_target().is_some() {
                            crate::transparent()
                        } else {
                            to_cpui_color(colors.list_focus_bg)
                        };
                        list_colors.inactive_selection_bg = crate::transparent();
                    }
                    let mut focused_row_key = state.focused_row_key;
                    let view_as_tree = state.view_as_tree;
                    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                        ui.column()
                            .w_fill()
                            .px(if modern_scm { 5 } else { 0 })
                            .gap(0)
                            .children(|ui| {
                                if !snap.staged.is_empty() {
                                    let (toggled, hdr_act) = render_group_header(
                                        ui,
                                        "Staged Changes",
                                        state.staged_count_str.as_str(),
                                        state.staged_expanded,
                                        true,
                                        true,
                                        fg,
                                        to_cpui_color(colors.icon_fg),
                                        hover_bg,
                                        icons,
                                        font_kinds,
                                        keymap,
                                        when_ctx,
                                    );
                                    if toggled {
                                        state.staged_expanded = !state.staged_expanded;
                                    }
                                    if hdr_act != ScmAction::None {
                                        action = hdr_act;
                                    }
                                    if state.staged_expanded {
                                        for (idx, entry) in snap.staged.iter().enumerate() {
                                            let row_act = render_scm_file_row(
                                                ui,
                                                super::reveal::STAGED + idx as u64,
                                                entry,
                                                true,
                                                view_as_tree,
                                                fg,
                                                muted,
                                                hover_bg,
                                                list_colors,
                                                &mut focused_row_key,
                                                theme,
                                                icons,
                                                icon_bitmaps,
                                                font_kinds,
                                                keymap,
                                                when_ctx,
                                                extensions,
                                                nls,
                                            );
                                            if row_act != ScmAction::None {
                                                action = row_act;
                                            }
                                        }
                                    }
                                }

                                let (toggled, hdr_act) = render_group_header(
                                    ui,
                                    "Changes",
                                    state.changes_count_str.as_str(),
                                    state.changes_expanded,
                                    false,
                                    !snap.working_tree.is_empty(),
                                    fg,
                                    to_cpui_color(colors.icon_fg),
                                    hover_bg,
                                    icons,
                                    font_kinds,
                                    keymap,
                                    when_ctx,
                                );
                                if toggled {
                                    state.changes_expanded = !state.changes_expanded;
                                }
                                if hdr_act != ScmAction::None {
                                    action = hdr_act;
                                }
                                if state.changes_expanded {
                                    for (idx, entry) in snap.working_tree.iter().enumerate() {
                                        let row_act = render_scm_file_row(
                                            ui,
                                            super::reveal::WORKING + idx as u64,
                                            entry,
                                            false,
                                            view_as_tree,
                                            fg,
                                            muted,
                                            hover_bg,
                                            list_colors,
                                            &mut focused_row_key,
                                            theme,
                                            icons,
                                            icon_bitmaps,
                                            font_kinds,
                                            keymap,
                                            when_ctx,
                                            extensions,
                                            nls,
                                        );
                                        if row_act != ScmAction::None {
                                            action = row_act;
                                        }
                                    }
                                }
                            });
                    });
                    if matches!(action, ScmAction::OpenDiff { .. }) {
                        state.focus_only = false;
                    } else if focused_row_key != state.focused_row_key {
                        state.focus_only = matches!(
                            crate::focus_zone::context_menu_target(),
                            Some(crate::focus_zone::ContextMenuTarget::ScmRow(_))
                        );
                    }
                    state.focused_row_key = focused_row_key;
                });
            },
        );
        state.panes = stack;
        match chevron_click.map_or(event, PaneStackEvent::ToggleExpanded) {
            PaneStackEvent::ToggleExpanded(i) if header_action == ScmAction::None => {
                state.pane_expanded[i] = !state.pane_expanded[i];
            }
            PaneStackEvent::ResizedPair {
                upper_ratio,
                lower_ratio,
                ..
            } => {
                state.pane_weights = [upper_ratio, lower_ratio];
            }
            _ => {}
        }
        if header_action != ScmAction::None {
            action = header_action;
        }
    });

    state.commit_input_focused = commit_focused;
    action
}

fn render_changes_actions(
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    hover_bg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> ScmAction {
    let mut act = ScmAction::None;
    let icon_fg = to_cpui_color(theme.colors.icon_fg);
    let mut more_resp = None;
    ui.row().gap(4).items_center().children(|ui| {
        for (icon, fallback, tip, cmd, emit) in [
            (
                "check",
                "✓",
                "Commit",
                Some(CommandId::GIT_COMMIT),
                ScmAction::Commit,
            ),
            (
                "refresh",
                "↻",
                "Refresh",
                Some(CommandId::GIT_REFRESH),
                ScmAction::Refresh,
            ),
        ] {
            let (_, btn) = ui
                .container(Style::row().size(20, 20).rounded(4).center())
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    render_codicon(ui, icons, font_kinds, icon, fallback, 16.0, icon_fg);
                });
            if btn.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(ui, &btn, tip, cmd, Side::Bottom, keymap, when_ctx);
            if btn.clicked() {
                act = emit;
            }
        }
        let (_, resp) = ui
            .container(Style::row().size(20, 20).rounded(4).center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                super::render_toolbar_more(ui, icons, font_kinds, icon_fg);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        workbench_tooltip(ui, &resp, "More Actions...", None, Side::Bottom, keymap, when_ctx);
        more_resp = Some(resp);
    });

    if let Some(resp) = &more_resp {
        let mut routes: [(usize, ScmAction); 3] =
            [(0, ScmAction::None), (0, ScmAction::None), (0, ScmAction::None)];
        let chosen = vsc_dropdown_menu(ui, resp, |menu| {
            routes[0] = (menu.item("Stage All Changes").id(), ScmAction::StageAll);
            routes[1] = (menu.item("Unstage All Changes").id(), ScmAction::UnstageAll);
            menu.separator();
            routes[2] = (menu.item("Refresh").id(), ScmAction::Refresh);
        });
        if let Some(id) = chosen {
            for (rid, ract) in routes {
                if rid == id {
                    act = ract;
                    break;
                }
            }
        }
    }

    act
}

fn render_split_commit_button(ui: &mut Ui<'_>, keymap: &KeychordMachine, when_ctx: WhenContext) -> ScmAction {
    let mut action = ScmAction::None;
    // scm.css:573 and button.css:113 — 16px icon, 4px per side and one outer border.
    let out = VscSplitButton::show_with_dropdown(ui, "Commit", Some("check"), true, 25.0);

    workbench_tooltip(
        ui,
        &out.primary_resp,
        "Commit",
        Some(CommandId::GIT_COMMIT),
        Side::Bottom,
        keymap,
        when_ctx,
    );
    workbench_tooltip(
        ui,
        &out.chevron_resp,
        "More Commit Actions...",
        None,
        Side::Bottom,
        keymap,
        when_ctx,
    );

    if out.primary_clicked {
        action = ScmAction::Commit;
    }

    let mut routes: [(usize, ScmAction); 4] = [
        (0, ScmAction::None),
        (0, ScmAction::None),
        (0, ScmAction::None),
        (0, ScmAction::None),
    ];
    let chosen = vsc_dropdown_menu(ui, &out.chevron_resp, |menu| {
        routes[0] = (menu.item("Commit Staged").id(), ScmAction::Commit);
        routes[1] = (menu.item("Commit All").id(), ScmAction::StageAll);
        routes[2] = (menu.item("Commit (Amend)").id(), ScmAction::Commit);
        menu.separator();
        routes[3] = (menu.item("Commit & Push").id(), ScmAction::Commit);
    });
    if let Some(id) = chosen {
        for (rid, ract) in routes {
            if rid == id {
                action = ract;
                break;
            }
        }
    }

    action
}
