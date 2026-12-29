use super::support::{Desktop, Fixture, center, desktop, fixture, label};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::path::Path;

pub(super) fn files(n: usize) -> (Fixture, Desktop) {
    let ws = fixture();
    let paths = ["a.txt", "b.txt", "c.txt", "d.txt"];
    for path in paths {
        std::fs::write(ws.0.join(path), "hello world\nsecond line").unwrap();
    }
    let mut h = desktop(WorkbenchApp::with_options(
        vec![ws.0.clone()],
        Platform::MacOs,
        None,
        Some(ws.0.join("session.json")),
        false,
    ));
    for path in &paths[..n] {
        open(&mut h, path, false);
    }
    (ws, h)
}

pub(super) fn open(h: &mut Desktop, path: &str, preview: bool) {
    assert!(h.app.open_file(Path::new(path), preview));
    h.settle();
}

pub(super) fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}

pub(super) fn names(h: &Desktop) -> Vec<&str> {
    h.app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.title.as_str())
        .collect()
}

pub(super) fn tab(h: &Desktop, name: &str) -> (f32, f32) {
    let mut r = h.app.last_layout.editor_rect;
    r.h = 36.;
    center(label(h, r, name))
}

pub(super) fn grid(h: &Desktop) -> (Vec<Vec<&str>>, usize) {
    let groups = &h.app.editor_groups;
    let ids = groups.leaf_ids();
    let active = ids
        .iter()
        .position(|&id| id == groups.active_group_id)
        .unwrap();
    (
        ids.into_iter()
            .map(|id| {
                groups
                    .root
                    .find_group(id)
                    .unwrap()
                    .tabs
                    .iter()
                    .map(|t| t.title.as_str())
                    .collect()
            })
            .collect(),
        active,
    )
}
