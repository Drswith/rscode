//! Extensions subsystem: Open VSX background worker, offline `.vsix` install,
//! sidebar UI, and `< 2 ms` zero-restart declarative hot reload (`DRS-304`, `ADR-0002`).

pub mod detail;
pub mod hot_reload;
pub mod view;
mod worker;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cpui::{Bitmap, Waker};
use ropey::Rope;
use rscode_core::{BufferId, CursorMotion, EditCommand, Selection, SelectionSet};
use rscode_core::snippets::{SnippetContext, apply_snippet_to_buffer};
use rscode_syntax::SyntaxRequest;
use rscode_theme::{RgbaBitmap, SvgIconCache};
use rscode_vsix::{
    CurlTransport, ExtensionId, ExtensionRegistry, HttpTransport, InstalledVsixPackage,
    OpenVsxExtensionSummary, VsixError,
};

use crate::{ActivityView, EDITOR_TAB_WIDTH, QuickInputMode, WorkbenchApp, empty_syntax_snapshot};
pub use detail::{ExtensionDetailState, ExtensionDetailSubTab, ExtensionDocLoaded};
pub use hot_reload::{HotReloadState, HotReloadSummary, MountedPackageAssets};
use worker::{OpenVsxWorker, PreloadedRecord, WorkerEvent, WorkerRequest};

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
    /// Whether the `Filter Extensions` preset menu dropdown is visible.
    pub filter_menu_open: bool,
    /// Whether the initial off-thread Open VSX `POPULAR` fetch has been triggered.
    pub popular_fetched: bool,
    /// Open main-editor `TabKind::ExtensionDetail` tab states keyed by `detail_id`.
    pub detail_tabs: HashMap<u64, ExtensionDetailState>,
    /// Empty image map passed to `render_markdown_preview` for extension READMEs.
    pub(crate) empty_images: HashMap<PathBuf, crate::preview::markdown::PreviewImageEntry>,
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
            marketplace_rows: Vec::new(),
            installed_header: "INSTALLED (0)".to_owned(),
            marketplace_header: "MARKETPLACE (OPEN VSX)".to_owned(),
            searching: false,
            status_message: None,
            error_message: None,
            hot_reload: HotReloadState::new(),
            installed_expanded: true,
            popular_expanded: true,
            filter_menu_open: false,
            popular_fetched: false,
            detail_tabs: HashMap::new(),
            empty_images: HashMap::new(),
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
}

impl WorkbenchApp {
    /// Overrides the local directory backing installed declarative `.vsix` extensions.
    pub fn set_extensions_dir(&mut self, dir: PathBuf) {
        self.extensions.registry_dir = Some(dir);
        self.extensions.worker = None;
    }

