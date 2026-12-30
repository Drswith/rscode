//! Extensions subsystem: Open VSX background worker, offline `.vsix` install,
//! sidebar UI, and `< 2 ms` zero-restart declarative hot reload (`DRS-304`, `ADR-0002`).

pub mod detail;
pub mod hot_reload;
pub mod icon_cache;
mod installed;
mod lang_bridge;
mod png_decode;
pub mod view;
mod worker;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cpui::Waker;
use rscode_vsix::{
    CurlTransport, ExtensionId, HttpTransport, InstalledVsixPackage,
    OpenVsxExtensionSummary,
};

use crate::{ActivityView, QuickInputMode, WorkbenchApp};
pub use detail::{ExtensionDetailState, ExtensionDetailSubTab, ExtensionDocLoaded};
pub use hot_reload::{HotReloadState, HotReloadSummary, MountedPackageAssets};
pub use icon_cache::{DETAIL_ICON_SIZE, ExtensionIconCache, LIST_ICON_SIZE};
use worker::{OpenVsxWorker, WorkerRequest};

/// Pre-formatted installed extension row rendered in the Extensions sidebar.
#[derive(Clone, Debug)]
pub struct ExtensionRecord {
    /// Parsed `.vsix` package metadata.
    pub pkg: InstalledVsixPackage,
    /// Whether this extension is currently disabled in `registry.json`.
    pub disabled: bool,
    /// Pre-formatted `"publisher.name · v1.2.3"` subtitle (zero steady-frame alloc).
    pub meta_line: String,
    /// Theme IDs contributed by this package (when enabled/mounted).
    pub theme_ids: Vec<String>,
    /// Icon theme IDs contributed by this package (when enabled/mounted).
    pub icon_theme_ids: Vec<String>,
}

impl ExtensionRecord {
    fn from_pkg(pkg: InstalledVsixPackage, disabled: bool, assets: Option<&MountedPackageAssets>) -> Self {
        let meta_line = format!("{} · v{}", pkg.id, pkg.version);
        let theme_ids = assets
            .map(|a| a.themes.iter().map(|t| t.id.clone()).collect())
            .unwrap_or_default();
        let icon_theme_ids = assets
            .map(|a| a.icon_themes.iter().map(|t| t.id.clone()).collect())
            .unwrap_or_default();
        Self {
            pkg,
            disabled,
            meta_line,
            theme_ids,
            icon_theme_ids,
        }
    }
}

/// Pre-formatted Open VSX search hit rendered in the Extensions sidebar.
#[derive(Clone, Debug)]
pub struct MarketplaceRow {
    /// Publisher namespace.
    pub namespace: String,
    /// Extension package name.
    pub name: String,
    /// Latest version string.
    pub version: String,
    /// Display title.
    pub title: String,
    /// Pre-formatted `"publisher.name · v1.2.3"` subtitle.
    pub meta_line: String,
    /// Normalized lowercase `<publisher>.<name>` key for O(1) installed lookup.
    pub dir_key: String,
    /// Short description.
    pub description: String,
}

impl From<OpenVsxExtensionSummary> for MarketplaceRow {
    fn from(s: OpenVsxExtensionSummary) -> Self {
        let dir_key = format!(
            "{}.{}",
            s.namespace.to_ascii_lowercase(),
            s.name.to_ascii_lowercase()
        );
        let title = s
            .display_name
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| s.name.clone());
        let meta_line = format!("{}.{} · v{}", s.namespace, s.name, s.version);
        Self {
            namespace: s.namespace,
            name: s.name,
            version: s.version,
            title,
            meta_line,
            dir_key,
            description: s.description.unwrap_or_default(),
        }
    }
}

/// User action emitted by [`view::render_extensions_sidebar`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtensionsAction {
    /// No action this frame.
    None,
    /// Run a debounced/live Open VSX search.
    Search(String),
    /// Download and install an extension from `open-vsx.org`.
    InstallMarketplace {
        /// Extension identifier.
        id: ExtensionId,
        /// Target version (empty = latest).
        version: String,
    },
    /// Uninstall an installed extension.
    Uninstall(ExtensionId),
    /// Enable or disable an installed extension.
    SetDisabled {
        /// Extension identifier.
        id: ExtensionId,
        /// `true` to disable, `false` to enable.
        disabled: bool,
    },
    /// Open the offline `.vsix` path Quick Input prompt.
    PromptInstallVsix,
    /// Hot-switch to an extension-contributed color theme.
    ApplyTheme(String),
    /// Open or focus the pure-CPU `Extension: <DisplayName>` main-editor detail tab.
    OpenDetail {
        /// Extension identifier.
        id: ExtensionId,
        /// Display title.
        display_name: String,
        /// Semantic version string.
        version: String,
        /// Short summary description.
        description: String,
    },
    /// Refresh the installed list from disk.
    Refresh,
}

