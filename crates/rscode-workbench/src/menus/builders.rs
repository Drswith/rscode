//! All 8 `WhenExpr`-driven VS Code floating context menu builders (`M10`, `ADR-0004` Decision A,
//! `ADR-0005` Decision A, `ADR-0007` Decision B). Built exclusively on `vsc_ui` locked floating
//! menu primitives with zero-allocation [`NlsCatalog`] label borrows.

use std::path::Path;

use cpui::{Response, Ui};
use rscode_vsix::MenuLocation;
use rscode_workspace::nls::NlsCatalog;
use rscode_workspace::{CommandId, KeychordMachine, Platform, WhenContext};

use crate::PanelTab;
use crate::extensions::ExtensionsState;
use crate::menus::ext_menus::append_ext_menu_section;
use crate::menus::{
    ChromeContextAction, DiffContextAction, EditorContextAction, ExplorerBlankAction,
    ManageGearAction, ProblemContextAction, ScmRowContextAction, TabContextAction,
    TerminalContextAction, vsc_menu_item_for_cmd,
};
use crate::nls::keys as nk;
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

/// Title Bar right-click context menu (`MenuId.TitleBarContext`, `ADR-0008` Decision C).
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
    let mut routes: Vec<(usize, TitleBarContextAction)> = Vec::new();
    let chosen = vsc_context_menu_with_extra_trigger(ui, resp, extra_secondary_click, |menu| {
        routes.push((
            menu.item(t(nk::TITLE_COMMAND_CENTER))
                .checked(command_center_visible)
                .id(),
            TitleBarContextAction::ToggleCommandCenter,
        ));
        routes.push((
            menu.item(t(nk::TITLE_LAYOUT_CONTROLS))
                .checked(layout_controls_visible)
                .id(),
            TitleBarContextAction::ToggleLayoutControls,
        ));
        menu.separator();
        routes.push((
            menu.item(t(nk::MI_MENU_BAR))
                .checked(menu_bar_visible)
                .id(),
            TitleBarContextAction::ToggleMenuBar,
        ));
    });
    pick_route(chosen, routes).unwrap_or(TitleBarContextAction::None)
}

fn shortcut_text(platform: Platform, key: char) -> String {
    let upper = key.to_ascii_uppercase();
    if platform == Platform::MacOs {
        format!("⌘{upper}")
    } else {
        format!("Ctrl+{upper}")
    }
}

/// Zone 1: Editor code canvas context menu.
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
    let mut routes: Vec<(usize, EditorContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for (label, cmd, act) in [
            (t(nk::MI_GOTO_DEFINITION), CommandId::REVEAL_DEFINITION, EditorContextAction::GoToDefinition),
            (t(nk::MI_GOTO_REFERENCES), CommandId::FIND_REFERENCES, EditorContextAction::FindReferences),
            (t(nk::CTX_RENAME_SYMBOL), CommandId::RENAME_SYMBOL, EditorContextAction::RenameSymbol),
        ] {
            let id = vsc_menu_item_for_cmd(menu, label, Some(cmd), keymap, ctx, true);
            routes.push((id, act));
        }
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_QUICK_FIX), Some(CommandId::QUICK_FIX), keymap, ctx, true),
            EditorContextAction::QuickFix,
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_FORMAT_DOC), Some(CommandId::FORMAT_DOCUMENT), keymap, ctx, true),
            EditorContextAction::FormatDocument,
        ));
        menu.separator();
        routes.push((
            menu.item(t(nk::MI_CUT)).shortcut(shortcut_text(platform, 'x')).disabled(!has_sel).id(),
            EditorContextAction::Cut,
        ));
        routes.push((
            menu.item(t(nk::MI_COPY)).shortcut(shortcut_text(platform, 'c')).disabled(!has_sel).id(),
            EditorContextAction::Copy,
        ));
        routes.push((
            menu.item(t(nk::MI_PASTE)).shortcut(shortcut_text(platform, 'v')).id(),
            EditorContextAction::Paste,
        ));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), keymap, ctx, true),
            EditorContextAction::CommandPalette,
        ));
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorContext, ctx) {
            routes.push((id, EditorContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(EditorContextAction::None)
}

/// Zone 2: Editor tab & group header context menu.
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
    let mut routes: Vec<(usize, TabContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        for (label, cmd, enabled, act) in [
            (t(nk::CTX_CLOSE), CommandId::CLOSE_ACTIVE_EDITOR, true, TabContextAction::Close),
            (t(nk::CTX_CLOSE_OTHERS), CommandId::CLOSE_OTHER_EDITORS, true, TabContextAction::CloseOthers),
            (t(nk::CTX_CLOSE_RIGHT), CommandId::CLOSE_EDITORS_TO_THE_RIGHT, true, TabContextAction::CloseToRight),
            (t(nk::CTX_CLOSE_SAVED), CommandId::CLOSE_SAVED_EDITORS, true, TabContextAction::CloseSaved),
            (t(nk::MI_CLOSE_EDITOR_GROUP), CommandId::CLOSE_EDITOR_GROUP, leaf_count > 1, TabContextAction::CloseGroup),
        ] {
            let id = vsc_menu_item_for_cmd(menu, label, Some(cmd), keymap, ctx, enabled);
            routes.push((id, act));
        }
        menu.separator();
        routes.push((
            menu.item("Keep Open").disabled(!is_preview).id(),
            TabContextAction::KeepOpen,
        ));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_SPLIT_RIGHT), Some(CommandId::SPLIT_EDITOR), keymap, ctx, true),
            TabContextAction::SplitRight,
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_SPLIT_DOWN), Some(CommandId::SPLIT_EDITOR_DOWN), keymap, ctx, true),
            TabContextAction::SplitDown,
        ));
        menu.separator();
        routes.push((menu.item("Copy Path").id(), TabContextAction::CopyPath));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::EXPLORER_COPY_REL_PATH), Some(CommandId::COPY_RELATIVE_FILE_PATH), keymap, ctx, true),
            TabContextAction::CopyRelativePath,
        ));
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::EditorTitleContext, ctx) {
            routes.push((id, TabContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(TabContextAction::None)
}

/// Zone 3b: Explorer blank-area context menu (below file tree rows).
pub fn render_explorer_blank_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ExplorerBlankAction {
    let t = |k| nls.lookup_plain(k);
    let mut routes: Vec<(usize, ExplorerBlankAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_NEW_FILE), Some(CommandId::EXPLORER_NEW_FILE), keymap, ctx, true),
            ExplorerBlankAction::NewFile,
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_NEW_FOLDER), Some(CommandId::EXPLORER_NEW_FOLDER), keymap, ctx, true),
            ExplorerBlankAction::NewFolder,
        ));
        menu.separator();
        routes.push((menu.item(t(nk::CTX_REVEAL_IN_OS)).id(), ExplorerBlankAction::RevealInFileManager));
        routes.push((menu.item(t(nk::CTX_OPEN_IN_TERMINAL)).id(), ExplorerBlankAction::OpenInTerminal));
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
        routes.push((menu.item("Open Changes").id(), ScmRowContextAction::OpenChanges));
        routes.push((menu.item(t(nk::MI_OPEN_FILE)).id(), ScmRowContextAction::OpenFile));
        menu.separator();
        if staged {
            routes.push((menu.item("Unstage Changes").id(), ScmRowContextAction::Unstage));
        } else {
            routes.push((menu.item("Stage Changes").id(), ScmRowContextAction::Stage));
            routes.push((menu.item("Discard Changes...").danger().id(), ScmRowContextAction::Discard));
        }
        for (id, cmd) in append_ext_menu_section(menu, extensions, MenuLocation::ScmResourceStateContext, ctx) {
            routes.push((id, ScmRowContextAction::ExtensionCommand(cmd)));
        }
    });
    pick_route(chosen, routes).unwrap_or(ScmRowContextAction::None)
}

