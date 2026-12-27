//! Workbench chrome and integrated terminal context menus.
use super::{for_each_grouped, pick_route, shortcut_text};
use cpui::{Response, Ui};
use rscode_workspace::nls::NlsCatalog;
use rscode_workspace::{CommandId, KeychordMachine, Platform, WhenContext};

use crate::{PanelAlignment, PanelLocation, PanelTab};
use crate::menus::{
    ChromeContextAction, ManageGearAction, MenuId, MenuWhenEnv, SubmenuId, TerminalContextAction,
    global_menu_registry, vsc_menu_item_for_cmd,
};
use crate::nls::keys as nk;
use crate::status_bar::visibility::{StatusBarItemId, StatusBarItemVisibility};
use crate::vsc_ui::floating_menu::pointer_context_menu;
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
    // The terminal text area retains focus while the secondary click opens its tab menu.
    let text_focus = ctx.contains(WhenContext::TERMINAL_FOCUS);
    let chosen = pointer_context_menu(ui, resp, false, text_focus, |menu| {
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
        // panelPart.ts:135–145 uses a horizontal composite bar. The activity rail is vertical.
        if resp.rect().w > resp.rect().h {
            panel_header_menu(menu, nls, &mut routes);
            return;
        }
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

// panelPart.ts:174–193. Only pinned composites and panel actions apply to empty
// title space. The leading item-specific groups require a clicked composite.
fn panel_header_menu(
    menu: &mut VscMenuBuilder,
    nls: &NlsCatalog,
    routes: &mut Vec<(usize, ChromeContextAction)>,
) {
    use ChromeContextAction::{SelectPanelTab, SetPanelAlignment, SetPanelLocation, TogglePanel};

    let env = MenuWhenEnv::from_when_context(WhenContext::empty());
    for_each_grouped(menu, MenuId::PanelTitleContext, &env, |m, cmd, title, submenu| {
        // panelActions.ts:168–181 defines the short labels and order for both submenus.
        match submenu {
            Some(SubmenuId::PanelPositionMenu) => {
                m.submenu(title, |sub| {
                    for (label, location) in [
                        ("Top", PanelLocation::Top),
                        ("Left", PanelLocation::Left),
                        ("Right", PanelLocation::Right),
                        ("Bottom", PanelLocation::Bottom),
                    ] {
                        routes.push((sub.item(label).id(), SetPanelLocation(location)));
                    }
                });
                return;
            }
            Some(SubmenuId::PanelAlignmentMenu) => {
                m.submenu(title, |sub| {
                    for (label, alignment) in [
                        ("Left", PanelAlignment::Left),
                        ("Right", PanelAlignment::Right),
                        ("Center", PanelAlignment::Center),
                        ("Justify", PanelAlignment::Justify),
                    ] {
                        routes.push((sub.item(label).id(), SetPanelAlignment(alignment)));
                    }
                });
                return;
            }
            _ => {}
        }
        let (key, tab) = match cmd {
            "panelTitleContext.problems" => (nk::PANEL_PROBLEMS, PanelTab::Problems),
            "panelTitleContext.output" => (nk::PANEL_OUTPUT, PanelTab::Output),
            "debug.toggleReplIgnoreFocus" => (nk::PANEL_DEBUG_CONSOLE, PanelTab::DebugConsole),
            "panelTitleContext.terminal" => (nk::PANEL_TERMINAL, PanelTab::Terminal),
            "panelTitleContext.ports" | "panelTitleContext.show.icons" => {
                // layout/panel.rs always pins Ports, but neither toggle is wired by the host.
                m.item(title).checked(cmd == "panelTitleContext.ports").disabled(true);
                return;
            }
            "workbench.action.closePanel" => {
                let id = m.item(title).shortcut(shortcut_text(Platform::host(), 'j')).id();
                routes.push((id, TogglePanel));
                return;
            }
            _ => return,
        };
        routes.push((m.item(nls.lookup_plain(key)).checked(true).id(), SelectPanelTab(tab)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vsc_ui::floating_menu::VscMenuEntry;

    #[test]
    fn panel_background_omits_item_actions_and_routes_both_submenus() {
        let mut menu = VscMenuBuilder::new();
        let mut routes = Vec::new();
        panel_header_menu(&mut menu, &NlsCatalog::english_arc(), &mut routes);
        let entries = menu.into_entries();
        assert!(matches!(&entries[0], VscMenuEntry::Item { label, checked: true, .. } if label == "Problems"));
        assert!(matches!(entries[4], VscMenuEntry::Item { checked: true, disabled: true, .. }));
        assert!(matches!(entries[5], VscMenuEntry::Separator));
        for (i, expected) in [
            (6, ChromeContextAction::SetPanelLocation(PanelLocation::Top)),
            (7, ChromeContextAction::SetPanelAlignment(PanelAlignment::Left)),
        ] {
            let VscMenuEntry::Submenu { children, .. } = &entries[i] else { panic!("missing submenu") };
            let VscMenuEntry::Item { id, .. } = children[0] else { panic!("missing action") };
            assert!(routes.contains(&(id, expected)));
        }
        assert!(matches!(routes.last(), Some((_, ChromeContextAction::TogglePanel))));
    }
}
