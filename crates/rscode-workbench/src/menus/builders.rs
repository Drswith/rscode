//! Data-driven VS Code context menu renderers evaluated strictly from `MenuRegistry` &
//! `specs/vscode-1.151.1-ref/ref-menus.json` (`ADR-0009` Decision B / `DRS-347`, `DRS-357`).
//!
//! Zero heap allocations occur while menus remain closed because `vsc_context_menu` /
//! `vsc_dropdown_menu` only invoke `build` when open.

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
        for_each_grouped_entries(menu, menu_id, env, |m, entry| {
            if let Some(sub_menu_id) = entry.submenu_id.and_then(submenu_to_menu_id) {
                m.submenu(entry.title_key.as_str(), |sm| {
                    for_each_grouped_entries(sm, sub_menu_id, env, |sm, se| {
                        if !se.command_id.is_empty() {
                            let label = se.title_key.as_str();
                            let id = vsc_menu_item_for_cmd(sm, label, cmd_id_opt(&se.command_id), keymap, env.base, true);
                            routes.push((id, se.command_id.clone()));
                        }
                    });
                });
            } else if !entry.command_id.is_empty() {
                let id = vsc_menu_item_for_cmd(m, entry.title_key.as_str(), cmd_id_opt(&entry.command_id), keymap, env.base, true);
                routes.push((id, entry.command_id.clone()));
            }
        });
    });
    pick_route(chosen, routes)
}

/// Title Bar right-click context menu (`MenuId.TitleBarContext`).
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
    let mut routes = Vec::new();
    let chosen = vsc_context_menu_with_extra_trigger(ui, resp, extra_secondary_click, |menu| {
        for_each_grouped(menu, MenuId::TitleBarContext, &env, |m, cmd_id, _, _| {
            let (id, act) = match cmd_id {
                "titleBar.toggleCommandCenter" => (m.item(t(nk::TITLE_COMMAND_CENTER)).checked(command_center_visible).id(), TitleBarContextAction::ToggleCommandCenter),
                "titleBar.toggleLayoutControls" => (m.item(t(nk::TITLE_LAYOUT_CONTROLS)).checked(layout_controls_visible).id(), TitleBarContextAction::ToggleLayoutControls),
                "toggle.window.customTitleBarVisibility" => (m.item(t(nk::MI_MENU_BAR)).checked(menu_bar_visible).id(), TitleBarContextAction::ToggleMenuBar),
                _ => return,
            };
            routes.push((id, act));
        });
    });
    pick_route(chosen, routes).unwrap_or(TitleBarContextAction::None)
}

/// Status Bar right-click context menu (`MenuId.StatusBarContext`).
pub fn render_status_bar_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    visibility: StatusBarItemVisibility,
) -> StatusBarContextAction {
    let env = MenuWhenEnv::from_when_context(WhenContext::empty());
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::StatusBarContext, &env, |m, cmd_id, title, _| {
            if cmd_id == "statusBarContext.hide.status.bar" {
                routes.push((m.item(title).id(), StatusBarContextAction::HideStatusBar));
            } else if let Some(item_id) = StatusBarItemId::from_command_id(cmd_id) {
                routes.push((m.item(title).checked(visibility.is_visible(item_id)).id(), StatusBarContextAction::ToggleItem(item_id)));
            }
        });
    });
    pick_route(chosen, routes).unwrap_or(StatusBarContextAction::None)
}