/// Persistent UI & hot-reload state for the Extensions subsystem.
pub struct ExtensionsState {
    /// Sidebar search query bound to the Extensions search input.
    pub search_query: String,
    /// One-shot flag requesting autofocus on the search input.
    pub focus_search_pending: bool,
    /// Installed declarative `.vsix` extensions (pre-formatted for zero-alloc rendering).
    pub installed: Vec<ExtensionRecord>,
    /// Normalized `<publisher>.<name>` keys for installed extensions.
    pub installed_keys: HashSet<String>,
    /// Live command registrations from the current host, separate from VSIX declarations.
    pub(crate) menu_command_owners: HashMap<String, String>,
    pub(crate) menu_command_revision: u64,
    /// Latest Open VSX marketplace results (pre-formatted).
    pub marketplace_rows: Vec<MarketplaceRow>,
    /// Pre-formatted `"INSTALLED (N)"` header string.
    pub installed_header: String,
    /// Pre-formatted `"MARKETPLACE (OPEN VSX)"` header string.
    pub marketplace_header: String,
    /// `true` while an Open VSX search request is in flight.
    pub searching: bool,
    /// Last informational status line.
    pub status_message: Option<String>,
    /// Last error message shown in the sidebar.
    pub error_message: Option<String>,
    /// Hot-reload asset registry (themes, icons, `syntect` grammars, lang config, snippets).
    pub hot_reload: HotReloadState,
    /// Whether the `INSTALLED` accordion is expanded in the sidebar.
    pub installed_expanded: bool,
    /// Whether the `POPULAR` accordion is expanded in the sidebar.
    pub popular_expanded: bool,
    pub(crate) recommended_expanded: bool,
    pub(crate) recommended_hidden: bool,
    pub(crate) installed_hidden: bool,
    /// Whether the `Filter Extensions` preset menu dropdown is visible.
    pub filter_menu_open: bool,
    /// Whether the initial off-thread Open VSX `POPULAR` fetch has been triggered.
    pub popular_fetched: bool,
    /// Open main-editor `TabKind::ExtensionDetail` tab states keyed by `detail_id`.
    pub detail_tabs: HashMap<u64, ExtensionDetailState>,
    /// Empty image map passed to `render_markdown_preview` for extension READMEs.
    pub(crate) empty_images: HashMap<PathBuf, crate::preview::markdown::PreviewImageEntry>,
    /// Off-thread pure-CPU `cpui::Bitmap` cache for extension icons (`36×36` list, `64×64` detail).
    pub icon_cache: ExtensionIconCache,
    /// Preloaded `package.json` `"description"` strings keyed by lowercase `dir_key`.
    pub descriptions: HashMap<String, String>,
    /// Open VSX `files.icon` URLs keyed by lowercase `dir_key`.
    pub marketplace_icon_urls: HashMap<String, String>,
    next_detail_id: u64,
    doc_tx: Option<std::sync::mpsc::Sender<ExtensionDocLoaded>>,
    doc_rx: Option<std::sync::mpsc::Receiver<ExtensionDocLoaded>>,
    registry_dir: Option<PathBuf>,
    transport: Arc<dyn HttpTransport>,
    worker: Option<OpenVsxWorker>,
    search_seq: u64,
}

impl Default for ExtensionsState {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionsState {
    /// Creates an empty [`ExtensionsState`] with zero disk I/O and no spawned thread.
    #[must_use]
    pub fn new() -> Self {
        Self {
            search_query: String::new(),
            focus_search_pending: false,
            installed: Vec::new(),
            installed_keys: HashSet::new(),
            menu_command_owners: HashMap::new(),
            menu_command_revision: 0,
            marketplace_rows: Vec::new(),
            installed_header: "INSTALLED (0)".to_owned(),
            marketplace_header: "MARKETPLACE (OPEN VSX)".to_owned(),
            searching: false,
            status_message: None,
            error_message: None,
            hot_reload: HotReloadState::new(),
            installed_expanded: true,
            popular_expanded: true,
            recommended_expanded: false,
            recommended_hidden: false,
            installed_hidden: false,
            filter_menu_open: false,
            popular_fetched: false,
            detail_tabs: HashMap::new(),
            empty_images: HashMap::new(),
            icon_cache: ExtensionIconCache::new(),
            descriptions: HashMap::new(),
            marketplace_icon_urls: HashMap::new(),
            next_detail_id: 1,
            doc_tx: None,
            doc_rx: None,
            registry_dir: None,
            transport: Arc::new(CurlTransport),
            worker: None,
            search_seq: 0,
        }
    }

