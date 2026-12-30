use super::{CommandId, Desktop, Fixture, Key, Platform, preferences, run, shortcut, type_filter};
use rscode_workbench::keybindings_editor::KeybindingsEditorAction;
use rscode_workspace::KeyChord;

const CLEAR: CommandId = CommandId("workbench.action.clearCommandHistory");
fn open(h: &mut Desktop) {
    shortcut(h, "cmd-k");
    shortcut(h, "cmd-s");
    assert!(h.app.keybindings_editor.modal_open);
}
fn keyboard() -> (Fixture, Desktop) {
    let (ws, mut h) = preferences("{}");
    open(&mut h);
    (ws, h)
}
fn record(h: &mut Desktop) {
    h.app
        .apply_keybindings_editor_action(KeybindingsEditorAction::StartRecord(CLEAR, None));
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_some());
}
fn chord(h: &Desktop) -> Option<KeyChord> {
    h.app
        .keybindings_editor
        .recording
        .as_ref()
        .unwrap()
        .current_chord()
}
fn expected(keys: &str) -> Option<KeyChord> {
    Some(KeyChord::parse_for_platform(keys, Platform::MacOs).unwrap())
}
#[test]
fn recording_a_third_chord_starts_over() {
    let (_ws, mut h) = keyboard();
    record(&mut h);
    for key in ["cmd-k", "cmd-s", "cmd-j"] {
        shortcut(&mut h, key);
    }
    let actual = chord(&h);
    assert!(
        actual == expected("cmd+j"),
        "[RK-1003] expected only Cmd+J, got {actual:?}"
    );
}
#[test]
fn shortcut_modal_accepts_a_filter_and_cmd_down() {
    let (_ws, mut h) = keyboard();
    assert!(h.app.keybindings_editor.rows.len() > 100);
    type_filter(&mut h, "copy");
    assert_eq!(h.app.keybindings_editor.query, "copy");
    shortcut(&mut h, "cmd-down");
    assert!(h.app.keybindings_editor.modal_open);
}
#[test]
#[ignore = "explicit difference suite"]
fn enter_after_cmd_down_opens_the_recorder() {
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "copy");
    shortcut(&mut h, "cmd-down");
    h.key(Key::Enter);
    h.settle();
    assert!(
        h.app.keybindings_editor.recording.is_some(),
        "[RK-1004] Enter did not open Define Keybinding"
    );
}
#[test]
fn plain_text_search_for_clear_command_history() {
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "clear command history");
    let actual: Vec<_> = h
        .app
        .keybindings_editor
        .rows
        .iter()
        .map(|r| r.command.0)
        .collect();
    assert!(
        actual == [CLEAR.0],
        "[RK-1005] expected only clear command history, got {actual:?}"
    );
}
#[test]
fn escape_in_filtered_shortcuts_closes_the_modal() {
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "clear command history");
    h.key(Key::Escape);
    h.settle();
    assert!(
        !h.app.keybindings_editor.modal_open,
        "[RK-1006] shortcut modal stayed open after Escape"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn reopening_shortcuts_clears_the_previous_search() {
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "copy");
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.keybindings_editor.modal_open);
    open(&mut h);
    let actual = &h.app.keybindings_editor.query;
    assert!(
        actual.is_empty(),
        "[RK-1007] shortcut search persisted as {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn exact_command_filter_selects_the_first_row() {
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "@command:workbench.action.clearCommandHistory");
    let state = &h.app.keybindings_editor;
    let actual = (
        state.rows.first().map(|r| r.command.0),
        state.selected_row,
        state.has_selection,
    );
    assert!(
        actual == (Some(CLEAR.0), 0, true),
        "[RK-1008] expected selected first command, got {actual:?}"
    );
}
#[test]
fn entering_a_two_step_binding_updates_the_user_file() {
    let (ws, mut h) = keyboard();
    record(&mut h);
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-j");
    assert_eq!(chord(&h), expected("cmd+k cmd+j"));
    h.key(Key::Enter);
    h.settle();
    let file = h.app.keybindings_file_path().unwrap();
    assert!(file.starts_with(&ws.0));
    super::support::wait_for(&mut h, |_| file.exists());
    let written = std::fs::read_to_string(file).unwrap();
    let json: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert!(
        json.as_array()
            .unwrap()
            .iter()
            .any(|v| v["command"] == CLEAR.0 && v["key"] == "cmd+k cmd+j"),
        "[RK-1009] unexpected binding {written:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn shortcut_modal_blocks_the_palette_key() {
    let (_ws, mut h) = keyboard();
    shortcut(&mut h, "cmd-shift-p");
    assert!(
        !h.app.quick_input_open,
        "[RK-1010] command palette shortcut escaped the modal"
    );
}
#[test]
fn show_commands_action_runs_above_the_shortcut_modal() {
    let (_ws, mut h) = keyboard();
    run(&mut h, CommandId::SHOW_COMMANDS);
    let actual = (h.app.quick_input_open, h.app.keybindings_editor.modal_open);
    assert!(
        actual == (true, true),
        "[RK-1011] expected palette above shortcuts, got {actual:?}"
    );
}
#[test]
fn disabling_modal_editors_allows_the_palette_key() {
    let (_ws, mut h) = preferences(r#"{"workbench.editor.useModal":"off"}"#);
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-s");
    shortcut(&mut h, "cmd-shift-p");
    assert!(
        h.app.quick_input_open,
        "[RK-1012] palette shortcut blocked with useModal off"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn shortcut_table_type_navigation_follows_the_prefix() {
    let (_ws, mut h) = keyboard();
    run(&mut h, CommandId("keybindings.editor.focusKeybindings"));
    let mut found = Vec::new();
    for key in ["t", "o"] {
        h.type_text(key);
        h.settle();
        let state = &h.app.keybindings_editor;
        found.push(
            state
                .rows
                .get(state.selected_row)
                .map(|r| r.title.to_lowercase()),
        );
    }
    assert!(
        found[0].as_deref().is_some_and(|v| v.starts_with('t'))
            && found[1].as_deref().is_some_and(|v| v.starts_with("to"))
            && h.app.keybindings_editor.query.is_empty(),
        "[RK-1013] expected table type navigation, search became {:?}",
        h.app.keybindings_editor.query
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn shortcuts_search_for_cmd_f19_excludes_ctrl() {
    let (_ws, mut h) = preferences("{}");
    h.app.apply_user_keybindings_jsonc(Some(
        r#"[{"key":"meta+f19","command":"test.meta"},{"key":"ctrl+f19","command":"test.ctrl"}]"#
            .into(),
    ));
    open(&mut h);
    type_filter(&mut h, "cmd f19");
    let actual: Vec<_> = h
        .app
        .keybindings_editor
        .rows
        .iter()
        .map(|r| r.command.0)
        .collect();
    assert!(
        actual == ["test.meta"],
        "[RK-1014] expected only test.meta, got {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn shortcut_table_navigation_updates_the_selected_row() {
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "workbench.action");
    assert!(h.app.keybindings_editor.rows.len() > 2);
    run(&mut h, CommandId("keybindings.editor.focusKeybindings"));
    for key in [Key::Home, Key::Down, Key::Down, Key::Up] {
        h.key(key);
        h.settle();
    }
    let state = &h.app.keybindings_editor;
    let actual = (state.selected_row, state.has_selection);
    assert!(
        actual == (1, true),
        "[RK-1023] expected selected row one, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn resize_column_opens_the_percentage_prompt() {
    let (_ws, mut h) = keyboard();
    run(&mut h, CommandId("keybindings.editor.focusKeybindings"));
    run(&mut h, CommandId("list.resizeColumn"));
    h.type_text("when");
    h.key(Key::Enter);
    h.settle();
    let prompt = "Please enter a width in percentage for the 'When' column.";
    assert!(
        h.app.quick_input_open && h.find(cpui_test::Role::Label, prompt).is_some(),
        "[RK-1024] missing When column percentage prompt"
    );
}
#[test]
fn default_save_shortcut_context_menu() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    let (_ws, mut h) = keyboard();
    type_filter(&mut h, "File: Save");
    let title = h
        .app
        .keybindings_editor
        .rows
        .iter()
        .find(|r| r.command == CommandId::SAVE && r.chord.is_some())
        .unwrap()
        .title
        .clone();
    let row = h
        .find(cpui_test::Role::Label, &title)
        .expect("Save command label");
    h.secondary_click_at(row.center());
    h.settle();
    let actual: Vec<String> = active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item {
                label, disabled, ..
            } => {
                if disabled {
                    format!("({label})")
                } else {
                    label
                }
            }
            VscMenuEntry::Separator => "---".to_string(),
            VscMenuEntry::Submenu { label, .. } => format!("{label} >"),
        })
        .collect();
    assert!(
        actual
            == [
                "Copy",
                "Copy Command ID",
                "Copy Command Title",
                "---",
                "Change Keybinding...",
                "Add Keybinding...",
                "---",
                "Remove Keybinding",
                "(Reset Keybinding)",
                "---",
                "Change When Expression",
                "---",
                "Show Same Keybindings"
            ],
        "[RK-1025] bound Save menu {actual:?}"
    );
}
fn remove_with_dirty_editor() -> (Fixture, Desktop, String) {
    let (ws, mut h) = preferences("{}");
    let file = ws.0.join("User/keybindings.json");
    let content = "// Place your key bindings in this file to override the defaults\n[\n  { \"key\": \"cmd+k cmd+j\", \"command\": \"workbench.action.clearCommandHistory\" }\n]";
    std::fs::write(&file, content).unwrap();
    h.app
        .apply_user_keybindings_jsonc(Some(content.to_string()));
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    h.type_text("x");
    h.settle();
    assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    super::modal_controls::dock_preferences_json(&mut h);
    let draft = h.app.active_buffer_entry().unwrap().buffer.text();
    open(&mut h);
    h.app
        .apply_keybindings_editor_action(KeybindingsEditorAction::RemoveBinding {
            command: CLEAR,
            chord: expected("cmd+k cmd+j").unwrap(),
            source: rscode_workspace::KeybindingSource::User,
        });
    h.settle();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), content);
    let buffer = &h.app.active_buffer_entry().unwrap().buffer;
    assert!(buffer.is_dirty());
    assert_eq!(buffer.text(), draft);
    (ws, h, content.to_owned())
}
#[test]
fn removing_a_binding_from_dirty_json_reports_the_error() {
    use rscode_workbench::notifications::NotificationSeverity;
    let (_ws, h, _) = remove_with_dirty_editor();
    let errors: Vec<_> = h
        .app
        .notifications
        .items
        .iter()
        .filter(|n| n.severity == NotificationSeverity::Error)
        .map(|n| n.message.as_str())
        .collect();
    assert!(
        errors
            == [
                "Unable to write because the keybindings configuration file has unsaved changes. Please save it first and then try again."
            ],
        "[RK-1042] dirty keybinding errors {errors:?}"
    );
}
fn committed_binding() -> (Fixture, Desktop) {
    let (ws, mut h) = keyboard();
    record(&mut h);
    let rev = h.app.keymap_revision();
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-j");
    h.key(Key::Enter);
    h.settle();
    super::support::wait_for(&mut h, |app| app.keymap_revision() != rev);
    let file = ws.0.join("User/keybindings.json");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("cmd+k cmd+j")
    );
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn recorded_chord_appears_in_shortcuts_table() {
    let (_ws, h) = committed_binding();
    let row = h
        .app
        .keybindings_editor
        .rows
        .iter()
        .find(|r| r.command == CLEAR && r.source == rscode_workspace::KeybindingSource::User);
    assert!(
        row.is_some_and(|r| r.chord == expected("cmd+k cmd+j")),
        "[RK-1043] saved binding missing from the shortcut table"
    );
}
fn copy_save(key: &str, when: Option<&str>) -> Option<String> {
    use rscode_workbench::vsc_ui::floating_menu::{
        VscMenuEntry, active_menu_entries, active_menu_rect,
    };
    let (_ws, mut h) = preferences("{}");
    let mut binding = serde_json::json!({"key":key,"command":"workbench.action.files.save"});
    if let Some(condition) = when {
        binding["when"] = condition.into();
    }
    h.app
        .apply_user_keybindings_jsonc(Some(serde_json::json!([binding]).to_string()));
    h.app.open_keybindings_editor();
    h.settle();
    assert!(h.app.keybindings_editor.modal_open);
    type_filter(&mut h, "@source:user");
    let state = &h.app.keybindings_editor;
    let save = state
        .rows
        .iter()
        .find(|row| row.command == CommandId::SAVE && row.chord == expected(key))
        .unwrap();
    assert_eq!(save.raw_when, when.unwrap_or_default());
    let row = h.find(cpui_test::Role::Label, &save.title).unwrap();
    h.secondary_click_at(row.center());
    h.settle();
    let rect = active_menu_rect().unwrap();
    active_menu_entries().iter().find(
        |entry| matches!(entry,VscMenuEntry::Item{label,disabled:false,..} if label=="Copy"),
    )?;
    let item = super::support::label(&h, rect, "Copy");
    h.click_at(super::support::center(item)).clipboard
}
#[test]
fn copy_save_without_when() {
    let actual = copy_save("cmd+k cmd+s", None);
    assert!(
        actual.as_deref()
            == Some(
                "{\n  \"key\": \"cmd+k cmd+s\",\n  \"command\": \"workbench.action.files.save\"\n}"
            ),
        "[RK-1044] copied unconditional binding {actual:?}"
    );
}
#[test]
fn copy_conditional_save() {
    let actual = copy_save("cmd+s", Some("editorFocus"));
    assert!(
        actual
            .as_deref()
            .is_some_and(|s| s.ends_with("\"when\": \"editorFocus\"\n}")),
        "[RK-1045] copied conditional binding {actual:?}"
    );
}
