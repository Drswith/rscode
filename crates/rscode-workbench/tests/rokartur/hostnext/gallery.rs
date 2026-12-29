use super::support::{Desktop, Fixture, center, label, shortcut, wait_for};
use super::{manifest, texts, workbench};
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::ActivityView;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

/// A stored ZIP containing only extension/package.json, encoded without a
/// compression dependency. Local and simulated gallery installs read the
/// same bytes using the production VSIX reader.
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
fn archive_for(id: &str) -> Vec<u8> {
    let fields = match id {
        "a.root" => json!({"extensionDependencies":["a.dep"],"extensionPack":["a.member"]}),
        "a.dep" => json!({"extensionDependencies":["a.leaf"]}),
        _ => json!({}),
    };
    let mut value = manifest(id, id, fields);
    value["version"] = json!("2.0.0");
    archive(value)
}
pub(super) struct Gallery {
    id: String,
    queries: Mutex<Vec<String>>,
    unavailable: AtomicBool,
}
impl Gallery {
    pub(super) fn new(id: &str) -> Arc<Self> {
        Arc::new(Self {
            id: id.into(),
            queries: Mutex::default(),
            unavailable: AtomicBool::new(false),
        })
    }
    fn record(&self) -> Vec<String> {
        self.queries.lock().unwrap().clone()
    }
}
impl HttpTransport for Gallery {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        let path = url.strip_prefix("https://open-vsx.org/api/").unwrap();
        self.queries.lock().unwrap().push(path.into());
        if self.unavailable.load(Ordering::SeqCst) {
            return Err(VsixError::Transport("offline".into()));
        }
        if path == "test/missing/1.2.3" {
            return Err(VsixError::Transport("HTTP 404".into()));
        }
        if let Some(id) = path.strip_suffix(".vsix") {
            return Ok(archive_for(id));
        }
        if let Some(query) = path.strip_prefix("-/search?query=") {
            let ids = if query.starts_with("toml&") {
                vec!["redhat.toml", "beta.toml"]
            } else {
                vec![self.id.as_str()]
            };
            let rows=ids.iter().map(|id|{
                let (publisher,name)=id.split_once('.').unwrap();
                json!({"namespace":publisher,"name":name,"displayName":"Package","version":if *id=="test.missing"{"1.2.3"}else{"2.0.0"},"description":"Local fixture"})
            }).collect::<Vec<_>>();
            return Ok(json!({"totalSize":rows.len(),"extensions":rows})
                .to_string()
                .into_bytes());
        }
        let mut parts = path.split('/');
        let publisher = parts.next().unwrap();
        let name = parts.next().unwrap();
        let id = format!("{publisher}.{name}");
        let extra = match id.as_str() {
            "a.root" => {
                json!({"dependencies":[{"namespace":"a","name":"dep"}],"bundledExtensions":[{"namespace":"a","name":"member"}]})
            }
            "a.dep" => json!({"dependencies":[{"namespace":"a","name":"leaf"}]}),
            _ => json!({}),
        };
        let mut row = extra;
        row["namespace"] = json!(publisher);
        row["name"] = json!(name);
        row["version"] = json!("2.0.0");
        row["files"] = json!({"download":format!("https://open-vsx.org/api/{id}.vsix")});
        Ok(row.to_string().into_bytes())
    }
}
pub(super) fn open_sidebar(h: &mut Desktop) {
    shortcut(h, "cmd-shift-x");
    assert_eq!(h.app.activity_view, ActivityView::Extensions);
    wait_for(h, |a| {
        !a.extensions.searching && !a.extensions.marketplace_rows.is_empty()
    });
    h.frame();
    h.settle();
}
pub(super) fn sidebar(id: &str) -> (Fixture, Desktop) {
    let (ws, mut h) = workbench(Gallery::new(id));
    open_sidebar(&mut h);
    (ws, h)
}
fn installed(h: &Desktop) -> Vec<String> {
    h.app
        .extensions
        .installed
        .iter()
        .map(|r| r.pkg.id.dir_key())
        .collect()
}
fn install(h: &mut Desktop) {
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(h, side, "Install")));
    h.settle();
    wait_for(h, |a| {
        !a.extensions.installed.is_empty() || a.extensions.error_message.is_some()
    });
    assert!(
        h.app.extensions.error_message.is_none(),
        "{:?}",
        h.app.extensions.error_message
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn missing_gallery_version_keeps_the_requested_id_and_version_in_the_error() {
    let server = Gallery::new("test.missing");
    let (_ws, mut h) = workbench(server.clone());
    open_sidebar(&mut h);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, side, "Install")));
    h.settle();
    wait_for(&mut h, |app| app.extensions.error_message.is_some());
    assert!(server.record().contains(&"test/missing/1.2.3".to_owned()));
    let error = h.app.extensions.error_message.as_deref().unwrap();
    assert!(
        error.contains("test.missing") && error.contains("1.2.3"),
        "[RK-4823] missing version error {error:?}"
    );
}
#[test]
fn gallery_install_uses_the_id_and_version_of_the_clicked_row() {
    let server = Gallery::new("pub.ext");
    let (_ws, mut h) = workbench(server.clone());
    open_sidebar(&mut h);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    assert!(texts(&h, side).contains(&"Install".to_owned()));
    install(&mut h);
    assert_eq!(installed(&h), ["pub.ext"]);
    assert_eq!(h.app.extensions.installed[0].pkg.version, "2.0.0");
    let calls = server.record();
    assert!(calls.ends_with(&["pub/ext/2.0.0".to_owned(), "pub.ext.vsix".to_owned()]));
}
