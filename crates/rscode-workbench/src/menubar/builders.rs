//! Declarative builders for the Vanilla `Code - OSS 1.151.1` 8 top-level menus.

use rscode_workspace::{CommandId, KeyChord, KeyMods, KeyStroke, KeyToken};

use crate::tooltip::{DisplayChord, resolve_command_chord};
use crate::PanelTab;

use super::model::{MenuKeyEquivalent, MenubarItem, MenubarSnapshotContext};
use super::{MenuBarVisibility, MenubarAction};

fn cmd_item(
    ctx: &MenubarSnapshotContext<'_>,
    label: &str,
    command: CommandId,
    checked: bool,
    enabled: bool,
) -> MenubarItem {
    let chord = resolve_command_chord(ctx.keymap, command, ctx.when_ctx);
    let shortcut = chord.map(|c| DisplayChord::new(c, ctx.keymap.platform()).to_string());
    let key_equivalent = chord.and_then(chord_to_key_equivalent);
    MenubarItem::Action {
        label: label.to_owned(),
        action: MenubarAction::Command(command),
        command: Some(command),
        shortcut,
        key_equivalent,
        checked,
        disabled: !enabled,
        danger: false,
    }
}

fn custom_item(label: &str, action: MenubarAction, checked: bool, enabled: bool) -> MenubarItem {
    MenubarItem::Action {
        label: label.to_owned(),
        action,
        command: None,
        shortcut: None,
        key_equivalent: None,
        checked,
        disabled: !enabled,
        danger: false,
    }
}

fn chord_to_key_equivalent(chord: KeyChord) -> Option<MenuKeyEquivalent> {
    match chord {
        KeyChord::Single(KeyStroke { mods, key }) => {
            let s = match key {
                KeyToken::Char(c) => c.to_ascii_lowercase().to_string(),
                KeyToken::Enter => "\r".to_owned(),
                KeyToken::Tab => "\t".to_owned(),
                KeyToken::Escape => "\u{1b}".to_owned(),
                KeyToken::Backspace => "\u{8}".to_owned(),
                KeyToken::Delete => "\u{7f}".to_owned(),
                KeyToken::Space => " ".to_owned(),
                KeyToken::Up => "\u{f700}".to_owned(),
                KeyToken::Down => "\u{f701}".to_owned(),
                KeyToken::Left => "\u{f702}".to_owned(),
                KeyToken::Right => "\u{f703}".to_owned(),
                KeyToken::F(n @ 1..=12) => {
                    let code = 0xf704_u32 + u32::from(n - 1);
                    char::from_u32(code)?.to_string()
                }
                _ => return None,
            };
            Some(MenuKeyEquivalent {
                key: s,
                shift: mods.contains(KeyMods::SHIFT),
                ctrl: mods.contains(KeyMods::CTRL),
                alt: mods.contains(KeyMods::ALT),
                cmd: mods.contains(KeyMods::CMD),
            })
        }
        KeyChord::TwoStep(..) => None,
    }
}

pub(super) fn build_file_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let recent_children = if ctx.recent_items.is_empty() {
        vec![custom_item("No Recent Workspaces", MenubarAction::Command(CommandId::QUICK_OPEN), false, false)]
    } else {
        ctx.recent_items
            .iter()
            .map(|r| custom_item(r, MenubarAction::Command(CommandId::QUICK_OPEN), false, true))
            .collect()
    };

    vec![
        cmd_item(ctx, "New File...", CommandId::EXPLORER_NEW_FILE, false, true),
        cmd_item(ctx, "New Folder...", CommandId::EXPLORER_NEW_FOLDER, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Open File...", CommandId::QUICK_OPEN, false, true),
        custom_item("Open Workspace from File...", MenubarAction::Command(CommandId::OPEN_WORKSPACE), false, ctx.multi_root_enabled),
        MenubarItem::Submenu { label: "Open Recent".to_owned(), disabled: false, items: recent_children },
        MenubarItem::Separator,
        custom_item("Add Folder to Workspace...", MenubarAction::Command(CommandId::ADD_ROOT_FOLDER), false, ctx.multi_root_enabled),
        custom_item("Remove Folder from Workspace", MenubarAction::Command(CommandId::REMOVE_ROOT_FOLDER), false, ctx.multi_root_enabled && ctx.has_workspace),
        custom_item("Save Workspace As...", MenubarAction::Command(CommandId::SAVE_WORKSPACE_AS), false, ctx.multi_root_enabled),
        custom_item("Open Workspace Configuration File", MenubarAction::Command(CommandId::OPEN_WORKSPACE_CONFIG_FILE), false, ctx.multi_root_enabled),
        MenubarItem::Separator,
        cmd_item(ctx, "Save", CommandId::SAVE, false, ctx.has_active_editor),
        MenubarItem::Separator,
        custom_item("Auto Save", MenubarAction::ToggleAutoSave, ctx.auto_save_on, true),
        MenubarItem::Submenu {
            label: "Preferences".to_owned(),
            disabled: false,
            items: vec![
                cmd_item(ctx, "Settings", CommandId::OPEN_SETTINGS, false, true),
                cmd_item(ctx, "Open User Settings (JSON)", CommandId::OPEN_SETTINGS_JSON, false, true),
                cmd_item(ctx, "Open Workspace Settings (JSON)", CommandId::OPEN_WORKSPACE_SETTINGS_JSON, false, ctx.has_workspace),
                cmd_item(ctx, "Import Settings from VS Code", CommandId::IMPORT_VSCODE_SETTINGS, false, true),
                MenubarItem::Separator,
                cmd_item(ctx, "Keyboard Shortcuts", CommandId::OPEN_GLOBAL_KEYBINDINGS, false, true),
                cmd_item(ctx, "Open Keyboard Shortcuts (JSON)", CommandId::OPEN_KEYBINDINGS_JSON, false, true),
                MenubarItem::Separator,
                cmd_item(ctx, "Color Theme", CommandId::SELECT_THEME, false, true),
                custom_item("File Icon Theme", MenubarAction::FileIconTheme, false, true),
            ],
        },
        MenubarItem::Separator,
        cmd_item(ctx, "Close Editor", CommandId::CLOSE_ACTIVE_EDITOR, false, ctx.has_active_editor),
    ]
}

