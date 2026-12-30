use super::*;
use cpui_test::Setup;
use rscode_workspace::Platform;

fn replay_app() -> Harness<desktop::ReplayApp> {
    let app = desktop::ReplayApp {
        workbench: WorkbenchApp::with_platform(vec![], Platform::MacOs),
        clipboard: "fixture-only".into(),
        wheel_point: None,
        wheel_clip: None,
    };
    Harness::with(Setup::new().size(1024, 768), app)
}

#[test]
fn replay_tracks_the_input_menu_until_escape() {
    let mut h = replay_app();
    h.settle();
    h.shortcut(Shortcut::parse("cmd-p").unwrap());
    h.settle();
    let point = h.all(Role::TextInput).into_iter().max_by_key(|e| e.rect().w as i32).unwrap().center();
    h.secondary_click_at(point);
    h.settle();
    assert!(menu_open(&h));
    let mut data = json!({});
    desktop::record_input_menu(&h, &mut data);
    assert_eq!(data["items"], json!(["Cut", "Copy", "Paste", "Select All"]));
    assert_eq!(data["menuRows"][0]["disabled"], true);
    assert_eq!(data["menuRows"][2]["disabled"], false);
    h.key(Key::Escape);
    h.settle();
    let mut after = json!({});
    desktop::record_input_menu(&h, &mut after);
    assert!(after.get("menu").is_none());
    assert!(!menu_open(&h));
    assert!(h.app.workbench.quick_input_open);
}

#[test]
fn replay_clipboard_stays_local_across_frames() {
    let mut h = replay_app();
    for _ in 0..2 {
        assert_eq!(h.frame().clipboard.as_deref(), Some("fixture-only"));
    }
    h.app.clipboard.clear();
    assert_eq!(h.frame().clipboard.as_deref(), Some(""));
}

#[test]
fn wheel_translation_depends_only_on_input_not_observed_scrolling() {
    let mut step: Step = serde_json::from_value(json!({"seq":1, "op":"scroll","point":[0,0],
            "wait":100,"phase":"scroll","key":"180","wheel":{"wheelDeltaY":-240,"deltaY":180}}))
    .unwrap();
    assert_eq!(step.logical_scroll().unwrap(), 100.);
    step.wheel = None;
    assert_eq!(step.logical_scroll().unwrap(), 180.);
}

#[test]
fn chords_and_local_change_are_bounded() {
    for s in [
        "Meta+Backslash",
        "Control+Backquote",
        "Meta+Shift+d",
        "Shift+ArrowRight",
        "ArrowLeft",
        "Meta+,",
        "Alt+Meta+[",
        "Meta+Shift+;",
        "Shift+Alt+F12",
        "Option+ArrowLeft",
        "Control+Space",
        "Escape",
        "Enter",
    ] {
        assert!(shortcut(s).is_ok(), "{s}");
    }
    let black = vec![0; 1280 * 800 * 4];
    let mut next = black.clone();
    next[0] = 200;
    assert_eq!(changed(&black, &next, [0, 0], [1280, 800]), 1);
    assert_eq!(changed(&black, &next, [1279, 799], [1280, 800]), 0);
}

#[test]
fn launch_is_bounded_and_confined_to_the_workspace() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths = |s: &str| launch_paths(base, Some(vec![s.into()]));
    assert!(paths("Cargo.toml").unwrap()[0].is_file());
    assert!(paths("../rscode-core/Cargo.toml").is_err());
    assert!(paths(env!("CARGO_MANIFEST_DIR")).is_err());
    assert!(launch_paths(base, Some(vec![])).unwrap().is_empty());
    assert!(desktop::check_size([1024, 768]).is_ok());
    assert!(desktop::check_size([0, 768]).is_err());
    assert!(desktop::check_size([8192, 8192]).is_err());
}

#[test]
fn each_window_uses_its_own_pre_resize_viewport() {
    let mut input = json!({
        "viewport":[1024,768],"startupViewport":[1300,850],
        "events":[{"seq":0,"op":"restart","point":[0,0],"key":"","phase":"","wait":0,
                   "startupViewport":[1100,800]}]
    });
    let plan: Plan = serde_json::from_value(input.clone()).unwrap();
    assert_eq!(plan.initial_size, Some([1300, 850]));
    assert_eq!(plan.events[0].startup_viewport, Some([1100, 800]));
    input["initialSize"] = json!([800, 600]);
    assert!(serde_json::from_value::<Plan>(input.clone()).is_err());
    input.as_object_mut().unwrap().remove("startupViewport");
    assert_eq!(
        serde_json::from_value::<Plan>(input).unwrap().initial_size,
        Some([800, 600])
    );
}

#[test]
fn scale_changes_the_target_without_changing_logical_coordinates() {
    let viewport = [1024, 768];
    assert_eq!(physical_size(viewport, 1).unwrap(), viewport);
    assert_eq!(physical_size(viewport, 2).unwrap(), [2048, 1536]);
    assert!(physical_size(viewport, 0).is_err());
    assert!(physical_size(viewport, u32::MAX).is_err());
    assert!(physical_size([4096, 4096], 2).is_err());
}

#[test]
fn opening_a_window_is_visible_on_the_request_frame_only() {
    struct Editor(bool);
    impl cpui::App for Editor {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            if std::mem::take(&mut self.0) {
                ui.open_window(cpui::Window::named("editor"), cpui::Options::new("Editor"));
            }
        }
    }
    let mut h = Harness::new(Editor(false));
    h.app.0 = true;
    let output = h.shortcut(shortcut("Meta+Shift+n").unwrap());
    assert_eq!(output.open_windows.len(), 1);
    assert_eq!(output.open_windows[0].0, cpui::Window::named("editor"));
    assert!(h.frame().open_windows.is_empty());
}
