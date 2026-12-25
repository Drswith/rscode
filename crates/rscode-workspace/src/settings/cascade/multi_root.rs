//! Per-root 5-layer settings bundle ([`MultiRootSettings`]) backed by [`MultiRootWorkspace`].

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Map;

use super::{
    ResolvedSettings, SecurityWarning, SettingsLayer, parse_optional_jsonc, read_optional_file,
};
use crate::multi_root::{MultiRootWorkspace, RootId, WorkspaceMode};
use crate::settings::SettingsError;

/// Resolved 5-layer settings bundle across an entire [`MultiRootWorkspace`], mapping each
/// [`RootId`] to its own sandboxed [`ResolvedSettings`] snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MultiRootSettings {
    window: ResolvedSettings,
    per_root: BTreeMap<RootId, ResolvedSettings>,
}

impl MultiRootSettings {
    /// Loads `User`, `Workspace`, and per-folder `<folder>/.vscode/settings.json` layers from
    /// disk for `workspace`.
    ///
    /// - In [`WorkspaceMode::SingleFolder`], `<root>/.vscode/settings.json` acts as the
    ///   `Workspace` layer (allowing `Window` keys while still blocking `Application` keys).
    /// - In [`WorkspaceMode::UntitledMultiRoot`] and [`WorkspaceMode::WorkspaceFile`],
    ///   `.code-workspace` `"settings"` acts as the `Workspace` layer and each root's
    ///   `.vscode/settings.json` acts as the sandboxed `Folder` layer (`Resource` and
    ///   `LanguageOverridable` only).
    pub fn load(
        user_path: Option<&Path>,
        workspace: &MultiRootWorkspace,
    ) -> Result<Self, SettingsError> {
        let user_raw = parse_optional_jsonc(read_optional_file(user_path)?.as_deref())?;
        if matches!(workspace.mode(), WorkspaceMode::SingleFolder(_)) {
            let ws_raw = if let Some(first) = workspace.roots().first() {
                let p = first.root_path.join(".vscode").join("settings.json");
                parse_optional_jsonc(read_optional_file(Some(&p))?.as_deref())?
            } else {
                Map::new()
            };
            let resolved = ResolvedSettings::from_maps_5(user_raw, ws_raw, Map::new());
            let mut per_root = BTreeMap::new();
            if let Some(first) = workspace.roots().first() {
                per_root.insert(first.id, resolved.clone());
            }
            return Ok(Self {
                window: resolved,
                per_root,
            });
        }

        let ws_raw = workspace.workspace_settings().clone();
        let window = ResolvedSettings::from_maps_5(user_raw.clone(), ws_raw.clone(), Map::new());
        let mut per_root = BTreeMap::new();
        for root in workspace.roots() {
            let p = root.root_path.join(".vscode").join("settings.json");
            let folder_raw = parse_optional_jsonc(read_optional_file(Some(&p))?.as_deref())?;
            per_root.insert(
                root.id,
                ResolvedSettings::from_maps_5(user_raw.clone(), ws_raw.clone(), folder_raw),
            );
        }
        Ok(Self { window, per_root })
    }

    /// Builds a [`MultiRootSettings`] bundle purely from JSONC strings (for deterministic tests).
    pub fn from_jsonc(
        user_jsonc: Option<&str>,
        workspace_jsonc: Option<&str>,
        folders: &[(RootId, Option<&str>)],
    ) -> Result<Self, SettingsError> {
        let user_raw = parse_optional_jsonc(user_jsonc)?;
        let ws_raw = parse_optional_jsonc(workspace_jsonc)?;
        let window = ResolvedSettings::from_maps_5(user_raw.clone(), ws_raw.clone(), Map::new());
        let mut per_root = BTreeMap::new();
        for &(root_id, folder_src) in folders {
            let folder_raw = parse_optional_jsonc(folder_src)?;
            per_root.insert(
                root_id,
                ResolvedSettings::from_maps_5(user_raw.clone(), ws_raw.clone(), folder_raw),
            );
        }
        Ok(Self { window, per_root })
    }

    /// Returns the window-level snapshot (`Default -> User -> Workspace`, no folder layer).
    #[must_use]
    pub fn window_settings(&self) -> &ResolvedSettings {
        &self.window
    }

    /// Returns the resolved 5-layer snapshot for `root_id`, falling back to window settings.
    #[must_use]
    pub fn for_root(&self, root_id: RootId) -> &ResolvedSettings {
        self.per_root.get(&root_id).unwrap_or(&self.window)
    }

    /// Resolves the 5-layer settings snapshot for `abs_path` based on its owning
    /// [`crate::multi_root::WorkspaceRoot`].
    #[must_use]
    pub fn for_path(&self, workspace: &MultiRootWorkspace, abs_path: &Path) -> &ResolvedSettings {
        match workspace.owner_root_for_path(abs_path) {
            Some(root) => self.for_root(root.id),
            None => &self.window,
        }
    }

    /// Aggregates security/scope warnings from the window layer and all folder layers.
    #[must_use]
    pub fn all_security_warnings(&self) -> Vec<SecurityWarning> {
        let mut warnings = self.window.security_warnings().to_vec();
        for snap in self.per_root.values() {
            for w in snap.security_warnings() {
                if w.layer == SettingsLayer::Folder || w.reason.contains("folder") {
                    warnings.push(w.clone());
                }
            }
        }
        warnings
    }
}
