use super::{extension, mac, refresh, support::Desktop, type_filter};
use rscode_workbench::TabKind;
use rscode_workspace::CommandId;
use serde_json::json;
use std::path::Path;

fn run(h: &mut Desktop, command: CommandId) {
    h.app.execute_command(command);
    h.frame();
    h.settle();
}
fn path(h: &Desktop) -> &Path {
    h.app.active_buffer_entry().unwrap().buffer.path().unwrap()
}
fn contains_defaults(h: &Desktop) -> bool {
    let groups = &h.app.editor_groups;
    groups.leaf_ids().iter().any(|&id| {
        let group = groups.root.find_group(id).unwrap();
        group
            .tabs
            .iter()
            .any(|tab| tab.rel_path == Path::new("//defaultsettings/settings.json"))
    })
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_json_query_reveals_the_tab_size_key() {
    let contents = "{\n\t\"editor.tabSize\": 2,\n}";
    let (ws, mut h) = mac(contents);
    run(&mut h, CommandId::OPEN_SETTINGS);
    type_filter(&mut h, "@id:editor.tabSize");
    assert_eq!(h.app.settings_editor.query, "@id:editor.tabSize");
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    assert_eq!(path(&h), ws.0.join("User/settings.json"));
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    assert_eq!(buf.text(), contents);
    let cursor = buf.selections().primary().head;
    let row = buf.rope().char_to_line(cursor);
    let col = cursor - buf.rope().line_to_char(row);
    assert!(
        (row, col) == (1, 1),
        "[RK-6050] caret after opening JSON from @id:editor.tabSize ({row}, {col})"
    );
}
#[test]
fn opening_settings_json_beside_itself_activates_the_second_group() {
    let (ws, mut h) = mac("{}");
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    let settings = ws.0.join("User/settings.json");
    assert_eq!(path(&h), settings);
    let original = h.app.active_buffer_id();
    run(&mut h, CommandId::SPLIT_EDITOR);
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    assert_eq!(path(&h), settings);
    assert_eq!(h.app.active_buffer_id(), original);
}
#[test]
#[ignore = "explicit difference suite"]
fn splitting_settings_json_retains_the_defaults_resource_in_both_views() {
    let (ws, mut h) =
        mac(r#"{"workbench.settings.useSplitJSON":true,"workbench.editor.useModal":"off"}"#);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    assert_eq!(path(&h), ws.0.join("User/settings.json"));
    let initial = contains_defaults(&h);
    run(&mut h, CommandId::SPLIT_EDITOR);
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    assert_eq!(path(&h), ws.0.join("User/settings.json"));
    let copied = contains_defaults(&h);
    assert!(
        initial && copied,
        "[RK-6051] defaultsettings/settings.json present at open and after split ({initial}, {copied})"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn switching_to_split_json_with_a_custom_association_opens_the_file() {
    let (ws, mut h) = mac(r#"{"workbench.settings.useSplitJSON":true}"#);
    extension(
        &ws,
        "port.settings-test",
        json!({"customEditors":[{
            "viewType":"port.settings-test","displayName":"Fixture JSON","selector":[{"filenamePattern":"settings.json"}],"priority":"default"
        }]}),
    );
    refresh(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS);
    h.app.dock_settings_editor_to_tab();
    h.frame();
    h.settle();
    let old = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(old.kind, TabKind::SettingsEditor);
    let old = old.id;
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    let current = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_ne!(current.id, old);
    assert_eq!(current.kind, TabKind::Text);
    assert_eq!(path(&h), ws.0.join("User/settings.json"));
    assert!(
        contains_defaults(&h),
        "[RK-6052] JSON switch opened the user file without the default settings side"
    );
}