/// Zone 4b: Dual-pane Diff canvas context menu.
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

/// Zone 6: Integrated Terminal canvas context menu.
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
    let mut routes: Vec<(usize, TerminalContextAction)> = Vec::new();
    let chosen = vsc_context_menu(ui, resp, |menu| {
        routes.push((
            menu.item(t(nk::MI_COPY)).shortcut(shortcut_text(platform, 'c')).disabled(!has_selection).id(),
            TerminalContextAction::Copy,
        ));
        routes.push((
            menu.item(t(nk::MI_PASTE)).shortcut(shortcut_text(platform, 'v')).id(),
            TerminalContextAction::Paste,
        ));
        routes.push((
            menu.item(t(nk::MI_SELECT_ALL)).shortcut(shortcut_text(platform, 'a')).id(),
            TerminalContextAction::SelectAll,
        ));
        menu.separator();
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_CLEAR_TERMINAL), Some(CommandId::TERMINAL_CLEAR), keymap, ctx, true),
            TerminalContextAction::Clear,
        ));
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::CTX_SPLIT_TERMINAL), Some(CommandId::TERMINAL_NEW), keymap, ctx, true),
            TerminalContextAction::SplitTerminal,
        ));
        routes.push((menu.item(t(nk::CTX_KILL_TERMINAL)).danger().id(), TerminalContextAction::KillTerminal));
    });
    pick_route(chosen, routes).unwrap_or(TerminalContextAction::None)
}

/// Zone 7: Activity Bar / Status Bar / Panel tab visibility toggles menu.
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

/// Zone 8: Activity Bar bottom-left Manage Gear menu (with `Themes` submenu).
///
/// Opens on both left-click (`vsc_dropdown_menu`) and right-click (`vsc_context_menu`).
pub fn render_manage_gear_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    nls: &NlsCatalog,
) -> ManageGearAction {
    let t = |k| nls.lookup_plain(k);
    let build = |menu: &mut VscMenuBuilder, routes: &mut Vec<(usize, ManageGearAction)>| {
        routes.push((
            vsc_menu_item_for_cmd(menu, t(nk::MI_COMMAND_PALETTE), Some(CommandId::SHOW_COMMANDS), keymap, ctx, true),
            ManageGearAction::CommandPalette,
        ));
        menu.separator();
        for (label, cmd, act) in [
            (t(nk::MI_SETTINGS), CommandId::OPEN_SETTINGS, ManageGearAction::Settings),
            (t(nk::MI_KEYBINDINGS), CommandId::OPEN_GLOBAL_KEYBINDINGS, ManageGearAction::KeyboardShortcuts),
            (t(nk::VIEW_EXTENSIONS), CommandId::VIEW_EXTENSIONS, ManageGearAction::Extensions),
        ] {
            routes.push((
                vsc_menu_item_for_cmd(menu, label, Some(cmd), keymap, ctx, true),
                act,
            ));
        }
        menu.separator();
        menu.submenu("Themes", |sub| {
            routes.push((
                vsc_menu_item_for_cmd(sub, t(nk::MI_COLOR_THEME), Some(CommandId::SELECT_THEME), keymap, ctx, true),
                ManageGearAction::ColorTheme,
            ));
            routes.push((
                sub.item(t(nk::MI_ICON_THEME)).id(),
                ManageGearAction::FileIconTheme,
            ));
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

fn pick_route<T>(chosen: Option<usize>, routes: Vec<(usize, T)>) -> Option<T> {
    let target = chosen?;
    routes.into_iter().find_map(|(id, act)| (id == target).then_some(act))
}
