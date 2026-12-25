//! Background `std::thread` worker for installing Open VSX language packs and loading
//! [`NlsCatalog`] snapshots off the UI thread (`ADR-0007` Decisions A & B).
//!
//! Strictly targets `open-vsx.org` via [`rscode_vsix::OpenVsxClient`].

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use cpui::Waker;
use rscode_vsix::localization::load_language_pack;
use rscode_vsix::{ExtensionId, ExtensionRegistry, HttpTransport, OpenVsxClient, VsixError};
use rscode_workspace::nls::{NlsCatalog, normalize_locale_tag, write_argv_locale};

const WORKER_CAP: usize = 16;

/// Event published from [`LocaleWorker`] back to the UI thread.
pub enum LocaleWorkerEvent {
    /// Background scan completed with normalized locale tags of installed enabled packs.
    InstalledLocales(Vec<String>),
    /// Progress update while downloading or unpacking an official language pack.
    Progress {
        /// Notification toast ID to update in place.
        notif_id: u64,
        /// Target normalized locale tag.
        locale: String,
        /// Human-readable status detail.
        message: String,
    },
    /// Language pack loaded (and `argv.json` persisted when configured); ready for atomic swap.
    Ready {
        /// Notification toast ID to finish/dismiss.
        notif_id: Option<u64>,
        /// Normalized locale tag (e.g. `"zh-cn"`).
        locale: String,
        /// Pre-built immutable zero-allocation catalog.
        catalog: Arc<NlsCatalog>,
    },
    /// Language pack download or load failed.
    Failed {
        /// Notification toast ID to replace with error.
        notif_id: Option<u64>,
        /// Target normalized locale tag.
        locale: String,
        /// Human-readable failure reason.
        error: String,
    },
}

/// Request sent to [`LocaleWorker`].
pub enum LocaleWorkerRequest {
    /// Scan `registry_dir` off-thread for installed language packs.
    ScanInstalled,
    /// Download and install an official `MS-CEINTL.vscode-language-pack-*` from `open-vsx.org`.
    InstallAndActivate {
        /// Notification toast ID tracking progress.
        notif_id: u64,
        /// Open VSX `<publisher>.<name>` identifier.
        extension_id: String,
        /// Normalized target locale tag.
        locale: String,
    },
    /// Load an already-installed pack matching `locale` (or persist `"en"`) off the UI thread.
    LoadInstalled {
        /// Normalized target locale tag.
        locale: String,
    },
}

/// Non-blocking handle to the background language pack installation/loading worker.
pub struct LocaleWorker {
    tx: SyncSender<LocaleWorkerRequest>,
    rx: Receiver<LocaleWorkerEvent>,
}

impl LocaleWorker {
    /// Spawns a dedicated `rscode-nls-worker` thread using the given Open VSX transport.
    #[must_use]
    pub fn spawn(
        registry_dir: PathBuf,
        argv_path: Option<PathBuf>,
        transport: Arc<dyn HttpTransport>,
        waker: Arc<Mutex<Option<Waker>>>,
    ) -> Self {
        let (req_tx, req_rx) = mpsc::sync_channel::<LocaleWorkerRequest>(WORKER_CAP);
        let (evt_tx, evt_rx) = mpsc::sync_channel::<LocaleWorkerEvent>(WORKER_CAP);

        let _ = thread::Builder::new()
            .name("rscode-nls-worker".to_owned())
            .spawn(move || {
                let registry = ExtensionRegistry::new(registry_dir);
                let client = OpenVsxClient::with_transport(SharedTransport(transport));
                let notify = || {
                    if let Ok(guard) = waker.lock()
                        && let Some(w) = guard.as_ref()
                    {
                        w.wake();
                    }
                };
                while let Ok(req) = req_rx.recv() {
                    handle_request(&registry, &client, argv_path.as_deref(), &evt_tx, &notify, req);
                }
            });

        Self {
            tx: req_tx,
            rx: evt_rx,
        }
    }

