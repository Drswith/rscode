//! The session service has one persisted layout. Exercise its container
//! ordering and cross-window saves without manufacturing a layout service.
use super::{
    Desktop, Fixture, labels, launch, run, save, start,
    support::{center, icon, label},
};
use rscode_workbench::{ExtensionTreeView, QuickInputMode, ViewContainerId as View, ViewSlot};
use rscode_workspace::CommandId;
const ID: &str = "workbench.view.extension.containersView";
const ENABLED: &str = r#"{"workbench.namedLayouts.enabled":true,"workbench.layoutControl.enabled":true,"workbench.experimental.modernUI":true}"#;
fn id() -> View {
    View::ExtensionTree(ID.into())
}
fn register(h: &mut Desktop) {
    h.app.ext_ui_mut().tree_views.push(ExtensionTreeView {
        plugin_id: "fixture.containers".into(),
        view_id: ID.into(),
        header: "Containers".into(),
        collapsed: false,
        rows: vec![rscode_ext_host::ExtensionTreeRow {
            id: "running".into(),
            label: "Running instance".into(),
            depth: 0,
            description: None,
            expandable: false,
            expanded: false,
            command: None,
        }],
    });
    h.app.view_containers.sync_extension_trees(&[ID.into()]);
    h.frame();
    h.settle();
}
fn unregister(h: &mut Desktop) {
    h.app.ext_ui_mut().tree_views.clear();
    h.app.view_containers.sync_extension_trees(&[]);
    h.frame();
    h.settle();
    assert!(!h.app.ext_ui().tree_views.iter().any(|v| v.view_id == ID));
    assert!(!drawn(h, "Running instance"));
}
fn drawn(h: &Desktop, name: &str) -> bool {
    let r = h.app.last_layout.side_bar_rect.unwrap();
    labels(h, r).iter().any(|s| s == name)
}
fn opened() -> (Fixture, Desktop) {
    let (ws, mut h) = start(ENABLED);
    register(&mut h);
    h.app.move_view_to_slot(id(), ViewSlot::PrimarySideBar);
    h.settle();
    assert!(drawn(&h, "Running instance"));
    assert_eq!(h.app.view_containers.active_primary, id());
    (ws, h)
}

#[test]
#[ignore = "explicit difference suite"]
fn a_view_container_that_goes_away_while_its_layout_is_active_stays_in_the_layout_until_another_view_container_opens_in_its_part_and_shows_when_the_layout_next_applies()
 {
    let (ws, mut h) = opened();
    let chosen = save(&ws, &h).view_containers.unwrap().active_primary;
    assert_eq!(chosen, id());
    unregister(&mut h);
    let fallback = drawn(&h, "a.md");
    let kept = save(&ws, &h).view_containers.unwrap().active_primary;
    drop(h);
    let mut reopened = launch(&ws);
    register(&mut reopened);
    let shown = drawn(&reopened, "Running instance");
    unregister(&mut reopened);
    run(&mut reopened, CommandId::VIEW_SEARCH);
    let replaced = save(&ws, &reopened).view_containers.unwrap().active_primary;
    assert!(
        fallback && kept == id() && shown && replaced == View::Search,
        "[RK-8006] Losing the active contributed view should show Explorer temporarily, retain the saved id through registration, and let opening Search replace it. Fallback={fallback}, restored={shown}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn while_named_layouts_are_enabled_the_layout_control_is_a_single_button_which_names_the_active_layout_once_the_window_restored()
 {
    let (ws, h) = start(ENABLED);
    save(&ws, &h);
    drop(h);
    let h = launch(&ws);
    let r = h.app.last_layout.title_bar_rect.unwrap();
    let tools = [
        "layout",
        "layout-sidebar-left",
        "layout-panel-off",
        "layout-sidebar-right-off",
    ]
    .map(icon);
    let visible = labels(&h, r);
    assert!(visible.contains(&tools[0]));
    let count = tools.iter().filter(|i| visible.contains(i)).count();
    assert!(
        count == 1,
        "[RK-8009] Named layouts should consolidate the title controls into a single layout button, observed {count} layout controls after restoration"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_layouts_menu_lists_the_layouts_with_the_active_one_checked_what_the_window_shows_and_the_actions_that_apply_and_switches_to_a_layout_from_its_entry()
 {
    let (_ws, mut h) = start(ENABLED);
    let area = h.app.last_layout.title_bar_rect.unwrap();
    h.click_at(center(label(&h, area, &icon("layout"))));
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::CustomizeLayout);
    let wanted = ["Primary Side Bar", "Secondary Side Bar", "Panel"];
    let rows = h.app.quick_input_items();
    let visible = rows
        .iter()
        .filter(|r| wanted.contains(&r.label.as_str()))
        .map(|r| (r.label.as_str(), r.checked))
        .collect::<Vec<_>>();
    let layout = h.app.last_layout;
    let expected = [
        ("Primary Side Bar", layout.side_bar_rect.is_some()),
        (
            "Secondary Side Bar",
            layout.secondary_side_bar_rect.is_some(),
        ),
        ("Panel", layout.panel_rect.is_some()),
    ];
    assert_eq!(visible.len(), 3, "{visible:?}");
    let default_selected = rows.iter().any(|r| r.label == "Default" && r.checked);
    assert!(
        default_selected && visible == expected,
        "[RK-8010] The layout control should check Default and the visible parts, its picker lacks the checked Default entry or visibility state"
    );
}