    /// Injects a custom [`HttpTransport`] (e.g. deterministic mock for tests).
    pub fn set_extensions_transport(&mut self, transport: Arc<dyn HttpTransport>) {
        self.extensions.transport = transport;
        self.extensions.worker = None;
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

    /// Synchronously installs an offline `.vsix` package and hot-reloads all contributions in one call.
    pub fn install_vsix_from_path(
        &mut self,
        path: &Path,
    ) -> Result<InstalledVsixPackage, VsixError> {
        let registry = ExtensionRegistry::new(self.extensions.effective_registry_dir());
        let pkg = registry.install_vsix_file(path)?;
        self.mount_and_hot_reload_package(pkg.clone());
        Ok(pkg)
    }

    /// Uninstalls an extension and immediately unmounts its hot-reloaded contributions.
    pub fn uninstall_extension(&mut self, id: &ExtensionId) -> Result<(), VsixError> {
        let registry = ExtensionRegistry::new(self.extensions.effective_registry_dir());
        registry.uninstall(id)?;
        let ext_key = id.dir_key();
        self.unmount_extension_assets(&ext_key, false);
        self.extensions.installed.retain(|r| r.pkg.id.dir_key() != ext_key);
        self.extensions.refresh_headers();
        Ok(())
    }

    /// Enables or disables an installed extension and hot-reloads active assets immediately.
    pub fn set_extension_disabled(
        &mut self,
        id: &ExtensionId,
        disabled: bool,
    ) -> Result<(), VsixError> {
        let registry = ExtensionRegistry::new(self.extensions.effective_registry_dir());
        registry.set_disabled(id, disabled)?;
        let ext_key = id.dir_key();
        if disabled {
            self.unmount_extension_assets(&ext_key, false);
            if let Some(rec) = self
                .extensions
                .installed
                .iter_mut()
                .find(|r| r.pkg.id.dir_key() == ext_key)
            {
                rec.disabled = true;
            }
        } else if let Some(pkg) = registry
            .list_installed()?
            .into_iter()
            .find(|p| p.id.dir_key() == ext_key)
        {
            self.mount_and_hot_reload_package(pkg);
        }
        Ok(())
    }

    /// Drains non-blocking background Open VSX / `.vsix` events during `poll_background_updates`.
    pub fn poll_extensions_updates(&mut self) {
        let mut events = Vec::new();
        if let Some(worker) = &self.extensions.worker {
            while let Ok(ev) = worker.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                WorkerEvent::SearchResults { seq, items } if seq == self.extensions.search_seq => {
                    self.extensions.searching = false;
                    self.extensions.marketplace_rows = items;
                    self.extensions.error_message = None;
                }
                WorkerEvent::SearchResults { .. } => {}
                WorkerEvent::SearchError { seq, error } if seq == self.extensions.search_seq => {
                    self.extensions.searching = false;
                    self.route_extension_message(
                        "Extensions",
                        crate::notifications::NotificationSeverity::Error,
                        error.clone(),
                    );
                    self.extensions.error_message = Some(error);
                }
                WorkerEvent::SearchError { .. } => {}
                WorkerEvent::InstalledSnapshot { records } => {
                    self.sync_installed_records(records);
                    self.sync_cached_locales_from_extensions();
                }
                WorkerEvent::PackageInstalled { pkg, assets } => {
                    self.mount_preloaded_package(*pkg, *assets, true);
                    self.sync_cached_locales_from_extensions();
                }
                WorkerEvent::ActionError(err) => {
                    self.route_extension_message(
                        "Extensions",
                        crate::notifications::NotificationSeverity::Error,
                        err.clone(),
                    );
                    self.extensions.error_message = Some(err);
                    self.extensions.status_message = None;
                }
            }
        }
        if let Some(rx) = &self.extensions.doc_rx {
            while let Ok(loaded) = rx.try_recv() {
                if let Some(tab) = self.extensions.detail_tabs.get_mut(&loaded.detail_id) {
                    tab.readme_doc = Some(loaded.readme);
                    tab.changelog_doc = Some(loaded.changelog);
                    tab.loading_docs = false;
                }
            }
        }
    }

    /// Mounts a package's assets (pre-parsed synchronously when invoked outside `ui()`).
    pub fn mount_and_hot_reload_package(&mut self, pkg: InstalledVsixPackage) {
        let assets =
            HotReloadState::load_package_assets(&pkg, &mut self.extensions.hot_reload.svg_cache);
        self.mount_preloaded_package(pkg, assets, false);
    }

