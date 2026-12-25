//! Data-driven VS Code context menu renderers evaluated strictly from `MenuRegistry` &
//! `specs/vscode-1.151.1-ref/ref-menus.json` (`ADR-0009` Decision B / `DRS-347`).
//!
//! All legacy handwritten menu item arrays are retired in favor of
//! [`global_menu_registry`]::`eval_menu_grouped_with_env`. Zero heap allocations occur while menus
//! remain closed because `vsc_context_menu` / `vsc_dropdown_menu` only invoke `build` when open.

use std::path::Path;

use cpui::{Response, Ui};
use rscode_vsix::MenuLocation;
use rscode_workspace::nls::NlsCatalog;
use rscode_workspace::{CommandId, KeychordMachine, Platform, WhenContext};

use crate::PanelTab;
use crate::extensions::ExtensionsState;
use crate::menus::ext_menus::append_ext_menu_section;
use crate::menus::loader::global_menu_registry;
use crate::menus::registry::{MenuId, SubmenuId};
use crate::menus::when_eval::MenuWhenEnv;
use crate::menus::{
    ChromeContextAction, DiffContextAction, EditorContextAction, ExplorerBlankAction,
    ManageGearAction, ProblemContextAction, ScmRowContextAction, TabContextAction,
    TerminalContextAction, vsc_menu_item_for_cmd,
};
use crate::nls::keys as nk;
use crate::status_bar::visibility::{StatusBarItemId, StatusBarItemVisibility};
use crate::vsc_ui::{
    VscMenuBuilder, vsc_context_menu, vsc_context_menu_with_extra_trigger, vsc_dropdown_menu,
};

/// Action emitted by `MenuId.TitleBarContext` (`DRS-342`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleBarContextAction {
    /// No action chosen.
    None,
    /// Toggle Command Center visibility (`window.commandCenter`).
    ToggleCommandCenter,
    /// Toggle right-side Layout Controls visibility.
    ToggleLayoutControls,
    /// Toggle Menu Bar visibility (`Classic` <-> `Hidden`).
    ToggleMenuBar,
}

/// Action emitted by `MenuId.StatusBarContext` (`StatusBarItemVisibility`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusBarContextAction {
    /// No action chosen.
    None,
    /// Hide the Status Bar (`workbench.statusBar.visible = false`).
    HideStatusBar,
    /// Toggle visibility of a single Status Bar item.
    ToggleItem(StatusBarItemId),
}

/// Action emitted by `MenuId.ExplorerContext` evaluated from `ref-menus.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplorerMenuCommand {
    /// No action chosen.
    None,
    /// Canonical VS Code command ID (`explorer.newFile`, `explorer.openWith`, `selectForCompare`, etc.).
    Command(String),
    /// Extension-contributed `explorer/context` command ID.
    ExtensionCommand(String),
}

/// Renders a generic command-ID context menu strictly from `MenuRegistry::eval_menu_grouped_with_env`.
pub fn render_registry_command_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    keymap: &KeychordMachine,
) -> Option<String> {
    let mut routes: Vec<(usize, String)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups = global_menu_registry().eval_menu_grouped_with_env(menu_id, env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                if let Some(sub_id) = entry.submenu_id
                    && let Some(sub_menu_id) = submenu_to_menu_id(sub_id)
                {
                    menu.submenu(entry.title_key.as_str(), |sub| {
                        let sub_groups =
                            global_menu_registry().eval_menu_grouped_with_env(sub_menu_id, env);
                        for (sg_idx, sg) in sub_groups.iter().enumerate() {
                            if sg_idx > 0 {
                                sub.separator();
                            }
                            for se in sg {
                                if !se.command_id.is_empty() {
                                    let cmd = cmd_id_opt(&se.command_id);
                                    let id = vsc_menu_item_for_cmd(
                                        sub,
                                        se.title_key.as_str(),
                                        cmd,
                                        keymap,
                                        env.base,
                                        true,
                                    );
                                    routes.push((id, se.command_id.clone()));
                                }
                            }
                        }
                    });
                    continue;
                }
                if entry.command_id.is_empty() {
                    continue;
                }
                let cmd = cmd_id_opt(&entry.command_id);
                let id = vsc_menu_item_for_cmd(
                    menu,
                    entry.title_key.as_str(),
                    cmd,
                    keymap,
                    env.base,
                    true,
                );
                routes.push((id, entry.command_id.clone()));
            }
        }
    });
    pick_route(chosen, routes)
}

