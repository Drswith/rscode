//! Welcome, walkthrough and layout assertions from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//!
//! Uses real Markdown previews, CSS and JavaScript editors, and file-backed
//! sessions for the corresponding subassertions. There is no test-only
//! walkthrough renderer, completion tracker, or named-layout store.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::Rect;
use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::{WorkbenchApp, WorkspaceSession};
use rscode_workspace::{CommandId, Platform};
use std::{fs, sync::Arc};
use support::{Desktop, Fixture, desktop, fixture};

struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline".into()))
    }
}
fn temp(config: &str) -> Fixture {
    let ws = fixture();
    for d in ["workspace", "extensions", "User"] {
        fs::create_dir(ws.0.join(d)).unwrap();
    }
    fs::write(ws.0.join("User/settings.json"), config).unwrap();
    fs::write(
        ws.0.join("workspace/a.md"),
        "## Interactive Editor Playground\n",
    )
    .unwrap();
    ws
}
fn launch(ws: &Fixture) -> Desktop {
    let mut app = WorkbenchApp::with_options(
        vec![ws.0.join("workspace")],
        Platform::MacOs,
        Some(ws.0.join("User/settings.json")),
        Some(ws.0.join("User/session.jsonc")),
        false,
    );
    app.set_extensions_dir(ws.0.join("extensions"));
    app.set_extensions_transport(Arc::new(Offline));
    let mut h = desktop(app);
    h.resize(1280., 800.);
    h.settle();
    h
}
fn start(config: &str) -> (Fixture, Desktop) {
    let ws = temp(config);
    let h = launch(&ws);
    (ws, h)
}
fn save(ws: &Fixture, h: &Desktop) -> WorkspaceSession {
    h.app.save_session_now().unwrap();
    rscode_workbench::load_session(&ws.0.join("User/session.jsonc")).unwrap()
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn labels(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

fn pixels(h: &Desktop, r: Rect) -> Vec<u32> {
    let frame = h.snapshot();
    let mut data = Vec::new();
    for row in r.y as usize..r.bottom() as usize {
        let n = row * frame.width as usize;
        data.extend_from_slice(&frame.pixels[n + r.x as usize..n + r.right() as usize]);
    }
    data
}
#[path = "rokartur/welcome_extra/layout.rs"]
mod layout;
#[path = "rokartur/welcome_extra/moves.rs"]
mod moves;
