use super::support::{Desktop, Fixture, center, label, workspace};
use rscode_workspace::CommandId;
use std::path::Path;

fn expect_groups(h: &Desktop, active: usize, expected: &[&[&str]]) {
    let layout = &h.app.editor_groups;
    let ids = layout.leaf_ids();
    assert_eq!(ids.len(), expected.len());
    assert_eq!(layout.active_group_id, ids[active]);
    for (id, files) in ids.into_iter().zip(expected) {
        let tabs = &layout.root.find_group(id).unwrap().tabs;
        let names: Vec<_> = tabs.iter().map(|tab| tab.title.as_str()).collect();
        assert_eq!(&names, files);
    }
}

fn two_files() -> (Fixture, Desktop) {
    let (ws, mut h) = workspace();
    for file in ["a.txt", "sub/b.txt"] {
        assert!(h.app.open_file(Path::new(file), false));
        h.settle();
    }
    expect_groups(&h, 0, &[&["a.txt", "b.txt"]]);
    (ws, h)
}

fn move_right() -> (Fixture, Desktop) {
    let (ws, mut h) = two_files();
    h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    h.settle();
    expect_groups(&h, 1, &[&["a.txt"], &["b.txt"]]);
    (ws, h)
}

#[test]
fn move_right_moves_the_editor_into_the_group_on_the_right() {
    let (_ws, mut h) = move_right();
    let tabs = h.app.last_layout.editor_rect;
    h.click_at(center(label(&h, tabs, "a.txt")));
    h.settle();
    expect_groups(&h, 0, &[&["a.txt"], &["b.txt"]]);
    h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    h.settle();
    expect_groups(&h, 0, &[&["b.txt", "a.txt"]]);
}

#[test]
fn closing_the_last_editor_of_a_group_closes_the_group() {
    let (_ws, mut h) = move_right();
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    h.settle();
    expect_groups(&h, 0, &[&["a.txt"]]);
}

#[test]
fn close_all_leaves_a_single_empty_group() {
    for split in [CommandId::SPLIT_EDITOR, CommandId::SPLIT_EDITOR_DOWN] {
        for close in [CommandId::CLOSE_ALL_GROUPS, CommandId::CLOSE_ALL_EDITORS] {
            let (_ws, mut h) = two_files();
            h.app.execute_command(split);
            h.settle();
            expect_groups(&h, 1, &[&["a.txt", "b.txt"], &["b.txt"]]);
            h.app.execute_command(close);
            h.settle();
            expect_groups(&h, 0, &[&[]]);
            assert_eq!(h.app.active_buffer_id(), None);
        }
    }
}

#[test]
fn a_file_opens_in_an_editor_group_while_the_output_panel_is_visible() {
    let (_ws, mut h) = workspace();
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.app.execute_command(CommandId::TOGGLE_OUTPUT);
    h.settle();
    assert!(h.app.last_layout.panel_rect.is_some());
    assert_eq!(h.app.panel_tab, rscode_workbench::PanelTab::Output);
    expect_groups(&h, 0, &[&["a.txt"]]);
    assert!(h.app.open_file(Path::new("sub/b.txt"), false));
    h.settle();
    expect_groups(&h, 0, &[&["a.txt", "b.txt"]]);
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    h.settle();
    expect_groups(&h, 1, &[&["a.txt", "b.txt"], &["b.txt"]]);
    assert!(h.app.last_layout.panel_rect.is_some());
    assert_eq!(h.app.panel_tab, rscode_workbench::PanelTab::Output);
}