/// Zone 1: Editor code canvas context menu evaluated from `MenuId.EditorContext`.
pub fn render_editor_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    has_diagnostics: bool,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> EditorContextAction {
    let t = |k| nls.lookup_plain(k);
    let _has_sel = ctx.contains(WhenContext::EDITOR_HAS_SELECTION);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx).with_diagnostics(has_diagnostics);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::EditorContext, &env, |m, cmd_id, title, _| {
            let (label, cmd, act, enabled, explicit_sc) = match cmd_id {
                "editor.action.revealDefinition" => (t(nk::MI_GOTO_DEFINITION), Some(CommandId::REVEAL_DEFINITION), EditorContextAction::GoToDefinition, true, None),
                "editor.action.goToTypeDefinition" => (title, None, EditorContextAction::ExtensionCommand("editor.action.goToTypeDefinition".to_owned()), true, None),
                "editor.action.sourceDefinition" => (title, None, EditorContextAction::ExtensionCommand("editor.action.sourceDefinition".to_owned()), true, None),
                "editor.action.goToImplementation" => (
                    title,
                    None,
                    EditorContextAction::ExtensionCommand("editor.action.goToImplementation".to_owned()),
                    true,
                    Some(if platform == Platform::MacOs { "⌘F12".to_owned() } else { "Ctrl+F12".to_owned() }),
                ),
                "editor.action.goToReferences" => (
                    title,
                    Some(CommandId::FIND_REFERENCES),
                    EditorContextAction::FindReferences,
                    true,
                    Some(if platform == Platform::MacOs { "⇧F12".to_owned() } else { "Shift+F12".to_owned() }),
                ),
                "references-view.findReferences" => (
                    t(nk::MI_GOTO_REFERENCES),
                    Some(CommandId::FIND_REFERENCES),
                    EditorContextAction::FindReferences,
                    true,
                    Some(if platform == Platform::MacOs { "⇧⌥F12".to_owned() } else { "Shift+Alt+F12".to_owned() }),
                ),
                "references-view.findImplementations" => (title, None, EditorContextAction::ExtensionCommand("references-view.findImplementations".to_owned()), true, None),
                "editor.showCallHierarchy" => (
                    title,
                    None,
                    EditorContextAction::ExtensionCommand("editor.showCallHierarchy".to_owned()),
                    true,
                    Some(if platform == Platform::MacOs { "⇧⌥H".to_owned() } else { "Shift+Alt+H".to_owned() }),
                ),
                "editor.action.rename" => (t(nk::CTX_RENAME_SYMBOL), Some(CommandId::RENAME_SYMBOL), EditorContextAction::RenameSymbol, true, None),
                "editor.action.changeAll" => (
                    title,
                    None,
                    EditorContextAction::ExtensionCommand("editor.action.changeAll".to_owned()),
                    true,
                    Some(if platform == Platform::MacOs { "⌘F2".to_owned() } else { "Ctrl+F2".to_owned() }),
                ),
                "editor.action.quickFix" => (t(nk::CTX_QUICK_FIX), Some(CommandId::QUICK_FIX), EditorContextAction::QuickFix, true, None),
                "editor.action.formatDocument" => (
                    t(nk::CTX_FORMAT_DOC),
                    Some(CommandId::FORMAT_DOCUMENT),
                    EditorContextAction::FormatDocument,
                    true,
                    Some(if platform == Platform::MacOs { "⇧⌥F".to_owned() } else { "Shift+Alt+F".to_owned() }),
                ),
                "editor.action.refactor" => (
                    title,
                    None,
                    EditorContextAction::ExtensionCommand("editor.action.refactor".to_owned()),
                    true,
                    Some(if platform == Platform::MacOs { "⌃⇧R".to_owned() } else { "Ctrl+Shift+R".to_owned() }),
                ),
                "editor.action.sourceAction" => (title, None, EditorContextAction::ExtensionCommand("editor.action.sourceAction".to_owned()), true, None),
                "editor.action.clipboardCutAction" => (t(nk::MI_CUT), None, EditorContextAction::Cut, true, Some(shortcut_text(platform, 'x'))),
                "editor.action.clipboardCopyAction" => (t(nk::MI_COPY), None, EditorContextAction::Copy, true, Some(shortcut_text(platform, 'c'))),
                "editor.action.clipboardPasteAction" => (t(nk::MI_PASTE), None, EditorContextAction::Paste, true, Some(shortcut_text(platform, 'v'))),
                "workbench.action.showCommands" => (
                    t(nk::MI_COMMAND_PALETTE),
                    Some(CommandId::SHOW_COMMANDS),
                    EditorContextAction::CommandPalette,
                    true,
                    Some(if platform == Platform::MacOs { "⇧⌘P".to_owned() } else { "Ctrl+Shift+P".to_owned() }),
                ),
                _ => return,
            };
            let id = if let Some(sc) = explicit_sc {
                m.item(label).shortcut(sc).disabled(!enabled).id()
            } else {
                vsc_menu_item_for_cmd(m, label, cmd, keymap, ctx, enabled)
            };
            routes.push((id, act));
            if cmd_id == "editor.action.goToReferences" {
                m.submenu("Peek", |sm| {
                    routes.push((vsc_menu_item_for_cmd(sm, "Peek Definition", Some(CommandId::REVEAL_DEFINITION), keymap, ctx, true), EditorContextAction::GoToDefinition));
                    routes.push((vsc_menu_item_for_cmd(sm, "Peek References", Some(CommandId::FIND_REFERENCES), keymap, ctx, true), EditorContextAction::FindReferences));
                });
            }
        });
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorContext, ctx) {
            routes.push((id, EditorContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(EditorContextAction::None)
}

/// Zone 2: Editor tab & group header context menu (`MenuId.EditorTitleContext` + `Split & Move >`).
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
    let env = MenuWhenEnv::from_when_context(ctx).for_editor_tab(is_preview, false, false);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::EditorTitleContext, &env, |m, cmd_id, title, sub| {
            if sub == Some(SubmenuId::EditorSplitMoveSubmenu) {
                let platform = keymap.platform();
                m.submenu(title, |sm| {
                    for_each_grouped(sm, MenuId::EditorSplitMoveSubmenu, &env, |sm, scmd, stitle, _| {
                        if let Some((act, _)) = map_split_move_cmd(scmd) {
                            let sc = split_move_shortcut(scmd, platform);
                            let mut h = sm.item(stitle);
                            if let Some(s) = sc {
                                h = h.shortcut(s);
                            }
                            routes.push((h.id(), act));
                        }
                    });
                });
                return;
            }
            if let Some((label, cmd, enabled, act)) =
                map_tab_context_entry(cmd_id, title, is_preview, leaf_count, nls)
            {
                let t = |k| nls.lookup_plain(k);
                let final_label = match act {
                    TabContextAction::Close => t(nk::CTX_CLOSE),
                    TabContextAction::CloseOthers => t(nk::CTX_CLOSE_OTHERS),
                    TabContextAction::CloseToRight => t(nk::CTX_CLOSE_RIGHT),
                    TabContextAction::CloseSaved => t(nk::CTX_CLOSE_SAVED),
                    TabContextAction::CopyRelativePath => t(nk::EXPLORER_COPY_REL_PATH),
                    TabContextAction::SplitRight => t(nk::MI_SPLIT_RIGHT),
                    _ => label,
                };
                let id = if let Some(sc) = tab_context_shortcut(cmd_id, keymap.platform()) {
                    m.item(final_label).shortcut(sc).disabled(!enabled).id()
                } else {
                    vsc_menu_item_for_cmd(m, final_label, cmd, keymap, ctx, enabled)
                };
                routes.push((id, act));
            }
        });
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorTitleContext, ctx) {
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
    nls: &'a NlsCatalog,
) -> Option<(&'a str, Option<CommandId>, bool, TabContextAction)> {
    let t = |k| nls.lookup_plain(k);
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
        "workbench.action.reopenWithEditor" => Some((ref_title, None, true, TabContextAction::ExtensionCommand("workbench.action.reopenWithEditor".to_owned()))),
        "workbench.action.moveEditorToNewWindow" => Some((ref_title, None, true, TabContextAction::ExtensionCommand("workbench.action.moveEditorToNewWindow".to_owned()))),
        "workbench.action.copyEditorToNewWindow" => Some((ref_title, None, true, TabContextAction::ExtensionCommand("workbench.action.copyEditorToNewWindow".to_owned()))),
        "references-view.findFileReferences" => Some((ref_title, None, true, TabContextAction::ExtensionCommand("references-view.findFileReferences".to_owned()))),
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

/// Returns `true` only when the OS clipboard holds a `file://` URI or existing filesystem path
/// (matching VS Code's `filesExplorer.paste` guard instead of arbitrary plain text).
fn has_explorer_file_clipboard(ui: &Ui<'_>, resp: &Response) -> bool {
    crate::vsc_ui::floating_menu::is_context_menu_open(resp.id())
        && ui.clipboard_text().is_some_and(|s| {
            let trimmed = s.trim();
            !trimmed.is_empty()
                && (trimmed.starts_with("file://") || std::path::Path::new(trimmed).exists())
        })
}

/// Zone 3a: Explorer file/folder row context menu evaluated strictly from `MenuId.ExplorerContext`.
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
    let has_clip = has_explorer_file_clipboard(ui, resp);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx).for_explorer(is_folder, is_root, selected_for_compare);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::ExplorerContext, &env, |m, cmd_id, title, _| {
            if cmd_id.is_empty() {
                return;
            }
            let mut h = m.item(title);
            if let Some(sc) = explorer_context_shortcut(cmd_id, platform) {
                h = h.shortcut(sc);
            } else if let Some(cid) = cmd_id_opt(cmd_id)
                && let Some(chord) = crate::tooltip::resolve_command_chord(keymap, cid, ctx)
            {
                h = h.shortcut(crate::tooltip::DisplayChord::new(chord, platform).to_string());
            }
            if cmd_id == "filesExplorer.paste" && !has_clip {
                h = h.disabled(true);
            }
            if matches!(cmd_id, "moveFileToTrash" | "deleteFile") {
                h = h.danger();
            }
            routes.push((h.id(), ExplorerMenuCommand::Command(cmd_id.to_owned())));
        });
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::ExplorerContext, ctx) {
            routes.push((id, ExplorerMenuCommand::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(ExplorerMenuCommand::None)
}

/// Zone 3b: Explorer blank-area context menu evaluated from `MenuId.ExplorerContext`.
pub fn render_explorer_blank_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ExplorerBlankAction {
    let t = |k| nls.lookup_plain(k);
    let has_clip = has_explorer_file_clipboard(ui, resp);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx).for_explorer(true, true, false);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::ExplorerContext, &env, |m, cmd_id, title, _| {
            if cmd_id.is_empty() {
                return;
            }
            let (label, act) = match cmd_id {
                "explorer.newFile" => (title, ExplorerBlankAction::NewFile),
                "explorer.newFolder" => (title, ExplorerBlankAction::NewFolder),
                "revealFileInOS" => (
                    if cfg!(target_os = "macos") { title } else { t(nk::CTX_REVEAL_IN_OS) },
                    ExplorerBlankAction::RevealInFileManager,
                ),
                "openInTerminal" => (t(nk::CTX_OPEN_IN_TERMINAL), ExplorerBlankAction::OpenInTerminal),
                _ => (title, ExplorerBlankAction::None),
            };
            let mut h = m.item(label);
            if let Some(sc) = explorer_context_shortcut(cmd_id, platform) {
                h = h.shortcut(sc);
            }
            if cmd_id == "filesExplorer.paste" && !has_clip {
                h = h.disabled(true);
            }
            routes.push((h.id(), act));
        });
    });
    pick_route(chosen, routes).unwrap_or(ExplorerBlankAction::None)
}

