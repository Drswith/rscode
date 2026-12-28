use super::*;
use crate::vsc_ui::floating_menu::VscMenuEntry;

#[test]
fn terminal_menu_focus_and_selection_belong_to_the_clicked_split() {
    use cpui_test::{Harness, Role, Setup};

    let mut app = WorkbenchApp::new(Vec::new());
    app.split_terminal(None);
    let mut h = Harness::with(Setup::new().size(1280, 800), app);
    h.settle();
    let pane = |slot| {
        let r = h.app.terminal_pane_snapshot(slot).unwrap().last_rect;
        (r.x + r.w / 2., r.y + r.h / 2.)
    };
    let (left, right) = (pane(0), pane(1));
    h.secondary_click_at(right);
    h.click_at(h.find(Role::Label, "Select All").unwrap().center());
    assert_eq!(h.app.active_terminal_idx, 1);
    let selected = h.app.terminal_selection.unwrap();
    h.secondary_click_at(right);
    assert_eq!(h.app.terminal_selection, Some(selected));
    h.key(cpui::Key::Escape);
    h.secondary_click_at(left);
    assert!(h.find(Role::Label, "Select All").is_some());
    assert_eq!(h.app.active_terminal_idx, 0);
    assert!(h.app.terminal_selection.is_none());
    h.key(cpui::Key::Escape);
    assert!(h.find(Role::Label, "Select All").is_none());
    assert_eq!(h.app.active_terminal_idx, 0);
}

#[test]
fn rail_uses_view_commands_and_the_invoking_windows_shortcuts() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.side_bar_location = SideBarLocation::Right;
    app.view_containers.move_to_slot(
        ViewContainerId::Search,
        crate::view_containers::ViewSlot::SecondarySideBar,
    );
    app.snapshot_chrome_menu();
    let mut menu = VscMenuBuilder::new();
    let mut routes = Vec::new();
    activity_bar_menu(&mut menu, &app.nls_catalog, &mut routes);
    let entries = menu.into_entries();
    let VscMenuEntry::Item {
        id,
        checked: true,
        shortcut: Some(_),
        ..
    } = entries[0]
    else {
        panic!("missing checked view and shortcut")
    };
    assert!(routes.contains(&(id, ChromeContextAction::FocusView(CommandId::VIEW_EXPLORER))));
    assert!(
        !routes
            .iter()
            .any(|(_, action)| *action == ChromeContextAction::FocusView(CommandId::VIEW_SEARCH))
    );
    assert!(matches!(
        routes.last(),
        Some((_, ChromeContextAction::MoveSideBar))
    ));
    assert!(
        matches!(entries.last(), Some(VscMenuEntry::Item { label, .. }) if label == "Move Primary Side Bar Left")
    );
    assert!(routes.iter().any(|(_, action)| *action
        == ChromeContextAction::SetActivityLocation(crate::ActivityBarLocation::Hidden)));
    app.apply_chrome_context_action(ChromeContextAction::MoveSideBar);
    assert_eq!(app.side_bar_location, SideBarLocation::Left);
}

#[test]
fn panel_background_omits_item_actions_and_routes_both_submenus() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.panel_location = PanelLocation::Top;
    app.panel_alignment = PanelAlignment::Left;
    app.snapshot_chrome_menu();
    let mut menu = VscMenuBuilder::new();
    let mut routes = Vec::new();
    panel_header_menu(&mut menu, &NlsCatalog::english_arc(), &mut routes);
    let entries = menu.into_entries();
    assert!(
        matches!(&entries[0], VscMenuEntry::Item { label, checked: true, .. } if label == "Problems")
    );
    let VscMenuEntry::Item {
        id,
        checked: true,
        disabled: false,
        ..
    } = entries[4]
    else {
        panic!("Ports")
    };
    assert!(routes.contains(&(id, ChromeContextAction::TogglePorts)));
    app.apply_chrome_context_action(ChromeContextAction::TogglePorts);
    assert!(app.view_containers.panel_bar.ports_hidden);
    app.apply_chrome_context_action(ChromeContextAction::TogglePanelPin(PanelTab::Terminal));
    assert_ne!(app.view_containers.active_panel, ViewContainerId::Terminal);
    app.apply_chrome_context_action(ChromeContextAction::TogglePanelPin(PanelTab::Terminal));
    assert_eq!(app.view_containers.active_panel, ViewContainerId::Terminal);
    assert!(
        routes
            .iter()
            .any(|(_, a)| *a == ChromeContextAction::TogglePanelLabels)
    );
    assert!(matches!(entries[5], VscMenuEntry::Separator));
    for (i, expected) in [
        (6, ChromeContextAction::SetPanelLocation(PanelLocation::Top)),
        (
            7,
            ChromeContextAction::SetPanelAlignment(PanelAlignment::Left),
        ),
    ] {
        let VscMenuEntry::Submenu { children, .. } = &entries[i] else {
            panic!("missing submenu")
        };
        let VscMenuEntry::Item {
            id,
            checked: true,
            disabled: false,
            ..
        } = children[0]
        else {
            panic!("missing action")
        };
        assert!(routes.contains(&(id, expected)));
        assert!(
            children[1..]
                .iter()
                .all(|item| matches!(item, VscMenuEntry::Item { checked: false, .. }))
        );
    }
    assert!(matches!(
        routes.last(),
        Some((_, ChromeContextAction::TogglePanel))
    ));
}
