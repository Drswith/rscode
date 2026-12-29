//! Editing, navigation and preview cases from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.

#[path = "rokartur/support.rs"]
#[allow(dead_code)]
mod support;
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use support::{Desktop, Fixture, desktop, fixture};

fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    h.settle();
}

fn configure(h: &mut Desktop, settings: &str) {
    h.app.apply_settings_jsonc(Some(settings), None).unwrap();
    h.settle();
}

fn files(names: &[&str]) -> (Fixture, Desktop) {
    let ws = fixture();
    for name in names {
        std::fs::write(ws.0.join(name), "hello world\nsecond line").unwrap();
    }
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    support::wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == names.len())
    });
    for name in names {
        assert!(h.app.open_file(std::path::Path::new(name), false));
    }
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().tabs.len(),
        names.len()
    );
    (ws, h)
}

fn active(h: &Desktop) -> &str {
    &h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .title
}

fn at(h: &Desktop, area: Rect, name: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && area.contains(e.center().0, e.center().1))
        .map(|e| e.rect())
}

fn area(h: &Desktop) -> Rect {
    h.app.active_tab_view().unwrap().last_rect
}

fn contents(h: &Desktop) -> String {
    h.app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .rope()
        .to_string()
}

fn grid(h: &Desktop) -> Vec<Vec<String>> {
    let groups = &h.app.editor_groups;
    groups
        .leaf_ids()
        .into_iter()
        .map(|id| {
            groups
                .root
                .find_group(id)
                .unwrap()
                .tabs
                .iter()
                .map(|t| t.title.clone())
                .collect()
        })
        .collect()
}
fn group_index(h: &Desktop) -> usize {
    let groups = &h.app.editor_groups;
    groups
        .leaf_ids()
        .iter()
        .position(|id| *id == groups.active_group_id)
        .unwrap()
}

#[path = "rokartur/editing/navigation.rs"]
mod navigation;
#[path = "rokartur/editing/options.rs"]
mod options;
#[path = "rokartur/editing/preview.rs"]
mod preview;
#[path = "rokartur/editing/scrolling.rs"]
mod scrolling;
#[path = "rokartur/editing/snippets.rs"]
mod snippets;
#[path = "rokartur/editing/text.rs"]
mod text;
#[path = "rokartur/editing/variables.rs"]
mod variables;
