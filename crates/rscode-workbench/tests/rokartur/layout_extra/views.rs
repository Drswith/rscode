use super::{
    Desktop, labels, launch, run, save, start,
    support::{icon, shortcut},
    temp,
};
use cpui_test::Role;
use rscode_workbench::{ExtensionTreeView, ViewContainerId as View, ViewSlot as Slot};
use rscode_workspace::CommandId;

const PORT: &str = "workbench.view.extension.portPanel";
fn register(h: &mut Desktop, id: &str, name: &str, collapsed: bool) -> View {
    h.app.ext_ui_mut().tree_views.push(ExtensionTreeView {
        plugin_id: "fixture.views".into(),
        view_id: id.into(),
        header: name.into(),
        collapsed,
        rows: vec![rscode_ext_host::ExtensionTreeRow {
            id: "row".into(),
            label: format!("{name} content"),
            depth: 0,
            description: None,
            expandable: false,
            expanded: false,
            command: None,
        }],
    });
    h.app.view_containers.sync_extension_trees(&[id.into()]);
    h.settle();
    View::ExtensionTree(id.into())
}
fn place(h: &mut Desktop, v: &View, slot: Slot) {
    h.app.move_view_to_slot(v.clone(), slot);
    h.settle();
    assert_eq!(h.app.view_containers.slot_of(v), slot);
    assert_eq!(h.app.view_containers.active_view(slot), Some(v));
}
fn shown(h: &Desktop, slot: Slot, name: &str) -> bool {
    let r = h.app.last_layout;
    let area = match slot {
        Slot::Panel => r.panel_rect,
        Slot::PrimarySideBar => r.side_bar_rect,
        Slot::SecondarySideBar => r.secondary_side_bar_rect,
    };
    area.is_some_and(|r| labels(h, r).contains(&name.to_string()))
}