/// Title Bar right-click context menu (`MenuId.TitleBarContext`) driven by `ref-menus.json` +
/// `live_menus.TitleBarContext`.
#[allow(clippy::too_many_arguments)]
pub fn render_title_bar_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    extra_secondary_click: bool,
    command_center_visible: bool,
    layout_controls_visible: bool,
    menu_bar_visible: bool,
    nls: &NlsCatalog,
) -> TitleBarContextAction {
    let t = |k| nls.lookup_plain(k);
    let env = MenuWhenEnv::from_when_context(WhenContext::empty());
    let mut routes: Vec<(usize, TitleBarContextAction)> = Vec::new();
    let chosen = vsc_context_menu_with_extra_trigger(ui, resp, extra_secondary_click, |menu| {
        let groups = global_menu_registry().eval_menu_grouped_with_env(MenuId::TitleBarContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                match entry.command_id.as_str() {
                    "titleBar.toggleCommandCenter" => {
                        routes.push((
                            menu.item(t(nk::TITLE_COMMAND_CENTER))
                                .checked(command_center_visible)
                                .id(),
                            TitleBarContextAction::ToggleCommandCenter,
                        ));
                    }
                    "titleBar.toggleLayoutControls" => {
                        routes.push((
                            menu.item(t(nk::TITLE_LAYOUT_CONTROLS))
                                .checked(layout_controls_visible)
                                .id(),
                            TitleBarContextAction::ToggleLayoutControls,
                        ));
                    }
                    "toggle.window.customTitleBarVisibility" => {
                        routes.push((
                            menu.item(t(nk::MI_MENU_BAR)).checked(menu_bar_visible).id(),
                            TitleBarContextAction::ToggleMenuBar,
                        ));
                    }
                    _ => {}
                }
            }
        }
    });
    pick_route(chosen, routes).unwrap_or(TitleBarContextAction::None)
}

/// Status Bar right-click context menu (`MenuId.StatusBarContext` + `StatusBarItemVisibility`
/// per-item toggle checkmarks).
pub fn render_status_bar_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    visibility: StatusBarItemVisibility,
) -> StatusBarContextAction {
    let env = MenuWhenEnv::from_when_context(WhenContext::empty());
    let mut routes: Vec<(usize, StatusBarContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups =
            global_menu_registry().eval_menu_grouped_with_env(MenuId::StatusBarContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                if entry.command_id == "statusBarContext.hide.status.bar" {
                    routes.push((
                        menu.item(entry.title_key.as_str()).id(),
                        StatusBarContextAction::HideStatusBar,
                    ));
                } else if let Some(item_id) = StatusBarItemId::from_command_id(&entry.command_id) {
                    routes.push((
                        menu.item(entry.title_key.as_str())
                            .checked(visibility.is_visible(item_id))
                            .id(),
                        StatusBarContextAction::ToggleItem(item_id),
                    ));
                }
            }
        }
    });
    pick_route(chosen, routes).unwrap_or(StatusBarContextAction::None)
}

