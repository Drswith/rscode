//! Workbench NLS runtime integration, live `Arc<NlsCatalog>` hot-swap, and `Configure Display
//! Language` (`workbench.action.configureLocale`) (`ADR-0007` Decisions A & B / `DRS-337`).

pub mod keys;
pub mod picker;
pub mod worker;

use std::path::Path;
use std::sync::Arc;

use rscode_vsix::{CurlTransport, HttpTransport};
use rscode_workspace::nls::{
    NlsCatalog, NlsKey, normalize_locale_tag, resolve_desktop_locale, write_argv_locale,
};

use crate::WorkbenchApp;
use crate::notifications::{NotificationProgress, NotificationSeverity, NotificationSource};
use crate::quick_input::QuickInputMode;

pub use worker::{
    LocaleWorker, LocaleWorkerEvent, LocaleWorkerRequest, list_installed_locales,
    load_catalog_from_pack_dir, load_installed_locale_catalog,
};

impl WorkbenchApp {
    /// Borrows the active immutable [`NlsCatalog`] with zero allocations.
    #[must_use]
    pub fn nls(&self) -> &NlsCatalog {
        &self.nls_catalog
    }

    /// Resolves a compile-time [`NlsKey`] to its pre-stripped plain string with zero heap
    /// allocations (returning `key.default_en` in `O(1)` when untranslated).
    #[must_use]
    pub fn tr(&self, key: NlsKey) -> &str {
        self.nls_catalog.lookup_plain(key)
    }

    /// Resolves a compile-time [`NlsKey`] to `(plain_label, mnemonic)` with zero allocations.
    #[must_use]
    pub fn tr_mnemonic(&self, key: NlsKey) -> (&str, Option<char>) {
        self.nls_catalog.lookup_mnemonic(key)
    }

    /// Atomically swaps the active [`Arc<NlsCatalog>`] for zero-restart live localization.
    ///
    /// Invalidates the macOS `NSMenu` fingerprint automatically because
    /// [`Self::menubar_state_fingerprint`] hashes `nls_catalog.locale()` and `entry_count()`.
    pub fn set_nls_catalog(&mut self, catalog: Arc<NlsCatalog>) {
        self.nls_catalog = catalog;
    }

    /// Overrides the injectable `argv.json` path (used by desktop launch & headless tests).
    pub fn set_argv_path(&mut self, path: Option<std::path::PathBuf>) {
        self.argv_path = path;
    }

    /// Returns the active `argv.json` path, if configured.
    #[must_use]
    pub fn argv_path(&self) -> Option<&Path> {
        self.argv_path.as_deref()
    }

    /// Returns the extension registry directory used for language packs.
    #[must_use]
    pub fn extensions_registry_dir(&self) -> std::path::PathBuf {
        self.extensions.effective_registry_dir()
    }

    /// Overrides the HTTP transport used by `Configure Display Language` (for deterministic tests).
    pub fn set_locale_transport(&mut self, transport: Arc<dyn HttpTransport>) {
        self.locale_transport = Some(transport);
        self.locale_worker = None;
    }

    /// Resolves desktop locale (`CLI --locale > argv.json > OS > "en"`) and loads any installed
    /// matching language pack off-thread (or synchronously during startup if already unpacked).
    pub fn init_desktop_locale(&mut self, cli_locale: Option<&str>) {
        let resolved = resolve_desktop_locale(cli_locale, self.argv_path.as_deref());
        if resolved.is_english() {
            self.set_nls_catalog(NlsCatalog::english_arc());
            return;
        }
        let reg_dir = self.extensions_registry_dir();
        if let Ok(Some(catalog)) = load_installed_locale_catalog(&reg_dir, &resolved.tag) {
            self.set_nls_catalog(catalog);
        }
    }

    /// Loads and immediately activates a language pack directly from `pack_dir`, optionally
    /// persisting `"locale"` into `argv.json` via lossless CST editing.
    pub fn apply_locale_from_pack_dir(
        &mut self,
        locale: &str,
        pack_dir: &Path,
        persist_argv: bool,
    ) -> Result<usize, String> {
        let norm = normalize_locale_tag(locale);
        let catalog = load_catalog_from_pack_dir(&norm, pack_dir)?;
        let count = catalog.entry_count();
        if persist_argv
            && let Some(argv) = self.argv_path.as_deref()
        {
            write_argv_locale(argv, Some(&norm))
                .map_err(|err| format!("Failed to update argv.json: {err}"))?;
        }
        self.set_nls_catalog(catalog);
        Ok(count)
    }

    /// Opens the `Configure Display Language` QuickInput picker.
    pub fn open_configure_locale_picker(&mut self) {
        self.quick_input_open = true;
        self.quick_input_mode = QuickInputMode::ConfigureLocale;
        self.quick_input_query.clear();
        self.quick_input_selected = 0;
        self.quick_input_from_command_center = false;
    }

