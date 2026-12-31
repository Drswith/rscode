//! macOS input paths across real workspace views, overlays and layout changes.
use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    ActivityView, PanelTab, WorkbenchApp, quick_input::QuickInputMode,
    vsc_ui::floating_menu::active_menu_rect,
};
use rscode_workspace::Platform;
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Desktop = Harness<WorkbenchApp>;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait(h: &mut Desktop, description: &str, ready: impl Fn(&Desktop) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        h.frame();
        if ready(h) {
            return;
        }
        assert!(Instant::now() < deadline, "waiting for {description}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn workspace() -> (Folder, Desktop) {
    let path = std::env::temp_dir().join(format!(
        "rscode-cross-{}-{:?}-{}",
        std::process::id(),
        std::thread::current().id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let file = folder.0.join("entry.txt");
    fs::write(&file, "initial").unwrap();
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_options(
        vec![folder.0.clone(), file],
        Platform::MacOs,
        None,
        None,
        false,
    );
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1120, 720).fonts(fonts).motion(false), app);
    wait(&mut h, "entry document", |h| {
        h.app
            .active_buffer_entry()
            .is_some_and(|e| e.buffer.text() == "initial")
    });
    h.settle();
    (folder, h)
}

fn shortcut(h: &mut Desktop, s: &str) {
    h.shortcut(Shortcut::parse(s).unwrap());
    h.settle();
}

fn editor(h: &mut Desktop) {
    let r = h.app.last_layout.editor_rect;
    h.click_at((r.x + r.w / 2., r.y + r.h / 2.));
    h.settle();
}

#[test]
fn visible_parts_cycle_through_panel_and_activity_without_editing() {
    let (_folder, mut h) = workspace();
    shortcut(&mut h, "cmd-j");
    let before = h.app.last_layout.panel_rect.unwrap();
    editor(&mut h);
    shortcut(&mut h, "f6");
    h.key(Key::Home);
    h.key(Key::Right);
    h.key(Key::Space);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Output);
    h.key(Key::Home);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Output);
    h.resize(1440., 900.);
    h.settle();
    assert!(h.app.last_layout.panel_rect.unwrap().w > before.w);
    editor(&mut h);
    shortcut(&mut h, "f6");
    h.key(Key::Home);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Problems);
    shortcut(&mut h, "cmd-alt-b");
    assert!(h.app.auxiliary_bar_visible);
    editor(&mut h);
    shortcut(&mut h, "f6");
    shortcut(&mut h, "f6");
    h.key(Key::End);
    h.key(Key::Enter);
    h.settle();
    assert!(!h.app.auxiliary_bar_visible);
    assert_eq!(h.app.panel_tab, PanelTab::Problems);
    shortcut(&mut h, "cmd-j");
    assert!(h.app.last_layout.panel_rect.is_none());
    editor(&mut h);
    shortcut(&mut h, "shift-f6");
    shortcut(&mut h, "shift-f6");
    h.key(Key::Home);
    h.key(Key::Down);
    h.key(Key::Space);
    h.settle();
    assert_eq!(h.app.activity_view, ActivityView::Search);
    assert!(h.app.search_view.query.is_empty());
    h.type_text("two");
    h.settle();
    h.key(Key::Space);
    h.settle();
    assert!(h.app.last_layout.side_bar_rect.is_some());
    h.type_text("words");
    h.settle();
    assert_eq!(h.app.search_view.query, "two words");
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "initial"
    );
}

#[test]
fn explorer_changes_survive_menu_blur_and_quick_open() {
    let (folder, mut h) = workspace();
    let path = folder.0.join("arrival.txt");
    wait(&mut h, "initial explorer row", |h| {
        let sidebar = h.app.last_layout.side_bar_rect.unwrap();
        h.all(Role::Label).iter().any(|row| {
            let (x, y) = row.center();
            row.name() == Some("entry.txt") && sidebar.contains(x, y)
        })
    });
    fs::write(&path, "arrived").unwrap();
    wait(&mut h, "new explorer row", |h| {
        h.find(Role::Label, "arrival.txt").is_some()
    });
    let row = h.find(Role::Label, "arrival.txt").unwrap().center();
    h.secondary_click_at(row);
    h.settle();
    assert!(active_menu_rect().is_some());
    h.ctx.set_window_focused(false);
    h.frame();
    h.ctx.set_window_focused(true);
    h.settle();
    assert!(active_menu_rect().is_none());
    shortcut(&mut h, "cmd-p");
    h.type_text("arrival.txt");
    h.settle();
    h.key(Key::Enter);
    wait(&mut h, "opened file", |h| {
        h.app
            .active_buffer_entry()
            .is_some_and(|e| e.buffer.text() == "arrived")
    });
    editor(&mut h);
    h.type_text("!");
    shortcut(&mut h, "cmd-s");
    wait(&mut h, "saved file", |_| {
        fs::read_to_string(&path).is_ok_and(|s| s == "arrived!")
    });
    assert_eq!(
        fs::read_to_string(folder.0.join("entry.txt")).unwrap(),
        "initial"
    );
}

#[test]
fn search_resumes_after_picker_cancel_and_window_blur_then_yields_to_editor() {
    let (_folder, mut h) = workspace();
    shortcut(&mut h, "cmd-shift-f");
    h.type_text("ini");
    h.settle();
    assert_eq!(h.app.search_view.query, "ini");
    shortcut(&mut h, "cmd-shift-p");
    h.type_text("Show Notifications");
    h.settle();
    assert!(h.app.quick_input_open);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open);
    assert!(!h.app.notifications.center_open);
    h.type_text("ti");
    h.settle();
    assert_eq!(h.app.search_view.query, "initi");
    shortcut(&mut h, "cmd-p");
    h.type_text("entry");
    h.settle();
    assert!(h.app.quick_input_open);
    h.ctx.set_window_focused(false);
    h.frame();
    assert!(!h.app.quick_input_open);
    h.ctx.set_window_focused(true);
    h.settle();
    assert!(!h.app.quick_input_open);
    h.type_text("al");
    h.settle();
    assert_eq!(h.app.search_view.query, "initial");
    editor(&mut h);
    h.type_text("!");
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "initial!"
    );
    assert_eq!(h.app.search_view.query, "initial");
}

#[test]
fn hidden_sidebar_skips_to_status_and_restores_actions_after_overlays() {
    let (_folder, mut h) = workspace();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    h.settle();
    shortcut(&mut h, "cmd-b");
    assert!(h.app.last_layout.side_bar_rect.is_none());
    editor(&mut h);
    shortcut(&mut h, "f6");
    for tab_into_center in [false, true] {
        h.key(Key::End);
        h.key(Key::Enter);
        h.settle();
        assert!(h.app.notifications.center_open);
        if tab_into_center {
            h.key(Key::Tab);
            h.settle();
        }
        h.key(Key::Escape);
        h.settle();
        assert!(!h.app.notifications.center_open);
        h.key(Key::Home);
        h.key(Key::Space);
        h.settle();
        assert!(
            h.app.quick_input_open,
            "status focus after Tab={tab_into_center}"
        );
        assert!(h.app.quick_input_query.is_empty());
        assert_eq!(h.app.quick_input_mode, QuickInputMode::RemotePicker);
        h.key(Key::Escape);
        h.settle();
        assert!(!h.app.quick_input_open);
    }
    shortcut(&mut h, "f6");
    h.key(Key::Home);
    h.key(Key::Down);
    h.key(Key::Down);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.activity_view, ActivityView::SourceControl);
    assert!(h.app.last_layout.side_bar_rect.is_some());
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "initial"
    );
}
