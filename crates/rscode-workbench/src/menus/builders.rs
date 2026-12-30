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

use crate::extensions::ExtensionsState;
use crate::menus::ext_menus::append_ext_menu_section;
use crate::menus::registry::{MenuId, SubmenuId};
use crate::menus::when_eval::MenuWhenEnv;
use crate::menus::{
    DiffContextAction, EditorContextAction, ExplorerBlankAction,
    TabContextAction,
    vsc_menu_item_for_cmd,
};
use crate::nls::keys as nk;
use crate::vsc_ui::{VscMenuBuilder, vsc_context_menu};

mod chrome;
mod diff;
mod manage;
pub use manage::{ManageGearAction, render_manage_gear_menu};
pub(crate) use manage::{render_manage_gear_menu_at, snapshot_manage_mode};
mod editor;
pub(crate) use editor::{place_split_before, render_tab_strip_menu};
pub(crate) mod contributions;
pub(crate) use contributions::{append_commands, append_history_commands};
pub(crate) use chrome::{render_terminal_tab_menu_for_split, set_blame_available};
pub(crate) mod rows;
pub use rows::{render_problem_context_menu, render_scm_row_menu};
mod sidebar;
pub(crate) mod explorer;
pub(crate) use chrome::{activity_bar_menu, panel_header_menu};
pub(crate) use chrome::render_status_bar_entry_menu;
pub use chrome::{
    StatusBarContextAction, TitleBarContextAction, render_chrome_visibility_menu,
    render_status_bar_context_menu, render_terminal_context_menu, render_terminal_tab_menu,
    render_title_bar_context_menu,
};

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