/// Zone 4a: Source Control change row context menu evaluated from `MenuId.ScmResourceContext`.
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
    let env = MenuWhenEnv::from_when_context(ctx).for_scm_row(staged);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::ScmResourceContext, &env, |m, cmd_id, title, _| {
            let (id, act) = match cmd_id {
                "git.openChange" => (m.item(title).id(), ScmRowContextAction::OpenChanges),
                "git.openFile" => (m.item(t(nk::MI_OPEN_FILE)).id(), ScmRowContextAction::OpenFile),
                "git.openHEADFile" => (m.item(title).id(), ScmRowContextAction::ExtensionCommand("git.openHEADFile".to_owned())),
                "git.clean" => (m.item(title).danger().id(), ScmRowContextAction::Discard),
                "git.stage" => (m.item(title).id(), ScmRowContextAction::Stage),
                "git.unstage" => (m.item(title).id(), ScmRowContextAction::Unstage),
                "git.ignore" => (m.item(title).id(), ScmRowContextAction::ExtensionCommand("git.ignore".to_owned())),
                "git.revealFileInOS" => (m.item(title).id(), ScmRowContextAction::ExtensionCommand("git.revealFileInOS".to_owned())),
                "git.revealInExplorer" => (m.item(title).id(), ScmRowContextAction::ExtensionCommand("git.revealInExplorer".to_owned())),
                _ => return,
            };
            routes.push((id, act));
        });
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::ScmResourceStateContext, ctx) {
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
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((menu.item(t(nk::MI_OPEN_FILE)).id(), DiffContextAction::OpenFile { rel_path: rel_path.to_path_buf() }));
        menu.separator();
        routes.push((vsc_menu_item_for_cmd(menu, t(nk::CTX_PREV_CHANGE), Some(CommandId::DIFF_PREV_CHANGE), keymap, ctx, true), DiffContextAction::PrevChange));
        routes.push((vsc_menu_item_for_cmd(menu, t(nk::CTX_NEXT_CHANGE), Some(CommandId::DIFF_NEXT_CHANGE), keymap, ctx, true), DiffContextAction::NextChange));
        routes.push((vsc_menu_item_for_cmd(menu, t(nk::CTX_TOGGLE_INLINE), Some(CommandId::DIFF_TOGGLE_INLINE), keymap, ctx, true), DiffContextAction::ToggleInline));
        menu.separator();
        routes.push((vsc_menu_item_for_cmd(menu, t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), keymap, ctx, true), DiffContextAction::CommandPalette));
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorContext, ctx) {
            routes.push((id, DiffContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(DiffContextAction::None)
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
    let env = MenuWhenEnv::from_when_context(ctx);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::ProblemsPanelContext, &env, |m, cmd_id, _, _| {
            let id = match cmd_id {
                "problems.action.copy" => m.item(t(nk::MI_COPY)).shortcut(shortcut_text(platform, 'c')).id(),
                "problems.action.copyMessage" => m.item(t(nk::CTX_COPY_MESSAGE)).id(),
                "editor.action.quickFix" => vsc_menu_item_for_cmd(m, t(nk::CTX_QUICK_FIX), Some(CommandId::QUICK_FIX), keymap, ctx, true),
                _ => return,
            };
            let act = match cmd_id {
                "problems.action.copy" => ProblemContextAction::Copy,
                "problems.action.copyMessage" => ProblemContextAction::CopyMessage,
                _ => ProblemContextAction::QuickFix,
            };
            routes.push((id, act));
        });
    });
    pick_route(chosen, routes).unwrap_or(ProblemContextAction::None)
}

