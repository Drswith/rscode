//! Declarative builders for the Vanilla `Code - OSS 1.151.1` 8 top-level menus.

use rscode_workspace::{CommandId, KeyChord, KeyMods, KeyStroke, KeyToken};

use crate::nls::keys as nk;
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
    let t = |k| ctx.nls.lookup_plain(k);
    let recent_children = if ctx.recent_items.is_empty() {
        vec![custom_item(t(nk::MI_NO_RECENT), MenubarAction::Command(CommandId::QUICK_OPEN), false, false)]
    } else {
        ctx.recent_items
            .iter()
            .map(|r| custom_item(r, MenubarAction::Command(CommandId::QUICK_OPEN), false, true))
            .collect()
    };

    vec![
        cmd_item(ctx, t(nk::MI_NEW_FILE), CommandId::EXPLORER_NEW_FILE, false, true),
        cmd_item(ctx, t(nk::MI_NEW_FOLDER), CommandId::EXPLORER_NEW_FOLDER, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_OPEN_FILE), CommandId::QUICK_OPEN, false, true),
        custom_item(t(nk::MI_OPEN_WORKSPACE), MenubarAction::Command(CommandId::OPEN_WORKSPACE), false, ctx.multi_root_enabled),
        MenubarItem::Submenu { submenu_id: Some("openRecent"), label: t(nk::MI_OPEN_RECENT).to_owned(), disabled: false, items: recent_children },
        MenubarItem::Separator,
        custom_item(t(nk::MI_ADD_FOLDER), MenubarAction::Command(CommandId::ADD_ROOT_FOLDER), false, ctx.multi_root_enabled),
        custom_item(t(nk::MI_REMOVE_FOLDER), MenubarAction::Command(CommandId::REMOVE_ROOT_FOLDER), false, ctx.multi_root_enabled && ctx.has_workspace),
        custom_item(t(nk::MI_SAVE_WORKSPACE_AS), MenubarAction::Command(CommandId::SAVE_WORKSPACE_AS), false, ctx.multi_root_enabled),
        custom_item(t(nk::MI_OPEN_WORKSPACE_CONFIG), MenubarAction::Command(CommandId::OPEN_WORKSPACE_CONFIG_FILE), false, ctx.multi_root_enabled),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_SAVE), CommandId::SAVE, false, ctx.has_active_editor),
        MenubarItem::Separator,
        custom_item(t(nk::MI_AUTO_SAVE), MenubarAction::ToggleAutoSave, ctx.auto_save_on, true),
        MenubarItem::Submenu {
            submenu_id: Some("preferences"),
            label: t(nk::MI_PREFERENCES).to_owned(),
            disabled: false,
            items: vec![
                cmd_item(ctx, t(nk::MI_SETTINGS), CommandId::OPEN_SETTINGS, false, true),
                cmd_item(ctx, t(nk::MI_SETTINGS_JSON), CommandId::OPEN_SETTINGS_JSON, false, true),
                cmd_item(ctx, t(nk::MI_WORKSPACE_SETTINGS_JSON), CommandId::OPEN_WORKSPACE_SETTINGS_JSON, false, ctx.has_workspace),
                cmd_item(ctx, "Import Settings from VS Code", CommandId::IMPORT_VSCODE_SETTINGS, false, true),
                MenubarItem::Separator,
                cmd_item(ctx, t(nk::MI_KEYBINDINGS), CommandId::OPEN_GLOBAL_KEYBINDINGS, false, true),
                cmd_item(ctx, t(nk::MI_KEYBINDINGS_JSON), CommandId::OPEN_KEYBINDINGS_JSON, false, true),
                MenubarItem::Separator,
                cmd_item(ctx, t(nk::MI_COLOR_THEME), CommandId::SELECT_THEME, false, true),
                custom_item(t(nk::MI_ICON_THEME), MenubarAction::FileIconTheme, false, true),
                cmd_item(ctx, t(nk::MI_CONFIGURE_LOCALE), CommandId::CONFIGURE_LOCALE, false, true),
            ],
        },
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_CLOSE_EDITOR), CommandId::CLOSE_ACTIVE_EDITOR, false, ctx.has_active_editor),
    ]
}

pub(super) fn build_edit_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    vec![
        cmd_item(ctx, t(nk::MI_UNDO), CommandId::UNDO, false, ctx.has_active_editor),
        cmd_item(ctx, t(nk::MI_REDO), CommandId::REDO, false, ctx.has_active_editor),
        MenubarItem::Separator,
        custom_item(t(nk::MI_CUT), MenubarAction::EditCut, false, ctx.has_selection),
        custom_item(t(nk::MI_COPY), MenubarAction::EditCopy, false, ctx.has_selection),
        custom_item(t(nk::MI_PASTE), MenubarAction::EditPaste, false, ctx.has_active_editor),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_FIND), CommandId::FIND_IN_FILE, false, ctx.has_active_editor),
        cmd_item(ctx, t(nk::MI_REPLACE), CommandId::REPLACE_IN_FILE, false, ctx.has_active_editor),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_FIND_IN_FILES), CommandId::VIEW_SEARCH, false, true),
        cmd_item(ctx, t(nk::MI_REPLACE_IN_FILES), CommandId::REPLACE_IN_FILES, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_COMMENT_LINE), CommandId::COMMENT_LINE, false, ctx.has_active_editor),
    ]
}

