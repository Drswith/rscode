//! Additional headless checks of rokartur/rscode preferences and theme behavior.
//! Rendered colors and editor state are observed independently of any compositor.
#[path = "rokartur/theme_extra/colors.rs"]
mod colors;
#[path = "rokartur/theme_extra/documents.rs"]
mod documents;
#[path = "rokartur/theme_extra/keyboard.rs"]
mod keyboard;
#[path = "rokartur/theme_extra/packages.rs"]
mod packages;
#[path = "rokartur/theme_extra/settings.rs"]
mod settings;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::Rect;
use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Arc, time::Duration};
use support::{Desktop, Fixture, desktop, fixture, wait_for};

struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline".to_string()))
    }
}
fn preferences(platform: Platform, contents: &str) -> (Fixture, Desktop) {
    let ws = fixture();
    let folder = ws.0.join("workspace");
    fs::create_dir(&folder).unwrap();
    let document = folder.join("editor.txt");
    fs::write(&document, "line one\nline two\n").unwrap();
    let settings = ws.0.join("User/settings.json");
    fs::create_dir(settings.parent().unwrap()).unwrap();
    fs::write(&settings, contents).unwrap();
    let extensions = ws.0.join("extensions");
    fs::create_dir(&extensions).unwrap();
    let mut app =
        WorkbenchApp::with_platform_and_settings(vec![folder, document], platform, Some(settings));
    app.set_extensions_dir(extensions);
    app.set_extensions_transport(Arc::new(Offline));
    let mut h = desktop(app);
    h.resize(1280, 800);
    wait_for(&mut h, |a| a.active_buffer_entry().is_some());
    h.frame();
    h.settle();
    (ws, h)
}
fn mac(contents: &str) -> (Fixture, Desktop) {
    preferences(Platform::MacOs, contents)
}
fn extension(ws: &Fixture, id: &str, contributes: Value) -> PathBuf {
    let (publisher, name) = id.split_once('.').unwrap();
    let dir = ws.0.join("extensions").join(id).join("extension");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name":name,"publisher":publisher,"version":"1.0.0","engines":{"vscode":"*"},"contributes":contributes});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    dir
}
fn refresh(h: &mut Desktop) {
    assert!(h.app.extensions.installed.is_empty());
    h.app.refresh_installed_extensions();
    wait_for(h, |a| {
        a.extensions.installed.len() == 1 || a.extensions.error_message.is_some()
    });
    assert!(h.app.extensions.error_message.is_none());
    assert_eq!(h.app.extensions.installed.len(), 1);
    h.frame();
    h.settle();
}
fn type_filter(h: &mut Desktop, query: &str) {
    h.type_text(query);
    h.advance(Duration::from_millis(500));
    h.frame();
    h.settle();
}
fn labels(h: &Desktop) -> Vec<(String, Rect)> {
    h.all(Role::Label)
        .into_iter()
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}
fn pixels(h: &mut Desktop, area: Rect) -> Vec<u32> {
    let snap = h.snapshot();
    let mut colors = Vec::new();
    assert!(
        area.x >= 0.
            && area.y >= 0.
            && area.right() <= snap.width as f32
            && area.bottom() <= snap.height as f32
    );
    for y in area.y.round() as usize..area.bottom().round() as usize {
        let start = y * snap.width as usize;
        colors.extend_from_slice(
            &snap.pixels[start + area.x.round() as usize..start + area.right().round() as usize],
        );
    }
    colors
}
