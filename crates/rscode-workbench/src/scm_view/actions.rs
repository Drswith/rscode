//! Source control pane and split-button actions, using the Git menu contributions.
use cpui::{Color, CursorIcon, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use super::ScmAction;
use crate::menus::{MenuId, MenuWhenEnv, builders::append_commands, registry::GitMenu};
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{VscSplitButton, vsc_dropdown_menu};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_changes_actions(
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    hover_bg: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    as_tree: &mut bool,
) -> ScmAction {
    let mut act = ScmAction::None;
    let icon_fg = to_cpui_color(theme.colors.icon_fg);
    let (view_cmd, view_label) = if *as_tree {
        ("workbench.scm.action.setListViewMode", "View as List")
    } else {
        ("workbench.scm.action.setTreeViewMode", "View as Tree")
    };
    let mut more_resp = None;
    let mut show_view = false;
    ui.row().gap(4).items_center().children(|ui| {
        let actions = [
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
        ];
        let toolbar = crate::vsc_ui::action::Toolbar::new(
            ui,
            "scm.changes",
            [view_cmd, CommandId::GIT_COMMIT.0, CommandId::GIT_REFRESH.0],
        )
        .with_titles([view_label, actions[0].2, actions[1].2]);
        show_view = toolbar.visible(0);
        for (index, (icon, fallback, tip, cmd, emit)) in actions.into_iter().enumerate() {
            let index = index + 1;
            if !toolbar.visible(index) {
                continue;
            }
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
            toolbar.attach(ui, &btn, index);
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
        workbench_tooltip(
            ui,
            &resp,
            "More Actions...",
            None,
            Side::Bottom,
            keymap,
            when_ctx,
        );
        more_resp = Some(resp);
    });

    if let Some(resp) = &more_resp {
        let mut routes = Vec::new();
        let mut toggle_view = None;
        let chosen = vsc_dropdown_menu(ui, resp, |menu| {
            if show_view {
                toggle_view = Some(menu.item(view_label).id());
                menu.separator();
            }
            append_commands(
                menu,
                MenuId::ScmTitle,
                &MenuWhenEnv::from_when_context(when_ctx),
                git_action,
                &mut routes,
            );
        });
        if let Some(id) = chosen {
            if Some(id) == toggle_view {
                *as_tree = !*as_tree;
            }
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

pub(super) fn render_split_commit_button(
    ui: &mut Ui<'_>,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> ScmAction {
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

    let mut routes = Vec::new();
    let chosen = vsc_dropdown_menu(ui, &out.chevron_resp, |menu| {
        append_commands(
            menu,
            MenuId::Git(GitMenu::Commit),
            &MenuWhenEnv::from_when_context(when_ctx),
            git_action,
            &mut routes,
        );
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

// Git commands must not fall through to a different write operation (e.g. Amend to Commit).
pub(super) fn git_action(command: &str) -> Option<(ScmAction, bool)> {
    let action = match command {
        "git.commit" | "git.commitStaged" => ScmAction::Commit,
        "git.stageAll" => ScmAction::StageAll,
        "git.unstageAll" => ScmAction::UnstageAll,
        "git.refresh" => ScmAction::Refresh,
        id if id.starts_with("git.") => return Some((ScmAction::None, false)),
        _ => return None,
    };
    Some((action, true))
}

#[test]
fn unsupported_commit_modes_never_dispatch_a_different_git_write() {
    for command in [
        "git.commitAmend",
        "git.commitAll",
        "git.commitSigned",
        "git.cleanAll",
    ] {
        assert_eq!(git_action(command), Some((ScmAction::None, false)));
    }
    assert_eq!(
        git_action("git.stageAll"),
        Some((ScmAction::StageAll, true))
    );
}
