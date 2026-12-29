//! Offline workbench comparisons of status bar interactions and middle-button scrolling.
#[path = "rokartur/status_actions/limits.rs"]
mod limits;
#[path = "rokartur/status_actions/middle.rs"]
mod middle;
#[path = "rokartur/status_actions/pickers.rs"]
mod pickers;
#[path = "rokartur/status_actions/status.rs"]
mod status;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use std::{fs, path::Path};
use support::{Desktop, Fixture, desktop, fixture};

fn file(name: &str, body: &str) -> (Fixture, Desktop) {
    let ws = fixture();
    fs::write(ws.0.join(name), body).unwrap();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    assert!(h.app.open_file(Path::new(name), false));
    h.resize(1280, 800);
    h.frame();
    h.settle();
    (ws, h)
}
fn bar(h: &Desktop) -> Rect {
    h.app.last_layout.status_bar_rect.unwrap()
}
fn labels(h: &Desktop) -> Vec<String> {
    let area = bar(h);
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