    /// Mounts already-parsed package assets on the UI thread with zero disk I/O, JSONC, or SVG parsing.
    pub fn mount_preloaded_package(
        &mut self,
        pkg: InstalledVsixPackage,
        assets: MountedPackageAssets,
        async_textmate: bool,
    ) {
        let ext_key = pkg.id.dir_key();

        // 1. Register color themes into `ThemeRegistry` & pre-activate first contributed theme.
        let mut activated_theme: Option<String> = None;
        for theme in &assets.themes {
            let id = theme.id.clone();
            self.theme_registry.register(theme.clone());
            if activated_theme.is_none() {
                activated_theme = Some(id);
            }
        }

        // 2. Copy pre-rasterized RGBA bitmaps (already rasterized off-thread via `zeno`).
        insert_pre_rasterized_bitmaps(
            &mut self.icon_bitmaps,
            &mut self.extensions.hot_reload.svg_cache,
            &assets.pre_rasterized,
        );
        let activated_icons = assets
            .icon_themes
            .first()
            .map(|t| (t.dark.clone(), t.light.clone(), t.id.clone()));

        let record = ExtensionRecord::from_pkg(pkg, false, Some(&assets));
        self.extensions.hot_reload.mount(assets);

        if let Some((dark, light, icon_id)) = activated_icons {
            self.icon_theme_dark = dark;
            self.icon_theme_light = light;
            self.extensions.hot_reload.active_icon_theme_id = Some(icon_id);
        }
        if let Some(theme_id) = activated_theme {
            self.preview_theme(&theme_id);
        }

        // 3. Re-highlight matching open buffers (via `SyntaxWorker` when called from `ui()`).
        if async_textmate {
            self.schedule_open_buffers_textmate_rehighlight();
        } else {
            self.rehighlight_open_buffers_with_textmate();
        }

        // 4. Update sidebar record list.
        if let Some(existing) = self
            .extensions
            .installed
            .iter_mut()
            .find(|r| r.pkg.id.dir_key() == ext_key)
        {
            *existing = record;
        } else {
            self.extensions.installed.push(record);
            self.extensions
                .installed
                .sort_by_key(|a| a.pkg.id.dir_key());
        }
        self.extensions.status_message = None;
        self.extensions.error_message = None;
        self.extensions.refresh_headers();
        self.rebuild_keymap();
    }

    fn unmount_extension_assets(&mut self, ext_key: &str, async_textmate: bool) {
        let Some(removed) = self.extensions.hot_reload.unmount(ext_key) else {
            return;
        };
        let mut reset_theme = false;
        for theme in &removed.themes {
            self.theme_registry.remove(&theme.id);
            if self.active_theme_id == theme.id {
                reset_theme = true;
            }
        }
        if reset_theme {
            let fallback = if self.theme_registry.get(&self.committed_theme_id).is_some() {
                self.committed_theme_id.clone()
            } else {
                "dark-modern".to_owned()
            };
            self.preview_theme(&fallback);
        }
        if self.extensions.hot_reload.active_icon_theme_id.is_none() {
            self.icon_theme_dark = rscode_theme::VsCodeIconTheme::builtin_for_appearance(true);
            self.icon_theme_light = rscode_theme::VsCodeIconTheme::builtin_for_appearance(false);
        }
        if async_textmate {
            self.schedule_open_buffers_textmate_rehighlight();
        } else {
            self.rehighlight_open_buffers_with_textmate();
        }
    }

    fn sync_installed_records(&mut self, records: Vec<PreloadedRecord>) {
        let live_keys: HashSet<String> = records.iter().map(|r| r.pkg.id.dir_key()).collect();
        let stale: Vec<String> = self
            .extensions
            .installed
            .iter()
            .map(|r| r.pkg.id.dir_key())
            .filter(|k| !live_keys.contains(k))
            .collect();
        for key in stale {
            self.unmount_extension_assets(&key, true);
        }
        let mut next = Vec::with_capacity(records.len());
        for rec in records {
            let key = rec.pkg.id.dir_key();
            if rec.disabled {
                self.unmount_extension_assets(&key, true);
                next.push(ExtensionRecord::from_pkg(rec.pkg, true, None));
            } else {
                if self.extensions.hot_reload.get_mounted(&key).is_none()
                    && let Some(assets) = rec.assets
                {
                    for theme in &assets.themes {
                        self.theme_registry.register(theme.clone());
                    }
                    insert_pre_rasterized_bitmaps(
                        &mut self.icon_bitmaps,
                        &mut self.extensions.hot_reload.svg_cache,
                        &assets.pre_rasterized,
                    );
                    self.extensions.hot_reload.mount(*assets);
                }
                let mounted = self.extensions.hot_reload.get_mounted(&key);
                next.push(ExtensionRecord::from_pkg(rec.pkg, false, mounted));
            }
        }
        self.extensions.installed = next;
        self.extensions.refresh_headers();
        self.rebuild_keymap();
        self.schedule_open_buffers_textmate_rehighlight();
    }

