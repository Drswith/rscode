//! Headless editor group, Open Editors and floating preferences scenarios.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/tab_fixture.rs"]
mod tab_fixture;

#[path = "rokartur/group_state/actions.rs"]
mod actions;
#[path = "rokartur/group_state/editors.rs"]
mod editors;
#[path = "rokartur/group_state/modal.rs"]
mod modal;
#[path = "rokartur/group_state/rows.rs"]
mod rows;
#[path = "rokartur/group_state/tabs.rs"]
mod tabs;

use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::EditorTab;
use support::{Desktop, center, label};
use tab_fixture::tab;

fn active(h: &Desktop) -> &EditorTab {
    h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
}
fn configure(h: &mut Desktop, settings: &str) {
    h.app.apply_settings_jsonc(Some(settings), None).unwrap();
    h.frame();
    h.settle();
    h.frame();
    h.settle();
}
fn click_tab(h: &mut Desktop, name: &str) {
    h.click_at(tab(h, name));
    h.settle();
    assert_eq!(active(h).title, name);
}
fn labels(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn click(h: &mut Desktop, area: Rect, name: &str) {
    h.click_at(center(label(h, area, name)));
    h.settle();
}