/// Renders a command-ID menu with the same grouping and submenu rules as typed actions.
pub fn render_registry_command_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    keymap: &KeychordMachine,
) -> Option<String> {
    let mut routes: Vec<(usize, String)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        contributions::append_entries(
            menu, menu_id, env, &[], Some(keymap),
            |cmd| Some((cmd.to_owned(), true)), &mut routes,
        );
    });
    pick_route(chosen, routes)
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
    let platform = keymap.platform();
    let env = MenuWhenEnv::from_when_context(ctx).with_diagnostics(has_diagnostics);
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        contributions::for_each_with_extensions(menu, MenuId::EditorContext, &env, extensions, |m, cmd_id, title, _, is_extension| {
            if is_extension {
                routes.push((m.item(title).id(), EditorContextAction::ExtensionCommand(cmd_id.to_owned())));
                return;
            }
            let (label, cmd, act, enabled, explicit_sc) = match cmd_id {
                "editor.action.revealDefinition" => (t(nk::MI_GOTO_DEFINITION), Some(CommandId::REVEAL_DEFINITION), EditorContextAction::GoToDefinition, true, None),
                "editor.action.goToTypeDefinition" => (title, None, EditorContextAction::CatalogCommand(CommandId("editor.action.goToTypeDefinition")), true, None),
                "editor.action.sourceDefinition" => (title, None, EditorContextAction::CatalogCommand(CommandId("editor.action.sourceDefinition")), true, None),
                "editor.action.goToImplementation" => (
                    title,
                    None,
                    EditorContextAction::CatalogCommand(CommandId("editor.action.goToImplementation")),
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
                "references-view.findImplementations" => (title, None, EditorContextAction::CatalogCommand(CommandId("references-view.findImplementations")), true, None),
                "editor.showCallHierarchy" => (
                    title,
                    None,
                    EditorContextAction::CatalogCommand(CommandId("editor.showCallHierarchy")),
                    true,
                    Some(if platform == Platform::MacOs { "⇧⌥H".to_owned() } else { "Shift+Alt+H".to_owned() }),
                ),
                "editor.action.rename" => (t(nk::CTX_RENAME_SYMBOL), Some(CommandId::RENAME_SYMBOL), EditorContextAction::RenameSymbol, true, None),
                "editor.action.changeAll" => (
                    title,
                    None,
                    EditorContextAction::CatalogCommand(CommandId("editor.action.changeAll")),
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
                    EditorContextAction::CatalogCommand(CommandId("editor.action.refactor")),
                    true,
                    Some(if platform == Platform::MacOs { "⌃⇧R".to_owned() } else { "Ctrl+Shift+R".to_owned() }),
                ),
                "editor.action.sourceAction" => (title, None, EditorContextAction::CatalogCommand(CommandId("editor.action.sourceAction")), true, None),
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
            let enabled = enabled && (!MenuWhenEnv::has_frame_context() || match act {
                EditorContextAction::Cut => env.command_enabled(CommandId("editor.action.clipboardCutAction")),
                EditorContextAction::Copy => env.command_enabled(CommandId("editor.action.clipboardCopyAction")),
                EditorContextAction::Paste => env.command_enabled(CommandId("editor.action.clipboardPasteAction")),
                _ => cmd.is_none_or(|id| env.command_enabled(id)),
            });
            let id = if let Some(sc) = explicit_sc {
                m.item(label).shortcut(sc).disabled(!enabled).id()
            } else {
                vsc_menu_item_for_cmd(m, label, cmd, keymap, ctx, enabled)
            };
            if enabled { routes.push((id, act)); }
            if cmd_id == "editor.action.goToReferences" {
                m.submenu(t(nk::CTX_PEEK), |sm| {
                    routes.push((vsc_menu_item_for_cmd(sm, t(nk::CTX_PEEK_DEFINITION), Some(CommandId::REVEAL_DEFINITION), keymap, ctx, true), EditorContextAction::GoToDefinition));
                    routes.push((vsc_menu_item_for_cmd(sm, t(nk::CTX_PEEK_REFERENCES), Some(CommandId::FIND_REFERENCES), keymap, ctx, true), EditorContextAction::FindReferences));
                });
            }
        });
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
    tab_menu(ui, resp, false, is_preview, None, leaf_count, keymap, || MenuWhenEnv::from_when_context(ctx), extensions, nls)
}

// Only unclaimed presses delivered to the close action bubble to its parent.
// A geometric hit would also match a tab behind a picker or modal.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tab_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    child_secondary: bool,
    is_preview: bool,
    position: Option<(usize, usize, &crate::EditorTab)>,
    leaf_count: usize,
    keymap: &KeychordMachine,
    group_env: impl FnOnce() -> MenuWhenEnv,
    extensions: Option<&ExtensionsState>,
    nls: &NlsCatalog,
) -> TabContextAction {
    let mut routes = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu_with_extra_trigger(ui, resp, child_secondary, |menu| {
        // editorTabsControl.ts binds these keys to the clicked tab even in an inactive group.
        let mut env = group_env();
        if let Some((_, _, tab)) = position {
            env = env.for_editor_tab(tab.is_preview, tab.is_sticky, matches!(tab.kind, crate::TabKind::Diff { .. }));
            env.editor_is_dirty = tab.is_dirty;
            if matches!(tab.kind, crate::TabKind::Terminal { .. }) {
                env.active_editor = Some("terminalEditor");
                env.is_filesystem_resource = false;
                env.can_split_in_group = false;
            } else if env.active_editor == Some("terminalEditor") {
                env.active_editor = Some("workbench.editors.files.textFileEditor");
                env.is_filesystem_resource = matches!(tab.kind, crate::TabKind::Text | crate::TabKind::Diff { .. });
            }
            env.explorer_language = Some(tab.language);
        } else {
            env.editor_is_preview = is_preview;
        }
        env.ts_file_references = extensions.is_some_and(|ext| ext.menu_command_owners.contains_key("typescript.findAllFileReferences"));
        contributions::for_each_with_extensions(menu, MenuId::EditorTitleContext, &env, extensions, |m, cmd_id, title, sub, is_extension| {
            if is_extension {
                routes.push((m.item(title).id(), TabContextAction::ExtensionCommand(cmd_id.to_owned())));
                return;
            }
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
                map_tab_context_entry(cmd_id, title, &env, leaf_count, nls)
            {
                // editor.contribution.ts:422–423 evaluates the clicked group, even if inactive.
                let enabled = enabled && position.is_none_or(|(index, count, _)| match act {
                    TabContextAction::CloseOthers => count > 1,
                    TabContextAction::CloseToRight => index + 1 < count && !env.multiple_editors_selected,
                    _ => true,
                });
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
                    vsc_menu_item_for_cmd(m, final_label, cmd, keymap, env.base, enabled)
                };
                if enabled {
                    routes.push((id, act));
                }
            }
        });
    });
    pick_route(chosen, routes).unwrap_or(TabContextAction::None)
}

