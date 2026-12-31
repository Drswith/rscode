//! VS Code panelActions.ts and layoutActions.ts expose the same actions in F1 and menus.
use crate::menus::ChromeContextAction::{self, MoveSideBar, SetPanelAlignment, SetPanelLocation};
use crate::editor_groups::{LOCK_GROUP, TOGGLE_LOCK_GROUP, UNLOCK_GROUP};
use crate::{
    PanelAlignment as Align, PanelLocation as Dock, ViewContainerId, ViewSlot, WorkbenchApp,
};
use rscode_workspace::{CommandDescriptor, CommandId, CommandRegistry};

pub(super) const MOVE_VIEW: CommandId = CommandId("workbench.action.moveView");
pub(super) const MOVE_PANEL: CommandId = CommandId("workbench.action.movePanelToSecondarySideBar");
pub(super) const MOVE_SECONDARY: CommandId =
    CommandId("workbench.action.moveSecondarySideBarToPanel");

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
    commands.register(CommandDescriptor {
        id: super::SHOW_REMOTE_MENU,
        category: "Remote",
        title: "Show Remote Menu",
    });
    for (id, title) in ACTIONS
        .iter()
        .map(|&(id, title, _)| (CommandId(id), title))
        .chain([
            (LOCK_GROUP, "Lock Editor Group"),
            (UNLOCK_GROUP, "Unlock Editor Group"),
            (TOGGLE_LOCK_GROUP, "Toggle Editor Group Lock"),
            (MOVE_VIEW, "Move View"),
            (MOVE_PANEL, "Move Panel Views To Secondary Side Bar"),
            (MOVE_SECONDARY, "Move Secondary Side Bar Views To Panel"),
        ])
    {
        commands.register(CommandDescriptor {
            id,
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

impl WorkbenchApp {
    // panelActions.ts: MoveViewsBetweenPanelsAction moves containers, preserving their children.
    pub(super) fn move_panel_views(&mut self, from: ViewSlot, to: ViewSlot) {
        let registry = &self.view_containers;
        let containers: Vec<_> = registry
            .views_in(from)
            .iter()
            .filter(|id| **id != ViewContainerId::Preview && self.view_container_visible(id) && registry.is_container(id))
            .cloned()
            .collect();
        let Some(first) = containers.first() else {
            return;
        };
        let active = [to, from]
            .into_iter()
            .filter_map(|slot| registry.active_view(slot))
            .find(|id| **id != ViewContainerId::Preview && self.view_container_visible(id))
            .unwrap_or(first)
            .clone();
        for id in containers {
            self.view_containers.move_to_slot(id, to);
        }
        let secondary = to == ViewSlot::SecondarySideBar;
        self.panel_visible = !secondary;
        self.auxiliary_bar_visible = secondary;
        self.reveal_view_slot(&active);
        self.sync_legacy_view_fields_from_registry();
    }
}

#[test]
fn moving_panel_containers_preserves_groups_and_existing_selection() {
    use crate::ViewContainerId::{Output, Preview, Problems, Timeline};
    use ViewSlot::{Panel, SecondarySideBar};

    let mut app = WorkbenchApp::default();
    app.dock_view_in(Timeline, Problems);
    app.execute_command(MOVE_PANEL);
    assert!(app.auxiliary_bar_visible && !app.panel_visible);
    assert_eq!(
        app.view_containers.active_view(SecondarySideBar),
        Some(&Problems)
    );
    app.execute_command(MOVE_SECONDARY);
    assert!(app.panel_visible && !app.auxiliary_bar_visible);
    app.move_view_to_slot(Output, SecondarySideBar);
    app.execute_command(MOVE_PANEL);
    assert!(app.view_containers.panel.is_empty());
    assert_eq!(
        app.view_containers.active_view(SecondarySideBar),
        Some(&Output)
    );
    app.execute_command(MOVE_SECONDARY);
    assert_eq!(app.view_containers.secondary, [Preview]);
    assert_eq!(app.view_containers.active_view(Panel), Some(&Output));
    assert_eq!(app.view_containers.container_of(&Timeline), &Problems);
    assert_eq!(app.view_containers.slot_of(&Timeline), Panel);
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