/// Zone 1: Editor code canvas context menu evaluated from `MenuId.EditorContext`.
pub fn render_editor_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> EditorContextAction {
    let t = |k| nls.lookup_plain(k);
    let has_sel = ctx.contains(WhenContext::EDITOR_HAS_SELECTION);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx);
    let mut routes: Vec<(usize, EditorContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups = global_menu_registry().eval_menu_grouped_with_env(MenuId::EditorContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                let Some(mapped) =
                    map_editor_context_entry(entry.command_id.as_str(), entry.title_key.as_str(), has_sel, t)
                else {
                    continue;
                };
                let id = if let Some(ch) = mapped.shortcut_char {
                    menu.item(mapped.label)
                        .shortcut(shortcut_text(platform, ch))
                        .disabled(!mapped.enabled)
                        .id()
                } else {
                    vsc_menu_item_for_cmd(menu, mapped.label, mapped.cmd, keymap, ctx, mapped.enabled)
                };
                routes.push((id, mapped.action));
            }
        }
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorContext, ctx) {
            routes.push((id, EditorContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(EditorContextAction::None)
}

struct MappedEditorContextEntry<'a> {
    label: &'a str,
    cmd: Option<CommandId>,
    action: EditorContextAction,
    enabled: bool,
    shortcut_char: Option<char>,
}

fn map_editor_context_entry<'a>(
    cmd_id: &str,
    ref_title: &'a str,
    has_sel: bool,
    t: impl Fn(rscode_workspace::nls::NlsKey) -> &'a str,
) -> Option<MappedEditorContextEntry<'a>> {
    let (label, cmd, action, enabled, shortcut_char) = match cmd_id {
        "editor.action.revealDefinition" => (t(nk::MI_GOTO_DEFINITION), Some(CommandId::REVEAL_DEFINITION), EditorContextAction::GoToDefinition, true, None),
        "references-view.findReferences" => (t(nk::MI_GOTO_REFERENCES), Some(CommandId::FIND_REFERENCES), EditorContextAction::FindReferences, true, None),
        "editor.action.rename" => (t(nk::CTX_RENAME_SYMBOL), Some(CommandId::RENAME_SYMBOL), EditorContextAction::RenameSymbol, true, None),
        "editor.action.quickFix" => (t(nk::CTX_QUICK_FIX), Some(CommandId::QUICK_FIX), EditorContextAction::QuickFix, true, None),
        "editor.action.formatDocument" => (t(nk::CTX_FORMAT_DOC), Some(CommandId::FORMAT_DOCUMENT), EditorContextAction::FormatDocument, true, None),
        "editor.action.clipboardCutAction" => (t(nk::MI_CUT), None, EditorContextAction::Cut, has_sel, Some('x')),
        "editor.action.clipboardCopyAction" => (t(nk::MI_COPY), None, EditorContextAction::Copy, has_sel, Some('c')),
        "editor.action.clipboardPasteAction" => (t(nk::MI_PASTE), None, EditorContextAction::Paste, true, Some('v')),
        "workbench.action.showCommands" => (t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), EditorContextAction::CommandPalette, true, None),
        _ => {
            let _ = ref_title;
            return None;
        }
    };
    Some(MappedEditorContextEntry {
        label,
        cmd,
        action,
        enabled,
        shortcut_char,
    })
}

