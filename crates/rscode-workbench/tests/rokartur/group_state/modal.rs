use super::support::{Desktop, Fixture, desktop, fixture, icon, shortcut, wait_for};
use super::tab_fixture::{grid, names, open, run};
use super::{active, click, configure, labels};
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{TabKind, WorkbenchApp, preferences_modal::preferences_modal_rect};
use rscode_workspace::{CommandId, Platform};
use std::fs;

fn preferences(json: &str) -> (Fixture, Desktop) {
    let ws = fixture();
    let folder = ws.0.join("folder");
    fs::create_dir_all(folder.join(".vscode")).unwrap();
    fs::write(folder.join(".vscode/settings.json"), "{}").unwrap();
    fs::write(folder.join("a.txt"), "one\ntwo").unwrap();
    fs::write(folder.join("b.txt"), "one\nTWO").unwrap();
    let user = ws.0.join("User");
    fs::create_dir(&user).unwrap();
    let settings = user.join("settings.json");
    fs::write(&settings, json).unwrap();
    let mut h = desktop(WorkbenchApp::with_platform_and_settings(
        vec![folder],
        Platform::MacOs,
        Some(settings),
    ));
    h.resize(1280., 800.);
    h.settle();
    (ws, h)
}
fn header(maximized: bool) -> Rect {
    let mut rect = preferences_modal_rect(1280., 800., maximized);
    rect.h = 34.;
    rect
}
fn json_path(h: &Desktop, ws: &Fixture, file: &str) {
    assert_eq!(active(h).rel_path, ws.0.join("User").join(file));
    assert_eq!(active(h).kind, TabKind::Text);
}
fn keybindings(h: &mut Desktop) {
    run(h, CommandId::OPEN_GLOBAL_KEYBINDINGS);
    assert!(h.app.keybindings_editor.modal_open);
    assert!(
        labels(h, header(false))
            .iter()
            .any(|s| s == "Keyboard Shortcuts")
    );
}
fn settings(h: &mut Desktop) {
    run(h, CommandId::OPEN_SETTINGS);
    assert!(h.app.settings_editor.modal_open);
    assert!(labels(h, header(false)).iter().any(|s| s == "Settings"));
}
#[test]
fn keybindings_json_opens_the_configured_user_file() {
    let (ws, mut h) = preferences("{}");
    open(&mut h, "a.txt", false);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    json_path(&h, &ws, "keybindings.json");
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
}
#[test]
fn keybindings_json_leaves_the_main_group_unchanged() {
    let (ws, mut h) = preferences("{}");
    open(&mut h, "a.txt", false);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    json_path(&h, &ws, "keybindings.json");
    let actual = (h.app.preferences_modal_open(), grid(&h));
    assert!(
        actual == (true, (vec![vec!["a.txt"]], 0)),
        "[RK-3000] keybindings JSON modal and main groups {actual:?}"
    );
}
#[test]
fn escape_from_keybindings_json_restores_the_main_file() {
    let (ws, mut h) = preferences("{}");
    open(&mut h, "a.txt", false);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    json_path(&h, &ws, "keybindings.json");
    h.key(Key::Escape);
    h.settle();
    let actual = (
        h.app.preferences_modal_open(),
        active(&h).title.as_str(),
        grid(&h),
    );
    assert!(
        actual == (false, "a.txt", (vec![vec!["a.txt"]], 0)),
        "[RK-3001] Escape from keybindings.json left {actual:?}"
    );
}
const OFF: &str = r#"{"workbench.editor.useModal":"off"}"#;
#[test]
fn modal_off_keeps_keybindings_json_in_the_active_group() {
    let (ws, mut h) = preferences(OFF);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    json_path(&h, &ws, "keybindings.json");
    assert!(!h.app.preferences_modal_open());
    assert_eq!(grid(&h), (vec![vec!["keybindings.json"]], 0));
}
#[test]
fn modal_off_preference_tabs_join_the_active_group() {
    let (_ws, mut h) = preferences(OFF);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    run(&mut h, CommandId::OPEN_SETTINGS);
    run(&mut h, CommandId::OPEN_GLOBAL_KEYBINDINGS);
    let actual = (h.app.preferences_modal_open(), names(&h));
    assert!(
        actual
            == (
                false,
                vec!["keybindings.json", "Settings", "Keyboard Shortcuts"]
            ),
        "[RK-3002] modal off preferences {actual:?}"
    );
}
#[test]
fn saving_settings_has_no_error_notification() {
    let (_ws, mut h) = preferences("{}");
    settings(&mut h);
    assert!(h.app.notifications.items.is_empty());
    run(&mut h, CommandId::SAVE);
    assert!(h.app.notifications.items.is_empty());
    assert!(h.app.settings_editor.modal_open);
}
#[test]
#[ignore = "explicit difference suite"]
fn default_keyboard_shortcuts_open_beside_the_user_file() {
    let (ws, mut h) = preferences(r#"{"workbench.settings.openDefaultKeybindings":true}"#);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    json_path(&h, &ws, "keybindings.json");
    assert!(!h.app.preferences_modal_open());
    let actual = grid(&h);
    assert!(
        actual.0.len() == 2 && actual.1 == 1,
        "[RK-3003] default and editable keybinding groups {actual:?}"
    );
    let groups = &h.app.editor_groups;
    assert_eq!(
        groups
            .root
            .find_group(groups.leaf_ids()[0])
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path,
        std::path::Path::new("//defaultsettings/keybindings.json")
    );
}
#[test]
fn keyboard_shortcuts_header_opens_user_json() {
    let (ws, mut h) = preferences("{}");
    keybindings(&mut h);
    click(&mut h, header(false), &icon("go-to-file"));
    wait_for(&mut h, |app| {
        app.editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .is_some_and(|t| t.title == "keybindings.json")
    });
    json_path(&h, &ws, "keybindings.json");
}
#[test]
fn settings_json_activates_the_requested_file() {
    let (ws, mut h) = preferences("{}");
    settings(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    json_path(&h, &ws, "settings.json");
}
#[test]
fn settings_json_replaces_the_settings_list_in_the_modal() {
    let (ws, mut h) = preferences("{}");
    settings(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    json_path(&h, &ws, "settings.json");
    // names() follows the foreground editor. Inspect the split tree independently.
    assert_eq!(names(&h), ["settings.json"]);
    let actual = (
        h.app.preferences_modal_open(),
        h.app.settings_editor.modal_open,
        grid(&h),
    );
    assert!(
        actual == (true, false, (vec![vec![]], 0)),
        "[RK-3005] settings list and main tabs after opening JSON {actual:?}"
    );
}
#[test]
fn closing_settings_json_returns_input_to_settings_search() {
    let (ws, mut h) = preferences("{}");
    settings(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    json_path(&h, &ws, "settings.json");
    shortcut(&mut h, "cmd-w");
    h.type_text("font");
    h.settle();
    let actual = (
        h.app.settings_editor.modal_open,
        h.app.settings_editor.query.as_str(),
        names(&h),
    );
    assert!(
        actual == (true, "font", vec![]),
        "[RK-3006] Settings after closing JSON and typing font {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_modal_wheel_scrolls_only_the_list() {
    let (ws, mut h) = preferences("{}");
    let text: String = (0..400).map(|i| format!("line {i}\n")).collect();
    fs::write(ws.0.join("folder/a.txt"), text).unwrap();
    open(&mut h, "a.txt", false);
    settings(&mut h);
    let list = Rect::new(392., 230., 700., 410.);
    let row = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .filter(|e| list.contains(e.center().0, e.center().1))
            .map(|e| (e.name().unwrap_or_default().to_owned(), e.rect().y))
            .collect::<Vec<_>>()
    };
    let before = row(&h);
    assert!(!before.is_empty());
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, 0.);
    let over_list = (header(false).x + 200. + 100., 450.);
    h.move_to(over_list);
    h.frame();
    h.scroll_at(over_list, 0., -60.);
    h.frame();
    h.settle();
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, 0.);
    let after = row(&h);
    let moved = before
        .iter()
        .any(|(s, y)| s.len() > 5 && after.iter().any(|(s2, y2)| s == s2 && *y2 < *y));
    assert!(
        moved,
        "[RK-3007] wheel did not move visible settings rows upward"
    );
}
#[test]
fn maximized_settings_header_preserves_modal_on_json_click() {
    let (ws, mut h) = preferences("{}");
    settings(&mut h);
    click(&mut h, header(false), &icon("screen-full"));
    assert!(h.app.settings_editor.modal_maximized);
    click(&mut h, header(true), &icon("go-to-file"));
    wait_for(&mut h, |app| {
        app.editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .is_some_and(|t| t.title == "settings.json")
    });
    json_path(&h, &ws, "settings.json");
    assert!(
        h.app.preferences_modal_open() && labels(&h, header(true)).contains(&icon("link-external")),
        "[RK-3008] maximized Open JSON removed the modal dock action"
    );
}
#[test]
fn docking_settings_then_opening_json_returns_to_the_main_settings_tab() {
    let (ws, mut h) = preferences("{}");
    settings(&mut h);
    click(&mut h, header(false), &icon("link-external"));
    assert!(!h.app.preferences_modal_open());
    assert_eq!(active(&h).kind, TabKind::SettingsEditor);
    let mut strip = h.app.last_layout.editor_rect;
    strip.h = 35.;
    click(&mut h, strip, &icon("go-to-file"));
    wait_for(&mut h, |app| {
        app.editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .is_some_and(|t| t.title == "settings.json")
    });
    json_path(&h, &ws, "settings.json");
    assert_eq!(grid(&h), (vec![vec!["Settings", "settings.json"]], 0));
    assert_eq!(h.app.editor_groups.active_group().unwrap().active_tab, 1);
    assert!(!h.app.preferences_modal_open());
    shortcut(&mut h, "cmd-w");
    assert_eq!(active(&h).kind, TabKind::SettingsEditor);
    assert!(!h.app.preferences_modal_open());
}
#[test]
#[ignore = "explicit difference suite"]
fn closing_settings_reveals_the_prior_keyboard_shortcuts_search() {
    let (_ws, mut h) = preferences("{}");
    keybindings(&mut h);
    settings(&mut h);
    shortcut(&mut h, "cmd-w");
    h.type_text("save");
    h.settle();
    let actual = (
        h.app.settings_editor.modal_open,
        h.app.keybindings_editor.modal_open,
        h.app.keybindings_editor.query.as_str(),
    );
    assert!(
        actual == (false, true, "save"),
        "[RK-3009] modal stack after closing settings {actual:?}"
    );
}
const ALL: &str = r#"{"workbench.editor.useModal":"all"}"#;
#[test]
fn modal_all_opens_a_file_outside_of_the_main_grid() {
    let (_ws, mut h) = preferences(ALL);
    open(&mut h, "a.txt", false);
    assert!(h.app.preferences_modal_open());
    assert_eq!(names(&h), ["a.txt"]);
    assert_eq!(grid(&h), (vec![vec![]], 0));
    let id = h.app.active_buffer_id().unwrap();
    open(&mut h, "a.txt", false);
    assert_eq!(h.app.active_buffer_id(), Some(id));
    assert_eq!(grid(&h), (vec![vec![]], 0));
    shortcut(&mut h, "cmd-p");
    assert!(h.app.quick_input_open);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open);
    assert_eq!(h.app.active_buffer_id(), Some(id));
    shortcut(&mut h, "cmd-p");
    h.type_text("b.txt");
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert_eq!(names(&h), ["b.txt"]);
    assert_eq!(grid(&h), (vec![vec![]], 0));
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.preferences_modal_open());
    assert!(h.app.active_buffer_id().is_none());
}
#[test]
#[ignore = "explicit difference suite"]
fn modal_all_keeps_the_main_grid_empty_for_a_diff() {
    let (ws, mut h) = preferences(ALL);
    open(&mut h, "a.txt", false);
    let a = fs::read(ws.0.join("folder/a.txt")).unwrap();
    let b = ws.0.join("folder/b.txt");
    h.app
        .open_local_history_diff_tab(
            &b,
            "comparison",
            "b.txt",
            &fs::read(&b).unwrap(),
            Some(&a),
            Some("a.txt"),
        )
        .unwrap();
    h.settle();
    assert!(h.app.active_diff_tab().is_some());
    let main_tabs = grid(&h).0.into_iter().flatten().collect::<Vec<_>>();
    let actual = (h.app.preferences_modal_open(), main_tabs);
    assert!(
        actual.0 && actual.1.is_empty(),
        "[RK-3011] modal all diff routing {actual:?}"
    );
}
#[test]
fn modal_reveal_if_open_returns_to_the_original_group() {
    let (_ws, mut h) = preferences("{}");
    open(&mut h, "a.txt", false);
    let original = h.app.active_buffer_id().unwrap();
    configure(
        &mut h,
        r#"{"workbench.editor.useModal":"all","workbench.editor.revealIfOpen":true}"#,
    );
    open(&mut h, "b.txt", false);
    open(&mut h, "a.txt", false);
    assert_eq!(h.app.active_buffer_id(), Some(original));
    assert_eq!(active(&h).title, "a.txt");
    assert_eq!(grid(&h).1, 0);
    assert!(!h.app.preferences_modal_open());
}
