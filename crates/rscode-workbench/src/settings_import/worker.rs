//! Background `std::thread` worker for external editor discovery, lossless import,
//! `open-vsx.org` extension migration, and clean offline static asset copy fallback
//! (`ADR-0002`, `ADR-0007` Decision C / `DRS-338`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use cpui::Waker;
use rscode_vsix::{ExtensionId, ExtensionRegistry, HttpTransport, OpenVsxClient, VsixError};
use rscode_workspace::import::{
    DiscoveryRoots, ExtensionCandidate, ExtensionClassification, ExternalEditorSource,
    ImportReport, ImportSelection, ImportTargets, StaticCopyOutcome, copy_static_extension_clean,
    discover_external_editors_with_roots, run_local_import,
};
use rscode_workspace::nls::{NlsCatalog, normalize_locale_tag, write_argv_locale};
use rscode_workspace::{mutate_jsonc_setting, read_jsonc_setting};
use serde_json::Value;

const WORKER_CAP: usize = 16;

/// Request dispatched from the UI thread to [`SettingsImportWorker`].
pub enum ImportWorkerRequest {
    /// Scan disk off-thread for installed VS Code / Insiders / Cursor / VSCodium profiles.
    ScanSources {
        /// Parameterized roots (host defaults or test temp dirs).
        roots: DiscoveryRoots,
    },
    /// Check once whether the first-launch welcome toast should be offered.
    CheckWelcomeOffer {
        /// Parameterized roots.
        roots: DiscoveryRoots,
        /// Target `rscode` user `settings.json`.
        settings_path: PathBuf,
    },
    /// Execute a full migration for selected asset categories off the UI thread.
    RunImport {
        /// Chosen external editor profile.
        source: ExternalEditorSource,
        /// Destination `rscode` paths.
        targets: ImportTargets,
        /// Selected asset checkboxes.
        selection: ImportSelection,
        /// Progress notification toast ID.
        notif_id: u64,
    },
}

/// Event emitted from [`SettingsImportWorker`] back to the UI thread.
pub enum ImportWorkerEvent {
    /// Completed discovery scan.
    SourcesScanned(Vec<ExternalEditorSource>),
    /// First-launch welcome toast should be shown (marker already persisted to `settings.json`).
    WelcomeOfferReady {
        /// Discovered external editors.
        sources: Vec<ExternalEditorSource>,
    },
    /// Incremental progress update for an in-flight import.
    Progress {
        /// Notification toast ID.
        notif_id: u64,
        /// Human-readable status line.
        message: String,
    },
    /// Import finished with summary report and preloaded hot-reload payloads.
    Complete {
        /// Notification toast ID.
        notif_id: u64,
        /// Full import/skip summary.
        report: Box<ImportReport>,
        /// Updated user `settings.json` text (when changed or read).
        settings_jsonc: Option<String>,
        /// Updated user `keybindings.json` text (when changed or read).
        keybindings_jsonc: Option<String>,
        /// Pre-built immutable `NlsCatalog` when a language pack was imported.
        nls_catalog: Option<Arc<NlsCatalog>>,
        /// Normalized locale persisted to `argv.json`.
        imported_locale: Option<String>,
        /// Whether extension registry assets should be refreshed/mounted.
        should_reload_extensions: bool,
    },
    /// Fatal import error.
    Failed {
        /// Notification toast ID.
        notif_id: u64,
        /// Human-readable error message.
        error: String,
    },
}

/// Handle to the dedicated `rscode-import-worker` background thread.
pub struct SettingsImportWorker {
    tx: SyncSender<ImportWorkerRequest>,
    rx: Receiver<ImportWorkerEvent>,
}

impl SettingsImportWorker {
    /// Spawns a background import worker using `transport` for `open-vsx.org` resolution.
    #[must_use]
    pub fn spawn(transport: Arc<dyn HttpTransport>, waker: Arc<Mutex<Option<Waker>>>) -> Self {
        let (req_tx, req_rx) = mpsc::sync_channel::<ImportWorkerRequest>(WORKER_CAP);
        let (evt_tx, evt_rx) = mpsc::sync_channel::<ImportWorkerEvent>(WORKER_CAP);

        let _ = thread::Builder::new()
            .name("rscode-import-worker".to_owned())
            .spawn(move || {
                let client = OpenVsxClient::with_transport(SharedTransport(transport));
                let notify = || {
                    if let Ok(guard) = waker.lock()
                        && let Some(w) = guard.as_ref()
                    {
                        w.wake();
                    }
                };
                while let Ok(req) = req_rx.recv() {
                    handle_request(&client, &evt_tx, &notify, req);
                }
            });

        Self {
            tx: req_tx,
            rx: evt_rx,
        }
    }