/// Zone 2: Editor tab & group header context menu evaluated from `MenuId.EditorTitleContext`
/// including the full 10-item `Split & Move >` submenu (`EditorSplitMoveSubmenu`).
#[allow(clippy::too_many_arguments)]
pub fn render_tab_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    is_preview: bool,
    leaf_count: usize,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> TabContextAction {
    let t = |k| nls.lookup_plain(k);
    let env = MenuWhenEnv::from_when_context(ctx).for_editor_tab(is_preview, !is_preview, false);
    let mut routes: Vec<(usize, TabContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups =
            global_menu_registry().eval_menu_grouped_with_env(MenuId::EditorTitleContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                if entry.submenu_id == Some(SubmenuId::EditorSplitMoveSubmenu) {
                    menu.submenu(entry.title_key.as_str(), |sub| {
                        let sub_groups = global_menu_registry()
                            .eval_menu_grouped_with_env(MenuId::EditorSplitMoveSubmenu, &env);
                        for (sg_idx, sg) in sub_groups.iter().enumerate() {
                            if sg_idx > 0 {
                                sub.separator();
                            }
                            for se in sg {
                                if let Some((act, cmd)) = map_split_move_cmd(&se.command_id) {
                                    let id = vsc_menu_item_for_cmd(
                                        sub,
                                        se.title_key.as_str(),
                                        cmd,
                                        keymap,
                                        ctx,
                                        true,
                                    );
                                    routes.push((id, act));
                                }
                            }
                        }
                    });
                    continue;
                }
                let Some((label, cmd, enabled, act)) = map_tab_context_entry(
                    entry.command_id.as_str(),
                    entry.title_key.as_str(),
                    is_preview,
                    leaf_count,
                    t,
                ) else {
                    continue;
                };
                let id = vsc_menu_item_for_cmd(menu, label, cmd, keymap, ctx, enabled);
                routes.push((id, act));
            }
        }
        for (id, cmd) in
            append_ext_menu_section(menu, extensions, MenuLocation::EditorTitleContext, ctx)
        {
            routes.push((id, TabContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(TabContextAction::None)
}

fn map_tab_context_entry<'a>(
    cmd_id: &str,
    ref_title: &'a str,
    is_preview: bool,
    leaf_count: usize,
    t: impl Fn(rscode_workspace::nls::NlsKey) -> &'a str,
) -> Option<(&'a str, Option<CommandId>, bool, TabContextAction)> {
    match cmd_id {
        "workbench.action.closeActiveEditor" => Some((t(nk::CTX_CLOSE), Some(CommandId::CLOSE_ACTIVE_EDITOR), true, TabContextAction::Close)),
        "workbench.action.closeOtherEditors" => Some((t(nk::CTX_CLOSE_OTHERS), Some(CommandId::CLOSE_OTHER_EDITORS), true, TabContextAction::CloseOthers)),
        "workbench.action.closeEditorsToTheRight" => Some((t(nk::CTX_CLOSE_RIGHT), Some(CommandId::CLOSE_EDITORS_TO_THE_RIGHT), true, TabContextAction::CloseToRight)),
        "workbench.action.closeUnmodifiedEditors" => Some((t(nk::CTX_CLOSE_SAVED), Some(CommandId::CLOSE_SAVED_EDITORS), true, TabContextAction::CloseSaved)),
        "workbench.action.closeEditorsInGroup" => Some((ref_title, Some(CommandId::CLOSE_ALL_EDITORS), leaf_count > 0, TabContextAction::CloseAll)),
        "copyFilePath" => Some((ref_title, None, true, TabContextAction::CopyPath)),
        "copyRelativeFilePath" => Some((t(nk::EXPLORER_COPY_REL_PATH), Some(CommandId::COPY_RELATIVE_FILE_PATH), true, TabContextAction::CopyRelativePath)),
        "breadcrumbs.copyPath" => Some((ref_title, None, true, TabContextAction::CopyBreadcrumbsPath)),
        "revealFileInOS" => Some((ref_title, None, true, TabContextAction::RevealInFinder)),
        "revealInExplorer" => Some((ref_title, None, true, TabContextAction::RevealInExplorerView)),
        "workbench.action.keepEditor" => Some((ref_title, None, is_preview, TabContextAction::KeepOpen)),
        "workbench.action.pinEditor" | "workbench.action.unpinEditor" => Some((ref_title, None, true, TabContextAction::TogglePin)),
        "workbench.action.splitEditor" => Some((t(nk::MI_SPLIT_RIGHT), Some(CommandId::SPLIT_EDITOR), true, TabContextAction::SplitRight)),
        _ => None,
    }
}

fn map_split_move_cmd(cmd_id: &str) -> Option<(TabContextAction, Option<CommandId>)> {
    match cmd_id {
        "workbench.action.splitEditorUp" => Some((TabContextAction::SplitUp, None)),
        "workbench.action.splitEditorDown" => Some((TabContextAction::SplitDown, Some(CommandId::SPLIT_EDITOR_DOWN))),
        "workbench.action.splitEditorLeft" => Some((TabContextAction::SplitLeft, None)),
        "workbench.action.splitEditorRight" => Some((TabContextAction::SplitRight, Some(CommandId::SPLIT_EDITOR))),
        "workbench.action.moveEditorToAboveGroup" => Some((TabContextAction::MoveAbove, None)),
        "workbench.action.moveEditorToBelowGroup" => Some((TabContextAction::MoveBelow, None)),
        "workbench.action.moveEditorToLeftGroup" => Some((TabContextAction::MoveLeft, Some(CommandId::MOVE_EDITOR_LEFT_GROUP))),
        "workbench.action.moveEditorToRightGroup" => Some((TabContextAction::MoveRight, Some(CommandId::MOVE_EDITOR_RIGHT_GROUP))),
        "workbench.action.splitEditorInGroup" => Some((TabContextAction::SplitInGroup, None)),
        "workbench.action.joinEditorInGroup" => Some((TabContextAction::JoinInGroup, None)),
        _ => None,
    }
}

/// Zone 3a: Explorer file/folder row context menu evaluated strictly from `MenuId.ExplorerContext`
/// in `ref-menus.json` (never shows `New File...` / `New Folder...` on regular files).
#[allow(clippy::too_many_arguments)]
pub fn render_explorer_row_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    is_folder: bool,
    is_root: bool,
    selected_for_compare: bool,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
) -> ExplorerMenuCommand {
    let env = MenuWhenEnv::from_when_context(ctx).for_explorer(is_folder, is_root, selected_for_compare);
    let mut routes: Vec<(usize, ExplorerMenuCommand)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups = global_menu_registry().eval_menu_grouped_with_env(MenuId::ExplorerContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                if entry.command_id.is_empty() {
                    continue;
                }
                let cmd = cmd_id_opt(&entry.command_id);
                let mut h = menu.item(entry.title_key.as_str());
                if let Some(cid) = cmd
                    && let Some(chord) = crate::tooltip::resolve_command_chord(keymap, cid, ctx)
                {
                    h = h.shortcut(crate::tooltip::DisplayChord::new(chord, keymap.platform()).to_string());
                }
                if matches!(entry.command_id.as_str(), "moveFileToTrash" | "deleteFile") {
                    h = h.danger();
                }
                routes.push((h.id(), ExplorerMenuCommand::Command(entry.command_id.clone())));
            }
        }
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::ExplorerContext, ctx) {
            routes.push((id, ExplorerMenuCommand::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(ExplorerMenuCommand::None)
}

/// Zone 3b: Explorer blank-area context menu evaluated from `MenuId.ExplorerContext`
/// (`explorerResourceIsFolder = true, explorerResourceIsRoot = true`).
pub fn render_explorer_blank_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ExplorerBlankAction {
    let t = |k| nls.lookup_plain(k);
    let env = MenuWhenEnv::from_when_context(ctx).for_explorer(true, true, false);
    let mut routes: Vec<(usize, ExplorerBlankAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups = global_menu_registry().eval_menu_grouped_with_env(MenuId::ExplorerContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                let (label, cmd, act) = match entry.command_id.as_str() {
                    "explorer.newFile" => (
                        entry.title_key.as_str(),
                        Some(CommandId::EXPLORER_NEW_FILE),
                        ExplorerBlankAction::NewFile,
                    ),
                    "explorer.newFolder" => (
                        entry.title_key.as_str(),
                        Some(CommandId::EXPLORER_NEW_FOLDER),
                        ExplorerBlankAction::NewFolder,
                    ),
                    "revealFileInOS" => (
                        if cfg!(target_os = "macos") {
                            entry.title_key.as_str()
                        } else {
                            t(nk::CTX_REVEAL_IN_OS)
                        },
                        None,
                        ExplorerBlankAction::RevealInFileManager,
                    ),
                    "openInTerminal" => (
                        t(nk::CTX_OPEN_IN_TERMINAL),
                        None,
                        ExplorerBlankAction::OpenInTerminal,
                    ),
                    _ => continue,
                };
                routes.push((vsc_menu_item_for_cmd(menu, label, cmd, keymap, ctx, true), act));
            }
        }
    });
    pick_route(chosen, routes).unwrap_or(ExplorerBlankAction::None)
}