pub(super) fn build_edit_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    vec![
        cmd_item(ctx, "Undo", CommandId::UNDO, false, ctx.has_active_editor),
        cmd_item(ctx, "Redo", CommandId::REDO, false, ctx.has_active_editor),
        MenubarItem::Separator,
        custom_item("Cut", MenubarAction::EditCut, false, ctx.has_selection),
        custom_item("Copy", MenubarAction::EditCopy, false, ctx.has_selection),
        custom_item("Paste", MenubarAction::EditPaste, false, ctx.has_active_editor),
        MenubarItem::Separator,
        cmd_item(ctx, "Find", CommandId::FIND_IN_FILE, false, ctx.has_active_editor),
        cmd_item(ctx, "Replace", CommandId::REPLACE_IN_FILE, false, ctx.has_active_editor),
        MenubarItem::Separator,
        cmd_item(ctx, "Find in Files", CommandId::VIEW_SEARCH, false, true),
        cmd_item(ctx, "Replace in Files", CommandId::REPLACE_IN_FILES, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Toggle Line Comment", CommandId::COMMENT_LINE, false, ctx.has_active_editor),
    ]
}

pub(super) fn build_selection_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let ed = ctx.has_active_editor;
    vec![
        cmd_item(ctx, "Select All", CommandId::SELECT_ALL, false, ed),
        MenubarItem::Separator,
        cmd_item(ctx, "Move Line Up", CommandId::MOVE_LINES_UP, false, ed),
        cmd_item(ctx, "Move Line Down", CommandId::MOVE_LINES_DOWN, false, ed),
        MenubarItem::Separator,
        cmd_item(ctx, "Add Next Occurrence", CommandId::ADD_NEXT_FIND_MATCH, false, ed),
    ]
}