    pub(crate) fn effective_registry_dir(&self) -> PathBuf {
        if let Some(dir) = &self.registry_dir {
            return dir.clone();
        }
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(".rscode")
            .join("extensions")
    }

    fn ensure_worker(&mut self, waker: Arc<Mutex<Option<Waker>>>) -> &OpenVsxWorker {
        if self.worker.is_none() {
            let dir = self.effective_registry_dir();
            self.worker = Some(OpenVsxWorker::spawn(dir, Arc::clone(&self.transport), waker));
        }
        self.worker.as_ref().expect("worker spawned")
    }

    fn refresh_headers(&mut self) {
        self.installed_header = format!("INSTALLED ({})", self.installed.len());
        self.installed_keys = self.installed.iter().map(|r| r.pkg.id.dir_key()).collect();
    }

    pub(crate) fn remote_icon_cache_dir(&self) -> PathBuf {
        self.effective_registry_dir().join(".rscode-remote-icons")
    }

    fn queue_missing_icons(&mut self, waker: &Arc<Mutex<Option<Waker>>>) {
        let transport = self.transport.clone();
        if self.installed_keys.iter().any(|key| !self.icon_cache.has_entry(key)) {
            for rec in &self.installed {
                let key = rec.pkg.id.dir_key();
                if !self.icon_cache.has_entry(&key) {
                    self.icon_cache.request_local(key, rec.pkg.install_dir.clone(), &transport, waker);
                }
            }
        }
        for row in &self.marketplace_rows {
            if self.installed_keys.contains(&row.dir_key) || self.icon_cache.has_entry(&row.dir_key)
            {
                continue;
            }
            if let Some(url) = self.marketplace_icon_urls.get(&row.dir_key) {
                self.icon_cache.request_remote(
                    row.dir_key.clone(),
                    url.clone(),
                    self.remote_icon_cache_dir(),
                    &transport,
                    waker,
                );
            }
        }
    }
}

impl WorkbenchApp {
    /// Overrides the local directory backing installed declarative `.vsix` extensions.
    pub fn set_extensions_dir(&mut self, dir: PathBuf) {
        self.extensions.registry_dir = Some(dir);
        self.extensions.worker = None;
        self.extensions.icon_cache.reset();
        self.extensions.descriptions.clear();
    }

    /// Injects a custom [`HttpTransport`] (e.g. deterministic mock for tests).
    pub fn set_extensions_transport(&mut self, transport: Arc<dyn HttpTransport>) {
        self.extensions.transport = transport;
        self.extensions.worker = None;
        self.extensions.icon_cache.reset();
    }

    /// Dispatches an asynchronous Open VSX search query on the background worker.
    pub fn trigger_extensions_search(&mut self, query: &str) {
        self.extensions.popular_fetched = true;
        self.extensions.search_seq = self.extensions.search_seq.wrapping_add(1);
        let seq = self.extensions.search_seq;
        self.extensions.searching = true;
        self.extensions.error_message = None;
        let waker = Arc::clone(&self.shared_waker);
        let worker = self.extensions.ensure_worker(waker);
        worker.send(WorkerRequest::Search {
            seq,
            query: query.to_owned(),
            size: 20,
        });
    }

    /// Requests a background refresh of the installed `.vsix` list.
    pub fn refresh_installed_extensions(&mut self) {
        let waker = Arc::clone(&self.shared_waker);
        let worker = self.extensions.ensure_worker(waker);
        worker.send(WorkerRequest::RefreshInstalled);
    }

    /// Queues an asynchronous offline `.vsix` install on the background worker.
    pub fn queue_install_vsix_from_path(&mut self, path: PathBuf) {
        self.extensions.error_message = None;
        self.extensions.status_message = Some(format!("Installing {}...", path.display()));
        let waker = Arc::clone(&self.shared_waker);
        let worker = self.extensions.ensure_worker(waker);
        worker.send(WorkerRequest::InstallPath { path });
    }

    pub(crate) fn apply_extensions_action(&mut self, action: ExtensionsAction) {
        match action {
            ExtensionsAction::None => {}
            ExtensionsAction::Search(query) => self.trigger_extensions_search(&query),
            ExtensionsAction::InstallMarketplace { id, version } => {
                let waker = Arc::clone(&self.shared_waker);
                let worker = self.extensions.ensure_worker(waker);
                worker.send(WorkerRequest::InstallMarketplace { id, version });
            }
            ExtensionsAction::Uninstall(id) => {
                let waker = Arc::clone(&self.shared_waker);
                let worker = self.extensions.ensure_worker(waker);
                worker.send(WorkerRequest::Uninstall { id });
            }
            ExtensionsAction::SetDisabled { id, disabled } => {
                let waker = Arc::clone(&self.shared_waker);
                let worker = self.extensions.ensure_worker(waker);
                worker.send(WorkerRequest::SetDisabled { id, disabled });
            }
            ExtensionsAction::PromptInstallVsix => {
                self.open_quick_input(QuickInputMode::InstallVsixPath, String::new());
            }
            ExtensionsAction::ApplyTheme(theme_id) => {
                self.commit_theme(&theme_id);
            }
            ExtensionsAction::OpenDetail {
                id,
                display_name,
                version,
                description,
            } => {
                self.open_extension_detail_tab(id, display_name, version, description);
            }
            ExtensionsAction::Refresh => {
                self.refresh_installed_extensions();
            }
        }
    }

