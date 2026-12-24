//! All 8 `WhenExpr`-driven native context menu builders (`M10`, `ADR-0004` Decision A).

use std::path::Path;

use cpui::{Response, Shortcut, Ui};
use rscode_vsix::MenuLocation;
use rscode_workspace::{CommandId, KeychordMachine, Platform, WhenContext};

use crate::PanelTab;
use crate::extensions::ExtensionsState;
use crate::menus::ext_menus::render_ext_menu_section;
use crate::menus::{
    ChromeContextAction, DiffContextAction, EditorContextAction, ExplorerBlankAction,
    ManageGearAction, ProblemContextAction, ScmRowContextAction, TabContextAction,
    TerminalContextAction, menu_item_for_cmd,
};

fn platform_shortcut(platform: Platform, key: char) -> Shortcut {
    let mut sc = Shortcut::new(key);
    if platform == Platform::MacOs {
        sc.mods.cmd = true;
    } else {
        sc.mods.ctrl = true;
    }
    sc
}

/// Zone 1: Editor code canvas context menu.
pub fn render_editor_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
) -> EditorContextAction {
    let has_sel = ctx.contains(WhenContext::EDITOR_HAS_SELECTION);
    let platform = keymap.platform();
    let mut action = EditorContextAction::None;

    ui.context_menu(resp).children(|ui| {
        for (label, cmd, act) in [
            ("Go to Definition", CommandId::REVEAL_DEFINITION, EditorContextAction::GoToDefinition),
            ("Find All References", CommandId::FIND_REFERENCES, EditorContextAction::FindReferences),
            ("Rename Symbol", CommandId::RENAME_SYMBOL, EditorContextAction::RenameSymbol),
        ] {
            if menu_item_for_cmd(ui, label, Some(cmd), keymap, ctx, true).clicked() {
                action = act;
            }
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Quick Fix...", Some(CommandId::QUICK_FIX), keymap, ctx, true).clicked() {
            action = EditorContextAction::QuickFix;
        }
        if menu_item_for_cmd(ui, "Format Document", Some(CommandId::FORMAT_DOCUMENT), keymap, ctx, true).clicked() {
            action = EditorContextAction::FormatDocument;
        }
        ui.menu_separator();
        if ui.menu_item("Cut").shortcut(platform_shortcut(platform, 'x')).disabled(!has_sel).clicked() {
            action = EditorContextAction::Cut;
        }
        if ui.menu_item("Copy").shortcut(platform_shortcut(platform, 'c')).disabled(!has_sel).clicked() {
            action = EditorContextAction::Copy;
        }
        if ui.menu_item("Paste").shortcut(platform_shortcut(platform, 'v')).clicked() {
            action = EditorContextAction::Paste;
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Command Palette...", Some(CommandId::SHOW_COMMANDS), keymap, ctx, true).clicked() {
            action = EditorContextAction::CommandPalette;
        }
        if let Some(cmd) = render_ext_menu_section(ui, extensions, MenuLocation::EditorContext, ctx) {
            action = EditorContextAction::ExtensionCommand(cmd);
        }
    });
    action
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
) -> TabContextAction {
    let mut action = TabContextAction::None;
    ui.context_menu(resp).children(|ui| {
        for (label, cmd, enabled, act) in [
            ("Close", CommandId::CLOSE_ACTIVE_EDITOR, true, TabContextAction::Close),
            ("Close Others", CommandId::CLOSE_OTHER_EDITORS, true, TabContextAction::CloseOthers),
            ("Close to the Right", CommandId::CLOSE_EDITORS_TO_THE_RIGHT, true, TabContextAction::CloseToRight),
            ("Close Saved", CommandId::CLOSE_SAVED_EDITORS, true, TabContextAction::CloseSaved),
            ("Close Group", CommandId::CLOSE_EDITOR_GROUP, leaf_count > 1, TabContextAction::CloseGroup),
        ] {
            if menu_item_for_cmd(ui, label, Some(cmd), keymap, ctx, enabled).clicked() {
                action = act;
            }
        }
        ui.menu_separator();
        if ui.menu_item("Keep Open").disabled(!is_preview).clicked() {
            action = TabContextAction::KeepOpen;
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Split Right", Some(CommandId::SPLIT_EDITOR), keymap, ctx, true).clicked() {
            action = TabContextAction::SplitRight;
        }
        if menu_item_for_cmd(ui, "Split Down", Some(CommandId::SPLIT_EDITOR_DOWN), keymap, ctx, true).clicked() {
            action = TabContextAction::SplitDown;
        }
        ui.menu_separator();
        if ui.menu_item("Copy Path").clicked() {
            action = TabContextAction::CopyPath;
        }
        if menu_item_for_cmd(ui, "Copy Relative Path", Some(CommandId::COPY_RELATIVE_FILE_PATH), keymap, ctx, true).clicked() {
            action = TabContextAction::CopyRelativePath;
        }
        if let Some(cmd) = render_ext_menu_section(ui, extensions, MenuLocation::EditorTitleContext, ctx) {
            action = TabContextAction::ExtensionCommand(cmd);
        }
    });
    action
}