pub(super) fn build_selection_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    let ed = ctx.has_active_editor;
    vec![
        cmd_item(ctx, t(nk::MI_SELECT_ALL), CommandId::SELECT_ALL, false, ed),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_MOVE_LINE_UP), CommandId::MOVE_LINES_UP, false, ed),
        cmd_item(ctx, t(nk::MI_MOVE_LINE_DOWN), CommandId::MOVE_LINES_DOWN, false, ed),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_ADD_NEXT_MATCH), CommandId::ADD_NEXT_FIND_MATCH, false, ed),
    ]
}

pub(super) fn build_view_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    let vis = ctx.menu_bar_visibility;
    let appearance = vec![
        cmd_item(ctx, t(nk::MI_ZEN_MODE), CommandId::TOGGLE_ZEN_MODE, ctx.zen_mode, true),
        cmd_item(ctx, t(nk::MI_CENTERED_LAYOUT), CommandId::CENTERED_LAYOUT, ctx.centered_layout, true),
        MenubarItem::Separator,
        MenubarItem::Submenu {
            submenu_id: Some("menuBar"),
            label: t(nk::MI_MENU_BAR).to_owned(),
            disabled: false,
            items: vec![
                custom_item(t(nk::MI_MENUBAR_CLASSIC), MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Classic), vis == MenuBarVisibility::Classic, true),
                custom_item(t(nk::MI_MENUBAR_COMPACT), MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Compact), vis == MenuBarVisibility::Compact, true),
                custom_item(t(nk::MI_MENUBAR_TOGGLE), MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Toggle), vis == MenuBarVisibility::Toggle, true),
                custom_item(t(nk::MI_MENUBAR_HIDDEN), MenubarAction::SetMenuBarVisibility(MenuBarVisibility::Hidden), vis == MenuBarVisibility::Hidden, true),
            ],
        },
        cmd_item(ctx, t(nk::MI_PRIMARY_SIDE_BAR), CommandId::TOGGLE_SIDEBAR, ctx.side_bar_visible, true),
        cmd_item(ctx, t(nk::MI_SECONDARY_SIDE_BAR), CommandId::TOGGLE_AUXILIARY_BAR, ctx.auxiliary_bar_visible, true),
        custom_item(t(nk::MI_STATUS_BAR), MenubarAction::ToggleStatusBar, ctx.status_bar_visible, true),
        cmd_item(ctx, t(nk::MI_PANEL), CommandId::TOGGLE_PANEL, ctx.panel_visible, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_CUSTOMIZE_LAYOUT), CommandId::CUSTOMIZE_LAYOUT, false, true),
    ];
    let editor_layout = vec![
        cmd_item(ctx, t(nk::MI_SPLIT_DOWN), CommandId::SPLIT_EDITOR_DOWN, false, true),
        cmd_item(ctx, t(nk::MI_SPLIT_RIGHT), CommandId::SPLIT_EDITOR, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_JOIN_ALL_GROUPS), CommandId::JOIN_ALL_GROUPS, false, ctx.leaf_count > 1),
        cmd_item(ctx, t(nk::MI_CLOSE_EDITOR_GROUP), CommandId::CLOSE_EDITOR_GROUP, false, ctx.leaf_count > 1),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_MOVE_LEFT_GROUP), CommandId::MOVE_EDITOR_LEFT_GROUP, false, ctx.leaf_count > 1),
        cmd_item(ctx, t(nk::MI_MOVE_RIGHT_GROUP), CommandId::MOVE_EDITOR_RIGHT_GROUP, false, ctx.leaf_count > 1),
    ];
    let mut items = vec![
        cmd_item(ctx, t(nk::MI_COMMAND_PALETTE), CommandId::SHOW_COMMANDS, false, true),
        MenubarItem::Separator,
        MenubarItem::Submenu { submenu_id: Some("appearance"), label: t(nk::MI_APPEARANCE).to_owned(), disabled: false, items: appearance },
        MenubarItem::Submenu { submenu_id: Some("editorLayout"), label: t(nk::MI_EDITOR_LAYOUT).to_owned(), disabled: false, items: editor_layout },
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::VIEW_EXPLORER), CommandId::VIEW_EXPLORER, false, true),
        cmd_item(ctx, t(nk::VIEW_SEARCH), CommandId::VIEW_SEARCH, false, true),
        cmd_item(ctx, t(nk::VIEW_SCM), CommandId::VIEW_SCM, false, true),
        cmd_item(ctx, t(nk::MENU_RUN), CommandId::VIEW_DEBUG, false, true),
        cmd_item(ctx, t(nk::VIEW_EXTENSIONS), CommandId::VIEW_EXTENSIONS, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::PANEL_PROBLEMS), CommandId::VIEW_PROBLEMS, ctx.panel_visible && ctx.panel_tab == PanelTab::Problems, true),
        cmd_item(ctx, t(nk::PANEL_OUTPUT), CommandId::TOGGLE_OUTPUT, ctx.panel_visible && ctx.panel_tab == PanelTab::Output, true),
        custom_item(t(nk::PANEL_DEBUG_CONSOLE), MenubarAction::OpenPanelTab(PanelTab::DebugConsole), ctx.panel_visible && ctx.panel_tab == PanelTab::DebugConsole, true),
        cmd_item(ctx, t(nk::PANEL_TERMINAL), CommandId::TOGGLE_TERMINAL, ctx.panel_visible && ctx.panel_tab == PanelTab::Terminal, true),
        MenubarItem::Separator,
        custom_item(t(nk::MI_WORD_WRAP), MenubarAction::ToggleWordWrap, ctx.word_wrap_on, true),
    ];
    if !ctx.when_ctx.contains(rscode_workspace::WhenContext::FROZEN_VIEWS_ENABLED) {
        items.retain(|item| !matches!(item, MenubarItem::Action {
            action: MenubarAction::Command(CommandId::VIEW_DEBUG)
                | MenubarAction::OpenPanelTab(PanelTab::DebugConsole), ..
        }));
    }
    items
}