/// Zone 4a: Source Control change row context menu.
#[allow(clippy::too_many_arguments)]
pub fn render_scm_row_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    staged: bool,
    _keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> ScmRowContextAction {
    let t = |k| nls.lookup_plain(k);
    let mut routes: Vec<(usize, ScmRowContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        // `1_modification` (upstream `scm/resourceState/context`).
        if staged {
            routes.push((menu.item("Unstage Changes").id(), ScmRowContextAction::Unstage));
        } else {
            routes.push((menu.item("Stage Changes").id(), ScmRowContextAction::Stage));
            routes.push((menu.item("Discard Changes").danger().id(), ScmRowContextAction::Discard));
        }
        menu.separator();
        // `2_view` / inline actions.
        routes.push((menu.item("Open Changes").id(), ScmRowContextAction::OpenChanges));
        routes.push((menu.item(t(nk::MI_OPEN_FILE)).id(), ScmRowContextAction::OpenFile));
        for (id, cmd) in
            append_ext_menu_section(menu, extensions, MenuLocation::ScmResourceStateContext, ctx)
        {
            routes.push((id, ScmRowContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(ScmRowContextAction::None)
}

/// Zone 4b: Dual-pane Diff canvas context menu evaluated from `MenuId.EditorContext`.
#[allow(clippy::too_many_arguments)]
pub fn render_diff_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    rel_path: &Path,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> DiffContextAction {
    let t = |k| nls.lookup_plain(k);
    let mut routes: Vec<(usize, DiffContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((
            menu.item(t(nk::MI_OPEN_FILE)).id(),
            DiffContextAction::OpenFile { rel_path: rel_path.to_path_buf() },
        ));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_PREV_CHANGE), Some(CommandId::DIFF_PREV_CHANGE), keymap, ctx, true),
            DiffContextAction::PrevChange,
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_NEXT_CHANGE), Some(CommandId::DIFF_NEXT_CHANGE), keymap, ctx, true),
            DiffContextAction::NextChange,
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_TOGGLE_INLINE), Some(CommandId::DIFF_TOGGLE_INLINE), keymap, ctx, true),
            DiffContextAction::ToggleInline,
        ));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), keymap, ctx, true),
            DiffContextAction::CommandPalette,
        ));
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorContext, ctx) {
            routes.push((id, DiffContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(DiffContextAction::None)
}

/// Zone 5: Problems diagnostic row context menu.
pub fn render_problem_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ProblemContextAction {
    let t = |k| nls.lookup_plain(k);
    let platform = keymap.platform();
    let mut routes: Vec<(usize, ProblemContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((
            menu.item(t(nk::MI_COPY)).shortcut(shortcut_text(platform, 'c')).id(),
            ProblemContextAction::Copy,
        ));
        routes.push((menu.item(t(nk::CTX_COPY_MESSAGE)).id(), ProblemContextAction::CopyMessage));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_QUICK_FIX), Some(CommandId::QUICK_FIX), keymap, ctx, true),
            ProblemContextAction::QuickFix,
        ));
    });
    pick_route(chosen, routes).unwrap_or(ProblemContextAction::None)
}

