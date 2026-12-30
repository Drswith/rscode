//! Installed extension snapshots, mounting and hot reload.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use cpui::Bitmap;
use rscode_theme::{RgbaBitmap, SvgIconCache};
use rscode_vsix::{ExtensionId, ExtensionRegistry, InstalledVsixPackage, VsixError, read_extension_description};

use super::worker::{PreloadedRecord, WorkerEvent};
use super::{ExtensionRecord, HotReloadState, MountedPackageAssets};
use crate::WorkbenchApp;

impl WorkbenchApp {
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
                WorkerEvent::SearchResults {
                    seq,
                    items,
                    icon_urls,
                } if seq == self.extensions.search_seq => {
                    self.extensions.searching = false;
                    self.extensions.marketplace_icon_urls = icon_urls;
                    self.extensions.marketplace_rows = items;
                    self.extensions.search_error = None;
                }
                WorkerEvent::SearchResults { .. } => {}
                WorkerEvent::SearchError { seq, error } if seq == self.extensions.search_seq => {
                    // extensionsViews.ts:268–274 replaces the failed query with an empty
                    // model and a local message. Installation errors still notify globally.
                    self.extensions.searching = false;
                    self.extensions.marketplace_rows.clear();
                    self.extensions.marketplace_icon_urls.clear();
                    self.extensions.search_error = Some(error);
                }
                WorkerEvent::SearchError { .. } => {}
                WorkerEvent::InstalledSnapshot { records } => {
                    self.sync_installed_records(records);
                    self.sync_cached_locales_from_extensions();
                }
                WorkerEvent::PackageInstalled {
                    pkg,
                    description,
                    assets,
                } => {
                    let key = pkg.id.dir_key();
                    self.extensions.icon_cache.invalidate(&key);
                    if let Some(desc) = description {
                        self.extensions.descriptions.insert(key, desc);
                    }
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
        let _ = self.extensions.icon_cache.poll();
        if !self.extensions.installed.is_empty()
            || !self.extensions.marketplace_icon_urls.is_empty()
        {
            let waker = Arc::clone(&self.shared_waker);
            self.extensions.queue_missing_icons(&waker);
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
        let install_dir = record.pkg.install_dir.clone();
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
        if !async_textmate && !self.extensions.descriptions.contains_key(&ext_key)
            && let Some(desc) = read_extension_description(&install_dir)
        {
            self.extensions.descriptions.insert(ext_key.clone(), desc);
        }
        let waker = Arc::clone(&self.shared_waker);
        self.extensions.icon_cache.request_local(
            ext_key,
            install_dir,
            &self.extensions.transport,
            &waker,
        );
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
            self.extensions.icon_cache.invalidate(&key);
            self.extensions.descriptions.remove(&key);
        }
        let mut next = Vec::with_capacity(records.len());
        for rec in records {
            let key = rec.pkg.id.dir_key();
            self.extensions.icon_cache.install(rec.icon);
            if let Some(desc) = rec.description {
                self.extensions.descriptions.insert(key.clone(), desc);
            }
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
        let waker = Arc::clone(&self.shared_waker);
        self.extensions.queue_missing_icons(&waker);
        self.rebuild_keymap();
        self.schedule_open_buffers_textmate_rehighlight();
    }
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