pub(super) fn build_go_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    let ed = ctx.has_active_editor;
    vec![
        cmd_item(ctx, t(nk::MI_BACK), CommandId::NAVIGATE_BACK, false, true),
        cmd_item(ctx, t(nk::MI_FORWARD), CommandId::NAVIGATE_FORWARD, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_GOTO_FILE), CommandId::QUICK_OPEN, false, true),
        cmd_item(ctx, t(nk::MI_GOTO_WORKSPACE_SYMBOL), CommandId::GOTO_WORKSPACE_SYMBOL, false, true),
        custom_item(t(nk::MI_GOTO_EDITOR_SYMBOL), MenubarAction::OpenSymbolsInEditor, false, ed),
        cmd_item(ctx, t(nk::MI_GOTO_DEFINITION), CommandId::REVEAL_DEFINITION, false, ed),
        cmd_item(ctx, t(nk::MI_GOTO_REFERENCES), CommandId::FIND_REFERENCES, false, ed),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_GOTO_LINE), CommandId::GOTO_LINE, false, ed),
    ]
}

pub(super) fn build_run_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    if !ctx.when_ctx.contains(rscode_workspace::WhenContext::FROZEN_VIEWS_ENABLED) {
        return Vec::new();
    }
    vec![
        cmd_item(ctx, t(nk::MI_START_DEBUG), CommandId::DEBUG_START_CONTINUE, false, true),
        cmd_item(ctx, t(nk::MI_STOP_DEBUG), CommandId::DEBUG_STOP, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_STEP_OVER), CommandId::DEBUG_STEP_OVER, false, true),
        cmd_item(ctx, t(nk::MI_STEP_INTO), CommandId::DEBUG_STEP_INTO, false, true),
        cmd_item(ctx, t(nk::MI_STEP_OUT), CommandId::DEBUG_STEP_OUT, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_TOGGLE_BREAKPOINT), CommandId::TOGGLE_BREAKPOINT, false, ctx.has_active_editor),
    ]
}

pub(super) fn build_terminal_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    vec![
        cmd_item(ctx, t(nk::MI_NEW_TERMINAL), CommandId::TERMINAL_NEW, false, true),
        cmd_item(ctx, t(nk::MI_SPLIT_TERMINAL), CommandId::TERMINAL_SPLIT, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_RUN_TASK), CommandId::RUN_TASK, false, true),
        cmd_item(ctx, t(nk::MI_RUN_BUILD_TASK), CommandId::RUN_BUILD_TASK, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, t(nk::MI_CLEAR_TERMINAL), CommandId::TERMINAL_CLEAR, false, true),
        cmd_item(ctx, t(nk::MI_KILL_TERMINAL), CommandId::TERMINAL_KILL, false, true),
    ]
}

pub(super) fn build_help_menu(ctx: &MenubarSnapshotContext<'_>) -> Vec<MenubarItem> {
    let t = |k| ctx.nls.lookup_plain(k);
    vec![
        cmd_item(ctx, t(nk::MI_SHOW_ALL_COMMANDS), CommandId::SHOW_COMMANDS, false, true),
        cmd_item(ctx, t(nk::MI_KEYBINDINGS_REF), CommandId::OPEN_GLOBAL_KEYBINDINGS, false, true),
        MenubarItem::Separator,
        cmd_item(ctx, "Install 'rscode' Command in PATH", CommandId::INSTALL_PATH_COMMAND, false, true),
        MenubarItem::Separator,
        custom_item(t(nk::MI_ABOUT), MenubarAction::ShowAbout, false, true),
    ]
}
