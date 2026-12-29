use super::support::{Desktop, Fixture, shortcut, wait_for};
use super::{local, project};
use std::{fs, path::Path};

fn document(name: &str, bytes: &[u8]) -> (Fixture, Desktop) {
    let (ws, mut h) = local();
    wait_for(&mut h, |a| a.workspace_index.is_some());
    fs::write(project(&ws, name), bytes).unwrap();
    assert!(h.app.open_file(Path::new(name), false));
    h.frame();
    h.settle();
    (ws, h)
}
const BINARY: &[u8] = b"a\0\0\0b";
#[test]
#[ignore = "explicit difference suite"]
fn shared_binary_document_reloads_replacement_text() {
    let (ws, mut h) = document("data.txt", BINARY);
    fs::write(project(&ws, "other.txt"), "other").unwrap();
    assert!(h.app.open_file(Path::new("other.txt"), false));
    assert!(h.app.open_file(Path::new("data.txt"), false));
    h.frame();
    h.settle();
    shortcut(&mut h, "cmd-\\");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    assert!(h.app.open_file(Path::new("other.txt"), false));
    fs::write(project(&ws, "data.txt"), "one\ntwo").unwrap();
    assert!(h.app.open_file(Path::new("data.txt"), false));
    let text = h.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        text == "one\ntwo",
        "[RK-4851] reread binary model produced {text:?}"
    );
}
#[test]
fn shared_binary_document_preserves_unsaved_changes() {
    let (ws, mut h) = document("data.txt", BINARY);
    shortcut(&mut h, "cmd-\\");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    h.type_text("unsaved ");
    fs::write(project(&ws, "data.txt"), "text by now").unwrap();
    assert!(h.app.open_file(Path::new("data.txt"), false));
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    assert!(buf.is_dirty());
    assert!(buf.text().starts_with("unsaved "));
}
#[test]
#[ignore = "explicit difference suite"]
fn edited_binary_placeholder_contains_only_the_users_edit() {
    let (ws, mut h) = document("data.txt", BINARY);
    h.type_text("unsaved");
    fs::write(project(&ws, "data.txt"), "text by now").unwrap();
    assert!(h.app.open_file(Path::new("data.txt"), false));
    let text = h.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        text == "unsaved",
        "[RK-4852] edited binary model contained {text:?}"
    );
}
#[test]
fn diff_of_two_binary_revisions_still_opens() {
    let (ws, mut h) = local();
    wait_for(&mut h, |a| a.workspace_index.is_some());
    for name in ["old.bin", "new.bin"] {
        fs::write(project(&ws, name), BINARY).unwrap();
    }
    let old = fs::read(project(&ws, "old.bin")).unwrap();
    let id = h
        .app
        .open_timeline_diff_tab(Path::new("new.bin"), "1a2b3c", "old.bin", &old);
    h.frame();
    h.settle();
    assert!(id.is_some());
    assert!(h.app.active_diff_tab().is_some());
}
#[test]
fn showing_then_hiding_far_js_in_a_second_group() {
    let (_ws, mut h) = document("far.js", b"one\ntwo");
    shortcut(&mut h, "cmd-\\");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    assert!(buf.path().unwrap().ends_with("far.js"));
    shortcut(&mut h, "cmd-w");
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
}
#[test]
#[ignore = "explicit difference suite"]
fn opening_documents_in_successive_columns_preserves_grid_order() {
    let (_ws, mut h) = document("far.js", b"one\ntwo");
    let mut actual = vec![];
    for keys in [None, Some("cmd-\\"), Some("cmd-\\"), Some("cmd-1")] {
        if let Some(k) = keys {
            shortcut(&mut h, k);
        }
        assert!(h.app.open_file(Path::new("far.js"), false));
        let groups = &h.app.editor_groups;
        let ids = groups.leaf_ids();
        actual.push((
            ids.len(),
            ids.iter()
                .position(|&id| id == groups.active_group_id)
                .unwrap(),
        ));
    }
    assert!(
        actual == [(1, 0), (2, 1), (3, 2), (3, 0)],
        "[RK-4854] group count and active column {actual:?}"
    );
}