#[test]
#[ignore = "explicit difference suite"]
fn the_top_activity_bar_shows_contributed_containers() {
    let (_ws, mut h) = start(r#"{"workbench.activityBar.location":"top"}"#);
    let a = register(
        &mut h,
        "workbench.view.extension.containersView",
        "Containers",
        false,
    );
    let icons = |h: &Desktop| labels(h, h.app.last_layout.activity_bar_rect.unwrap());
    let first = icons(&h);
    assert!(!first.is_empty());
    let b = register(
        &mut h,
        "workbench.view.extension.todo-tree-container",
        "TODOs",
        false,
    );
    let list = h.app.view_containers.views_in(Slot::PrimarySideBar);
    assert!(list.contains(&a) && list.contains(&b));
    let count = |items: &[String]| items.iter().filter(|s| **s == icon("list-tree")).count();
    assert!(
        count(&first) >= 1 && count(&icons(&h)) > count(&first),
        "[RK-6638] The top activity bar should gain a second contributed tree icon after runtime registration, both registered trees lack separate buttons"
    );
}

#[test]
fn a_contributed_container_draws_its_views_as_panes() {
    let (_ws, mut h) = start(r#"{"workbench.experimental.enableFrozenViews":true}"#);
    let names = [
        "Containers",
        "Images",
        "Registries",
        "Networks",
        "Volumes",
        "Docker Contexts",
        "Help",
    ];
    for name in names {
        register(
            &mut h,
            &format!("vscode-containers.views.{}", name.to_lowercase()),
            name,
            name == "Networks",
        );
    }
    run(&mut h, CommandId::VIEW_EXTENSIONS);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let rows = labels(&h, side);
    let headers: Vec<_> = rows
        .iter()
        .map(String::as_str)
        .filter(|s| names.contains(s))
        .collect();
    assert_eq!(headers, names);
    assert!(shown(&h, Slot::PrimarySideBar, "Images content"));
    assert!(!shown(&h, Slot::PrimarySideBar, "Networks content"));
    h.click(Role::Label, "Networks");
    h.settle();
    assert!(!h.app.ext_ui().tree_views[3].collapsed);
    assert!(shown(&h, Slot::PrimarySideBar, "Networks content"));
}

#[test]
#[ignore = "explicit difference suite"]
fn a_collapsed_view_stays_collapsed_in_the_panel() {
    let (_ws, mut h) = start("{}");
    let images = register(&mut h, "vscode-containers.views.images", "Images", false);
    let networks = register(&mut h, "vscode-containers.views.networks", "Networks", true);
    place(&mut h, &images, Slot::Panel);
    assert!(shown(&h, Slot::Panel, "Images content"));
    place(&mut h, &networks, Slot::Panel);
    assert!(h.app.ext_ui().tree_views[1].collapsed);
    assert!(
        !shown(&h, Slot::Panel, "Networks content"),
        "[RK-6640] The collapsed Networks pane should hide its body after moving into the panel, its content is visible"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_moved_collapsed_view_keeps_its_descriptor_collapsed_in_another_workspace() {
    let (_ws, mut h) = start("{}");
    let networks = register(&mut h, "vscode-containers.views.networks", "Networks", true);
    place(&mut h, &networks, Slot::SecondarySideBar);
    place(&mut h, &networks, Slot::PrimarySideBar);
    assert!(
        !h.app.ext_ui().tree_views[0].collapsed,
        "[RK-6641] A collapsed contributed view moved into the primary sidebar should open expanded in this workspace, its descriptor stayed collapsed"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn an_extension_container_is_shown_from_the_command_palette() {
    let (_ws, mut h) = start("{}");
    let id = "workbench.view.extension.portPanes";
    let view = register(&mut h, id, "Port Panes", false);
    h.app.view_containers.sync_extension_trees(&[id.into()]);
    assert_eq!(
        h.app
            .view_containers
            .primary
            .iter()
            .filter(|v| **v == view)
            .count(),
        1
    );
    run(&mut h, CommandId::SHOW_COMMANDS);
    assert!(h.app.quick_input_open);
    h.type_text("Port Panes");
    h.settle();
    let n = h
        .all(Role::Label)
        .iter()
        .filter(|e| e.name() == Some("View: Show Port Panes"))
        .count();
    assert!(
        n == 1,
        "[RK-6642] After two registrations, searching for Port Panes should offer exactly one View: Show Port Panes action, got {n}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn an_extension_panel_container_is_a_panel_tab() {
    let (_ws, mut h) = start("{}");
    let panel = register(&mut h, PORT, "Port Panel", false);
    place(&mut h, &panel, Slot::Panel);
    assert!(!h.app.view_containers.primary.contains(&panel));
    assert!(shown(&h, Slot::Panel, "Port Panel content"));
    let r = h.app.last_layout.panel_rect.unwrap();
    let tabs = labels(&h, cpui::Rect::new(r.x, r.y, r.w, 35.));
    assert!(
        tabs.iter().any(|s| s.eq_ignore_ascii_case("Port Panel")),
        "[RK-6643] The selected panel tree should draw its contributed tab title Port Panel, no matching tab appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_panel_container_moved_to_the_side_bar_draws_its_panes_there() {
    let (_ws, mut h) = start("{}");
    for (id, name) in [
        ("portPanel.first", "Panel First"),
        ("portPanel.second", "Panel Second"),
    ] {
        let v = register(&mut h, id, name, false);
        place(&mut h, &v, Slot::Panel);
        place(&mut h, &v, Slot::PrimarySideBar);
    }
    assert!(shown(&h, Slot::PrimarySideBar, "Panel Second content"));
    assert!(
        shown(&h, Slot::PrimarySideBar, "Panel First")
            && shown(&h, Slot::PrimarySideBar, "Panel Second"),
        "[RK-6644] After relocating both contributed trees to the sidebar their two pane headers should be visible together, only the selected tree draws"
    );
}

#[test]
fn a_moved_contributed_container_in_side_bar_is_laid_out() {
    let (ws, mut h) = start(r#"{"workbench.experimental.enableFrozenViews":true}"#);
    let v = register(&mut h, PORT, "Port Panel", false);
    place(&mut h, &v, Slot::Panel);
    assert!(shown(&h, Slot::Panel, "Port Panel content"));
    place(&mut h, &v, Slot::PrimarySideBar);
    h.move_to((800., 450.));
    h.settle();
    assert!(shown(&h, Slot::PrimarySideBar, "Port Panel content"));
    assert!(!shown(&h, Slot::Panel, "Port Panel content"));
    let registry = save(&ws, &h).view_containers.unwrap();
    assert_eq!(registry.slot_of(&v), Slot::PrimarySideBar);
}

#[test]
#[ignore = "explicit difference suite"]
fn a_container_dropped_on_the_panel_opens_focused() {
    let (_ws, mut h) = start("{}");
    let view = register(&mut h, "portPanes.first", "First", false);
    place(&mut h, &view, Slot::Panel);
    assert!(shown(&h, Slot::Panel, "First content"));
    place(&mut h, &View::Extensions, Slot::Panel);
    let r = h.app.last_layout.panel_rect.unwrap();
    assert!(
        h.all(Role::TextInput)
            .iter()
            .any(|e| r.contains(e.center().0, e.center().1))
    );
    h.type_text("query");
    h.settle();
    assert!(
        h.app.extensions.search_query == "query",
        "[RK-6646] Moving Extensions to the panel should immediately focus the search input, typing without an extra click left the query empty"
    );
}

#[test]
fn an_extension_secondary_sidebar_command_opens_its_webview() {
    let (_ws, mut h) = start("{}");
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    h.settle();
    let view = register(&mut h, "tools.preview", "Preview", false);
    place(&mut h, &view, Slot::SecondarySideBar);
    assert!(h.app.view_containers.secondary.contains(&view));
    assert!(!h.app.view_containers.primary.contains(&view));
    assert!(shown(&h, Slot::SecondarySideBar, "Preview content"));
}

#[test]
fn a_hidden_panel_with_an_empty_stored_view_opens_its_first_visible_container() {
    let ws = temp("{}");
    let mut session = rscode_workbench::WorkspaceSession::default();
    let mut registry = rscode_workbench::ViewContainerRegistry::default();
    registry.active_panel = View::ExtensionTree("workbench.panel.testResults".into());
    session.view_containers = Some(registry);
    session.panel_tab = "testResults".into();
    rscode_workbench::save_session(&ws.0.join("User/session.jsonc"), &session).unwrap();
    let mut h = launch(&ws);
    assert!(!h.app.panel_visible);
    shortcut(&mut h, "cmd-j");
    assert!(h.app.last_layout.panel_rect.is_some());
    let v = h.app.view_containers.active_view(Slot::Panel);
    assert!(
        v == Some(&View::Problems),
        "Showing a hidden panel whose saved view has no results should activate Problems, got {v:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_side_bar_left_empty_by_a_removed_container_shows_extensions_again() {
    let (_ws, mut h) = start("{}");
    let from = h.app.view_containers.primary.clone();
    for v in from {
        h.app.move_view_to_slot(v, Slot::Panel);
    }
    let panes = register(&mut h, "portPanes", "Port Panes", false);
    register(&mut h, "containersView", "Containers", false);
    place(&mut h, &panes, Slot::PrimarySideBar);
    assert_eq!(h.app.view_containers.primary.len(), 2);
    h.app.ext_ui_mut().tree_views.clear();
    h.app.view_containers.sync_extension_trees(&[]);
    h.frame();
    h.settle();
    assert!(
        h.app.last_layout.side_bar_rect.is_none(),
        "[RK-6649] Removing the last two contributed trees should hide the otherwise empty sidebar, a blank sidebar is still visible"
    );
    run(&mut h, CommandId::VIEW_EXTENSIONS);
    assert!(h.app.last_layout.side_bar_rect.is_some());
}
