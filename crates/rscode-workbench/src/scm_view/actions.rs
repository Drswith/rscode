//! Source control pane and split-button actions, using the Git menu contributions.
use cpui::{Color, CursorIcon, Side, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use super::{ScmAction, ScmViewState};
use crate::menus::{MenuId, MenuWhenEnv, builders::contributions::append_declared_commands, registry::GitMenu};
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
    state: &mut ScmViewState,
) -> ScmAction {
    let icon_fg = to_cpui_color(theme.colors.icon_fg);
    // scmViewPane.ts:1268–1314 places the next view mode in More by default.
    let view = if state.view_as_tree {
        (
            "list-tree",
            "≡",
            "View as List",
            CommandId("workbench.scm.action.setListViewMode"),
        )
    } else {
        (
            "list-flat",
            "≡",
            "View as Tree",
            CommandId("workbench.scm.action.setTreeViewMode"),
        )
    };
    let actions = [
        view,
        ("check", "✓", "Commit", CommandId::GIT_COMMIT),
        ("refresh", "↻", "Refresh", CommandId::GIT_REFRESH),
    ];
    let toolbar = crate::vsc_ui::action::Toolbar::new(
        ui,
        "scm.changes",
        actions.map(|(.., cmd)| cmd.0),
    )
    .with_titles(actions.map(|a| a.2))
    .with_hidden_by_default([true, false, false])
    .with_overflow();
    let mut more_resp = None;
    let mut selected = None;
    ui.row().gap(4).items_center().children(|ui| {
        for (index, (icon, fallback, tip, cmd)) in actions.into_iter().enumerate() {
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
            workbench_tooltip(ui, &btn, tip, Some(cmd), Side::Bottom, keymap, when_ctx);
            if toolbar.attach(ui, &btn, index) {
                selected = Some(index);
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
        let (hidden, chosen) = toolbar.overflow_menu(ui, resp, keymap, when_ctx, |menu| {
            append_declared_commands(
                menu,
                MenuId::ScmTitle,
                &state.git_menu_env(when_ctx),
                |cmd| state.overflow_action(cmd),
                &mut routes,
            );
        });
        if let Some(id) = chosen
            && let Some((_, action)) = routes.into_iter().find(|(rid, _)| *rid == id)
        {
            return state.apply_overflow_action(action);
        }
        selected = hidden.or(selected);
    }

    if let Some(index) = selected {
        let command = actions[index].3;
        if command == view.3 {
            state.select_view(!state.view_as_tree, None);
        } else if let Some((action, true)) = git_action(command.0) {
            return action;
        }
    }
    ScmAction::None
}

pub(super) fn render_split_commit_button(
    state: &ScmViewState,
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

    crate::vsc_ui::action::button(ui, &out.primary_resp, "scm.commit", true);
    crate::vsc_ui::action::button(ui, &out.chevron_resp, "scm.commit", true);
    if out.primary_clicked || crate::vsc_ui::action::keyboard_activated(out.primary_resp.id()) {
        action = ScmAction::Commit;
    }

    let mut routes = Vec::new();
    let chosen = vsc_dropdown_menu(ui, &out.chevron_resp, |menu| {
        append_declared_commands(
            menu,
            MenuId::Git(GitMenu::Commit),
            &state.git_menu_env(when_ctx),
            |cmd| state.git_menu_action(cmd),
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

impl ScmViewState {
    fn git_menu_env(&self, ctx: WhenContext) -> MenuWhenEnv {
        let mut env = MenuWhenEnv::from_when_context(ctx).with_view("workbench.scm");
        env.scm_has_remote = self.branch_has_upstream == Some(true);
        env.scm_tree = self.view_as_tree;
        env.scm_repository_count = self.repo_entries.len().max(usize::from(self.has_git_repo));
        env
    }

    pub(super) fn git_menu_action(&self, cmd: &str) -> Option<(ScmAction, bool)> {
        if cmd == "git.checkout" {
            return Some((ScmAction::Checkout, self.checkout_available));
        }
        let (action, enabled) = git_action(cmd)?;
        let available = match action {
            ScmAction::StageAll => self.snapshot().is_some_and(|s| !s.working_tree.is_empty()),
            ScmAction::UnstageAll | ScmAction::Commit => {
                self.snapshot().is_some_and(|s| !s.staged.is_empty())
            }
            _ => enabled,
        };
        Some((action, available))
    }
}

// Git commands must not fall through to a different write operation (e.g. Amend to Commit).
pub(super) fn git_action(command: &str) -> Option<(ScmAction, bool)> {
    let action = match command {
        "git.commit" | "git.commitStaged" => ScmAction::Commit,
        "git.stageAll" => ScmAction::StageAll,
        "git.unstageAll" => ScmAction::UnstageAll,
        "git.refresh" => ScmAction::Refresh,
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
        assert_eq!(git_action(command), None);
    }
    assert_eq!(
        git_action("git.stageAll"),
        Some((ScmAction::StageAll, true))
    );
}

#[test]
fn git_overflow_uses_the_current_snapshot() {
    let mut state = ScmViewState::default();
    state.set_snapshot(rscode_workspace::GitScmSnapshot::default());
    assert_eq!(
        state.git_menu_action("git.stageAll"),
        Some((ScmAction::StageAll, false))
    );
    assert_eq!(
        state.git_menu_action("git.commitStaged"),
        Some((ScmAction::Commit, false))
    );
    assert_eq!(state.git_menu_action("git.rebase"), None);
}

impl crate::WorkbenchApp {
    pub(crate) fn scm_checkout_available(&self) -> bool {
        self.git_enabled
            && self.scm_view.has_git_repo()
            && self.multi_root.workspace.roots().len() <= 1
            && self.git_scm_worker.as_ref().zip(self.workspace_index.as_ref())
                .is_some_and(|(worker, index)| worker.root() == index.root())
    }

    pub(crate) fn show_ignore_rule(&mut self, path: &std::path::Path) {
        use crate::notifications::{
            NotificationProgress, NotificationSeverity, NotificationSource,
        };
        let Some(rule) = ignore_rule(path) else {
            self.route_git_error(
                "This path cannot be represented as a single .gitignore rule.".into(),
            );
            return;
        };
        self.notifications.push(
            NotificationSeverity::Info,
            format!("Add this line to the repository's .gitignore to ignore untracked files: {rule}\nAlready tracked files are unaffected. No file was changed."),
            NotificationSource::Git,
            NotificationProgress::None,
            vec![],
            vec![],
            false,
            None,
        );
    }
}

fn ignore_rule(path: &std::path::Path) -> Option<String> {
    let path = path.to_str()?;
    if path.is_empty() || path.contains(char::is_control) {
        return None;
    }
    let mut rule = String::from("/");
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | ' ') {
            rule.push('\\');
        }
        rule.push(c);
    }
    Some(rule)
}

#[test]
fn ignore_rule_is_rooted_and_literal() {
    assert_eq!(
        ignore_rule("a/b[0]* ?".as_ref()).as_deref(),
        Some(r"/a/b\[0\]\*\ \?")
    );
    assert_eq!(ignore_rule("a\nb".as_ref()), None);
}
