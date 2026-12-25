//! Workbench import wizard, once-only first-launch welcome toast, and live hot-reload
//! integration for `Preferences: Import from VS Code, Cursor or VSCodium…`
//! (`ADR-0007` Decision C / `DRS-338`).
//!
//! Zero main-thread disk I/O inside `ui()`: discovery, lossless merging, `open-vsx.org`
//! resolution, clean static copies, and language pack loading all run on `SettingsImportWorker`.

pub mod picker;
pub mod worker;

use std::path::PathBuf;
use std::sync::Arc;

use rscode_vsix::{CurlTransport, HttpTransport};
use rscode_workspace::CommandId;
use rscode_workspace::import::{
    DiscoveryRoots, ExternalEditorSource, ImportReport, ImportSelection, ImportTargets,
};

use crate::WorkbenchApp;
use crate::notifications::{
    NotificationAction, NotificationActionKind, NotificationProgress, NotificationSeverity,
    NotificationSource,
};
use crate::quick_input::QuickInputMode;

pub use picker::{SettingsImportAction, apply_settings_import_action, settings_import_items};
pub use worker::{
    ImportWorkerEvent, ImportWorkerRequest, SettingsImportWorker, claim_welcome_offer_marker,
};

/// Active step shown inside `QuickInputMode::SettingsImport`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsImportStep {
    /// Background disk scan in flight.
    #[default]
    Scanning,
    /// Choosing one of the discovered external editors.
    SelectSource,
    /// Toggling the 5 importable asset categories before confirming.
    SelectAssets,
}

/// Persistent workbench state for the external editor import wizard.
pub struct SettingsImportState {
    /// Current wizard step.
    pub step: SettingsImportStep,
    /// Discovered external editor profiles from the latest background scan.
    pub sources: Vec<ExternalEditorSource>,
    /// Index of the selected source inside `sources`.
    pub selected_source_idx: usize,
    /// Multi-select checkboxes for the 5 importable asset categories.
    pub selection: ImportSelection,
    /// Most recent completed import report (useful for diagnostics & tests).
    pub last_report: Option<ImportReport>,
    /// Newly imported local `file://` recent folders appended after existing recents.
    pub imported_recents: Vec<PathBuf>,
    /// Whether the once-only welcome toast check has already been dispatched this session.
    welcome_checked: bool,
    /// Optional custom discovery roots override (used in deterministic temp-dir tests).
    discovery_roots: Option<DiscoveryRoots>,
    /// Optional custom HTTP transport override for `open-vsx.org` resolution.
    transport: Option<Arc<dyn HttpTransport>>,
    /// Optional explicit destination path overrides (for deterministic tests).
    target_overrides: Option<ImportTargets>,
    /// Background worker handle (spawned lazily off-thread).
    worker: Option<SettingsImportWorker>,
}

impl Default for SettingsImportState {
    fn default() -> Self {
        Self {
            step: SettingsImportStep::Scanning,
            sources: Vec::new(),
            selected_source_idx: 0,
            selection: ImportSelection::all(),
            last_report: None,
            imported_recents: Vec::new(),
            welcome_checked: false,
            discovery_roots: None,
            transport: None,
            target_overrides: None,
            worker: None,
        }
    }
}

impl SettingsImportState {
    /// Returns the currently selected external editor source, if any.
    #[must_use]
    pub fn selected_source(&self) -> Option<&ExternalEditorSource> {
        self.sources.get(self.selected_source_idx)
    }
}

impl WorkbenchApp {
    /// Overrides the discovery roots used by the import wizard and welcome toast probe.
    pub fn set_import_discovery_roots(&mut self, roots: DiscoveryRoots) {
        self.settings_import.discovery_roots = Some(roots);
        self.settings_import.welcome_checked = false;
    }

    /// Overrides the HTTP transport used for `open-vsx.org` extension migration.
    pub fn set_import_transport(&mut self, transport: Arc<dyn HttpTransport>) {
        self.settings_import.transport = Some(transport);
        self.settings_import.worker = None;
    }

    /// Overrides destination `rscode` paths used during import (for deterministic tests).
    pub fn set_import_target_paths(&mut self, targets: ImportTargets) {
        self.settings_import.target_overrides = Some(targets);
    }

    /// Returns the most recent completed [`ImportReport`], if any.
    #[must_use]
    pub fn last_import_report(&self) -> Option<&ImportReport> {
        self.settings_import.last_report.as_ref()
    }

