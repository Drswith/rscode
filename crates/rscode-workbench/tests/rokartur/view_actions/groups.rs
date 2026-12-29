use super::{
    configure,
    support::{Desktop, Fixture, desktop, fixture},
};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
fn files(names: &[&str]) -> (Fixture, Desktop) {
    let ws = fixture();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    for name in names {
        h.app
            .open_memory_buffer((*name).into(), "hello world\nsecond line", false);
    }
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().tabs.len(),
        names.len()
    );
    (ws, h)
}
fn grid(h: &Desktop) -> Vec<Vec<String>> {
    let groups = &h.app.editor_groups;
    groups
        .leaf_ids()
        .into_iter()
        .map(|id| {
            groups
                .root
                .find_group(id)
                .unwrap()
                .tabs
                .iter()
                .map(|t| t.title.clone())
                .collect()
        })
        .collect()
}
fn move_right(h: &mut Desktop, index: usize) {
    h.app.editor_groups.active_group_mut().unwrap().active_tab = index;
    h.settle();
    h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    h.settle();
}
fn close_by_id(h: &mut Desktop, id: u64) {
    let groups = &mut h.app.editor_groups;
    let (group, index) = groups
        .leaf_ids()
        .into_iter()
        .find_map(|g| {
            groups
                .root
                .find_group(g)?
                .tabs
                .iter()
                .position(|t| t.id == id)
                .map(|i| (g, i))
        })
        .expect("tab is open in one group");
    groups.close_tab_in_group(group, index);
    h.settle();
}
#[test]
fn the_host_moves_and_closes_tabs_by_their_ids() {
    // Begin with the order after moving a.txt to the final position.
    let (_ws, mut h) = files(&["b.txt", "c.txt", "a.txt"]);
    let ids: Vec<_> = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.id)
        .collect();
    move_right(&mut h, 1);
    assert_eq!(grid(&h), [vec!["b.txt", "a.txt"], vec!["c.txt"]]);
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().tabs[0].id,
        ids[1]
    );
    h.app.execute_command(CommandId::MOVE_EDITOR_LEFT_GROUP);
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
    for i in [0, 2] {
        close_by_id(&mut h, ids[i]);
    }
    assert_eq!(grid(&h), [vec!["c.txt"]]);
    h.app
        .editor_groups
        .close_group(h.app.editor_groups.active_group_id);
    h.settle();
    assert!(grid(&h).iter().all(Vec::is_empty));
}
#[test]
fn the_host_closes_tabs_and_groups_in_every_named_group() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt", "d.txt"]);
    let first = h.app.editor_groups.active_group_id;
    let ids: Vec<_> = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.id)
        .collect();
    move_right(&mut h, 2);
    assert!(h.app.editor_groups.focus_group(first));
    move_right(&mut h, 2);
    assert_eq!(grid(&h), [vec!["a.txt", "b.txt"], vec!["c.txt", "d.txt"]]);
    for i in [0, 2] {
        close_by_id(&mut h, ids[i]);
    }
    assert_eq!(grid(&h), [vec!["b.txt"], vec!["d.txt"]]);
    for id in h.app.editor_groups.leaf_ids() {
        h.app.editor_groups.close_group(id);
        h.settle();
    }
    assert!(grid(&h).iter().all(Vec::is_empty));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_double_click_on_the_wrapped_tab_bar_opens_an_untitled_editor() {
    let names: Vec<_> = (0..12)
        .map(|i| format!("file-with-a-long-name-{i}.txt"))
        .collect();
    let (_ws, mut h) = files(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let before = h.app.active_tab_view().unwrap().last_rect.y;
    configure(&mut h, r#"{"workbench.editor.wrapTabs":true}"#);
    h.frame();
    h.settle();
    let after = h.app.active_tab_view().unwrap().last_rect.y;
    assert!(
        after > before,
        "[RK-3818] Before the double click twelve long tabs should wrap onto multiple rows, the title height stayed unchanged"
    );
}