    /// Sends a request without blocking the UI thread.
    pub fn send(&self, req: LocaleWorkerRequest) {
        let _ = self.tx.try_send(req);
    }

    /// Drains the next completed event, if any.
    pub fn try_recv(&self) -> Result<LocaleWorkerEvent, TryRecvError> {
        self.rx.try_recv()
    }
}

struct SharedTransport(Arc<dyn HttpTransport>);

impl HttpTransport for SharedTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.0.get_bytes(url)
    }
}

fn handle_request(
    registry: &ExtensionRegistry,
    client: &OpenVsxClient<SharedTransport>,
    argv_path: Option<&Path>,
    evt_tx: &SyncSender<LocaleWorkerEvent>,
    notify: &dyn Fn(),
    req: LocaleWorkerRequest,
) {
    match req {
        LocaleWorkerRequest::ScanInstalled => {
            let locales = list_installed_locales(registry.root_dir());
            let _ = evt_tx.send(LocaleWorkerEvent::InstalledLocales(locales));
            notify();
        }
        LocaleWorkerRequest::LoadInstalled { locale } => {
            let norm = normalize_locale_tag(&locale);
            if norm == "en" {
                if let Some(argv) = argv_path
                    && let Err(err) = write_argv_locale(argv, Some("en"))
                {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: None,
                        locale: norm,
                        error: format!("Failed to update argv.json: {err}"),
                    });
                } else {
                    let _ = evt_tx.send(LocaleWorkerEvent::Ready {
                        notif_id: None,
                        locale: norm,
                        catalog: NlsCatalog::english_arc(),
                    });
                }
                notify();
                return;
            }
            match load_installed_locale_catalog(registry.root_dir(), &norm) {
                Ok(Some(catalog)) => {
                    if let Some(argv) = argv_path
                        && let Err(err) = write_argv_locale(argv, Some(&norm))
                    {
                        let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                            notif_id: None,
                            locale: norm,
                            error: format!("Loaded pack, but failed to update argv.json: {err}"),
                        });
                    } else {
                        let _ = evt_tx.send(LocaleWorkerEvent::Ready {
                            notif_id: None,
                            locale: norm,
                            catalog,
                        });
                    }
                }
                Ok(None) => {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: None,
                        locale: norm.clone(),
                        error: format!("No installed language pack found for locale `{norm}`"),
                    });
                }
                Err(err) => {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: None,
                        locale: norm,
                        error: err,
                    });
                }
            }
            notify();
        }
        LocaleWorkerRequest::InstallAndActivate {
            notif_id,
            extension_id,
            locale,
        } => {
            let norm = normalize_locale_tag(&locale);
            let Some(ext_id) = ExtensionId::parse(&extension_id) else {
                let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                    notif_id: Some(notif_id),
                    locale: norm,
                    error: format!("Invalid language pack ID `{extension_id}`"),
                });
                notify();
                return;
            };

            let _ = evt_tx.try_send(LocaleWorkerEvent::Progress {
                notif_id,
                locale: norm.clone(),
                message: format!("Fetching {extension_id} metadata from open-vsx.org..."),
            });
            notify();

            let detail = match client.extension_detail(&ext_id.publisher, &ext_id.name, None) {
                Ok(d) => d,
                Err(err) => {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: Some(notif_id),
                        locale: norm,
                        error: format!("Open VSX lookup failed for {extension_id}: {err}"),
                    });
                    notify();
                    return;
                }
            };
            let Some(dl_url) = detail.download_url() else {
                let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                    notif_id: Some(notif_id),
                    locale: norm,
                    error: format!("Open VSX package {extension_id} has no download URL"),
                });
                notify();
                return;
            };

            let _ = evt_tx.try_send(LocaleWorkerEvent::Progress {
                notif_id,
                locale: norm.clone(),
                message: format!("Downloading {extension_id} from open-vsx.org..."),
            });
            notify();

            let bytes = match client.download_vsix(dl_url) {
                Ok(b) => b,
                Err(err) => {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: Some(notif_id),
                        locale: norm,
                        error: format!("Download failed for {extension_id}: {err}"),
                    });
                    notify();
                    return;
                }
            };

            let tmp_path = registry
                .root_dir()
                .join(format!(".tmp-nls-{}-{}.vsix", ext_id.publisher, ext_id.name));
            if let Some(parent) = tmp_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Err(err) = fs::write(&tmp_path, &bytes) {
                let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                    notif_id: Some(notif_id),
                    locale: norm,
                    error: format!("Failed to save temporary .vsix: {err}"),
                });
                notify();
                return;
            }

            let install_res = registry.install_vsix_file(&tmp_path);
            let _ = fs::remove_file(&tmp_path);
            let installed = match install_res {
                Ok(pkg) => pkg,
                Err(err) => {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: Some(notif_id),
                        locale: norm,
                        error: format!("Failed to unpack language pack: {err}"),
                    });
                    notify();
                    return;
                }
            };

            match load_catalog_from_pack_dir(&norm, &installed.install_dir) {
                Ok(catalog) => {
                    if let Some(argv) = argv_path
                        && let Err(err) = write_argv_locale(argv, Some(&norm))
                    {
                        let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                            notif_id: Some(notif_id),
                            locale: norm,
                            error: format!("Installed pack, but failed to update argv.json: {err}"),
                        });
                        notify();
                        return;
                    }
                    let _ = evt_tx.send(LocaleWorkerEvent::Ready {
                        notif_id: Some(notif_id),
                        locale: norm,
                        catalog,
                    });
                }
                Err(err) => {
                    let _ = evt_tx.send(LocaleWorkerEvent::Failed {
                        notif_id: Some(notif_id),
                        locale: norm,
                        error: err,
                    });
                }
            }
            notify();
        }
    }
}