/// Zone 3b: Explorer blank-area context menu (below file tree rows).
pub fn render_explorer_blank_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
) -> ExplorerBlankAction {
    let mut action = ExplorerBlankAction::None;
    ui.context_menu(resp).children(|ui| {
        if menu_item_for_cmd(ui, "New File...", Some(CommandId::EXPLORER_NEW_FILE), keymap, ctx, true).clicked() {
            action = ExplorerBlankAction::NewFile;
        }
        if menu_item_for_cmd(ui, "New Folder...", Some(CommandId::EXPLORER_NEW_FOLDER), keymap, ctx, true).clicked() {
            action = ExplorerBlankAction::NewFolder;
        }
        ui.menu_separator();
        if ui.menu_item("Reveal in File Manager").clicked() {
            action = ExplorerBlankAction::RevealInFileManager;
        }
        if ui.menu_item("Open in Integrated Terminal").clicked() {
            action = ExplorerBlankAction::OpenInTerminal;
        }
    });
    action
}

/// Zone 4a: Source Control change row context menu.
pub fn render_scm_row_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    staged: bool,
    _keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
) -> ScmRowContextAction {
    let mut action = ScmRowContextAction::None;
    ui.context_menu(resp).children(|ui| {
        if ui.menu_item("Open Changes").clicked() {
            action = ScmRowContextAction::OpenChanges;
        }
        if ui.menu_item("Open File").clicked() {
            action = ScmRowContextAction::OpenFile;
        }
        ui.menu_separator();
        if staged {
            if ui.menu_item("Unstage Changes").clicked() {
                action = ScmRowContextAction::Unstage;
            }
        } else {
            if ui.menu_item("Stage Changes").clicked() {
                action = ScmRowContextAction::Stage;
            }
            if ui.menu_item("Discard Changes...").danger().clicked() {
                action = ScmRowContextAction::Discard;
            }
        }
        if let Some(cmd) = render_ext_menu_section(ui, extensions, MenuLocation::ScmResourceStateContext, ctx) {
            action = ScmRowContextAction::ExtensionCommand(cmd);
        }
    });
    action
}

/// Zone 4b: Dual-pane Diff canvas context menu.
pub fn render_diff_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    rel_path: &Path,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
) -> DiffContextAction {
    let mut action = DiffContextAction::None;
    ui.context_menu(resp).children(|ui| {
        if ui.menu_item("Open File").clicked() {
            action = DiffContextAction::OpenFile { rel_path: rel_path.to_path_buf() };
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Previous Change", Some(CommandId::DIFF_PREV_CHANGE), keymap, ctx, true).clicked() {
            action = DiffContextAction::PrevChange;
        }
        if menu_item_for_cmd(ui, "Next Change", Some(CommandId::DIFF_NEXT_CHANGE), keymap, ctx, true).clicked() {
            action = DiffContextAction::NextChange;
        }
        if menu_item_for_cmd(ui, "Toggle Inline View", Some(CommandId::DIFF_TOGGLE_INLINE), keymap, ctx, true).clicked() {
            action = DiffContextAction::ToggleInline;
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Command Palette...", Some(CommandId::SHOW_COMMANDS), keymap, ctx, true).clicked() {
            action = DiffContextAction::CommandPalette;
        }
        if let Some(cmd) = render_ext_menu_section(ui, extensions, MenuLocation::EditorContext, ctx) {
            action = DiffContextAction::ExtensionCommand(cmd);
        }
    });
    action
}

/// Zone 5: Problems diagnostic row context menu.
pub fn render_problem_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
) -> ProblemContextAction {
    let platform = keymap.platform();
    let mut action = ProblemContextAction::None;
    ui.context_menu(resp).children(|ui| {
        if ui.menu_item("Copy").shortcut(platform_shortcut(platform, 'c')).clicked() {
            action = ProblemContextAction::Copy;
        }
        if ui.menu_item("Copy Message").clicked() {
            action = ProblemContextAction::CopyMessage;
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Quick Fix...", Some(CommandId::QUICK_FIX), keymap, ctx, true).clicked() {
            action = ProblemContextAction::QuickFix;
        }
    });
    action
}