/// Zone 6a: Integrated Terminal canvas context menu evaluated from `MenuId.TerminalInstanceContext`.
pub fn render_terminal_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    _has_selection: bool,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> TerminalContextAction {
    let t = |k| nls.lookup_plain(k);
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::TerminalInstanceContext, &env, |m, cmd_id, title, _| {
            let (id, act) = match cmd_id {
                "workbench.action.terminal.copySelection" => (m.item(t(nk::MI_COPY)).shortcut(shortcut_text(platform, 'c')).id(), TerminalContextAction::Copy),
                "workbench.action.terminal.copySelectionAsHtml" => (m.item(title).id(), TerminalContextAction::None),
                "workbench.action.terminal.paste" => (m.item(t(nk::MI_PASTE)).shortcut(shortcut_text(platform, 'v')).id(), TerminalContextAction::Paste),
                "workbench.action.terminal.selectAll" => (m.item(t(nk::MI_SELECT_ALL)).shortcut(shortcut_text(platform, 'a')).id(), TerminalContextAction::SelectAll),
                "workbench.action.terminal.clear" => (m.item(t(nk::MI_CLEAR_TERMINAL)).shortcut(shortcut_text(platform, 'k')).id(), TerminalContextAction::Clear),
                "workbench.action.terminal.killViewOrEditor" => (m.item(t(nk::CTX_KILL_TERMINAL)).danger().id(), TerminalContextAction::KillTerminal),
                "workbench.action.terminal.sizeToContentWidth" => (
                    m.item(title).shortcut(if platform == Platform::MacOs { "⌥Z" } else { "Alt+Z" }).id(),
                    TerminalContextAction::None,
                ),
                _ => return,
            };
            routes.push((id, act));
        });
    });
    pick_route(chosen, routes).unwrap_or(TerminalContextAction::None)
}