    /// Sends a request without blocking the UI thread.
    pub fn send(&self, req: ImportWorkerRequest) {
        let _ = self.tx.try_send(req);
    }

    /// Polls the next worker event without blocking.
    pub fn try_recv(&self) -> Result<ImportWorkerEvent, TryRecvError> {
        self.rx.try_recv()
    }
}

struct SharedTransport(Arc<dyn HttpTransport>);

impl HttpTransport for SharedTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.0.get_bytes(url)
    }
}

/// Checks whether `settingsImport.offered` is already set or `settings.json` exists; if not,
/// persists `settingsImport.offered = true` atomically and returns `true` so the welcome toast
/// is offered strictly once.
pub fn claim_welcome_offer_marker(settings_path: &Path) -> bool {
    if settings_path.exists() {
        // Existing user configuration: never nag with the first-launch toast.
        if let Ok(raw) = fs::read_to_string(settings_path)
            && read_jsonc_setting(&raw, &["settingsImport.offered"])
                .ok()
                .flatten()
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        {
            return false;
        }
        return false;
    }

    let updated = match mutate_jsonc_setting(
        "",
        &["settingsImport.offered"],
        Some(&Value::Bool(true)),
    ) {
        Ok(text) => text,
        Err(_) => return false,
    };
    if let Some(parent) = settings_path.parent()
        && !parent.as_os_str().is_empty()
        && fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    fs::write(settings_path, format!("{}\n", updated.trim_end())).is_ok()
}

fn handle_request(
    client: &OpenVsxClient<SharedTransport>,
    evt_tx: &SyncSender<ImportWorkerEvent>,
    notify: &dyn Fn(),
    req: ImportWorkerRequest,
) {
    match req {
        ImportWorkerRequest::ScanSources { roots } => {
            let sources = discover_external_editors_with_roots(&roots);
            let _ = evt_tx.send(ImportWorkerEvent::SourcesScanned(sources));
            notify();
        }
        ImportWorkerRequest::CheckWelcomeOffer {
            roots,
            settings_path,
        } => {
            if settings_path.exists() {
                return;
            }
            let sources = discover_external_editors_with_roots(&roots);
            if sources.is_empty() {
                return;
            }
            if claim_welcome_offer_marker(&settings_path) {
                let _ = evt_tx.send(ImportWorkerEvent::WelcomeOfferReady { sources });
                notify();
            }
        }
        ImportWorkerRequest::RunImport {
            source,
            targets,
            selection,
            notif_id,
        } => {
            let _ = evt_tx.try_send(ImportWorkerEvent::Progress {
                notif_id,
                message: format!("Importing from {}...", source.display_name),
            });
            notify();

            let mut report = run_local_import(&source, &targets, selection);
            let mut should_reload_extensions = false;
            let mut imported_locale = None;
            let mut nls_catalog = None;

            if selection.extensions && !report.extension_candidates.is_empty() {
                if let Some(reg_dir) = targets.extensions_registry_dir.as_deref() {
                    let candidates = report.extension_candidates.clone();
                    let (imported, skipped, details, any_mounted) =
                        migrate_extensions(client, reg_dir, &candidates, notif_id, evt_tx, notify);
                    report.extensions.imported += imported;
                    report.extensions.skipped += skipped;
                    report.extensions.details.extend(details);
                    should_reload_extensions = any_mounted;
                } else {
                    report.extensions.skipped += report.extension_candidates.len();
                    report
                        .extensions
                        .details
                        .push("No extension registry directory configured".to_owned());
                }
            }

            if selection.extensions
                && let Some(locale) = report.detected_locale.clone()
                && let Some(reg_dir) = targets.extensions_registry_dir.as_deref()
            {
                let norm = normalize_locale_tag(&locale);
                if norm != "en"
                    && let Ok(Some(catalog)) =
                        crate::nls::load_installed_locale_catalog(reg_dir, &norm)
                {
                    if let Some(argv_path) = targets.argv_path.as_deref()
                        && let Err(err) = write_argv_locale(argv_path, Some(&norm))
                    {
                        report.errors.push(format!("argv.json: {err}"));
                    }
                    imported_locale = Some(norm);
                    nls_catalog = Some(catalog);
                }
            }

            let settings_jsonc = if selection.settings || selection.recents_and_layout {
                targets
                    .settings_path
                    .as_deref()
                    .and_then(|p| fs::read_to_string(p).ok())
            } else {
                None
            };
            let keybindings_jsonc = if selection.keybindings {
                targets
                    .keybindings_path
                    .as_deref()
                    .and_then(|p| fs::read_to_string(p).ok())
            } else {
                None
            };

            let _ = evt_tx.send(ImportWorkerEvent::Complete {
                notif_id,
                report: Box::new(report),
                settings_jsonc,
                keybindings_jsonc,
                nls_catalog,
                imported_locale,
                should_reload_extensions,
            });
            notify();
        }
    }
}

