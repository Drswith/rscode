//! Offline behavioral comparisons for extension views and getting-started inputs.
#[path = "rokartur/welcome/details.rs"]
mod details;
#[path = "rokartur/welcome/startup.rs"]
mod startup;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/welcome/views.rs"]
mod views;

use cpui::Rect;
use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use std::{
    fs,
    sync::{Arc, Mutex},
};
use support::{Desktop, Fixture, desktop, fixture};

#[derive(Default)]
struct Offline {
    requests: Mutex<Vec<String>>,
    icon: bool,
}
impl HttpTransport for Offline {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.requests.lock().unwrap().push(url.to_owned());
        if url.ends_with("/fixture.svg") {
            return Ok(br##"<svg viewBox="0 0 36 36"><rect width="36" height="36" fill="#ff00ff"/></svg>"##.to_vec());
        }
        if !url.contains("/-/search?") {
            return Err(VsixError::Transport("unexpected offline request".into()));
        }
        let mut row = serde_json::json!({"namespace":"pub","name":"ext","displayName":"Extension","version":"1.0.0","description":"Fixture"});
        if self.icon {
            row["files"] = serde_json::json!({"icon":"https://open-vsx.org/api/pub/ext/1.0.0/file/fixture.svg"});
        }
        Ok(serde_json::json!({"totalSize":1,"extensions":[row]})
            .to_string()
            .into_bytes())
    }
}
fn isolated(workspace: bool, icon: bool, settings: &str) -> (Fixture, Desktop, Arc<Offline>) {
    let ws = fixture();
    let config = ws.0.join("User/settings.json");
    let installed = ws.0.join("extensions");
    let root = ws.0.join("workspace");
    for dir in [config.parent().unwrap(), &installed, &root] {
        fs::create_dir(dir).unwrap();
    }
    fs::write(&config, settings).unwrap();
    let paths = if workspace { vec![root] } else { vec![] };
    let mut app = WorkbenchApp::with_platform_and_settings(paths, Platform::MacOs, Some(config));
    let offline = Arc::new(Offline {
        icon,
        ..Default::default()
    });
    app.set_extensions_dir(installed);
    app.set_extensions_transport(offline.clone());
    let h = desktop(app);
    (ws, h, offline)
}
const TITLE: &str = "Markdown Language Features";
fn write_fixture(ws: &Fixture, readme: &str) {
    let dir = ws.0.join("extensions/vscode.markdown-language-features");
    let files = dir.join("extension");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join("README.md"), readme).unwrap();
    let contributes = serde_json::json!({
        "configuration":[{"title":"Markdown","properties":{
            "markdown.preview.scrollPreviewWithEditor":{"type":"boolean","default":true,"description":"Scroll the preview with the editor."}
        }}],
        "commands":[{"command":"markdown.showPreview","title":"Open Preview"}]
    });
    let manifest = serde_json::json!({"publisher":"vscode","name":"markdown-language-features","displayName":TITLE,"version":"1.0.0","contributes":contributes});
    fs::write(files.join("package.json"), manifest.to_string()).unwrap();
}
fn texts(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