fn map_tab_context_entry<'a>(
    cmd_id: &str,
    ref_title: &'a str,
    env: &MenuWhenEnv,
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
        "breadcrumbs.copyPath" => Some((ref_title, None, env.breadcrumbs_visible && env.breadcrumbs_has_symbols, TabContextAction::CopyBreadcrumbsPath)),
        "revealFileInOS" => Some((ref_title, None, true, TabContextAction::RevealInFinder)),
        "revealInExplorer" => Some((ref_title, None, true, TabContextAction::RevealInExplorerView)),
        "typescript.findAllFileReferences" => Some((ref_title, None, true, TabContextAction::CatalogCommand(CommandId("typescript.findAllFileReferences")))),
        "markdown.findAllFileReferences" => Some((ref_title, None, true, TabContextAction::CatalogCommand(CommandId("markdown.findAllFileReferences")))),
        "workbench.action.terminal.moveToTerminalPanel" | "workbench.action.terminal.changeColor"
        | "workbench.action.terminal.changeIcon" if env.active_editor == Some("terminalEditor") => {
            use crate::app::terminal::{COLOR, ICON, MOVE_TO_PANEL};
            let command = [COLOR, ICON, MOVE_TO_PANEL].into_iter().find(|id| id.0 == cmd_id)?;
            Some((ref_title, None, true, TabContextAction::CatalogCommand(command)))
        }
        "workbench.action.keepEditor" => Some((ref_title, Some(CommandId::KEEP_EDITOR), env.editor_is_preview, TabContextAction::KeepOpen)),
        "workbench.action.pinEditor" => Some((ref_title, Some(CommandId::PIN_EDITOR), true, TabContextAction::TogglePin)),
        "workbench.action.unpinEditor" => Some((ref_title, Some(CommandId::UNPIN_EDITOR), true, TabContextAction::TogglePin)),
        "workbench.action.splitEditor" => Some((t(nk::MI_SPLIT_RIGHT), Some(CommandId::SPLIT_EDITOR), true, TabContextAction::SplitRight)),
        "workbench.action.reopenWithEditor" => Some((ref_title, None, true, TabContextAction::CatalogCommand(CommandId("workbench.action.reopenWithEditor")))),
        "workbench.action.moveEditorToNewWindow" => Some((ref_title, None, true, TabContextAction::CatalogCommand(CommandId("workbench.action.moveEditorToNewWindow")))),
        "workbench.action.copyEditorToNewWindow" => Some((ref_title, None, true, TabContextAction::CatalogCommand(CommandId("workbench.action.copyEditorToNewWindow")))),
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
    let platform = keymap.platform();
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        let env = explorer::row_env(ctx, is_folder, is_root, selected_for_compare);
        contributions::for_each_with_extensions(menu, MenuId::ExplorerContext, &env, extensions, |m, cmd_id, title, _, is_extension| {
            if is_extension {
                routes.push((m.item(title).id(), ExplorerMenuCommand::ExtensionCommand(cmd_id.to_owned())));
                return;
            }
            if cmd_id.is_empty() {
                return;
            }
            let mut h = m.item(title);
            if let Some(sc) = explorer::shortcut(cmd_id, platform) {
                h = h.shortcut(sc);
            } else if let Some(cid) = cmd_id_opt(cmd_id)
                && let Some(chord) = crate::tooltip::resolve_command_chord(keymap, cid, ctx)
            {
                h = h.shortcut(crate::tooltip::DisplayChord::new(chord, platform).to_string());
            }
            let action = explorer::route(cmd_id);
            if matches!(action, ExplorerMenuCommand::None) {
                h.disabled(true);
                return;
            }
            if matches!(cmd_id, "moveFileToTrash" | "deleteFile") {
                h = h.danger();
            }
            routes.push((h.id(), action));
        });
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
    let platform = keymap.platform();
    let env = explorer::row_env(ctx, true, true, false);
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
                _ => {
                    let action = match explorer::route(cmd_id) {
                        ExplorerMenuCommand::Command(id) => ExplorerBlankAction::Command(id),
                        _ => ExplorerBlankAction::None,
                    };
                    (title, action)
                }
            };
            let mut h = m.item(label);
            if let Some(sc) = explorer::shortcut(cmd_id, platform) {
                h = h.shortcut(sc);
            }
            // Clipboard transfers are restricted to a single workspace root.
            if (env.workspace_folder_count > 1 && cmd_id == "filesExplorer.paste")
                || matches!(act, ExplorerBlankAction::None) {
                h.disabled(true);
            } else {
                routes.push((h.id(), act));
            }
        });
    });
    pick_route(chosen, routes).unwrap_or(ExplorerBlankAction::None)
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

pub(crate) fn for_each_grouped(
    menu: &mut VscMenuBuilder,
    menu_id: MenuId,
    env: &MenuWhenEnv,
    mut f: impl FnMut(&mut VscMenuBuilder, &str, &str, Option<SubmenuId>),
) {
    contributions::for_each_with_extensions(menu, menu_id, env, None, |m, id, title, sub, _| {
        f(m, id, title, sub);
    });
}

fn shortcut_text(platform: Platform, key: char) -> String {
    let upper = key.to_ascii_uppercase();
    if platform == Platform::MacOs { format!("⌘{upper}") } else { format!("Ctrl+{upper}") }
}

pub(crate) fn tab_context_shortcut(cmd_id: &str, platform: Platform) -> Option<&'static str> {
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