fn migrate_extensions(
    client: &OpenVsxClient<SharedTransport>,
    registry_dir: &Path,
    candidates: &[ExtensionCandidate],
    notif_id: u64,
    evt_tx: &SyncSender<ImportWorkerEvent>,
    notify: &dyn Fn(),
) -> (usize, usize, Vec<String>, bool) {
    let registry = ExtensionRegistry::new(registry_dir.to_path_buf());
    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut details = Vec::new();
    let mut any_mounted = false;

    for cand in candidates {
        if !cand.classification.is_compatible() {
            skipped += 1;
            let reason = match cand.classification {
                ExtensionClassification::ProprietarySkipped => "proprietary/AI",
                _ => "JS-only",
            };
            details.push(format!("Skipped {} ({reason})", cand.id));
            continue;
        }

        let _ = evt_tx.try_send(ImportWorkerEvent::Progress {
            notif_id,
            message: format!("Resolving {} via open-vsx.org...", cand.id),
        });
        notify();

        if try_install_from_open_vsx(client, &registry, cand) {
            imported += 1;
            any_mounted = true;
            details.push(format!("Installed {} from open-vsx.org", cand.id));
            continue;
        }

        // Clean read-only offline static asset copy fallback (strips `__metadata`, zero JS exec).
        if cand.classification.allows_offline_static_copy()
            && let Some(src_dir) = cand.install_dir.as_deref()
        {
            match copy_static_extension_clean(src_dir, registry_dir, &cand.id) {
                Ok(StaticCopyOutcome::Copied) => {
                    imported += 1;
                    any_mounted = true;
                    details.push(format!(
                        "Offline clean static copy for {} (__metadata stripped)",
                        cand.id
                    ));
                }
                Ok(StaticCopyOutcome::SkippedAlreadyInstalled) => {
                    skipped += 1;
                    details.push(format!("Already installed {}", cand.id));
                }
                Err(err) => {
                    skipped += 1;
                    details.push(format!("Skipped {} (offline copy failed: {err})", cand.id));
                }
            }
        } else {
            skipped += 1;
            details.push(format!("Skipped {} (not available on open-vsx.org)", cand.id));
        }
    }

    (imported, skipped, details, any_mounted)
}

fn try_install_from_open_vsx(
    client: &OpenVsxClient<SharedTransport>,
    registry: &ExtensionRegistry,
    cand: &ExtensionCandidate,
) -> bool {
    let Some(ext_id) = ExtensionId::parse(&cand.id) else {
        return false;
    };
    let target_dir = registry.root_dir().join(ext_id.dir_key());
    if target_dir.is_dir() {
        // Already installed; caller should count cleanly via fallback or treat as skipped.
        return false;
    }
    let Ok(detail) = client.extension_detail(&ext_id.publisher, &ext_id.name, None) else {
        return false;
    };
    let Some(dl_url) = detail.download_url() else {
        return false;
    };
    let Ok(bytes) = client.download_vsix(dl_url) else {
        return false;
    };
    let tmp_path = registry.root_dir().join(format!(
        ".tmp-import-{}-{}.vsix",
        ext_id.publisher, ext_id.name
    ));
    if let Some(parent) = tmp_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::write(&tmp_path, &bytes).is_err() {
        return false;
    }
    let ok = registry.install_vsix_file(&tmp_path).is_ok();
    let _ = fs::remove_file(&tmp_path);
    ok
}