/// Zone 6b: Terminal vertical tabs list row context menu evaluated from `MenuId.TerminalTabContext`.
pub fn render_terminal_tab_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
) -> Option<String> {
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for_each_grouped(menu, MenuId::TerminalTabContext, &env, |m, cmd_id, title, _| {
            if cmd_id.is_empty() {
                return;
            }
            let mut h = m.item(title);
            let sc = match (cmd_id, platform) {
                ("workbench.action.terminal.splitActiveTab", Platform::MacOs) => Some("⌘\\"),
                ("workbench.action.terminal.splitActiveTab", _) => Some("Ctrl+Shift+5"),
                ("workbench.action.terminal.renameActiveTab", _) => Some("Enter"),
                ("workbench.action.terminal.sizeToContentWidth", Platform::MacOs) => Some("⌥Z"),
                ("workbench.action.terminal.sizeToContentWidth", _) => Some("Alt+Z"),
                ("workbench.action.terminal.killActiveTab", Platform::MacOs) => Some("⌘Backspace"),
                ("workbench.action.terminal.killActiveTab", _) => Some("Delete"),
                _ => None,
            };
            if let Some(s) = sc {
                h = h.shortcut(s);
            }
            routes.push((h.id(), cmd_id.to_owned()));
        });
    });
    pick_route(chosen, routes)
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
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((menu.item(t(nk::MI_PRIMARY_SIDE_BAR)).checked(side_bar_visible).id(), ChromeContextAction::ToggleSideBar));
        routes.push((menu.item(t(nk::MI_PANEL)).checked(panel_visible).id(), ChromeContextAction::TogglePanel));
        routes.push((menu.item(t(nk::MI_STATUS_BAR)).checked(status_bar_visible).id(), ChromeContextAction::ToggleStatusBar));
        menu.separator();
        for (tab, label) in [
            (PanelTab::Problems, t(nk::PANEL_PROBLEMS)),
            (PanelTab::Output, t(nk::PANEL_OUTPUT)),
            (PanelTab::DebugConsole, t(nk::PANEL_DEBUG_CONSOLE)),
            (PanelTab::Terminal, t(nk::PANEL_TERMINAL)),
        ] {
            routes.push((menu.item(label).checked(panel_visible && active_panel_tab == tab).id(), ChromeContextAction::SelectPanelTab(tab)));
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
        routes.push((vsc_menu_item_for_cmd(menu, t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), keymap, ctx, true), ManageGearAction::CommandPalette));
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
            routes.push((vsc_menu_item_for_cmd(sub, t(nk::MI_COLOR_THEME), Some(CommandId::SELECT_THEME), keymap, ctx, true), ManageGearAction::ColorTheme));
            routes.push((sub.item(t(nk::MI_ICON_THEME)).id(), ManageGearAction::FileIconTheme));
        });
    };

    let mut routes = Vec::new();
    let mut chosen = vsc_dropdown_menu(ui, resp, |menu| build(menu, &mut routes));
    if chosen.is_none() {
        routes.clear();
        chosen = vsc_context_menu(ui, resp, |menu| build(menu, &mut routes));
    }
    pick_route(chosen, routes).unwrap_or(ManageGearAction::None)
}

