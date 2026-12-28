use cpui::{Response, Ui};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext, nls::NlsCatalog};

use super::{contributions, for_each_grouped, pick_route, shortcut_text};
use crate::extensions::ExtensionsState;
use crate::menus::{
    MenuId, MenuWhenEnv, ProblemContextAction, ScmRowContextAction, vsc_menu_item_for_cmd,
};
use crate::nls::keys as nk;
use crate::vsc_ui::vsc_context_menu;

/// Zone 4a: Source Control change row context menu evaluated from `MenuId.ScmResourceContext`.
#[allow(clippy::too_many_arguments)]
pub fn render_scm_row_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    staged: bool,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> ScmRowContextAction {
    render_scm_resource_menu(ui, resp, staged, None, false, keymap, ctx, extensions, nls)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_scm_resource_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    staged: bool,
    resource: Option<&rscode_workspace::ScmFileEntry>,
    multi_root: bool,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> ScmRowContextAction {
    let t = |k| nls.lookup_plain(k);
    crate::vsc_ui::floating_menu::glass::scm::record_row(staged, resp.rect());
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let mut env = MenuWhenEnv::from_when_context(ctx)
            .for_scm_row(staged)
            .with_view("workbench.scm");
        env.is_macos = keymap.platform() == rscode_workspace::Platform::MacOs;
        env.is_filesystem_resource = true;
        env.explorer_has_resource = true;
        env.explorer_language =
            resource.map(|file| rscode_syntax::LanguageId::from_path(&file.rel_path));
        let present =
            resource.is_none_or(|file| file.status != rscode_workspace::GitFileStatus::Deleted);
        contributions::for_each_with_extensions(
            menu,
            MenuId::ScmResourceContext,
            &env,
            extensions,
            |m, cmd_id, title, submenu, is_extension| {
                if let Some(child) = submenu {
                    m.submenu(title, |sub| {
                        contributions::append_declared_commands(
                            sub, child.target(), &env, |_| None, &mut routes,
                        );
                    });
                    return;
                }
                if is_extension {
                    routes.push((
                        m.item(title).id(),
                        ScmRowContextAction::ExtensionCommand(cmd_id.to_owned()),
                    ));
                    return;
                }
                let (id, act) = match cmd_id {
                    "git.openChange" => (m.item(title).id(), ScmRowContextAction::OpenChanges),
                    "git.openFile" if present => (
                        m.item(t(nk::MI_OPEN_FILE)).id(),
                        ScmRowContextAction::OpenFile,
                    ),
                    "git.openHEADFile" if !multi_root => {
                        (m.item(title).id(), ScmRowContextAction::OpenHead)
                    }
                    "git.ignore" if !multi_root => {
                        (m.item(title).id(), ScmRowContextAction::Ignore)
                    }
                    "git.clean" if !multi_root => {
                        (m.item(title).danger().id(), ScmRowContextAction::Discard)
                    }
                    "git.revealFileInOS.mac" if present && !multi_root => {
                        (m.item(title).id(), ScmRowContextAction::RevealInFinder)
                    }
                    "git.revealInExplorer" if present && !multi_root => {
                        (m.item(title).id(), ScmRowContextAction::RevealInExplorer)
                    }
                    "git.stage" => (m.item(title).id(), ScmRowContextAction::Stage),
                    "git.unstage" => (m.item(title).id(), ScmRowContextAction::Unstage),
                    _ => {
                        m.item(title).disabled(true);
                        return;
                    }
                };
                routes.push((id, act));
            },
        );
    });
    pick_route(chosen, routes).unwrap_or(ScmRowContextAction::None)
}

/// Zone 5: Problems diagnostic row context menu evaluated from `MenuId.ProblemsPanelContext`.
pub fn render_problem_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ProblemContextAction {
    let t = |k| nls.lookup_plain(k);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx)
        .with_view("workbench.panel.markers.view")
        .with_diagnostics(true);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(
            menu,
            MenuId::ProblemsPanelContext,
            &env,
            |m, cmd_id, _, _| {
                let id = match cmd_id {
                    "problems.action.copy" => m
                        .item(t(nk::MI_COPY))
                        .shortcut(shortcut_text(platform, 'c'))
                        .id(),
                    "problems.action.copyMessage" => m.item(t(nk::CTX_COPY_MESSAGE)).id(),
                    "editor.action.quickFix" => vsc_menu_item_for_cmd(
                        m,
                        t(nk::CTX_QUICK_FIX),
                        Some(CommandId::QUICK_FIX),
                        keymap,
                        ctx,
                        true,
                    ),
                    _ => return,
                };
                let act = match cmd_id {
                    "problems.action.copy" => ProblemContextAction::Copy,
                    "problems.action.copyMessage" => ProblemContextAction::CopyMessage,
                    _ => ProblemContextAction::QuickFix,
                };
                routes.push((id, act));
            },
        );
    });
    pick_route(chosen, routes).unwrap_or(ProblemContextAction::None)
}
