//! Background `std::thread` worker for Open VSX REST calls and declarative `.vsix` install/uninstall.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use cpui::Waker;
use rscode_theme::SvgIconCache;
use rscode_vsix::{
    ExtensionId, ExtensionRegistry, HttpTransport, InstalledVsixPackage, OpenVsxClient, VsixError,
    read_extension_description,
};

use crate::extensions::hot_reload::{HotReloadState, MountedPackageAssets};
use crate::extensions::{MarketplaceRow, query::SearchFailure};

const WORKER_CHANNEL_CAPACITY: usize = 32;

pub(crate) enum WorkerRequest {
    Search {
        seq: u64,
        query: String,
        size: usize,
    },
    InstallMarketplace {
        id: ExtensionId,
        version: String,
    },
    InstallPath {
        path: PathBuf,
    },
    Uninstall {
        id: ExtensionId,
    },
    SetDisabled {
        id: ExtensionId,
        disabled: bool,
    },
    RefreshInstalled,
}

pub(crate) struct PreloadedRecord {
    pub(super) icon: super::icon_cache::DecodedIconResult,
    pub(crate) pkg: InstalledVsixPackage,
    pub(crate) disabled: bool,
    pub(crate) description: Option<String>,
    pub(crate) assets: Option<Box<MountedPackageAssets>>,
}

pub(crate) enum WorkerEvent {
    SearchResults {
        seq: u64,
        items: Vec<MarketplaceRow>,
        icon_urls: HashMap<String, String>,
    },
    SearchError {
        seq: u64,
        error: SearchFailure,
    },
    InstalledSnapshot {
        records: Vec<PreloadedRecord>,
    },
    PackageInstalled {
        pkg: Box<InstalledVsixPackage>,
        description: Option<String>,
        assets: Box<MountedPackageAssets>,
    },
    ActionError(String),
}

pub(crate) struct OpenVsxWorker {
    tx: SyncSender<WorkerRequest>,
    rx: Receiver<WorkerEvent>,
}

impl OpenVsxWorker {
    pub(crate) fn spawn(
        registry_dir: PathBuf,
        transport: Arc<dyn HttpTransport>,
        waker: Arc<Mutex<Option<Waker>>>,
    ) -> Self {
        let (req_tx, req_rx) = mpsc::sync_channel::<WorkerRequest>(WORKER_CHANNEL_CAPACITY);
        let (evt_tx, evt_rx) = mpsc::sync_channel::<WorkerEvent>(WORKER_CHANNEL_CAPACITY);

        let _ = thread::Builder::new()
            .name("rscode-openvsx-worker".to_owned())
            .spawn(move || {
                let registry = ExtensionRegistry::new(registry_dir);
                let client = OpenVsxClient::with_transport(SharedTransport(transport));
                let mut svg_cache = SvgIconCache::new();
                while let Ok(req) = req_rx.recv() {
                    let event = handle_worker_request(&registry, &client, &mut svg_cache, req);
                    if evt_tx.send(event).is_err() {
                        break;
                    }
                    if let Ok(guard) = waker.lock()
                        && let Some(w) = guard.as_ref()
                    {
                        w.wake();
                    }
                }
            });

        Self {
            tx: req_tx,
            rx: evt_rx,
        }
    }

    pub(crate) fn send(&self, req: WorkerRequest) -> bool {
        self.tx.try_send(req).is_ok()
    }

    pub(crate) fn try_recv(&self) -> Result<WorkerEvent, TryRecvError> {
        self.rx.try_recv()
    }
}

struct SharedTransport(Arc<dyn HttpTransport>);

impl HttpTransport for SharedTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.0.get_bytes(url)
    }
}