    /// Returns imported local `file://` recent folders appended after existing recents.
    #[must_use]
    pub fn imported_recents(&self) -> &[PathBuf] {
        &self.settings_import.imported_recents
    }

    /// Opens the multi-select external editor import wizard (`QuickInputMode::SettingsImport`)
    /// and starts a non-blocking background disk scan.
    pub fn open_settings_import_wizard(&mut self) {
        self.quick_input_open = true;
        self.quick_input_mode = QuickInputMode::SettingsImport;
        self.quick_input_query.clear();
        self.quick_input_selected = 0;
        self.quick_input_from_command_center = false;
        self.settings_import.selection = ImportSelection::all();
        self.settings_import.step = SettingsImportStep::Scanning;
        self.trigger_settings_import_scan();
    }

    /// Dispatches a non-blocking background scan of installed external editors.
    pub(crate) fn trigger_settings_import_scan(&mut self) {
        let roots = self
            .settings_import
            .discovery_roots
            .clone()
            .unwrap_or_else(DiscoveryRoots::host_defaults);
        self.ensure_import_worker()
            .send(ImportWorkerRequest::ScanSources { roots });
    }

    /// Dispatches a once-only first-launch check for external editor configs.
    ///
    /// When user `settings.json` does not exist yet and at least one supported editor is
    /// detected, the background worker atomically writes `"settingsImport.offered": true` and
    /// emits a non-blocking welcome Toast with an `Import...` button.
    pub fn maybe_offer_settings_import_once(&mut self) {
        if self.settings_import.welcome_checked {
            return;
        }
        self.settings_import.welcome_checked = true;
        let Some(settings_path) = self.effective_import_targets().settings_path else {
            return;
        };
        let roots = self
            .settings_import
            .discovery_roots
            .clone()
            .unwrap_or_else(DiscoveryRoots::host_defaults);
        self.ensure_import_worker()
            .send(ImportWorkerRequest::CheckWelcomeOffer {
                roots,
                settings_path,
            });
    }

    /// Launches the background import job for the currently selected source & checkboxes.
    pub fn start_selected_settings_import(&mut self) {
        let Some(source) = self.settings_import.selected_source().cloned() else {
            return;
        };
        let selection = self.settings_import.selection;
        let targets = self.effective_import_targets();
        let progress_key = "settings-import".to_owned();
        let notif_id = self
            .notifications
            .upsert_progress(
                progress_key,
                NotificationSeverity::Info,
                NotificationSource::System("Settings Import".to_owned()),
                format!("Importing from {}...", source.display_name),
                None,
                None,
                false,
            )
            .0;
        self.ensure_import_worker()
            .send(ImportWorkerRequest::RunImport {
                source,
                targets,
                selection,
                notif_id,
            });
    }