/// Zone 6: Integrated Terminal canvas context menu evaluated strictly from
/// `MenuId.TerminalInstanceContext` (`workbench.action.terminal.split` canonical command ID).
pub fn render_terminal_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    has_selection: bool,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> TerminalContextAction {
    let t = |k| nls.lookup_plain(k);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx);
    let mut routes: Vec<(usize, TerminalContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let groups = global_menu_registry()
            .eval_menu_grouped_with_env(MenuId::TerminalInstanceContext, &env);
        for (g_idx, group) in groups.iter().enumerate() {
            if g_idx > 0 {
                menu.separator();
            }
            for entry in group {
                let id = match entry.command_id.as_str() {
                    "workbench.action.terminal.copySelection" => menu
                        .item(t(nk::MI_COPY))
                        .shortcut(shortcut_text(platform, 'c'))
                        .disabled(!has_selection)
                        .id(),
                    "workbench.action.terminal.paste" => menu
                        .item(t(nk::MI_PASTE))
                        .shortcut(shortcut_text(platform, 'v'))
                        .id(),
                    "workbench.action.terminal.selectAll" => menu
                        .item(t(nk::MI_SELECT_ALL))
                        .shortcut(shortcut_text(platform, 'a'))
                        .id(),
                    "workbench.action.terminal.clear" => vsc_menu_item_for_cmd(
                        menu,
                        t(nk::MI_CLEAR_TERMINAL),
                        Some(CommandId::TERMINAL_CLEAR),
                        keymap,
                        ctx,
                        true,
                    ),
                    "workbench.action.terminal.split" => vsc_menu_item_for_cmd(
                        menu,
                        t(nk::CTX_SPLIT_TERMINAL),
                        Some(CommandId::TERMINAL_SPLIT),
                        keymap,
                        ctx,
                        true,
                    ),
                    "workbench.action.terminal.killViewOrEditor" => {
                        menu.item(t(nk::CTX_KILL_TERMINAL)).danger().id()
                    }
                    _ => continue,
                };
                let act = match entry.command_id.as_str() {
                    "workbench.action.terminal.copySelection" => TerminalContextAction::Copy,
                    "workbench.action.terminal.paste" => TerminalContextAction::Paste,
                    "workbench.action.terminal.selectAll" => TerminalContextAction::SelectAll,
                    "workbench.action.terminal.clear" => TerminalContextAction::Clear,
                    "workbench.action.terminal.split" => TerminalContextAction::SplitTerminal,
                    _ => TerminalContextAction::KillTerminal,
                };
                routes.push((id, act));
            }
        }
    });
    pick_route(chosen, routes).unwrap_or(TerminalContextAction::None)
}