/// Zone 6: Integrated Terminal canvas context menu.
pub fn render_terminal_context_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    has_selection: bool,
    keymap: &KeychordMachine,
    ctx: WhenContext,
) -> TerminalContextAction {
    let platform = keymap.platform();
    let mut action = TerminalContextAction::None;
    ui.context_menu(resp).children(|ui| {
        if ui.menu_item("Copy").shortcut(platform_shortcut(platform, 'c')).disabled(!has_selection).clicked() {
            action = TerminalContextAction::Copy;
        }
        if ui.menu_item("Paste").shortcut(platform_shortcut(platform, 'v')).clicked() {
            action = TerminalContextAction::Paste;
        }
        if ui.menu_item("Select All").shortcut(platform_shortcut(platform, 'a')).clicked() {
            action = TerminalContextAction::SelectAll;
        }
        ui.menu_separator();
        if menu_item_for_cmd(ui, "Clear", Some(CommandId::TERMINAL_CLEAR), keymap, ctx, true).clicked() {
            action = TerminalContextAction::Clear;
        }
        if menu_item_for_cmd(ui, "Split Terminal", Some(CommandId::TERMINAL_NEW), keymap, ctx, true).clicked() {
            action = TerminalContextAction::SplitTerminal;
        }
        if ui.menu_item("Kill Terminal").danger().clicked() {
            action = TerminalContextAction::KillTerminal;
        }
    });
    action
}

/// Zone 7: Activity Bar / Status Bar / Panel tab visibility toggles menu.
pub fn render_chrome_visibility_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    side_bar_visible: bool,
    panel_visible: bool,
    status_bar_visible: bool,
    active_panel_tab: PanelTab,
) -> ChromeContextAction {
    let mut action = ChromeContextAction::None;
    ui.context_menu(resp).children(|ui| {
        if ui.menu_item("Primary Side Bar").checked(side_bar_visible).clicked() {
            action = ChromeContextAction::ToggleSideBar;
        }
        if ui.menu_item("Panel").checked(panel_visible).clicked() {
            action = ChromeContextAction::TogglePanel;
        }
        if ui.menu_item("Status Bar").checked(status_bar_visible).clicked() {
            action = ChromeContextAction::ToggleStatusBar;
        }
        ui.menu_separator();
        for (tab, label) in [
            (PanelTab::Problems, "Problems"),
            (PanelTab::Output, "Output"),
            (PanelTab::DebugConsole, "Debug Console"),
            (PanelTab::Terminal, "Terminal"),
        ] {
            if ui.menu_item(label).checked(panel_visible && active_panel_tab == tab).clicked() {
                action = ChromeContextAction::SelectPanelTab(tab);
            }
        }
    });
    action
}

/// Zone 8: Activity Bar bottom-left Manage Gear menu (with `Themes` submenu).
///
/// Opens on both left-click (`dropdown_menu`) and right-click (`context_menu`).
pub fn render_manage_gear_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
) -> ManageGearAction {
    let draw_items = |ui: &mut Ui<'_>, action: &mut ManageGearAction| {
        if menu_item_for_cmd(ui, "Command Palette...", Some(CommandId::SHOW_COMMANDS), keymap, ctx, true).clicked() {
            *action = ManageGearAction::CommandPalette;
        }
        ui.menu_separator();
        for (label, cmd, act) in [
            ("Settings", CommandId::OPEN_SETTINGS, ManageGearAction::Settings),
            ("Keyboard Shortcuts", CommandId::OPEN_GLOBAL_KEYBINDINGS, ManageGearAction::KeyboardShortcuts),
            ("Extensions", CommandId::VIEW_EXTENSIONS, ManageGearAction::Extensions),
        ] {
            if menu_item_for_cmd(ui, label, Some(cmd), keymap, ctx, true).clicked() {
                *action = act;
            }
        }
        ui.menu_separator();
        ui.submenu("Themes").children(|ui| {
            if menu_item_for_cmd(ui, "Color Theme", Some(CommandId::SELECT_THEME), keymap, ctx, true).clicked() {
                *action = ManageGearAction::ColorTheme;
            }
            if ui.menu_item("File Icon Theme").clicked() {
                *action = ManageGearAction::FileIconTheme;
            }
        });
    };
    let mut action = ManageGearAction::None;
    ui.dropdown_menu(resp).children(|ui| draw_items(ui, &mut action));
    if action == ManageGearAction::None {
        ui.context_menu(resp).children(|ui| draw_items(ui, &mut action));
    }
    action
}