    fn effective_import_targets(&self) -> ImportTargets {
        if let Some(ov) = &self.settings_import.target_overrides {
            return ov.clone();
        }
        let settings_path = self
            .settings_path
            .clone()
            .or_else(rscode_workspace::default_user_settings_path);
        let snippets_dir = settings_path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|dir| dir.join("snippets"));
        ImportTargets {
            settings_path,
            keybindings_path: self
                .keybindings_path
                .clone()
                .or_else(rscode_workspace::default_user_keybindings_path),
            snippets_dir,
            extensions_registry_dir: Some(self.extensions_registry_dir()),
            argv_path: self
                .argv_path()
                .map(PathBuf::from)
                .or_else(rscode_workspace::nls::default_argv_path),
            existing_recents: self.settings_import.imported_recents.clone(),
        }
    }

    fn ensure_import_worker(&mut self) -> &SettingsImportWorker {
        if self.settings_import.worker.is_none() {
            let transport: Arc<dyn HttpTransport> = self
                .settings_import
                .transport
                .clone()
                .unwrap_or_else(|| Arc::new(CurlTransport));
            self.settings_import.worker = Some(SettingsImportWorker::spawn(
                transport,
                Arc::clone(&self.shared_waker),
            ));
        }
        self.settings_import
            .worker
            .as_ref()
            .expect("settings import worker initialized")
    }

    /// Drains pending background import events without blocking `ui()`.
    pub(crate) fn poll_settings_import_worker(&mut self) {
        let Some(worker) = self.settings_import.worker.as_ref() else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(evt) = worker.try_recv() {
            events.push(evt);
        }
        for evt in events {
            match evt {
                ImportWorkerEvent::SourcesScanned(sources) => {
                    self.settings_import.sources = sources;
                    self.settings_import.selected_source_idx = 0;
                    self.settings_import.step = SettingsImportStep::SelectSource;
                    self.quick_input_selected = 0;
                }
                ImportWorkerEvent::WelcomeOfferReady { sources } => {
                    let first_name = sources
                        .first()
                        .map_or("VS Code", |s| s.display_name)
                        .to_owned();
                    self.settings_import.sources = sources;
                    self.notifications.push(
                        NotificationSeverity::Info,
                        format!(
                            "Detected {first_name} configuration. Import settings, shortcuts, themes & language packs?"
                        ),
                        NotificationSource::System("Settings Import".to_owned()),
                        NotificationProgress::None,
                        vec![NotificationAction {
                            label: "Import...".to_owned(),
                            is_primary: true,
                            kind: NotificationActionKind::Command(
                                CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR,
                            ),
                        }],
                        Vec::new(),
                        false,
                        None,
                    );
                }
                ImportWorkerEvent::Progress { notif_id: _, message } => {
                    self.notifications.upsert_progress(
                        "settings-import".to_owned(),
                        NotificationSeverity::Info,
                        NotificationSource::System("Settings Import".to_owned()),
                        String::new(),
                        Some(message),
                        None,
                        false,
                    );
                }
                ImportWorkerEvent::Complete {
                    notif_id: _,
                    report,
                    settings_jsonc,
                    keybindings_jsonc,
                    nls_catalog,
                    imported_locale,
                    should_reload_extensions,
                } => {
                    self.apply_import_completion(
                        *report,
                        settings_jsonc,
                        keybindings_jsonc,
                        nls_catalog,
                        imported_locale,
                        should_reload_extensions,
                    );
                }
                ImportWorkerEvent::Failed { notif_id: _, error } => {
                    let _ = self
                        .notifications
                        .finish_progress("settings-import", Some(error.clone()));
                    self.notifications.push(
                        NotificationSeverity::Error,
                        error,
                        NotificationSource::System("Settings Import".to_owned()),
                        NotificationProgress::None,
                        Vec::new(),
                        Vec::new(),
                        false,
                        None,
                    );
                }
            }
        }
    }

    fn apply_import_completion(
        &mut self,
        report: ImportReport,
        settings_jsonc: Option<String>,
        keybindings_jsonc: Option<String>,
        nls_catalog: Option<Arc<rscode_workspace::nls::NlsCatalog>>,
        imported_locale: Option<String>,
        should_reload_extensions: bool,
    ) {
        if let Some(ref raw) = settings_jsonc {
            let _ = self.apply_settings_jsonc(Some(raw), None);
        }
        if let Some(kb_raw) = keybindings_jsonc {
            self.apply_user_keybindings_jsonc(Some(kb_raw));
        }
        if should_reload_extensions {
            self.refresh_installed_extensions();
        }
        if let Some(ref icon_theme) = report.layout_prefs.icon_theme {
            self.extensions.hot_reload.active_icon_theme_id = Some(icon_theme.clone());
        }
        if let Some(ref side) = report.layout_prefs.side_bar_location {
            self.side_bar_location = crate::layout::SideBarLocation::parse(side);
        }
        if let Some(ref panel) = report.layout_prefs.panel_location {
            self.panel_location = crate::layout::PanelLocation::parse(panel);
        }
        if let Some(visible) = report.layout_prefs.status_bar_visible {
            self.status_bar_visible = visible;
        }
        for path in &report.added_recents {
            if !self.settings_import.imported_recents.contains(path) {
                self.settings_import.imported_recents.push(path.clone());
            }
        }
        if let Some(catalog) = nls_catalog {
            self.set_nls_catalog(catalog);
        } else if let Some(locale) = imported_locale {
            self.locale_rt.record_installed(&locale);
        }

        let summary = report.summary_line();
        let severity = if report.errors.is_empty() {
            NotificationSeverity::Info
        } else {
            NotificationSeverity::Warning
        };
        let _ = self
            .notifications
            .finish_progress("settings-import", Some(summary.clone()));
        self.notifications.push(
            severity,
            summary,
            NotificationSource::System("Settings Import".to_owned()),
            NotificationProgress::None,
            Vec::new(),
            Vec::new(),
            false,
            None,
        );
        self.settings_import.last_report = Some(report);
    }
}
