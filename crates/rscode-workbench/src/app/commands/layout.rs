//! VS Code panelActions.ts and layoutActions.ts expose the same actions in F1 and menus.
use crate::menus::ChromeContextAction::{self, MoveSideBar, SetPanelAlignment, SetPanelLocation};
use crate::{PanelAlignment as Align, PanelLocation as Dock};
use rscode_workspace::{CommandDescriptor, CommandId, CommandRegistry};

const ACTIONS: &[(&str, &str, ChromeContextAction)] = &[
    (
        "workbench.action.positionPanelLeft",
        "Move Panel Left",
        SetPanelLocation(Dock::Left),
    ),
    (
        "workbench.action.positionPanelRight",
        "Move Panel Right",
        SetPanelLocation(Dock::Right),
    ),
    (
        "workbench.action.positionPanelTop",
        "Move Panel To Top",
        SetPanelLocation(Dock::Top),
    ),
    (
        "workbench.action.positionPanelBottom",
        "Move Panel To Bottom",
        SetPanelLocation(Dock::Bottom),
    ),
    (
        "workbench.action.alignPanelLeft",
        "Set Panel Alignment to Left",
        SetPanelAlignment(Align::Left),
    ),
    (
        "workbench.action.alignPanelRight",
        "Set Panel Alignment to Right",
        SetPanelAlignment(Align::Right),
    ),
    (
        "workbench.action.alignPanelCenter",
        "Set Panel Alignment to Center",
        SetPanelAlignment(Align::Center),
    ),
    (
        "workbench.action.alignPanelJustify",
        "Set Panel Alignment to Justify",
        SetPanelAlignment(Align::Justify),
    ),
    (
        "workbench.action.toggleSidebarPosition",
        "Toggle Primary Side Bar Position",
        MoveSideBar,
    ),
];

pub(in crate::app) fn register(commands: &mut CommandRegistry) {
    for &(id, title, _) in ACTIONS {
        commands.register(CommandDescriptor {
            id: CommandId(id),
            category: "View",
            title,
        });
    }
}

pub(super) fn action(id: CommandId) -> Option<ChromeContextAction> {
    ACTIONS
        .iter()
        .find(|entry| entry.0 == id.0)
        .map(|entry| entry.2.clone())
}

#[test]
fn positioning_and_alignment_share_the_menu_state() {
    let mut app = crate::WorkbenchApp::default();
    assert!(!app.panel_visible);
    for &(id, title, ref action) in ACTIONS {
        let cmd = CommandId(id);
        assert_eq!(app.commands.get(cmd).unwrap().title, title);
        assert!(app.command_enabled(cmd));
        if matches!(action, MoveSideBar) {
            continue;
        }
        app.execute_command(cmd);
        assert!(app.panel_visible);
        assert_eq!(app.last_command, Some(cmd));
        match action {
            SetPanelLocation(location) => assert_eq!(&app.panel_location, location),
            SetPanelAlignment(align) => assert_eq!(&app.panel_alignment, align),
            _ => unreachable!(),
        }
    }
    app.toggle_panel_maximized();
    app.execute_command(CommandId("workbench.action.positionPanelTop"));
    app.execute_command(CommandId("workbench.action.alignPanelLeft"));
    assert_eq!(app.panel_location, Dock::Top);
    assert!(!app.is_panel_maximized());
}

#[test]
fn unrelated_settings_keep_runtime_position_until_layout_settings_change() {
    let mut app = crate::WorkbenchApp::default();
    app.execute_command(CommandId("workbench.action.positionPanelTop"));
    app.execute_command(CommandId("workbench.action.alignPanelJustify"));
    app.apply_settings_jsonc(Some(r#"{"workbench.sideBar.location":"right"}"#), None)
        .unwrap();
    assert_eq!(app.side_bar_location, crate::SideBarLocation::Right);
    assert_eq!(app.panel_location, Dock::Top);
    assert_eq!(app.panel_alignment, Align::Justify);
    app.apply_settings_jsonc(
        Some(r#"{"workbench.panel.defaultLocation":"left","workbench.panel.alignment":"right"}"#),
        None,
    )
    .unwrap();
    assert_eq!(app.panel_location, Dock::Left);
    assert_eq!(app.panel_alignment, Align::Right);
    app.apply_settings_jsonc(Some("{}"), None).unwrap();
    assert_eq!(app.panel_location, Dock::Bottom);
    assert_eq!(app.panel_alignment, Align::Center);
}
