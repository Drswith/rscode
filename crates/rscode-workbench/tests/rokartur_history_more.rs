//! Behavioral assertions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use rscode_workbench::{DiffSource, WorkbenchApp};
use rscode_workspace::{CommandId, LocalHistoryConfig, Platform, nls::NlsCatalog, record_snapshot};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{Desktop, Fixture, desktop, fixture, wait_for};

fn project(first: &str) -> (Fixture, Desktop) {
    let ws = fixture();
    fs::create_dir(ws.0.join("User")).unwrap();
    for (name, text) in [
        ("User/settings.json", "{}"),
        ("User/b.txt", "beta"),
        ("a.txt", "alpha"),
        ("b.txt", "beta"),
        ("notes.txt", "saved"),
    ] {
        fs::write(ws.0.join(name), text).unwrap();
    }
    let mut app = WorkbenchApp::with_options(
        vec![ws.0.clone()],
        Platform::MacOs,
        Some(ws.0.join("User/settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(ws.0.join("History"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    assert!(h.app.open_file(Path::new(first), true));
    h.settle();
    (ws, h)
}
fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}
fn uri(ws: &Fixture, file: &str) -> String {
    rscode_lsp::path_to_uri(&ws.0.join(file))
        .unwrap()
        .as_str()
        .to_owned()
}
fn insert(ws: &Fixture, file: &str, value: &str) -> Value {
    let pos = json!({"line":0,"character":0});
    json!({"textDocument":{"uri":uri(ws,file),"version":null},"edits":[{"range":{"start":pos,"end":pos},"newText":value}]})
}
fn batch(h: &mut Desktop, steps: Vec<Value>) -> bool {
    let edit = serde_json::from_value(json!({"documentChanges":steps})).unwrap();
    h.app.open_rename_preview_for_edit("batch".into(), &edit);
    let applied = h.app.apply_rename_preview_batch();
    h.settle();
    applied
}

#[test]
#[ignore = "explicit difference suite"]
fn history9_undo_reloads_closed_user_file() {
    // Use the actual isolated profile directory. The native resolver takes file URIs.
    let (ws, mut h) = project("User/b.txt");
    let b = Path::new("User/b.txt");
    assert!(h.app.open_file(b, false));
    assert!(h.app.open_file(Path::new("a.txt"), false));
    assert!(batch(
        &mut h,
        vec![insert(&ws, "a.txt", "1"), insert(&ws, "User/b.txt", "2")]
    ));
    assert_eq!(text(&h), "1alpha");
    assert!(h.app.open_file(b, false));
    assert_eq!(text(&h), "2beta");
    assert!(h.app.save_active_buffer());
    assert_eq!(fs::read_to_string(ws.0.join(b)).unwrap(), "2beta");
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    h.settle();
    assert!(h.app.buffer_id_for_rel_path(b).is_none());
    assert_eq!(text(&h), "1alpha");
    h.app.execute_command(CommandId::UNDO);
    h.settle();
    let active = text(&h);
    let restored = h
        .app
        .buffer_id_for_rel_path(b)
        .and_then(|id| h.app.buffer_text_and_dirty(id))
        .map(|pair| pair.0);
    assert!(
        active == "alpha" && restored.as_deref() == Some("beta"),
        "[RK-8900] after undo across the closed profile file: active={active:?}, User/b.txt={restored:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn history9_named_entry_in_localized_diff() {
    let (_ws, mut h) = project("notes.txt");
    let path = h.app.active_local_history_target().unwrap();
    record_snapshot(
        h.app.timeline_state.local_history().history_root(),
        &path,
        b"snapshot",
        &LocalHistoryConfig::default(),
        1000,
        Some("Version {2}"),
    )
    .unwrap()
    .unwrap();
    h.app.set_nls_catalog(
        NlsCatalog::from_contents(
            "pl",
            [(
                "vs/workbench/contrib/localHistory/browser/localHistoryCommands",
                [("localHistoryCompareToFileEditorLabel", "{3} ↔ {1} ({0})")],
            )],
        )
        .into(),
    );
    h.app
        .timeline_state
        .local_history_mut()
        .ensure_entries(&path, true, Box::new(|| {}));
    wait_for(&mut h, |a| {
        a.timeline_state
            .local_history()
            .entries()
            .first()
            .is_some_and(|e| e.source.as_deref() == Some("Version {2}"))
    });
    h.app
        .timeline_state
        .local_history()
        .spawn_load(0, false, false, Box::new(|| {}));
    wait_for(&mut h, |a| a.active_diff_tab().is_some());
    let d = h.app.active_diff_tab().unwrap();
    assert_eq!(d.source, DiffSource::Timeline);
    assert_eq!(d.left_rope.to_string(), "snapshot");
    let title = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .title
        .as_str();
    assert!(
        title == "notes.txt ↔ Version {2} (notes.txt)",
        "[RK-8902] localized comparison with Version {{2}} has tab title {title:?}"
    );
}

#[test]
fn history9_clean_move_onto_retained_model() {
    let (ws, mut h) = project("b.txt");
    let b = Path::new("b.txt");
    let target = h.app.buffer_id_for_rel_path(b).unwrap();
    assert_eq!(text(&h), "beta");
    // Replacing the preview leaves the original buffer loaded without a visible tab.
    assert!(h.app.open_file(Path::new("a.txt"), true));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 1);
    assert_eq!(
        h.app.buffer_text_and_dirty(target),
        Some(("beta".to_owned(), false))
    );
    assert_eq!(text(&h), "alpha");
    assert!(!h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    fs::rename(ws.0.join("a.txt"), ws.0.join(b)).unwrap();
    assert!(!ws.0.join("a.txt").exists());
    assert_eq!(fs::read_to_string(ws.0.join(b)).unwrap(), "alpha");

    // Reconcile the still-loaded model before showing it. The public API
    // reports disk changes per path, so reopen the destination explicitly.
    h.app.reconcile_external_disk_path(b);
    h.settle();
    assert_eq!(
        h.app.buffer_text_and_dirty(target),
        Some(("alpha".to_owned(), false))
    );
    assert!(h.app.open_file(b, true));
    h.settle();
    let group = h.app.editor_groups.active_group().unwrap();
    assert_eq!(group.tabs.len(), 1);
    let tab = group.active_tab_ref().unwrap();
    assert_eq!(tab.rel_path, b);
    assert!(!tab.is_dirty);
    assert_eq!(text(&h), "alpha");
    assert_eq!(h.app.active_buffer_id(), Some(target));
    assert_eq!(h.app.buffer_id_for_rel_path(b), Some(target));
}
