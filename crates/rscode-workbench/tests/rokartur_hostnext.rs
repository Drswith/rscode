//! Headless extension contributions and host-facing editor behavior.
//! Files, package archives and all transport replies are local fixtures.
#[path = "rokartur/hostnext/features.rs"]
mod features;
#[path = "rokartur/hostnext/gallery.rs"]
mod gallery;
#[path = "rokartur/hostnext/models.rs"]
mod models;
#[path = "rokartur/hostnext/runtime.rs"]
mod runtime;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/hostnext/topics.rs"]
mod topics;

use cpui::Rect;
use cpui_test::Role;
use rscode_vsix::{ExtensionId, HttpTransport, VsixError};
use rscode_workbench::{WorkbenchApp, extensions::ExtensionDetailSubTab};
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use support::{Desktop, Fixture, center, desktop, fixture, label, wait_for};

struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline".into()))
    }
}
fn workbench(transport: Arc<dyn HttpTransport>) -> (Fixture, Desktop) {
    let ws = fixture();
    let folder = ws.0.join("project");
    let extensions = ws.0.join("extensions");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(&extensions).unwrap();
    let mut app = WorkbenchApp::with_platform_and_settings(
        vec![folder],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
    );
    app.set_extensions_dir(extensions);
    app.set_extensions_transport(transport);
    let mut h = desktop(app);
    h.resize(1280, 800);
    h.settle();
    (ws, h)
}
fn local() -> (Fixture, Desktop) {
    workbench(Arc::new(Offline))
}
fn manifest(id: &str, name: &str, mut extra: Value) -> Value {
    let (publisher, ext) = id.split_once('.').unwrap();
    extra["publisher"] = json!(publisher);
    extra["name"] = json!(ext);
    extra["displayName"] = json!(name);
    extra["version"] = json!("1.0.0");
    extra
}
fn package(ws: &Fixture, id: &str, name: &str, extra: Value) -> PathBuf {
    let dir = ws.0.join("extensions").join(id).join("extension");
    fs::create_dir_all(&dir).unwrap();
    let body = manifest(id, name, extra);
    fs::write(dir.join("package.json"), body.to_string()).unwrap();
    fs::write(dir.join("README.md"), format!("# {name}")).unwrap();
    dir
}
fn refresh(h: &mut Desktop, count: usize) {
    assert_ne!(h.app.extensions.installed.len(), count);
    h.app.refresh_installed_extensions();
    wait_for(h, |a| {
        a.extensions.installed.len() == count || a.extensions.error_message.is_some()
    });
    assert_eq!(h.app.extensions.installed.len(), count);
    h.frame();
    h.settle();
}
fn detail(h: &mut Desktop, id: &str) -> u64 {
    let ext = h
        .app
        .extensions
        .installed
        .iter()
        .find(|r| r.pkg.id.dir_key() == id)
        .unwrap()
        .pkg
        .clone();
    let tab = h
        .app
        .open_extension_detail_tab(ext.id, ext.display_name, ext.version, String::new());
    wait_for(h, |a| !a.extensions.detail_tabs[&tab].loading_docs);
    h.frame();
    h.settle();
    assert!(h.app.extensions.detail_tabs[&tab].installed);
    tab
}
fn enter_features(h: &mut Desktop, tab: u64) {
    h.click_at(center(label(
        h,
        h.app.last_layout.editor_rect,
        "Feature Contributions",
    )));
    h.settle();
    assert_eq!(
        h.app.extensions.detail_tabs[&tab].sub_tab,
        ExtensionDetailSubTab::FeatureContributions
    );
}
fn texts(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn editor_labels(h: &Desktop) -> Vec<String> {
    texts(h, h.app.last_layout.editor_rect)
}
fn project(ws: &Fixture, rel: &str) -> PathBuf {
    ws.0.join("project").join(Path::new(rel))
}
fn extension_id(id: &str) -> ExtensionId {
    let (publisher, name) = id.split_once('.').unwrap();
    ExtensionId {
        publisher: publisher.to_string(),
        name: name.to_string(),
    }
}
