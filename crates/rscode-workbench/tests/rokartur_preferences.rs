//! Headless settings, appearance and keyboard shortcut assertions.
#[path = "rokartur/pref_keyboard.rs"]
mod keyboard;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/preferences_modal.rs"]
mod modal_controls;

use cpui::Key;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::time::Duration;
use support::{Desktop, Fixture, desktop, fixture, shortcut};

fn preferences(json: &str) -> (Fixture, Desktop) {
    let ws = fixture();
    let root = ws.0.join("workspace");
    std::fs::create_dir(&root).unwrap();
    let user = ws.0.join("User");
    std::fs::create_dir(&user).unwrap();
    let settings = user.join("settings.json");
    if !json.is_empty() {
        std::fs::write(&settings, json).unwrap();
    }
    let mut h = desktop(WorkbenchApp::with_platform_and_settings(
        vec![root],
        Platform::MacOs,
        Some(settings),
    ));
    h.resize(1280., 800.);
    h.settle();
    (ws, h)
}
fn run(h: &mut Desktop, command: CommandId) {
    h.app.execute_command(command);
    h.settle();
}
fn type_filter(h: &mut Desktop, query: &str) {
    h.type_text(query);
    h.advance(Duration::from_millis(500));
    h.frame();
    h.settle();
}
fn settings(query: &str) -> (Fixture, Desktop) {
    let (ws, mut h) = preferences("{}");
    run(&mut h, CommandId::OPEN_SETTINGS);
    assert!(h.app.settings_editor.modal_open);
    if !query.is_empty() {
        type_filter(&mut h, query);
    }
    assert_eq!(h.app.settings_editor.query, query);
    (ws, h)
}
#[test]
fn search_trigger_keeps_the_prefix() {
    let (_ws, mut h) = settings("font ");
    type_filter(&mut h, "@");
    assert_eq!(h.app.settings_editor.query, "font @");
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_suggestion_replaces_the_trigger() {
    let (_ws, mut h) = settings("font ");
    type_filter(&mut h, "@");
    h.key(Key::Down);
    h.key(Key::Enter);
    h.settle();
    let actual = &h.app.settings_editor.query;
    assert!(
        actual == "font @feature:chat ",
        "[RK-1001] expected second feature suggestion, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn terminal_settings_command_opens_filtered_settings() {
    let (_ws, mut h) = preferences(r#"{"workbench.settings.editor":"json"}"#);
    run(&mut h, CommandId("workbench.action.terminal.openSettings"));
    let actual = (
        h.app.settings_editor.modal_open,
        h.app.settings_editor.query.as_str(),
    );
    assert!(
        actual == (true, "@feature:terminal"),
        "[RK-1002] expected terminal settings UI, got {actual:?}"
    );
}
#[test]
fn clicking_cursor_style_applies_the_enum_and_closes_the_list() {
    let (_ws, mut h) = settings("cursorStyle");
    let row = h
        .app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.cursorStyle")
        .unwrap();
    assert!(row.is_interactive());
    h.click(Role::Label, "line");
    h.settle();
    let block = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some("block"))
        .min_by(|a, b| a.rect().y.total_cmp(&b.rect().y))
        .unwrap();
    h.click_at(block.center());
    h.settle();
    support::wait_for(&mut h, |app| {
        app.settings_editor
            .user_raw
            .contains_key("editor.cursorStyle")
    });
    assert!(h.find(Role::Label, "line").is_none());
    assert_eq!(
        h.app
            .settings_editor
            .user_raw
            .get("editor.cursorStyle")
            .and_then(serde_json::Value::as_str),
        Some("block")
    );
}
fn edit_value(h: &mut Desktop, query: &str, value: &str) {
    assert_eq!(h.app.settings_editor.query, query);
    let input = h
        .all(Role::TextInput)
        .into_iter()
        .filter(|e| e.center().1 < 690.)
        .max_by(|a, b| a.rect().y.total_cmp(&b.rect().y))
        .unwrap();
    let initial = h.focused().map(|e| e.rect());
    assert_ne!(
        initial,
        Some(input.rect()),
        "value input must be distinct from search"
    );
    h.click_at(input.center());
    h.settle();
    assert_eq!(h.focused().map(|e| e.rect()), Some(input.rect()));
    h.shortcut(cpui::Shortcut::command('a'));
    h.settle();
    h.type_text(value);
    h.settle();
    assert_eq!(h.app.settings_editor.query, query);
}
#[test]
#[ignore = "explicit difference suite"]
fn typing_font_family_writes_the_selected_setting() {
    let (_ws, mut h) = settings("editor.fontFamily");
    assert!(
        h.all(Role::TextInput)
            .iter()
            .any(|e| e.center().1 > 200. && e.center().1 < 690.),
        "[RK-1015] editor.fontFamily has no editable input"
    );
    edit_value(&mut h, "editor.fontFamily", "JetBrains Mono");
    h.key(Key::Enter);
    h.settle();
    assert_eq!(
        h.app
            .settings_editor
            .user_raw
            .get("editor.fontFamily")
            .and_then(serde_json::Value::as_str),
        Some("JetBrains Mono")
    );
}
fn invalid_tab_size(value: &str) -> String {
    let (_ws, mut h) = settings("editor.tabSize");
    edit_value(&mut h, "editor.tabSize", value);
    h.key(Key::Enter);
    h.settle();
    assert!(
        !h.app
            .settings_editor
            .user_raw
            .contains_key("editor.tabSize")
    );
    let row = h
        .app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .unwrap();
    match &row.widget {
        rscode_workbench::settings_editor::RowWidgetState::Int { error, .. } => {
            error.clone().expect("validation error")
        }
        _ => panic!("not an integer input"),
    }
}
#[test]
fn fractional_tab_size_is_rejected() {
    assert!(!invalid_tab_size("1.5").is_empty());
}
#[test]
#[ignore = "explicit difference suite"]
fn fractional_tab_size_reports_the_integer_error() {
    let actual = invalid_tab_size("1.5");
    assert!(
        actual == "Value must be an integer.",
        "[RK-1016] invalid integer message {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn zero_tab_size_reports_the_minimum() {
    let actual = invalid_tab_size("0");
    assert!(
        actual == "Value must be greater than or equal to 1.",
        "[RK-1017] minimum value message {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn default_keybindings_command_opens_the_default_bindings() {
    let (_ws, mut h) = preferences("{}");
    run(
        &mut h,
        CommandId("workbench.action.openDefaultKeybindingsFile"),
    );
    let title = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .map(|t| t.title.as_str());
    assert!(
        title == Some("Default Keybindings"),
        "[RK-1020] expected Default Keybindings, got {title:?}"
    );
    let doc = h.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        doc.starts_with(
            "// Override key bindings by placing them into your key bindings file.\n[\n"
        )
    );
    assert!(doc.contains("// - workbench.action.openRawDefaultSettings"));
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_json_without_folder_reports_the_prerequisite() {
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    app.editor_groups.active_group_mut().unwrap().tabs.clear();
    let mut h = desktop(app);
    assert!(h.app.active_buffer_entry().is_none());
    assert!(h.app.workspace_index.is_none());
    run(&mut h, CommandId::OPEN_WORKSPACE_SETTINGS_JSON);
    assert!(h.app.active_buffer_entry().is_none());
    let messages: Vec<_> = h
        .app
        .notifications
        .items
        .iter()
        .map(|m| m.message.as_str())
        .collect();
    assert!(
        messages == ["Open a folder or workspace first to create workspace or folder settings."],
        "[RK-1021] missing workspace notification, got {messages:?}"
    );
}
#[test]
fn split_json_keeps_the_user_file_primary() {
    let (ws, mut h) = preferences(r#"{"workbench.settings.useSplitJSON":true}"#);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    assert_eq!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path,
        ws.0.join("User/settings.json")
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn switching_to_json_reveals_the_filtered_key() {
    let (_ws, mut h) = preferences("{\n  \"editor.fontSize\": 16\n}");
    run(&mut h, CommandId::OPEN_SETTINGS);
    type_filter(&mut h, "@modified editor.fontSize");
    assert_eq!(h.app.settings_editor.rows.len(), 1);
    assert_eq!(h.app.settings_editor.rows[0].key, "editor.fontSize");
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    let line = buf.rope().char_to_line(buf.selections().primary().head);
    let actual = buf.rope().line(line).to_string();
    assert!(
        actual.trim() == "\"editor.fontSize\": 16",
        "[RK-1022] expected the editor.fontSize line, got {actual:?}"
    );
}

#[path = "rokartur/pref_settings.rs"]
mod settings_ui;
#[path = "rokartur/pref_theme.rs"]
mod theme;