    /// Dispatches non-blocking `SyntaxRequest::ParseTextMate` jobs to `SyntaxWorker` for all
    /// open buffers matching active TextMate grammars (zero `syntect` work on `ui()` thread).
    pub(crate) fn schedule_open_buffers_textmate_rehighlight(&mut self) {
        let ids: Vec<(BufferId, PathBuf, u64, Rope)> = self
            .buffers
            .iter()
            .filter_map(|(&id, entry)| {
                entry.buffer.path().map(|p| {
                    (
                        id,
                        p.to_path_buf(),
                        entry.buffer.version(),
                        entry.buffer.rope().clone(),
                    )
                })
            })
            .collect();
        for (buf_id, path, ver, rope) in ids {
            if !self.submit_textmate_parse(buf_id, ver, &path, &rope)
                && let Some(entry) = self.buffers.get_mut(&buf_id)
                && entry.language == rscode_syntax::LanguageId::PlainText
                && !entry.syntax.line_highlights.is_empty()
            {
                entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, entry.language));
            }
        }
    }

    /// Enqueues a coalesced TextMate parse on `SyntaxWorker` if `path` matches a mounted grammar.
    pub(crate) fn submit_textmate_parse(
        &self,
        buffer_id: BufferId,
        version: u64,
        path: &Path,
        rope: &Rope,
    ) -> bool {
        let Some((scope_name, registry)) = self
            .extensions
            .hot_reload
            .compiled_textmate_for_path(path)
        else {
            return false;
        };
        if let Some(worker) = &self.syntax_worker {
            worker.send(SyntaxRequest::ParseTextMate {
                buffer_id,
                version,
                scope_name,
                registry,
                rope: rope.clone(),
            });
        }
        true
    }

    /// Re-runs `syntect` TextMate highlighting across all open matching buffers.
    pub fn rehighlight_open_buffers_with_textmate(&mut self) {
        let ids: Vec<(rscode_core::BufferId, PathBuf)> = self
            .buffers
            .iter()
            .filter_map(|(&id, entry)| {
                entry
                    .buffer
                    .path()
                    .map(|p| (id, p.to_path_buf()))
            })
            .collect();
        for (buf_id, path) in ids {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                continue;
            };
            let ver = entry.buffer.version();
            if let Some(snap) = self.extensions.hot_reload.highlight_if_matched(
                buf_id,
                ver,
                &path,
                entry.buffer.rope(),
            ) {
                entry.syntax = snap;
            } else if entry.language == rscode_syntax::LanguageId::PlainText
                && !entry.syntax.line_highlights.is_empty()
            {
                entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, entry.language));
            }
        }
    }

    /// Resolves the active buffer's line-comment prefix (extension `language-configuration.json` first).
    #[must_use]
    pub fn comment_prefix_for_active(&self) -> String {
        if let Some(entry) = self.active_buffer_entry()
            && let Some(path) = entry.buffer.path()
            && let Some(prefix) = self
                .extensions
                .hot_reload
                .comment_prefix_for_path(path, entry.language)
        {
            return prefix;
        }
        comment_prefix_for_language(self.active_language).to_owned()
    }

    /// Returns the active buffer's extension-contributed auto-closing string for `open`, if any.
    #[must_use]
    pub fn auto_closing_pair_for_active(&self, open: &str) -> Option<String> {
        let entry = self.active_buffer_entry()?;
        let path = entry.buffer.path()?;
        self.extensions
            .hot_reload
            .auto_closing_pair_for_path(path, entry.language, open)
            .map(str::to_owned)
    }

    /// Handles extension-contributed `autoClosingPairs` (collapsed carets only, stepping left
    /// by `close.chars().count()`) and `surroundingPairs` (wrapping non-empty selections).
    pub(crate) fn try_auto_close_or_surround(&mut self, committed: &str) -> bool {
        let (all_carets, close_opt, wrap_edits) = {
            let Some(entry) = self.active_buffer_entry() else {
                return false;
            };
            let Some(path) = entry.buffer.path() else {
                return false;
            };
            let sels = entry.buffer.selections();
            let all_carets = sels.as_slice().iter().copied().all(Selection::is_caret);
            if all_carets {
                let close = self
                    .extensions
                    .hot_reload
                    .auto_closing_pair_for_path(path, entry.language, committed)
                    .map(str::to_owned);
                (true, close, Vec::new())
            } else {
                let Some(close) = self
                    .extensions
                    .hot_reload
                    .surrounding_pair_for_path(path, entry.language, committed)
                    .map(str::to_owned)
                else {
                    return false;
                };
                let rope = entry.buffer.rope();
                let edits: Vec<(std::ops::Range<usize>, String)> = sels
                    .as_slice()
                    .iter()
                    .map(|sel| {
                        let range = sel.start()..sel.end();
                        let selected = rope.slice(range.clone()).to_string();
                        (range, format!("{committed}{selected}{close}"))
                    })
                    .collect();
                (false, Some(close), edits)
            }
        };
        let Some(close) = close_opt else {
            return false;
        };
        if all_carets {
            let pair = format!("{committed}{close}");
            let _ = self.apply_editor_command(EditCommand::InsertText(pair));
            let steps = close.chars().count();
            if let Some(entry) = self.active_buffer_entry_mut() {
                for _ in 0..steps {
                    entry
                        .buffer
                        .move_cursors(CursorMotion::Left, false, EDITOR_TAB_WIDTH);
                }
            }
            true
        } else {
            self.apply_editor_command(EditCommand::ReplaceRanges { edits: wrap_edits })
        }
    }

    /// Attempts to expand an active `.vsix` snippet whose prefix immediately precedes the caret(s).
    /// Replaces the typed prefix token(s) atomically and leaves selection on `$1` (or `$0`).
    pub(crate) fn try_expand_snippet_on_tab(&mut self) -> bool {
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let (prefix_len, body, ctx) = {
            let Some(entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let Some(path) = entry.buffer.path() else {
                return false;
            };
            let sels = entry.buffer.selections();
            if !sels.as_slice().iter().copied().all(Selection::is_caret) {
                return false;
            }
            let rope = entry.buffer.rope();
            let prefix = word_prefix_before_char(rope, sels.primary().head);
            if prefix.is_empty() {
                return false;
            }
            let Some(def) =
                self.extensions
                    .hot_reload
                    .find_snippet_by_prefix(path, entry.language, &prefix)
            else {
                return false;
            };
            let prefix_chars = prefix.chars().count();
            let all_match = sels.as_slice().iter().all(|sel| {
                sel.head >= prefix_chars
                    && rope.slice(sel.head - prefix_chars..sel.head) == prefix.as_str()
            });
            if !all_match {
                return false;
            }
            (prefix_chars, def.body.clone(), SnippetContext::from_path(path))
        };
        let Some(entry) = self.buffers.get_mut(&buf_id) else {
            return false;
        };
        let sels_slice = entry.buffer.selections().as_slice();
        let primary_sel = entry.buffer.selections().primary();
        let primary_idx = sels_slice
            .iter()
            .position(|s| *s == primary_sel)
            .unwrap_or(0);
        let replaced_sels: Vec<Selection> = sels_slice
            .iter()
            .map(|sel| Selection::range(sel.head - prefix_len, sel.head))
            .collect();
        entry
            .buffer
            .set_selections(SelectionSet::from_selections(replaced_sels, primary_idx));
        let res = apply_snippet_to_buffer(&mut entry.buffer, &body, &ctx);
        entry.refresh_gutter_diff();
        if let Some(first_sels) = res.step_selections.first() {
            entry.buffer.set_selections(first_sels.clone());
        }
        let changed = res.delta.changed;
        if changed {
            self.finish_editor_edit(buf_id, &res.delta);
            self.focus_editor_pending = true;
        }
        changed
    }

    /// Expands a snippet matching `prefix` (or raw snippet body if no prefix matches) across active cursors.
    pub fn expand_snippet_at_active_cursor(&mut self, prefix_or_body: &str) -> bool {
        if self.try_expand_snippet_on_tab() {
            return true;
        }
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let (body, ctx) = {
            let Some(entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let path = entry.buffer.path();
            let resolved_body = path
                .and_then(|p| {
                    self.extensions
                        .hot_reload
                        .find_snippet_by_prefix(p, entry.language, prefix_or_body)
                })
                .map_or_else(|| prefix_or_body.to_owned(), |s| s.body.clone());
            let ctx = path.map_or_else(SnippetContext::default, SnippetContext::from_path);
            (resolved_body, ctx)
        };
        let Some(entry) = self.buffers.get_mut(&buf_id) else {
            return false;
        };
        let res = apply_snippet_to_buffer(&mut entry.buffer, &body, &ctx);
        entry.refresh_gutter_diff();
        if let Some(first_sels) = res.step_selections.first() {
            entry.buffer.set_selections(first_sels.clone());
        }
        let changed = res.delta.changed;
        if changed {
            self.finish_editor_edit(buf_id, &res.delta);
            self.focus_editor_pending = true;
        }
        changed
    }

    /// Toggles line comments in the active editor using dynamic `language-configuration.json` rules.
    pub(crate) fn toggle_comment_active(&mut self) {
        let prefix = self.comment_prefix_for_active();
        let _ = self.apply_editor_command(EditCommand::ToggleLineCommentDynamic { prefix });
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
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: rscode_core::LineEnding::Lf,
            breadcrumbs: vec!["Extensions".to_owned(), display_name],
        };
        if let Some(group) = self.editor_groups.active_group_mut() {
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

fn comment_prefix_for_language(lang: rscode_syntax::LanguageId) -> &'static str {
    match lang {
        rscode_syntax::LanguageId::Python
        | rscode_syntax::LanguageId::Toml
        | rscode_syntax::LanguageId::Bash => "# ",
        rscode_syntax::LanguageId::Css => "/* ",
        rscode_syntax::LanguageId::Html | rscode_syntax::LanguageId::Markdown => "<!-- ",
        rscode_syntax::LanguageId::PlainText => "",
        rscode_syntax::LanguageId::Rust
        | rscode_syntax::LanguageId::TypeScript
        | rscode_syntax::LanguageId::Tsx
        | rscode_syntax::LanguageId::JavaScript
        | rscode_syntax::LanguageId::Json => "// ",
    }
}

fn word_prefix_before_char(rope: &Rope, char_idx: usize) -> String {
    let mut start = char_idx.min(rope.len_chars());
    while start > 0 {
        let ch = rope.char(start - 1);
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            start -= 1;
        } else {
            break;
        }
    }
    rope.slice(start..char_idx.min(rope.len_chars())).to_string()
}

fn insert_pre_rasterized_bitmaps(
    icon_bitmaps: &mut HashMap<u32, Bitmap>,
    svg_cache: &mut SvgIconCache,
    pre_rasterized: &[(u32, RgbaBitmap)],
) {
    for (key, bmp) in pre_rasterized {
        svg_cache.insert_cached(*key, bmp.clone());
        if let Some(cpui_bmp) =
            Bitmap::from_rgba(u32::from(bmp.width), u32::from(bmp.height), bmp.rgba.clone())
        {
            icon_bitmaps.insert(*key, cpui_bmp);
        }
    }
}
