use super::{Desktop, Duration, Fixture, Key, Role, preferences, shortcut, support::wait_for};
use rscode_workbench::QuickInputMode;

fn picker(h: &mut Desktop) {
    shortcut(h, "cmd-k");
    shortcut(h, "cmd-t");
    assert!(h.app.quick_input_open);
    assert_eq!(h.app.quick_input_mode, QuickInputMode::ThemePicker);
}
fn fresh() -> (Fixture, Desktop) {
    let (ws, mut h) = preferences("");
    assert_eq!(h.app.committed_theme_id, "dark-2026");
    picker(&mut h);
    (ws, h)
}
// The initial picker focus is covered by RK-202. Start these checks on the
// committed row to isolate the change caused by a single ArrowDown.
fn focus_committed(h: &mut Desktop) {
    let selected = h
        .app
        .quick_input_items()
        .iter()
        .position(|item| item.detail == h.app.committed_theme_id)
        .unwrap();
    let delta = selected as isize - h.app.quick_input_selected as isize;
    for _ in 0..delta.unsigned_abs() {
        h.key(if delta < 0 { Key::Up } else { Key::Down });
        h.settle();
    }
    h.advance(Duration::from_millis(250));
    h.frame();
    assert_eq!(h.app.quick_input_selected, selected);
    assert_eq!(h.app.active_theme_id, "dark-2026");
}
#[test]
#[ignore = "explicit difference suite"]
fn theme_picker_explains_automatic_scheme_detection() {
    let (_ws, h) = fresh();
    let labels = h.all(Role::Label);
    let hint = labels
        .iter()
        .filter_map(|e| e.name())
        .find(|s| s.starts_with("Select Color Theme"));
    assert!(
        hint == Some("Select Color Theme (detect system color mode disabled)"),
        "[RK-1034] theme picker placeholder {hint:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn theme_picker_includes_all_bundled_colors_in_order() {
    let (_ws, h) = fresh();
    let names: Vec<_> = h
        .app
        .quick_input_items()
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert!(
        names
            == [
                "Light 2026",
                "Light (Visual Studio)",
                "Light Modern",
                "Light+",
                "Quiet Light",
                "Solarized Light",
                "Dark 2026",
                "Abyss",
                "Dark (Visual Studio)",
                "Dark Modern",
                "Dark+",
                "Kimbie Dark",
                "Monokai",
                "Monokai Dimmed",
                "Red",
                "Solarized Dark",
                "Tomorrow Night Blue",
                "Dark High Contrast",
                "Light High Contrast"
            ],
        "[RK-1035] bundled theme order {names:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn theme_preview_waits_two_hundred_ms() {
    let (_ws, mut h) = fresh();
    focus_committed(&mut h);
    h.key(Key::Down);
    h.advance(Duration::from_millis(199));
    h.frame();
    let id = &h.app.active_theme_id;
    assert!(
        id == "dark-2026",
        "[RK-1036] active theme at 199ms was {id}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn next_theme_is_abyss_at_two_hundred_ms() {
    let (_ws, mut h) = fresh();
    focus_committed(&mut h);
    h.key(Key::Down);
    h.advance(Duration::from_millis(200));
    h.frame();
    let id = &h.app.active_theme_id;
    assert!(
        id.eq_ignore_ascii_case("Abyss"),
        "[RK-1037] active theme at 200ms was {id}"
    );
}
#[test]
fn cancelling_a_preview_never_creates_user_settings() {
    let (ws, mut h) = fresh();
    let path = ws.0.join("User/settings.json");
    focus_committed(&mut h);
    h.key(Key::Down);
    h.advance(Duration::from_millis(200));
    h.frame();
    h.settle();
    assert_ne!(h.app.active_theme_id, h.app.committed_theme_id);
    assert!(!path.exists());
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open);
    assert_eq!(h.app.active_theme_id, "dark-2026");
    assert!(!path.exists());
}
#[test]
#[ignore = "explicit difference suite"]
fn accepting_quiet_light_writes_only_its_setting() {
    let (ws, mut h) = fresh();
    h.type_text("quiet");
    h.settle();
    assert_eq!(h.app.quick_input_query, "quiet");
    h.key(Key::Enter);
    h.settle();
    let actual = (h.app.active_theme_id.as_str(), h.app.quick_input_open);
    assert!(
        actual == ("Quiet Light", false),
        "[RK-1038] accepting quiet left theme and picker {actual:?}"
    );
    let path = ws.0.join("User/settings.json");
    wait_for(&mut h, |_| path.exists());
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        written,
        serde_json::json!({"workbench.colorTheme":"Quiet Light"})
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn accepting_default_theme_removes_the_override() {
    let (ws, mut h) = preferences(r#"{"workbench.colorTheme":"light-modern"}"#);
    assert_eq!(h.app.committed_theme_id, "light-modern");
    picker(&mut h);
    h.type_text("dark 2026");
    h.settle();
    h.key(Key::Enter);
    h.settle();
    assert!(!h.app.quick_input_open);
    assert_eq!(h.app.active_theme_id, "dark-2026");
    wait_for(&mut h, |app| {
        app.resolved_settings().workbench_color_theme() == "dark-2026"
    });
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(ws.0.join("User/settings.json")).unwrap()).unwrap();
    assert!(
        written == serde_json::json!({}),
        "[RK-1039] default theme wrote {written}"
    );
}
#[test]
fn unresolved_theme_accept_preserves_preview_and_revert_colors() {
    let (_ws, mut h) = preferences(r#"{"workbench.colorTheme":"light-modern"}"#);
    let accepted = h.app.colors.editor_bg;
    assert_eq!(h.app.committed_theme_id, "light-modern");
    assert!(h.app.preview_theme("dark-2026"));
    h.settle();
    let preview = h.app.colors.editor_bg;
    assert_ne!(accepted, preview);
    assert!(!h.app.commit_theme("Broken Theme"));
    h.settle();
    assert_eq!(h.app.active_theme_id, "dark-2026");
    assert_eq!(h.app.committed_theme_id, "light-modern");
    assert_eq!(h.app.colors.editor_bg, preview);
    h.app.revert_theme_preview();
    h.settle();
    assert_eq!(h.app.active_theme_id, "light-modern");
    assert_eq!(h.app.colors.editor_bg, accepted);
}
