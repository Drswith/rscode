use super::{
    CommandId, Desktop, Fixture, Key, Slot, View, center, icon, key, label, reopen, run, save,
    session, shortcut, sized, visible,
};
use cpui_test::Role;
use rscode_workbench::{
    ExtensionTreeView, MenubarItem, TopLevelMenuId, explorer::ExplorerPaneId as Pane,
};
fn expanded(h: &Desktop, pane: Pane) -> bool {
    h.app.explorer_panes.is_expanded(pane)
}
fn collapse_folder() -> (Fixture, Desktop) {
    let (ws, mut h) = session(true);
    let panes = &h.app.explorer_panes;
    let idx = panes.visible_ordinal(Pane::Folders, true, true).unwrap();
    let header = panes.stack.header_rects[idx];
    assert!(header.h > 0. && header.w > 0.);
    assert!(expanded(&h, Pane::Folders));
    h.click_at(center(header));
    h.settle();
    (ws, h)
}
#[test]
fn clicking_folder_header_persists_collapse() {
    let (ws, h) = collapse_folder();
    let actual = expanded(&h, Pane::Folders);
    assert!(
        !actual,
        "[RK-2034] click did not collapse the folder header"
    );
    assert_eq!(save(&ws, &h).pane_expanded.get("folders"), Some(&false));
    let h = reopen(&ws, h);
    assert!(!expanded(&h, Pane::Folders));
    assert!(!expanded(&h, Pane::Outline));
}
#[test]
#[ignore = "explicit difference suite"]
fn arrows_expand_only_the_next_explorer_pane() {
    let (_ws, mut h) = collapse_folder();
    key(&mut h, Key::Down);
    key(&mut h, Key::Right);
    let actual = (expanded(&h, Pane::Outline), expanded(&h, Pane::Timeline));
    assert!(
        actual == (true, false),
        "[RK-2035] Outline and Timeline after Down Right {actual:?}"
    );
    key(&mut h, Key::Space);
    key(&mut h, Key::Enter);
    assert!(expanded(&h, Pane::Outline));
    key(&mut h, Key::Space);
    assert!(!expanded(&h, Pane::Outline));
}
#[test]
fn focus_timeline_expands_its_header() {
    let (_ws, mut h) = session(true);
    assert!(!expanded(&h, Pane::Timeline));
    run(&mut h, CommandId("timeline.focus"));
    assert!(
        expanded(&h, Pane::Timeline),
        "timeline.focus left the pane collapsed"
    );
    use rscode_workbench::focus_zone::{FocusZone, current_focus_zone};
    assert_eq!(current_focus_zone(), FocusZone::Timeline);
    run(&mut h, CommandId("outline.focus"));
    assert!(expanded(&h, Pane::Outline));
    assert_eq!(current_focus_zone(), FocusZone::Timeline, "empty Outline has no tree");
}
#[test]
fn focus_outline_expands_its_header() {
    let (_ws, mut h) = session(true);
    assert!(!expanded(&h, Pane::Outline));
    run(&mut h, CommandId("outline.focus"));
    assert!(
        expanded(&h, Pane::Outline),
        "outline.focus left the pane collapsed"
    );
}
fn pane_height(density: &str) -> f32 {
    let (_ws, mut h) = session(true);
    h.app
        .apply_settings_jsonc(
            Some(&format!(r#"{{"window.density.layout":"{density}"}}"#)),
            None,
        )
        .unwrap();
    h.frame();
    h.settle();
    let height = h.app.last_layout.side_bar_rect.unwrap().h;
    sized(&mut h, 1024, (768. + 700. - height) as u32);
    assert_eq!(h.app.last_layout.side_bar_rect.unwrap().h, 700.);
    h.app.explorer_panes.stack.last_total_height
}
#[test]
#[ignore = "explicit difference suite"]
fn default_panes_fill_the_sidebar() {
    let actual = pane_height("default");
    assert!(
        actual == 666.,
        "[RK-2038] default pane stack height {actual}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn compact_panes_fill_the_sidebar() {
    let actual = pane_height("compact");
    assert!(
        actual == 666.,
        "[RK-2039] compact pane stack height {actual}"
    );
}
fn appearance(h: &Desktop) -> Option<bool> {
    fn find(items: &[MenubarItem]) -> Option<bool> {
        items.iter().find_map(|i| match i {
            MenubarItem::Action {
                command: Some(CommandId::TOGGLE_AUXILIARY_BAR),
                checked,
                ..
            } => Some(*checked),
            MenubarItem::Submenu { items, .. } => find(items),
            _ => None,
        })
    }
    let model = h.app.build_menubar_model();
    find(
        &model
            .menus
            .iter()
            .find(|m| m.id == TopLevelMenuId::View)
            .unwrap()
            .items,
    )
}
#[test]
fn secondary_sidebar_check_tracks_visibility() {
    let (_ws, mut h) = session(true);
    let before = appearance(&h);
    shortcut(&mut h, "cmd-alt-b");
    assert!(visible(&h)[3]);
    let after = appearance(&h);
    assert_eq!((before, after), (Some(false), Some(true)));
}
#[test]
fn output_relocation_round_trips_through_session() {
    let (ws, mut h) = session(true);
    run(&mut h, CommandId::TOGGLE_OUTPUT);
    h.app
        .move_view_to_slot(View::Output, Slot::SecondarySideBar);
    h.settle();
    assert!(visible(&h)[3]);
    let saved = save(&ws, &h).view_containers.unwrap();
    assert_eq!(
        saved.active_view(Slot::SecondarySideBar),
        Some(&View::Output)
    );
    assert!(!saved.views_in(Slot::Panel).contains(&View::Output));
    let mut h = reopen(&ws, h);
    assert_eq!(
        h.app.view_containers.slot_of(&View::Output),
        Slot::SecondarySideBar
    );
    assert_eq!(
        h.app.view_containers.active_view(Slot::SecondarySideBar),
        Some(&View::Output)
    );
    h.app.move_view_to_slot(View::Output, Slot::Panel);
    h.settle();
    assert!(visible(&h)[2]);
    let saved = save(&ws, &h).view_containers.unwrap();
    assert_eq!(saved.slot_of(&View::Output), Slot::Panel);
    assert_eq!(saved.active_view(Slot::Panel), Some(&View::Output));
}
#[test]
fn extension_search_is_editable_in_the_panel() {
    let (_ws, mut h) = session(true);
    h.app.move_view_to_slot(View::Extensions, Slot::Panel);
    h.settle();
    let rect = h.app.last_layout.panel_rect.unwrap();
    let search = h
        .all(Role::TextInput)
        .iter()
        .find(|e| rect.contains(e.center().0, e.center().1))
        .map(|e| e.center());
    assert!(
        search.is_some(),
        "[RK-2040] no Extensions search input in panel"
    );
    h.click_at(search.unwrap());
    h.type_text("abc");
    h.settle();
    assert_eq!(h.app.extensions.search_query, "abc");
}

fn register(h: &mut Desktop, id: &str, name: &str) -> View {
    h.app.ext_ui_mut().tree_views.push(ExtensionTreeView {
        plugin_id: "fixture.port".to_owned(),
        view_id: id.to_owned(),
        header: name.to_owned(),
        rows: vec![],
        collapsed: false,
    });
    h.app.view_containers.sync_extension_trees(&[id.to_owned()]);
    h.frame();
    h.settle();
    View::ExtensionTree(id.to_owned())
}
fn remove(h: &mut Desktop) {
    h.app.ext_ui_mut().tree_views.clear();
    h.app.view_containers.sync_extension_trees(&[]);
    h.frame();
    h.settle();
}
fn with_panel(move_terminal: bool) -> (Fixture, Desktop) {
    let (ws, mut h) = session(true);
    if move_terminal {
        h.app
            .move_view_to_slot(View::Terminal, Slot::SecondarySideBar);
    }
    let view = register(&mut h, "portPanel", "Port Panel");
    h.app.move_view_to_slot(view.clone(), Slot::Panel);
    h.settle();
    assert_eq!(h.app.view_containers.active_view(Slot::Panel), Some(&view));
    (ws, h)
}
fn hidden_fallback(move_terminal: bool) -> Option<View> {
    let (_ws, mut h) = with_panel(move_terminal);
    shortcut(&mut h, "cmd-j");
    assert!(!visible(&h)[2]);
    remove(&mut h);
    assert!(!visible(&h)[2]);
    shortcut(&mut h, "cmd-j");
    assert!(visible(&h)[2]);
    h.app.view_containers.active_view(Slot::Panel).cloned()
}
#[test]
#[ignore = "explicit difference suite"]
fn removed_hidden_panel_view_falls_back_to_problems() {
    let actual = hidden_fallback(false);
    assert!(
        actual == Some(View::Problems),
        "[RK-2041] panel fallback with terminal {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn removed_hidden_panel_view_without_terminal() {
    let actual = hidden_fallback(true);
    assert!(
        actual == Some(View::Problems),
        "[RK-2042] panel fallback without terminal {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn removing_shown_trees_restores_default_views() {
    let (_ws, mut h) = with_panel(false);
    let side = register(&mut h, "portPanes", "Port Panes");
    h.app.move_view_to_slot(side.clone(), Slot::PrimarySideBar);
    h.settle();
    assert_eq!(
        h.app.view_containers.active_view(Slot::PrimarySideBar),
        Some(&side)
    );
    remove(&mut h);
    let actual =
        [Slot::PrimarySideBar, Slot::Panel].map(|s| h.app.view_containers.active_view(s).cloned());
    assert!(
        actual == [Some(View::Explorer), Some(View::Terminal)],
        "[RK-2043] active views after removal {actual:?}"
    );
}
#[test]
fn removing_an_inactive_view_keeps_search() {
    let (_ws, mut h) = session(true);
    let tree = register(&mut h, "containersView", "Containers");
    h.app.move_view_to_slot(tree, Slot::PrimarySideBar);
    run(&mut h, CommandId::VIEW_SEARCH);
    assert_eq!(
        h.app.view_containers.active_view(Slot::PrimarySideBar),
        Some(&View::Search)
    );
    remove(&mut h);
    assert_eq!(
        h.app.view_containers.active_view(Slot::PrimarySideBar),
        Some(&View::Search)
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn removed_view_with_no_explorer_uses_first_sidebar_view() {
    let (_ws, mut h) = session(true);
    h.app.move_view_to_slot(View::Explorer, Slot::Panel);
    let tree = register(&mut h, "portPanes", "Port Panes");
    h.app.move_view_to_slot(tree, Slot::PrimarySideBar);
    h.settle();
    assert_eq!(
        h.app.view_containers.views_in(Slot::PrimarySideBar).first(),
        Some(&View::Search)
    );
    remove(&mut h);
    let actual = h.app.view_containers.active_view(Slot::PrimarySideBar);
    assert!(
        actual == Some(&View::Search),
        "[RK-2044] sidebar fallback with Explorer moved {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn new_layout_prompts_for_a_valid_name() {
    let (_ws, mut h) = session(true);
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.namedLayouts.enabled":true}"#), None)
        .unwrap();
    run(&mut h, CommandId("workbench.action.newLayout"));
    assert!(
        h.app.quick_input_open,
        "[RK-2045] New Layout did not open a name prompt"
    );
    h.type_text(" ");
    h.settle();
    assert!(
        h.find(Role::Label, "Provide a name for the layout.")
            .is_some()
    );
}
fn density(h: &mut Desktop) -> bool {
    use rscode_workbench::vsc_ui::floating_menu::{
        VscMenuEntry, active_menu_entries, active_menu_rect,
    };
    let rect = h.app.last_layout.activity_bar_rect.unwrap();
    let button = label(h, rect, &icon("settings-gear"));
    h.click_at(center(button));
    h.settle();
    assert!(active_menu_rect().is_some());
    let found = active_menu_entries()
        .iter()
        .any(|item| matches!(item,VscMenuEntry::Submenu{label,..} if label=="Layout Density"));
    key(h, Key::Escape);
    found
}
#[test]
#[ignore = "explicit difference suite"]
fn layout_control_owns_density_when_enabled() {
    let (_ws, mut h) = session(true);
    h.app.apply_settings_jsonc(Some(r#"{"workbench.experimental.modernUI":true,"workbench.layoutControl.enabled":true,"workbench.namedLayouts.enabled":true}"#),None).unwrap();
    h.frame();
    h.settle();
    assert!(h.app.last_layout.title_bar_rect.is_some());
    assert!(
        !density(&mut h),
        "[RK-2046] Manage still shows Layout Density with the layout control enabled"
    );
}
#[test]
fn manage_menu_offers_density_without_layout_control() {
    let (_ws, mut h) = session(true);
    h.app.apply_settings_jsonc(Some(r#"{"workbench.experimental.modernUI":true,"workbench.layoutControl.enabled":false}"#),None).unwrap();
    h.frame();
    h.settle();
    assert!(
        density(&mut h),
        "[RK-2047] Manage lacks Layout Density without the layout control"
    );
}
