use super::{
    Desktop, Fixture, run, start,
    support::{icon, wait_for},
};
use cpui::Rect;
use cpui_test::Role;
use rscode_core::{EditCommand, ExternalChangeAction, Selection, SelectionSet};
use rscode_workbench::{TabKind, settings_editor::SettingsScopeTab as Scope};
use rscode_workspace::CommandId;
use serde_json::json;
use std::{fs, path::Path, time::Duration};

fn settings(query: &str) -> (Fixture, Desktop) {
    let (ws, mut h) = start("{}");
    run(&mut h, CommandId::OPEN_SETTINGS);
    assert!(h.app.settings_editor.modal_open);
    if !query.is_empty() {
        h.type_text(query);
        h.advance(Duration::from_millis(500));
        h.frame();
        h.settle();
    }
    assert_eq!(h.app.settings_editor.query, query);
    (ws, h)
}
fn tab(h: &Desktop) -> &rscode_workbench::EditorTab {
    h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
}
fn buffer(h: &Desktop) -> &rscode_core::TextBuffer {
    &h.app.active_buffer_entry().unwrap().buffer
}
fn edit(h: &mut Desktop, content: &str) {
    let b = &mut h.app.active_buffer_entry_mut().unwrap().buffer;
    b.set_selections(SelectionSet::single(Selection::range(
        0,
        b.rope().len_chars(),
    )));
    b.apply_edit(EditCommand::InsertText(content.into()));
    assert!(b.is_dirty());
    assert_eq!(b.text(), content);
}
fn dock(h: &mut Desktop) {
    run(h, CommandId::OPEN_SETTINGS);
    h.app.dock_settings_editor_to_tab();
    h.settle();
    assert_eq!(tab(h).kind, TabKind::SettingsEditor);
}

#[test]
fn switch_to_json_routes_a_late_custom_editor_to_its_original_group() {
    let (ws, mut h) = start("{}");
    assert!(h.app.open_file(Path::new("a.txt"), false));
    run(&mut h, CommandId::SPLIT_EDITOR);
    dock(&mut h);
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    let json = icon("go-to-file");
    let item = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(json.as_str()) && e.center().0 > 700.)
        .unwrap();
    let point = item.center();
    h.press_at(point);
    h.release_at(point);
    assert!(h.app.editor_groups.focus_group(ids[0]));
    let path = ws.0.join("User/settings.json");
    wait_for(&mut h, |app| {
        ids.iter().any(|&g| {
            app.editor_groups
                .root
                .find_group(g)
                .unwrap()
                .tabs
                .iter()
                .any(|t| t.rel_path == path)
        })
    });
    let has = ids
        .iter()
        .map(|&g| {
            h.app
                .editor_groups
                .root
                .find_group(g)
                .unwrap()
                .tabs
                .iter()
                .any(|t| t.rel_path == path)
        })
        .collect::<Vec<_>>();
    assert!(
        has == [false, true] && h.app.editor_groups.active_group_id == ids[0],
        "A deferred Settings JSON open should return to the source group while preserving later left focus, observed JSON membership {has:?}"
    );
}

#[test]
fn oversized_settings_custom_editor_falls_back_in_place_with_use_modal_all() {
    let (ws, mut h) = start(r#"{"workbench.editor.useModal":"all"}"#);
    let config = ws.0.join("workspace/.vscode/settings.json");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::write(&config, r#"{ "editor.fontSize": 16 }"#).unwrap();
    dock(&mut h);
    let source = h.app.editor_groups.active_group_id;
    assert!(h.app.open_settings_json(Scope::Workspace));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, source);
    assert_eq!(tab(&h).rel_path, Path::new(".vscode/settings.json"));
    assert_eq!(buffer(&h).text(), fs::read_to_string(config).unwrap());
    assert!(!h.app.settings_editor.modal_open);
}

#[test]
fn rows_advance_by_their_rounded_heights() {
    let (_ws, h) = settings("");
    let top = |name: &str| {
        h.all(Role::Label)
            .iter()
            .find(|e| e.name() == Some(name))
            .unwrap()
            .rect()
            .y
    };
    let first = top("Font Size");
    let second = top("Format On Save");
    let third = top("Auto Save");
    for dy in [second - first, third - second] {
        assert!(dy > 60. && (dy - dy.round()).abs() < 0.001, "{dy}");
    }
}
fn crop(h: &Desktop, r: Rect) -> Vec<u32> {
    let s = h.snapshot();
    let mut out = Vec::new();
    for y in r.y as usize..r.bottom() as usize {
        let line = y * s.width as usize;
        out.extend_from_slice(&s.pixels[line + r.x as usize..line + r.right() as usize]);
    }
    out
}

#[test]
fn hovering_an_enum_option_highlights_it_and_not_the_rows_below() {
    let (_ws, mut h) = settings("cursorStyle");
    h.click(Role::Label, "line");
    h.settle();
    let option = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("underline-thin"))
        .unwrap()
        .rect();
    let before = crop(&h, option);
    h.move_to(super::support::center(option));
    h.frame();
    h.settle();
    let after = crop(&h, option);
    assert!(before != after);
    h.key(cpui::Key::Enter);
    h.settle();
    wait_for(&mut h, |app| {
        app.settings_editor
            .user_raw
            .contains_key("editor.cursorStyle")
    });
    assert_eq!(
        h.app.settings_editor.user_raw.get("editor.cursorStyle"),
        Some(&json!("underline-thin"))
    );
}

#[test]
fn layout_settings_json_follows_storage_and_detects_conflicting_saves() {
    let (ws, mut h) = start("{}");
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    let file = ws.0.join("User/settings.json");
    let mut other = |text: &str| {
        fs::write(&file, text).unwrap();
        h.app
            .active_buffer_entry_mut()
            .unwrap()
            .buffer
            .reconcile_external_disk_change(fs::read(&file).unwrap(), None)
    };
    let first = r#"{"workbench.statusBar.visible":false}"#;
    assert!(matches!(
        other(first),
        Some(ExternalChangeAction::SilentReloaded)
    ));
    assert_eq!(buffer(&h).text(), first);
    assert!(!buffer(&h).is_dirty());
    edit(&mut h, "{ /* local */ }");
    let second = r#"{"workbench.statusBar.visible":true}"#;
    fs::write(&file, second).unwrap();
    let change = h
        .app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .reconcile_external_disk_change(fs::read(&file).unwrap(), None);
    assert!(
        matches!(change,Some(ExternalChangeAction::ConflictDetected{disk_bytes,..}) if disk_bytes==second.as_bytes())
    );
    assert_eq!(buffer(&h).text(), "{ /* local */ }");
    assert!(buffer(&h).is_dirty());
    assert_eq!(fs::read_to_string(&file).unwrap(), second);
}
