use super::{
    menu_click,
    support::{Desktop, center, label, shortcut, wait_for, workspace},
};
use cpui::Key;
use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;
use std::path::Path;

fn tree_menu(h: &mut Desktop, name: &str) {
    let bar = h.app.last_layout.side_bar_rect.unwrap();
    h.secondary_click_at(center(label(h, bar, name)));
    h.settle();
    assert!(active_menu_rect().is_some());
}

#[test]
fn the_context_menu_selects_the_row_and_runs_its_items_with_keys_and_clicks() {
    let (_ws, mut h) = workspace();
    tree_menu(&mut h, "a.txt");
    let menu = active_menu_rect().unwrap();
    for item in [
        "Open to the Side",
        "Copy Relative Path",
        "Copy Path",
        "Rename...",
    ] {
        label(&h, menu, item);
    }
    h.move_to(center(label(&h, menu, "Rename...")));
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert!(active_menu_rect().is_none());
    assert_eq!(
        h.app.explorer_inline.as_ref().unwrap().target_rel,
        Path::new("a.txt")
    );
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.explorer_inline.is_none());
    tree_menu(&mut h, "a.txt");
    menu_click(&mut h, "Open to the Side");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let active = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(active.rel_path, Path::new("a.txt"));
}

#[test]
fn copy_path_copies_the_selected_items_paths() {
    let (ws, mut h) = workspace();
    let bar = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, bar, "sub")));
    h.settle();
    for (name, file) in [("a.txt", "a.txt"), ("sub", "sub"), ("b.txt", "sub/b.txt")] {
        let rel = Path::new(file);
        for (command, expected) in [
            ("Copy Path", ws.0.join(rel)),
            ("Copy Relative Path", rel.to_owned()),
        ] {
            tree_menu(&mut h, name);
            let item = label(&h, active_menu_rect().unwrap(), command);
            let copied = h.click_at(center(item)).clipboard.unwrap();
            h.settle();
            assert!(active_menu_rect().is_none());
            assert_eq!(Path::new(&copied), expected);
        }
    }
}

#[test]
fn find_in_folder_searches_the_selected_folder() {
    let (_ws, mut h) = workspace();
    tree_menu(&mut h, "sub");
    menu_click(&mut h, "Find in Folder...");
    assert_eq!(h.app.activity_view, rscode_workbench::ActivityView::Search);
    assert!(h.app.search_view.filters_expanded);
    assert_eq!(h.app.search_view.include_globs, "sub/**");
    h.click_at(center(h.app.search_view.query_rect.unwrap()));
    h.type_text("alpha");
    wait_for(&mut h, |app| !app.search_view.is_searching());
    let results = &h.app.search_view.results;
    assert_eq!(results.total_matches(), 2);
    assert_eq!(results.total_files(), 1);
    assert_eq!(results.groups()[0].rel_path, Path::new("sub/b.txt"));
}

#[test]
fn opening_a_nested_file_selects_it_in_the_tree() {
    let (_ws, mut h) = workspace();
    for (query, file) in [("b.txt", "sub/b.txt"), ("a.txt", "a.txt")] {
        shortcut(&mut h, "cmd-p");
        h.type_text(query);
        h.settle();
        h.key(Key::Enter);
        h.settle();
        let index = h.app.workspace_index.as_ref().unwrap();
        let focused = h.app.explorer_panes.ux.focused_node_id.unwrap();
        let node = index
            .compact_tree_rows()
            .iter()
            .find(|row| row.node_id == focused)
            .unwrap();
        assert_eq!(node.rel_path, Path::new(file));
        label(&h, h.app.last_layout.side_bar_rect.unwrap(), query);
    }
}

#[test]
fn new_file_opens_the_named_resource_and_escape_cancels_a_new_folder() {
    use rscode_workspace::CommandId;
    let (ws, mut h) = workspace();
    for (command, name, key) in [
        (CommandId::EXPLORER_NEW_FILE, "b.txt", Key::Enter),
        (CommandId::EXPLORER_NEW_FOLDER, "cancelled", Key::Escape),
    ] {
        h.app.execute_command(command);
        h.settle();
        assert!(h.app.explorer_inline.is_some());
        h.type_text(name);
        h.settle();
        assert_eq!(h.app.explorer_inline.as_ref().unwrap().input, name);
        h.key(key);
        h.settle();
        assert!(h.app.explorer_inline.is_none());
        assert_eq!(
            h.app.active_buffer_entry().unwrap().buffer.path(),
            Some(ws.0.join("b.txt").as_path())
        );
    }
    assert!(ws.0.join("b.txt").is_file());
    assert!(!ws.0.join("cancelled").exists());
}