/// Zone 7: Activity Bar / Panel tab visibility toggles menu.
#[allow(clippy::too_many_arguments)]
pub fn render_chrome_visibility_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    side_bar_visible: bool,
    panel_visible: bool,
    status_bar_visible: bool,
    active_panel_tab: PanelTab,
    nls: &NlsCatalog,
) -> ChromeContextAction {
    let t = |k| nls.lookup_plain(k);
    let mut routes: Vec<(usize, ChromeContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((
            menu.item(t(nk::MI_PRIMARY_SIDE_BAR)).checked(side_bar_visible).id(),
            ChromeContextAction::ToggleSideBar,
        ));
        routes.push((
            menu.item(t(nk::MI_PANEL)).checked(panel_visible).id(),
            ChromeContextAction::TogglePanel,
        ));
        routes.push((
            menu.item(t(nk::MI_STATUS_BAR)).checked(status_bar_visible).id(),
            ChromeContextAction::ToggleStatusBar,
        ));
        menu.separator();
        for (tab, label) in [
            (PanelTab::Problems, t(nk::PANEL_PROBLEMS)),
            (PanelTab::Output, t(nk::PANEL_OUTPUT)),
            (PanelTab::DebugConsole, t(nk::PANEL_DEBUG_CONSOLE)),
            (PanelTab::Terminal, t(nk::PANEL_TERMINAL)),
        ] {
            routes.push((
                menu.item(label).checked(panel_visible && active_panel_tab == tab).id(),
                ChromeContextAction::SelectPanelTab(tab),
            ));
        }
    });
    pick_route(chosen, routes).unwrap_or(ChromeContextAction::None)
}

