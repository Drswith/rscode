//! Single-repo Source Control commit form (`26px` autogrow input + `26px` split Commit button)
//! and `Changes` repository pane header (`ADR-0012`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/scm/browser/media/scm.css`
//! - `src/vs/workbench/contrib/scm/browser/scmViewPane.ts`

use std::collections::HashMap;

use cpui::{Key, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use super::actions::{render_changes_actions, render_split_commit_button};
use super::repo_section::{render_group_header, render_scm_file_row};
use super::{ScmAction, ScmViewState};
use crate::extensions::ExtensionsState;
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{PaneDescriptor, PaneStackColors, PaneStackEvent, VscPaneStack};
use crate::vsc_ui::{VscButton, VscButtonKind, VscTextInput};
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
                            render_changes_actions(ui, theme, hover_bg, icons, font_kinds, keymap, when_ctx, state);
                    });
                } else {
                    // scm.css:856 and extensions/git/package.json scm/history/title.
                    ui.row().h(20).gap(4).pr(if modern { 1 } else { 4 }).items_center().children(|ui| {
                        let remote = match state.branch_has_upstream {
                            Some(true) => ("git.pushRef", "Push", "repo-push"),
                            Some(false) => ("git.publish", "Publish Branch...", "cloud-upload"),
                            None => ("", "", ""),
                        };
                        let actions = [
                            ("workbench.scm.action.graph.pickHistoryItemRefs", "History Item Reference Picker", "git-branch"),
                            ("workbench.scm.action.graph.revealCurrentHistoryItem", "Go to Current History Item", "target"),
                            ("git.fetchAll", "Fetch From All Remotes", "git-fetch"),
                            ("git.pullRef", "Pull", "repo-pull"),
                            remote,
                            ("workbench.scm.action.graph.refresh", "Refresh", "refresh"),
                        ];
                        // Only Refresh has a Graph handler, including when moved to More.
                        let toolbar = crate::vsc_ui::action::Toolbar::new(ui, "scm.history", actions.map(|a| a.0))
                            .with_titles(actions.map(|a| a.1))
                            .with_enabled(actions.map(|a| a.0 == "workbench.scm.action.graph.refresh"))
                            .with_overflow();
                        let mut has_hidden = false;
                        for (index, (command, tip, name)) in actions.into_iter().enumerate() {
                            if command.is_empty() {
                                continue;
                            }
                            if !toolbar.visible(index) {
                                has_hidden = true;
                                continue;
                            }
                            let picker = name == "git-branch";
                            let cmd = toolbar.enabled(index).then_some(CommandId::GIT_REFRESH);
                            let style = if picker {
                                Style::row().h(20).pr(4).items_center()
                            } else {
                                Style::row().size(20, 20).rounded(4).center()
                            };
                            let tint = if name == "repo-pull" && state.branch_has_upstream != Some(true) {
                                to_cpui_color(colors.disabled_fg)
                            } else {
                                icon
                            };
                            let (_, btn) = ui.container(style)
                                .hover(|s| if cmd.is_some() { s.bg(hover_bg) } else { s })
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, name, "", 16.0, tint);
                                    if picker {
                                        ui.text("Auto").text_size(11).text_color(icon);
                                    }
                                });
                            if picker {
                                super::graph::record_graph_auto(btn.rect());
                            } else {
                                super::graph::record_graph_toolbar_button(name, btn.rect());
                            }
                            let activated = toolbar.attach(ui, &btn, index);
                            if cmd.is_some() {
                                workbench_tooltip(ui, &btn, tip, cmd, Side::Bottom, keymap, when_ctx);
                                if activated {
                                    header_action = ScmAction::Refresh;
                                }
                            } else {
                                crate::vsc_ui::VscHoverTooltip::show_attached(
                                    ui, &btn, format_args!("{tip} (unavailable)"), None::<&str>, Side::Bottom,
                                );
                            }
                        }
                        let (_, more) = ui.container(Style::row().size(20, 20).rounded(4).center())
                            .hover(|s| if has_hidden { s.bg(hover_bg) } else { s })
                            .children_with_response(|ui| super::render_toolbar_more(ui, icons, font_kinds, icon));
                        super::graph::record_graph_toolbar_button("more", more.rect());
                        if has_hidden {
                            if more.hovered() {
                                ui.set_cursor(cpui::CursorIcon::Pointer);
                            }
                            workbench_tooltip(ui, &more, "More Actions...", None, Side::Bottom, keymap, when_ctx);
                            let (hidden, _) = toolbar.overflow_menu(ui, &more, keymap, when_ctx, |_| {});
                            if hidden.is_some_and(|index| toolbar.enabled(index)) {
                                header_action = ScmAction::Refresh;
                            }
                        } else {
                            toolbar.attach_overflow(ui, &more);
                            crate::vsc_ui::action::bind(ui, &more, "", "More Actions (unavailable)");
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
                                crate::vsc_ui::text_input::InputHint::EditorPlaceholder(placeholder),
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
                            let split_act = render_split_commit_button(state, ui, keymap, when_ctx);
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
                                        view_as_tree,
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
                                                false,
                                                view_as_tree,
                                                state.always_show_actions,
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
                                    view_as_tree,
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
                                            state.always_show_actions,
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