fn for_each_grouped(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    mut f: impl FnMut(&mut VscMenuBuilder, &str, &str, Option<SubmenuId>),
) {
    let groups = global_menu_registry().eval_menu_grouped_with_env(menu_id, env);
    for (g_idx, group) in groups.iter().enumerate() {
        if g_idx > 0 {
            menu.separator();
        }
        for entry in group {
            f(menu, entry.command_id.as_str(), entry.title_key.as_str(), entry.submenu_id);
        }
    }
}

fn for_each_grouped_entries(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    mut f: impl FnMut(&mut VscMenuBuilder, &crate::menus::MenuItemEntry),
) {
    let groups = global_menu_registry().eval_menu_grouped_with_env(menu_id, env);
    for (g_idx, group) in groups.iter().enumerate() {
        if g_idx > 0 {
            menu.separator();
        }
        for entry in group {
            f(menu, entry);
        }
    }
}

fn shortcut_text(platform: Platform, key: char) -> String {
    let upper = key.to_ascii_uppercase();
    if platform == Platform::MacOs { format!("⌘{upper}") } else { format!("Ctrl+{upper}") }
}

fn tab_context_shortcut(cmd_id: &str, platform: Platform) -> Option<&'static str> {
    if platform != Platform::MacOs {
        return None;
    }
    match cmd_id {
        "workbench.action.closeActiveEditor" => Some("⌘W"),
        "workbench.action.closeOtherEditors" => Some("⌥⌘T"),
        "workbench.action.closeUnmodifiedEditors" => Some("⌘K U"),
        "workbench.action.closeEditorsInGroup" => Some("⌘K W"),
        "copyFilePath" => Some("⌥⌘C"),
        "copyRelativeFilePath" => Some("⇧⌥⌘C"),
        "revealFileInOS" => Some("⌥⌘R"),
        "workbench.action.keepEditor" => Some("⌘K Enter"),
        "workbench.action.pinEditor" | "workbench.action.unpinEditor" => Some("⌘K ⇧Enter"),
        "workbench.action.splitEditor" => Some("⌘\\"),
        "workbench.action.copyEditorToNewWindow" => Some("⌘K O"),
        _ => None,
    }
}

fn split_move_shortcut(cmd_id: &str, platform: Platform) -> Option<&'static str> {
    if platform != Platform::MacOs {
        return None;
    }
    match cmd_id {
        "workbench.action.splitEditorUp" => Some("⌘K ⌘\\"),
        "workbench.action.splitEditorInGroup" => Some("⌘K ⇧⌘\\"),
        _ => None,
    }
}

fn explorer_context_shortcut(cmd_id: &str, platform: Platform) -> Option<&'static str> {
    if platform != Platform::MacOs {
        return None;
    }
    match cmd_id {
        "revealFileInOS" => Some("⌥⌘R"),
        "filesExplorer.findInFolder" => Some("⇧⌥F"),
        "filesExplorer.cut" => Some("⌘X"),
        "filesExplorer.copy" => Some("⌘C"),
        "filesExplorer.paste" => Some("⌘V"),
        "copyFilePath" => Some("⌥⌘C"),
        "copyRelativeFilePath" => Some("⇧⌥⌘C"),
        "renameFile" => Some("Enter"),
        "moveFileToTrash" | "deleteFile" => Some("⌘Backspace"),
        _ => None,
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