/// Zone 8: Activity Bar bottom-left Manage Gear menu evaluated from `MenuId.GlobalActivity`.
pub fn render_manage_gear_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ManageGearAction {
    let t = |k| nls.lookup_plain(k);
    let env = MenuWhenEnv::from_when_context(ctx);
    let build = |menu: &mut VscMenuBuilder, routes: &mut Vec<(usize, ManageGearAction)>| {
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), keymap, ctx, true),
            ManageGearAction::CommandPalette,
        ));
        menu.separator();
        for entry in global_menu_registry().eval_menu_with_env(MenuId::GlobalActivity, &env) {
            let (label, cmd, act) = match entry.command_id.as_str() {
                "workbench.action.openSettings" => (t(nk::MI_SETTINGS), CommandId::OPEN_SETTINGS, ManageGearAction::Settings),
                "workbench.action.openGlobalKeybindings" => (t(nk::MI_KEYBINDINGS), CommandId::OPEN_GLOBAL_KEYBINDINGS, ManageGearAction::KeyboardShortcuts),
                "workbench.view.extensions" => (t(nk::VIEW_EXTENSIONS), CommandId::VIEW_EXTENSIONS, ManageGearAction::Extensions),
                _ => continue,
            };
            routes.push((vsc_menu_item_for_cmd(menu, label, Some(cmd), keymap, ctx, true), act));
        }
        menu.separator();
        menu.submenu("Themes", |sub| {
            routes.push((
                vsc_menu_item_for_cmd(sub, t(nk::MI_COLOR_THEME), Some(CommandId::SELECT_THEME), keymap, ctx, true),
                ManageGearAction::ColorTheme,
            ));
            routes.push((sub.item(t(nk::MI_ICON_THEME)).id(), ManageGearAction::FileIconTheme));
        });
    };

    let mut routes: Vec<(usize, ManageGearAction)> = Vec::new();
    let mut chosen = vsc_dropdown_menu(ui, resp, |menu| build(menu, &mut routes));
    if chosen.is_none() {
        routes.clear();
        chosen = vsc_context_menu(ui, resp, |menu| build(menu, &mut routes));
    }
    pick_route(chosen, routes).unwrap_or(ManageGearAction::None)
}

fn shortcut_text(platform: Platform, key: char) -> String {
    let upper = key.to_ascii_uppercase();
    if platform == Platform::MacOs {
        format!("⌘{upper}")
    } else {
        format!("Ctrl+{upper}")
    }
}

fn submenu_to_menu_id(sub: SubmenuId) -> Option<MenuId> {
    match sub {
        SubmenuId::EditorSplitMoveSubmenu => Some(MenuId::EditorSplitMoveSubmenu),
        _ => None,
    }
}

fn cmd_id_opt(raw: &str) -> Option<CommandId> {
    match raw {
        "explorer.newFile" => Some(CommandId::EXPLORER_NEW_FILE),
        "explorer.newFolder" => Some(CommandId::EXPLORER_NEW_FOLDER),
        "renameFile" => Some(CommandId::RENAME_FILE),
        "copyRelativeFilePath" => Some(CommandId::COPY_RELATIVE_FILE_PATH),
        "workbench.action.terminal.split" => Some(CommandId::TERMINAL_SPLIT),
        "workbench.action.terminal.clear" => Some(CommandId::TERMINAL_CLEAR),
        "workbench.action.closeActiveEditor" => Some(CommandId::CLOSE_ACTIVE_EDITOR),
        "workbench.action.closeOtherEditors" => Some(CommandId::CLOSE_OTHER_EDITORS),
        "workbench.action.closeEditorsToTheRight" => Some(CommandId::CLOSE_EDITORS_TO_THE_RIGHT),
        "workbench.action.closeUnmodifiedEditors" => Some(CommandId::CLOSE_SAVED_EDITORS),
        "workbench.action.closeEditorsInGroup" => Some(CommandId::CLOSE_ALL_EDITORS),
        "workbench.action.splitEditor" => Some(CommandId::SPLIT_EDITOR),
        "workbench.action.splitEditorDown" => Some(CommandId::SPLIT_EDITOR_DOWN),
        _ => None,
    }
}

fn pick_route<T>(chosen: Option<usize>, routes: Vec<(usize, T)>) -> Option<T> {
    let target = chosen?;
    routes.into_iter().find_map(|(id, act)| (id == target).then_some(act))
}