pub(super) fn build_view_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let vis = ctx.menu_bar_visibility;
    let appearance = vec![
        cmd_item(ctx, "Zen Mode", CommandId::TOGGLE_ZEN_MODE, ctx.zen_mode, true),
        cmd_item(ctx, "Centered Layout", CommandId::CENTERED_LAYOUT, ctx.centered_layout, true),
        MenubarItem::Separator,
        MenubarItem::Submenu {
            label: "Menu Bar".to_owned(),
            disabled: false,
            items: vec![
                custom_item("Classic", MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Classic), vis == MenuBarVisibility::Classic, true),
                custom_item("Compact", MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Compact), vis == MenuBarVisibility::Compact, true),
                custom_item("Toggle", MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Toggle), vis == MenuBarVisibility::Toggle, true),
                custom_item("Hidden", MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Hidden), vis == MenuBarVisibility::Hidden, true),
            ],
        },
        cmd_item(ctx, "Primary Side Bar", CommandId::TOGGLE_SIDEBAR, ctx.side_bar_visible, true),
        cmd_item(ctx, "Secondary Side Bar", CommandId::TOGGLE_AUXILIARY_BAR, ctx.auxiliary_bar_visible, true),
        custom_item("Status Bar", MenubarAction::ToggleStatusBar, ctx.status_bar_visible, true),
        cmd_item(ctx, "Panel", CommandId::TOGGLE_PANEL, ctx.panel_visible, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Customize Layout...", CommandId::CUSTOMIZE_LAYOUT, false, true),
    ];
    let editor_layout = vec![
        cmd_item(ctx, "Split Down", CommandId::SPLIT_EDITOR_DOWN, false, true),
        cmd_item(ctx, "Split Right", CommandId::SPLIT_EDITOR, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Join All Groups", CommandId::JOIN_ALL_GROUPS, false, ctx.leaf_count > 1),
        cmd_item(ctx, "Close Editor Group", CommandId::CLOSE_EDITOR_GROUP, false, ctx.leaf_count > 1),
        MenubarItem::Separator,
        cmd_item(ctx, "Move Editor into Left Group", CommandId::MOVE_EDITOR_LEFT_GROUP, false, ctx.leaf_count > 1),
        cmd_item(ctx, "Move Editor into Right Group", CommandId::MOVE_EDITOR_RIGHT_GROUP, false, ctx.leaf_count > 1),
    ];
    vec![
        cmd_item(ctx, "Command Palette...", CommandId::SHOW_COMMANDS, false, true),
        MenubarItem::Separator,
        MenubarItem::Submenu { label: "Appearance".to_owned(), disabled: false, items: appearance },
        MenubarItem::Submenu { label: "Editor Layout".to_owned(), disabled: false, items: editor_layout },
        MenubarItem::Separator,
        cmd_item(ctx, "Explorer", CommandId::VIEW_EXPLORER, false, true),
        cmd_item(ctx, "Search", CommandId::VIEW_SEARCH, false, true),
        cmd_item(ctx, "Source Control", CommandId::VIEW_SCM, false, true),
        cmd_item(ctx, "Run", CommandId::VIEW_DEBUG, false, true),
        cmd_item(ctx, "Extensions", CommandId::VIEW_EXTENSIONS, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Problems", CommandId::VIEW_PROBLEMS, ctx.panel_visible && ctx.panel_tab == PanelTab::Problems, true),
        custom_item("Output", MenubarAction::OpenPanelTab(PanelTab::Output), ctx.panel_visible && ctx.panel_tab == PanelTab::Output, true),
        custom_item("Debug Console", MenubarAction::OpenPanelTab(PanelTab::DebugConsole), ctx.panel_visible && ctx.panel_tab == PanelTab::DebugConsole, true),
        cmd_item(ctx, "Terminal", CommandId::TOGGLE_TERMINAL, ctx.panel_visible && ctx.panel_tab == PanelTab::Terminal, true),
        MenubarItem::Separator,
        custom_item("Word Wrap", MenubarAction::ToggleWordWrap, ctx.word_wrap_on, true),
    ]
}

pub(super) fn build_go_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let ed = ctx.has_active_editor;
    vec![
        cmd_item(ctx, "Back", CommandId::NAVIGATE_BACK, false, true),
        cmd_item(ctx, "Forward", CommandId::NAVIGATE_FORWARD, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Go to File...", CommandId::QUICK_OPEN, false, true),
        cmd_item(ctx, "Go to Symbol in Workspace...", CommandId::GOTO_WORKSPACE_SYMBOL, false, true),
        custom_item("Go to Symbol in Editor...", MenubarAction::OpenSymbolsInEditor, false, ed),
        cmd_item(ctx, "Go to Definition", CommandId::REVEAL_DEFINITION, false, ed),
        cmd_item(ctx, "Go to References", CommandId::FIND_REFERENCES, false, ed),
        MenubarItem::Separator,
        cmd_item(ctx, "Go to Line/Column...", CommandId::GOTO_LINE, false, ed),
    ]
}

pub(super) fn build_run_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    vec![
        cmd_item(ctx, "Start Debugging", CommandId::DEBUG_START_CONTINUE, false, true),
        cmd_item(ctx, "Stop Debugging", CommandId::DEBUG_STOP, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Step Over", CommandId::DEBUG_STEP_OVER, false, true),
        cmd_item(ctx, "Step Into", CommandId::DEBUG_STEP_INTO, false, true),
        cmd_item(ctx, "Step Out", CommandId::DEBUG_STEP_OUT, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Toggle Breakpoint", CommandId::TOGGLE_BREAKPOINT, false, ctx.has_active_editor),
    ]
}

pub(super) fn build_terminal_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    vec![
        cmd_item(ctx, "New Terminal", CommandId::TERMINAL_NEW, false, true),
        cmd_item(ctx, "Split Terminal", CommandId::TERMINAL_NEW, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Run Task...", CommandId::RUN_TASK, false, true),
        cmd_item(ctx, "Run Build Task...", CommandId::RUN_BUILD_TASK, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Clear Terminal", CommandId::TERMINAL_CLEAR, false, true),
        cmd_item(ctx, "Kill Active Terminal", CommandId::TERMINAL_KILL, false, true),
    ]
}

pub(super) fn build_help_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    vec![
        cmd_item(ctx, "Show All Commands", CommandId::SHOW_COMMANDS, false, true),
        cmd_item(ctx, "Keyboard Shortcuts Reference", CommandId::OPEN_GLOBAL_KEYBINDINGS, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Install 'rscode' Command in PATH", CommandId::INSTALL_PATH_COMMAND, false, true),
        MenubarItem::Separator,
        custom_item("About rscode", MenubarAction::ShowAbout, false, true),
    ]
}
