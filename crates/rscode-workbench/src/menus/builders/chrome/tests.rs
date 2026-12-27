use super::*;
use crate::vsc_ui::floating_menu::VscMenuEntry;

#[test]
fn rail_uses_view_commands_and_the_invoking_windows_shortcuts() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.side_bar_location = SideBarLocation::Right;
    app.view_containers.move_to_slot(ViewContainerId::Search, crate::view_containers::ViewSlot::SecondarySideBar);
    app.snapshot_chrome_menu();
    let mut menu = VscMenuBuilder::new();
    let mut routes = Vec::new();
    activity_bar_menu(&mut menu, &app.nls_catalog, &mut routes);
    let entries = menu.into_entries();
    let VscMenuEntry::Item { id, checked: true, shortcut: Some(_), .. } = entries[0]
        else { panic!("missing checked view and shortcut") };
    assert!(routes.contains(&(id, ChromeContextAction::FocusView(CommandId::VIEW_EXPLORER))));
    assert!(!routes.iter().any(|(_, action)| *action == ChromeContextAction::FocusView(CommandId::VIEW_SEARCH)));
    assert!(matches!(routes.last(), Some((_, ChromeContextAction::MoveSideBar))));
    assert!(matches!(entries.last(), Some(VscMenuEntry::Item { label, .. }) if label == "Move Primary Side Bar Left"));
    assert!(routes.iter().any(|(_, action)| *action == ChromeContextAction::SetActivityLocation(crate::ActivityBarLocation::Hidden)));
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
    assert!(matches!(&entries[0], VscMenuEntry::Item { label, checked: true, .. } if label == "Problems"));
    let VscMenuEntry::Item { id, checked: true, disabled: false, .. } = entries[4] else { panic!("Ports") };
    assert!(routes.contains(&(id, ChromeContextAction::TogglePorts)));
    app.apply_chrome_context_action(ChromeContextAction::TogglePorts);
    assert!(app.view_containers.panel_bar.ports_hidden);
    app.apply_chrome_context_action(ChromeContextAction::TogglePanelPin(PanelTab::Terminal));
    assert_ne!(app.view_containers.active_panel, ViewContainerId::Terminal);
    app.apply_chrome_context_action(ChromeContextAction::TogglePanelPin(PanelTab::Terminal));
    assert_eq!(app.view_containers.active_panel, ViewContainerId::Terminal);
    assert!(routes.iter().any(|(_, a)| *a == ChromeContextAction::TogglePanelLabels));
    assert!(matches!(entries[5], VscMenuEntry::Separator));
    for (i, expected) in [
        (6, ChromeContextAction::SetPanelLocation(PanelLocation::Top)),
        (7, ChromeContextAction::SetPanelAlignment(PanelAlignment::Left)),
    ] {
        let VscMenuEntry::Submenu { children, .. } = &entries[i] else { panic!("missing submenu") };
        let VscMenuEntry::Item { id, checked: true, disabled: false, .. } = children[0] else { panic!("missing action") };
        assert!(routes.contains(&(id, expected)));
        assert!(children[1..].iter().all(|item| matches!(item, VscMenuEntry::Item { checked: false, .. })));
    }
    assert!(matches!(routes.last(), Some((_, ChromeContextAction::TogglePanel))));
}

#[test]
fn second_scm_command_requires_a_branch_and_respects_sync_setting() {
    let mut app = WorkbenchApp::new(Vec::new());
    let mut snapshot = rscode_workspace::GitScmSnapshot::default();
    app.scm_view.set_snapshot(snapshot.clone());
    app.snapshot_chrome_menu();
    assert_eq!(CHROME.get().sync_label, None);

    snapshot.branch = Some("topic".into());
    app.scm_view.set_snapshot(snapshot.clone());
    app.snapshot_chrome_menu();
    assert_eq!(CHROME.get().sync_label, Some("Source Control Publish"));
    let mut menu = VscMenuBuilder::new();
    let mut visibility = StatusBarItemVisibility::default();
    visibility.toggle(StatusBarItemId::Checkout);
    let sync_id = status_bar_items(&mut menu, visibility, &mut Vec::new()).unwrap();
    let entries = menu.into_entries();
    assert!(matches!(entries[1], VscMenuEntry::Separator));
    assert!(matches!(&entries[2], VscMenuEntry::Item { label, .. } if label == "Remote Host"));
    assert!(matches!(&entries[3], VscMenuEntry::Item { label, checked: false, .. } if label == "Source Control Checkout"));
    assert!(matches!(&entries[4], VscMenuEntry::Item { id, label, checked: true, .. } if *id == sync_id && label == "Source Control Publish"));
    assert!(matches!(&entries[5], VscMenuEntry::Item { label, .. } if label == "Problems"));

    snapshot.behind = 1;
    app.scm_view.set_snapshot(snapshot);
    app.snapshot_chrome_menu();
    assert_eq!(CHROME.get().sync_label, Some("Source Control Sync"));

    app.apply_settings_jsonc(Some(r#"{"git.enableStatusBarSync":false}"#), None).unwrap();
    app.snapshot_chrome_menu();
    assert_eq!(CHROME.get().sync_label, None);
}
