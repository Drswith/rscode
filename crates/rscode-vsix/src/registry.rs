//! Local declarative `.vsix` extension registry (install, list, disable, uninstall).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{
    ArchiveLimits, ExtensionId, InstalledVsixPackage, LanguagePack, VsixError, extract_vsix_file,
    load_language_pack, parse_extension_manifest_jsonc, parse_extension_manifest_jsonc_for_locale,
};

const REGISTRY_STATE_FILE: &str = "registry.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RegistryState {
    #[serde(default)]
    disabled: BTreeSet<String>,
}

/// Filesystem-backed registry managing unpacked declarative `.vsix` extensions.
#[derive(Clone, Debug)]
pub struct ExtensionRegistry {
    root_dir: PathBuf,
    limits: ArchiveLimits,
}

impl ExtensionRegistry {
    /// Creates a registry rooted at `root_dir` using default [`ArchiveLimits`].
    #[must_use]
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
            limits: ArchiveLimits::default(),
        }
    }

    /// Overrides the archive safety limits used during [`Self::install_vsix_file`].
    #[must_use]
    pub const fn with_limits(mut self, limits: ArchiveLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the root extensions directory.
    #[must_use]
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Unpacks `vsix_path` into a staging directory, validates `extension/package.json`, and
    /// promotes it atomically into `<root_dir>/<publisher>.<name>`.
    pub fn install_vsix_file(&self, vsix_path: &Path) -> Result<InstalledVsixPackage, VsixError> {
        fs::create_dir_all(&self.root_dir)?;
        let staging_name = format!(
            ".staging-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let staging_dir = self.root_dir.join(staging_name);
        let mut pkg = extract_vsix_file(vsix_path, &staging_dir, self.limits)?;

        let final_dir = self.root_dir.join(pkg.id.dir_key());
        if final_dir.exists() {
            fs::remove_dir_all(&final_dir)?;
        }
        fs::rename(&staging_dir, &final_dir)?;
        pkg.install_dir = fs::canonicalize(&final_dir).unwrap_or(final_dir);
        Ok(pkg)
    }

    /// Lists all installed declarative packages in sorted directory order.
    pub fn list_installed(&self) -> Result<Vec<InstalledVsixPackage>, VsixError> {
        self.list_installed_inner(None)
    }

    /// Lists all installed declarative packages with `%key%` placeholders localized for `locale`.
    pub fn list_installed_for_locale(
        &self,
        locale: &str,
    ) -> Result<Vec<InstalledVsixPackage>, VsixError> {
        self.list_installed_inner(Some(locale))
    }

    /// Lists only enabled installed packages.
    pub fn list_enabled(&self) -> Result<Vec<InstalledVsixPackage>, VsixError> {
        let state = self.load_state();
        let all = self.list_installed()?;
        Ok(all
            .into_iter()
            .filter(|pkg| !state.disabled.contains(&pkg.id.dir_key()))
            .collect())
    }

    /// Lists only enabled installed packages with `%key%` placeholders localized for `locale`.
    pub fn list_enabled_for_locale(
        &self,
        locale: &str,
    ) -> Result<Vec<InstalledVsixPackage>, VsixError> {
        let state = self.load_state();
        let all = self.list_installed_for_locale(locale)?;
        Ok(all
            .into_iter()
            .filter(|pkg| !state.disabled.contains(&pkg.id.dir_key()))
            .collect())
    }

    /// Finds and loads the first enabled language pack matching `locale`, if installed.
    pub fn load_language_pack(&self, locale: &str) -> Result<Option<LanguagePack>, VsixError> {
        let state = self.load_state();
        for pkg in self.list_installed()? {
            if state.disabled.contains(&pkg.id.dir_key()) || pkg.contributes.localizations.is_empty()
            {
                continue;
            }
            if let Some(pack) = load_language_pack(&pkg.install_dir, Some(locale))? {
                return Ok(Some(pack));
            }
        }
        Ok(None)
    }

    fn list_installed_inner(
        &self,
        locale: Option<&str>,
    ) -> Result<Vec<InstalledVsixPackage>, VsixError> {
        if !self.root_dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut dirs: Vec<PathBuf> = fs::read_dir(&self.root_dir)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with('.'))
            })
            .collect();
        dirs.sort();

        let mut packages = Vec::new();
        for dir in dirs {
            let manifest = dir.join("extension").join("package.json");
            if !manifest.is_file() {
                continue;
            }
            let Ok(text) = fs::read_to_string(&manifest) else {
                continue;
            };
            let parsed = match locale {
                Some(loc) => parse_extension_manifest_jsonc_for_locale(&text, dir.clone(), loc)
                    .or_else(|_| parse_extension_manifest_jsonc(&text, dir)),
                None => parse_extension_manifest_jsonc(&text, dir),
            };
            if let Ok(pkg) = parsed {
                packages.push(pkg);
            }
        }
        Ok(packages)
    }

    /// Returns `true` if `id` is currently marked disabled.
    #[must_use]
    pub fn is_disabled(&self, id: &ExtensionId) -> bool {
        self.load_state().disabled.contains(&id.dir_key())
    }

    /// Marks `id` disabled (`true`) or enabled (`false`), persisting state to `registry.json`.
    pub fn set_disabled(&self, id: &ExtensionId, disabled: bool) -> Result<(), VsixError> {
        let dir = self.root_dir.join(id.dir_key());
        if !dir.is_dir() {
            return Err(VsixError::NotInstalled(id.to_string()));
        }
        let mut state = self.load_state();
        if disabled {
            state.disabled.insert(id.dir_key());
        } else {
            state.disabled.remove(&id.dir_key());
        }
        self.save_state(&state)
    }

    /// Removes the unpacked extension directory for `id` and clears its disabled flag.
    pub fn uninstall(&self, id: &ExtensionId) -> Result<(), VsixError> {
        let dir = self.root_dir.join(id.dir_key());
        if !dir.is_dir() {
            return Err(VsixError::NotInstalled(id.to_string()));
        }
        fs::remove_dir_all(&dir)?;
        let mut state = self.load_state();
        if state.disabled.remove(&id.dir_key()) {
            self.save_state(&state)?;
        }
        Ok(())
    }

    fn state_path(&self) -> PathBuf {
        self.root_dir.join(REGISTRY_STATE_FILE)
    }

    fn load_state(&self) -> RegistryState {
        let Ok(raw) = fs::read_to_string(self.state_path()) else {
            return RegistryState::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save_state(&self, state: &RegistryState) -> Result<(), VsixError> {
        fs::create_dir_all(&self.root_dir)?;
        let json = serde_json::to_string_pretty(state)?;
        fs::write(self.state_path(), json)?;
        Ok(())
    }
}