    /// Handles selection of a locale in `Configure Display Language`.
    ///
    /// - `"en"`: writes `argv.json` (when configured) and swaps to `NlsCatalog::english_arc()`.
    /// - Already installed: writes `argv.json` and loads/swaps `Arc<NlsCatalog>` immediately.
    /// - Uninstalled: spawns/dispatches background `open-vsx.org` download with a progress Toast.
    pub fn select_display_locale(
        &mut self,
        locale: &str,
        extension_id: Option<&str>,
        installed: bool,
    ) {
        let norm = normalize_locale_tag(locale);
        if norm == "en" {
            if let Some(argv) = self.argv_path.as_deref() {
                let _ = write_argv_locale(argv, Some("en"));
            }
            self.set_nls_catalog(NlsCatalog::english_arc());
            self.notifications.push(
                NotificationSeverity::Info,
                "Display language set to English (en).".to_owned(),
                NotificationSource::System("Localization".to_owned()),
                NotificationProgress::None,
                Vec::new(),
                Vec::new(),
                false,
                None,
            );
            return;
        }

        let reg_dir = self.extensions_registry_dir();
        if installed {
            match load_installed_locale_catalog(&reg_dir, &norm) {
                Ok(Some(catalog)) => {
                    if let Some(argv) = self.argv_path.as_deref() {
                        let _ = write_argv_locale(argv, Some(&norm));
                    }
                    self.set_nls_catalog(catalog);
                    self.notifications.push(
                        NotificationSeverity::Info,
                        format!("Display language switched to {norm}."),
                        NotificationSource::System("Localization".to_owned()),
                        NotificationProgress::None,
                        Vec::new(),
                        Vec::new(),
                        false,
                        None,
                    );
                    return;
                }
                Ok(None) => {}
                Err(err) => {
                    self.notifications.push(
                        NotificationSeverity::Error,
                        format!("Failed to load language pack `{norm}`: {err}"),
                        NotificationSource::System("Localization".to_owned()),
                        NotificationProgress::None,
                        Vec::new(),
                        Vec::new(),
                        false,
                        None,
                    );
                    return;
                }
            }
        }

        let Some(ext_id) = extension_id else {
            self.notifications.push(
                NotificationSeverity::Warning,
                format!("No Open VSX language pack known for locale `{norm}`."),
                NotificationSource::System("Localization".to_owned()),
                NotificationProgress::None,
                Vec::new(),
                Vec::new(),
                false,
                None,
            );
            return;
        };

        let progress_key = format!("nls:{norm}");
        let notif_id = self
            .notifications
            .upsert_progress(
                progress_key,
                NotificationSeverity::Info,
                NotificationSource::Extension(ext_id.to_owned()),
                format!("Installing language pack {ext_id} from open-vsx.org..."),
                None,
                None,
                false,
            )
            .0;
        self.ensure_locale_worker()
            .send(LocaleWorkerRequest::InstallAndActivate {
                notif_id,
                extension_id: ext_id.to_owned(),
                locale: norm,
            });
    }

    fn ensure_locale_worker(&mut self) -> &LocaleWorker {
        if self.locale_worker.is_none() {
            let reg_dir = self.extensions_registry_dir();
            let argv_path = self.argv_path.clone();
            let transport: Arc<dyn HttpTransport> = self
                .locale_transport
                .clone()
                .unwrap_or_else(|| Arc::new(CurlTransport));
            self.locale_worker = Some(LocaleWorker::spawn(
                reg_dir,
                argv_path,
                transport,
                Arc::clone(&self.shared_waker),
            ));
        }
        self.locale_worker
            .as_ref()
            .expect("locale worker initialized")
    }

    /// Drains pending background language pack events without blocking `ui()`.
    pub(crate) fn poll_locale_worker(&mut self) {
        let Some(worker) = self.locale_worker.as_ref() else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(evt) = worker.try_recv() {
            events.push(evt);
        }
        for evt in events {
            match evt {
                LocaleWorkerEvent::Progress { notif_id: _, locale, message } => {
                    let key = format!("nls:{locale}");
                    self.notifications.upsert_progress(
                        key,
                        NotificationSeverity::Info,
                        NotificationSource::System("Localization".to_owned()),
                        String::new(),
                        Some(message),
                        None,
                        false,
                    );
                }
                LocaleWorkerEvent::Ready {
                    notif_id,
                    locale,
                    catalog,
                } => {
                    let count = catalog.entry_count();
                    self.set_nls_catalog(catalog);
                    if notif_id.is_some() {
                        let key = format!("nls:{locale}");
                        let _ = self.notifications.finish_progress(
                            &key,
                            Some(format!(
                                "Display language switched to {locale} ({count} strings)."
                            )),
                        );
                    }
                    self.notifications.push(
                        NotificationSeverity::Info,
                        format!("Display language switched to {locale} ({count} strings)."),
                        NotificationSource::System("Localization".to_owned()),
                        NotificationProgress::None,
                        Vec::new(),
                        Vec::new(),
                        false,
                        None,
                    );
                }
                LocaleWorkerEvent::Failed { notif_id: _, locale, error } => {
                    let key = format!("nls:{locale}");
                    let _ = self.notifications.finish_progress(&key, Some(error.clone()));
                    self.notifications.push(
                        NotificationSeverity::Error,
                        error,
                        NotificationSource::System("Localization".to_owned()),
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
}