fn handle_worker_request(
    registry: &ExtensionRegistry,
    client: &OpenVsxClient<SharedTransport>,
    svg_cache: &mut SvgIconCache,
    req: WorkerRequest,
) -> WorkerEvent {
    match req {
        WorkerRequest::Search { seq, query, size } => {
            // extensionsViews.ts:294–303: an exact-id query must not leak fuzzy matches.
            let id = query.strip_prefix("@id:");
            let resp = match client.search(id.unwrap_or(&query), size) {
                Ok(resp) => resp,
                Err(err) => return WorkerEvent::SearchError {
                    seq, error: SearchFailure::new(&err),
                },
            };
            let mut icon_urls = HashMap::new();
            let mut items = Vec::with_capacity(resp.extensions.len());
            for ext in resp.extensions {
                let row = MarketplaceRow::from(ext.clone());
                if id.is_some_and(|id| !id.eq_ignore_ascii_case(&row.dir_key)) {
                    continue;
                }
                if let Some(url) = ext.icon_url() {
                    icon_urls.insert(row.dir_key.clone(), url.to_owned());
                }
                items.push(row);
            }
            WorkerEvent::SearchResults { seq, items, icon_urls }
        }
        WorkerRequest::InstallMarketplace { id, version } => {
            let ver_opt = (!version.trim().is_empty()).then_some(version.as_str());
            let detail = match client.extension_detail(&id.publisher, &id.name, ver_opt) {
                Ok(d) => d,
                Err(err) => return WorkerEvent::ActionError(err.to_string()),
            };
            let Some(dl_url) = detail.download_url() else {
                return WorkerEvent::ActionError(format!(
                    "Open VSX extension {id} has no download URL"
                ));
            };
            let bytes = match client.download_vsix(dl_url) {
                Ok(b) => b,
                Err(err) => return WorkerEvent::ActionError(err.to_string()),
            };
            let tmp_path = registry.root_dir().join(format!(
                ".download-{}-{}.vsix",
                id.dir_key(),
                std::process::id()
            ));
            if let Err(err) = fs::create_dir_all(registry.root_dir())
                .and_then(|()| fs::write(&tmp_path, &bytes))
            {
                return WorkerEvent::ActionError(err.to_string());
            }
            let install_res = registry.install_vsix_file(&tmp_path);
            let _ = fs::remove_file(&tmp_path);
            match install_res {
                Ok(pkg) => {
                    let description = read_extension_description(&pkg.install_dir);
                    let assets = HotReloadState::load_package_assets(&pkg, svg_cache);
                    WorkerEvent::PackageInstalled {
                        pkg: Box::new(pkg),
                        description,
                        assets: Box::new(assets),
                    }
                }
                Err(err) => WorkerEvent::ActionError(err.to_string()),
            }
        }
        WorkerRequest::InstallPath { path } => match registry.install_vsix_file(&path) {
            Ok(pkg) => {
                let description = read_extension_description(&pkg.install_dir);
                let assets = HotReloadState::load_package_assets(&pkg, svg_cache);
                WorkerEvent::PackageInstalled {
                    pkg: Box::new(pkg),
                    description,
                    assets: Box::new(assets),
                }
            }
            Err(err) => WorkerEvent::ActionError(err.to_string()),
        },
        WorkerRequest::Uninstall { id } => match registry.uninstall(&id) {
            Ok(()) => snapshot_event(registry, svg_cache),
            Err(err) => WorkerEvent::ActionError(err.to_string()),
        },
        WorkerRequest::SetDisabled { id, disabled } => match registry.set_disabled(&id, disabled) {
            Ok(()) => snapshot_event(registry, svg_cache),
            Err(err) => WorkerEvent::ActionError(err.to_string()),
        },
        WorkerRequest::RefreshInstalled => snapshot_event(registry, svg_cache),
    }
}

fn snapshot_event(registry: &ExtensionRegistry, svg_cache: &mut SvgIconCache) -> WorkerEvent {
    match registry.list_installed() {
        Ok(list) => {
            let records = list
                .into_iter()
                .map(|pkg| {
                    let disabled = registry.is_disabled(&pkg.id);
                    let description = read_extension_description(&pkg.install_dir);
                    let assets = (!disabled)
                        .then(|| Box::new(HotReloadState::load_package_assets(&pkg, svg_cache)));
                    PreloadedRecord {
                        // Publish each installed row with its local icon, independent of gallery I/O.
                        icon: super::icon_cache::decode_local(pkg.id.dir_key(), &pkg.install_dir),
                        pkg,
                        disabled,
                        description,
                        assets,
                    }
                })
                .collect();
            WorkerEvent::InstalledSnapshot { records }
        }
        Err(err) => WorkerEvent::ActionError(err.to_string()),
    }
}