/// Loads a single unpacked language pack directory into an immutable [`Arc<NlsCatalog>`].
pub fn load_catalog_from_pack_dir(locale: &str, pack_dir: &Path) -> Result<Arc<NlsCatalog>, String> {
    let norm = normalize_locale_tag(locale);
    let pack = load_language_pack(pack_dir, Some(&norm))
        .map_err(|err| format!("Failed to parse language pack `{}`: {err}", pack_dir.display()))?;
    let Some(pack) = pack else {
        return Err(format!(
            "No localization bundle matching `{norm}` found in `{}`",
            pack_dir.display()
        ));
    };
    Ok(Arc::new(NlsCatalog::from_contents(
        norm,
        pack.main_translations.contents,
    )))
}

/// Scans `registry_dir` for installed language packs matching `locale` and builds an
/// [`Arc<NlsCatalog>`].
pub fn load_installed_locale_catalog(
    registry_dir: &Path,
    locale: &str,
) -> Result<Option<Arc<NlsCatalog>>, String> {
    let norm = normalize_locale_tag(locale);
    if norm == "en" {
        return Ok(Some(NlsCatalog::english_arc()));
    }
    let registry = ExtensionRegistry::new(registry_dir.to_path_buf());
    let records = registry.list_enabled().unwrap_or_default();
    for rec in records {
        if let Ok(Some(pack)) = load_language_pack(&rec.install_dir, Some(&norm)) {
            return Ok(Some(Arc::new(NlsCatalog::from_contents(
                norm,
                pack.main_translations.contents,
            ))));
        }
    }
    Ok(None)
}

/// Returns the normalized locale tags that already have an installed enabled language pack under
/// `registry_dir` (called strictly on background threads or startup — never inside `ui()`).
#[must_use]
pub fn list_installed_locales(registry_dir: &Path) -> Vec<String> {
    let mut locales = Vec::new();
    let registry = ExtensionRegistry::new(registry_dir.to_path_buf());
    for rec in registry.list_enabled().unwrap_or_default() {
        for loc in &rec.contributes.localizations {
            let norm = normalize_locale_tag(&loc.language_id);
            if !norm.is_empty() && norm != "en" && !locales.contains(&norm) {
                locales.push(norm);
            }
        }
    }
    locales
}