    /// Opens (or focuses if already open) an `Extension: <DisplayName>` main-editor tab.
    pub fn open_extension_detail_tab(
        &mut self,
        id: ExtensionId,
        display_name: String,
        version: String,
        description: String,
    ) -> u64 {
        let dir_key = id.dir_key();
        let virtual_path = PathBuf::from(format!("rscode-extension://{dir_key}"));

        // Reuse existing detail tab for this extension if already open.
        if let Some((&existing_id, _)) = self
            .extensions
            .detail_tabs
            .iter()
            .find(|(_, d)| d.id.dir_key() == dir_key)
            && let Some(group) = self.editor_groups.active_group_mut()
            && let Some(pos) = group.tabs.iter().position(|t| {
                t.kind
                    == crate::editor_groups::TabKind::ExtensionDetail {
                        detail_id: existing_id,
                    }
            })
        {
            group.active_tab = pos;
            return existing_id;
        }

        let detail_id = self.extensions.next_detail_id;
        self.extensions.next_detail_id += 1;

        let installed_rec = self
            .extensions
            .installed
            .iter()
            .find(|r| r.pkg.id.dir_key() == dir_key)
            .cloned();
        let (installed, disabled, has_ignored_js, theme_ids, contributes, install_dir) =
            if let Some(rec) = installed_rec {
                (
                    true,
                    rec.disabled,
                    rec.pkg.has_ignored_js_entrypoint,
                    rec.theme_ids,
                    rec.pkg.contributes,
                    Some(rec.pkg.install_dir),
                )
            } else {
                (
                    false,
                    false,
                    false,
                    Vec::new(),
                    rscode_vsix::VsixContributes::default(),
                    None,
                )
            };

        if self.extensions.doc_tx.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            self.extensions.doc_tx = Some(tx);
            self.extensions.doc_rx = Some(rx);
        }
        let tx = self.extensions.doc_tx.as_ref().expect("doc_tx initialized").clone();

        let state = ExtensionDetailState {
            detail_id,
            id: id.clone(),
            display_name: display_name.clone(),
            version: version.clone(),
            description: description.clone(),
            installed,
            disabled,
            has_ignored_js_entrypoint: has_ignored_js,
            sub_tab: ExtensionDetailSubTab::Details,
            theme_ids,
            contributes,
            readme_doc: None,
            changelog_doc: None,
            loading_docs: true,
        };
        self.extensions.detail_tabs.insert(detail_id, state);

        detail::spawn_extension_doc_loader(
            detail_id,
            display_name.clone(),
            id,
            version,
            description,
            install_dir,
            tx,
            Arc::clone(&self.shared_waker),
        );

        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = crate::editor_groups::EditorTab {
            id: tab_id,
            title: format!("Extension: {display_name}"),
            rel_path: virtual_path,
            language: rscode_syntax::LanguageId::Markdown,
            kind: crate::editor_groups::TabKind::ExtensionDetail { detail_id },
            is_preview: false,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: rscode_core::LineEnding::Lf,
            breadcrumbs: vec!["Extensions".to_owned(), display_name],
        };
        if let Some(group) = self.editor_groups.active_grid_group_mut() {
            group.open_or_focus(tab, false);
        }
        self.terminal_focused = false;
        self.editor_focused = true;
        detail_id
    }

    pub(crate) fn focus_extensions_view(&mut self) {
        self.activity_view = ActivityView::Extensions;
        self.view_containers.set_active(&crate::view_containers::ViewContainerId::Extensions);
        match self.view_containers.slot_of(&crate::view_containers::ViewContainerId::Extensions) {
            crate::view_containers::ViewSlot::PrimarySideBar => self.side_bar_visible = true,
            crate::view_containers::ViewSlot::SecondarySideBar => self.auxiliary_bar_visible = true,
            crate::view_containers::ViewSlot::Panel => self.panel_visible = true,
        }
        self.extensions.focus_search_pending = true;
        self.terminal_focused = false;
        self.refresh_installed_extensions();
    }
}
