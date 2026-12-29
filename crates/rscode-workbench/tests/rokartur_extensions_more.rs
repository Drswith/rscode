//! Extension and trust cases adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//! No external HTTP, credentials, native windows or desktop clipboard.
#[path = "rokartur/extensions_more/install.rs"]
mod install;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/extensions_more/view.rs"]
mod view;

use cpui::Rect;
use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::{ActivityView, WorkbenchApp};
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
};
use support::{Desktop, Fixture, desktop, fixture, shortcut, wait_for};

struct Gallery {
    rows: Vec<Value>,
    calls: Mutex<Vec<String>>,
}
fn row(id: &str, title: &str) -> Value {
    let (publisher, name) = id.split_once('.').unwrap();
    json!({
        "namespace": publisher, "name": name, "version":"2.0.0",
        "displayName": title, "description":"Local extension fixture",
        "files":{"download":format!("https://open-vsx.org/api/{id}.vsix")}
    })
}
impl Gallery {
    fn new(rows: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            rows,
            calls: Mutex::default(),
        })
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn downloads(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|s| s.ends_with(".vsix"))
            .collect()
    }
}
impl HttpTransport for Gallery {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        // This method never delegates to the network, including unknown routes.
        let path = url
            .strip_prefix("https://open-vsx.org/api/")
            .expect("unexpected gallery");
        self.calls.lock().unwrap().push(path.into());
        if path.starts_with("-/search?") {
            let number = |field: &str| {
                path.split(['?', '&']).find_map(|kv| {
                    let (name, val) = kv.split_once('=')?;
                    if field == name {
                        val.parse::<usize>().ok()
                    } else {
                        None
                    }
                })
            };
            let page = self
                .rows
                .iter()
                .skip(number("offset").unwrap_or(0))
                .take(number("size").unwrap_or(self.rows.len()))
                .collect::<Vec<_>>();
            return Ok(
                serde_json::to_vec(&json!({"totalSize":self.rows.len(),"extensions":page}))
                    .unwrap(),
            );
        }
        for item in &self.rows {
            let publisher = item["namespace"].as_str().unwrap();
            let name = item["name"].as_str().unwrap();
            if path == format!("{publisher}.{name}.vsix") {
                let mut manifest = item.clone();
                manifest["publisher"] = json!(publisher);
                return Ok(archive(manifest));
            }
            if path == format!("{publisher}/{name}")
                || path == format!("{publisher}/{name}/{}", item["version"].as_str().unwrap())
            {
                return Ok(serde_json::to_vec(item).unwrap());
            }
        }
        Err(VsixError::Transport(
            "offline fixture: no such extension".into(),
        ))
    }
}

// A stored, unsigned ZIP with one declarative manifest. Use the production
// installer and parser for all integrity, registry and hot-reload behavior.
fn archive(manifest: Value) -> Vec<u8> {
    let name = b"extension/package.json";
    let data = manifest.to_string().into_bytes();
    let n = u16::try_from(name.len()).unwrap();
    let len = u32::try_from(data.len()).unwrap();
    let mut crc = u32::MAX;
    for b in &data {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & (crc & 1).wrapping_neg());
        }
    }
    let mut common = vec![];
    for field in [20u16, 0, 0, 0, 0] {
        common.extend(field.to_le_bytes());
    }
    for field in [!crc, len, len] {
        common.extend(field.to_le_bytes());
    }
    common.extend(n.to_le_bytes());
    common.extend([0u8; 2]);
    let mut bytes = b"PK\x03\x04".to_vec();
    bytes.extend(&common);
    bytes.extend(name);
    bytes.extend(data);
    let start = u32::try_from(bytes.len()).unwrap();
    bytes.extend(b"PK\x01\x02");
    bytes.extend(20u16.to_le_bytes());
    bytes.extend(common);
    bytes.extend([0u8; 14]);
    bytes.extend(name);
    let size = u32::try_from(bytes.len()).unwrap() - start;
    bytes.extend(b"PK\x05\x06");
    for field in [0u16, 0, 1, 1] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.extend(size.to_le_bytes());
    bytes.extend(start.to_le_bytes());
    bytes.extend([0u8; 2]);
    bytes
}

fn app(
    ws: &Fixture,
    gallery: Arc<Gallery>,
    settings: Value,
    target: Option<std::path::PathBuf>,
) -> WorkbenchApp {
    let folder = ws.0.join("project");
    let config = ws.0.join("User/settings.json");
    let dir = ws.0.join("extensions");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(&config, settings.to_string()).unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![target.unwrap_or(folder)],
        Platform::MacOs,
        Some(config),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    app.set_extensions_dir(dir);
    app.set_extensions_transport(gallery.clone());
    app.set_locale_transport(gallery);
    app.set_argv_path(Some(ws.0.join("argv.json")));
    app
}
fn sidebar(ws: &Fixture, gallery: Arc<Gallery>, settings: Value) -> Desktop {
    let mut h = desktop(app(ws, gallery, settings, None));
    h.resize(1280, 800);
    shortcut(&mut h, "cmd-shift-x");
    assert_eq!(h.app.activity_view, ActivityView::Extensions);
    wait_for(&mut h, |a| {
        !a.extensions.searching && !a.extensions.marketplace_rows.is_empty()
    });
    h.frame();
    h.settle();
    h
}
fn labels(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

// Search and install jobs use the same FIFO worker. An acknowledged search
// fences a preceding click without depending on a sleep or a network timeout.
fn fence(h: &mut Desktop) {
    h.app.trigger_extensions_search("");
    wait_for(h, |a| !a.extensions.searching);
    h.frame();
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_empty_saved_workspace_prompts_at_startup() {
    use rscode_workspace::{WorkspaceMode, nls::NlsCatalog};
    let ws = fixture();
    let path = ws.0.join("project.code-workspace");
    fs::write(&path, r#"{"folders":[]}"#).unwrap();
    let mut a = app(
        &ws,
        Gallery::new(vec![]),
        json!({"security.workspace.trust.enabled":true,"security.workspace.trust.startupPrompt":"always"}),
        Some(path.clone()),
    );
    a.set_nls_catalog(
        NlsCatalog::from_contents(
            "pl",
            [(
                "vs/workbench/contrib/workspace/browser/workspace.contribution",
                [
                    ("workspaceTrust", "Czy ufasz autorom plików?"),
                    ("trustOption", "&&Tak"),
                    ("dontTrustOption", "&&Nie"),
                    (
                        "workspaceStartupTrustDetails",
                        "Program {0} może uruchamiać pliki.",
                    ),
                ],
            )],
        )
        .into(),
    );

    let h = desktop(a);
    assert_eq!(
        h.app.multi_root().mode(),
        &WorkspaceMode::WorkspaceFile(path)
    );
    assert!(h.app.multi_root().roots().is_empty());
    let texts = labels(&h, h.app.last_layout.bounds);
    assert!(
        texts.iter().any(|v| v == "Czy ufasz autorom plików?"),
        "[RK-8600] No localized trust question at startup for a saved workspace with an empty folders list"
    );
    for expected in ["Tak", "Nie"] {
        assert!(texts.iter().any(|v| v == expected));
    }
}
