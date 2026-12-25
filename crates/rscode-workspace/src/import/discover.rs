//! Cross-platform discovery of installed VS Code, VS Code Insiders, Cursor, and VSCodium profiles.
//!
//! All paths are parameterized via [`DiscoveryRoots`] so tests run deterministically against
//! isolated temporary directories without touching the host user's real configuration.

use std::path::{Path, PathBuf};

/// Supported external VS Code-family source editors (`ADR-0007` Decision C).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ExternalEditorKind {
    /// Visual Studio Code (`Code`).
    VsCode,
    /// Visual Studio Code Insiders (`Code - Insiders`).
    VsCodeInsiders,
    /// Cursor (`Cursor`).
    Cursor,
    /// VSCodium (`VSCodium`).
    VsCodium,
}

impl ExternalEditorKind {
    /// Canonical enumeration order shown in the import picker.
    pub const ALL: [Self; 4] = [
        Self::VsCode,
        Self::VsCodeInsiders,
        Self::Cursor,
        Self::VsCodium,
    ];

    /// Human-readable editor display name.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::VsCodeInsiders => "VS Code Insiders",
            Self::Cursor => "Cursor",
            Self::VsCodium => "VSCodium",
        }
    }

    /// Stable machine identifier used in logs and UI keys.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::VsCode => "vscode",
            Self::VsCodeInsiders => "vscode-insiders",
            Self::Cursor => "cursor",
            Self::VsCodium => "vscodium",
        }
    }

    /// OS application-support / config directory name.
    #[must_use]
    pub const fn config_dir_name(self) -> &'static str {
        match self {
            Self::VsCode => "Code",
            Self::VsCodeInsiders => "Code - Insiders",
            Self::Cursor => "Cursor",
            Self::VsCodium => "VSCodium",
        }
    }

    /// Home dot-directory name containing `argv.json` and `extensions/`.
    #[must_use]
    pub const fn dot_dir_name(self) -> &'static str {
        match self {
            Self::VsCode => ".vscode",
            Self::VsCodeInsiders => ".vscode-insiders",
            Self::Cursor => ".cursor",
            Self::VsCodium => ".vscode-oss",
        }
    }
}

/// Target platform layout used when resolving external editor profile paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscoveryPlatform {
    /// macOS (`~/Library/Application Support/<App>/User`).
    MacOs,
    /// Linux / Unix (`$XDG_CONFIG_HOME/<App>/User` or `~/.config/<App>/User`).
    Linux,
    /// Windows (`%APPDATA%\<App>\User`).
    Windows,
}

impl DiscoveryPlatform {
    /// Detects the active host platform at compile time.
    #[must_use]
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        {
            Self::Linux
        }
    }
}

/// Root directories used to probe external editor installations deterministically.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscoveryRoots {
    /// User home directory (`$HOME` or `%USERPROFILE%`).
    pub home: Option<PathBuf>,
    /// Linux XDG config root (`$XDG_CONFIG_HOME`) or macOS Application Support override.
    pub config_dir: Option<PathBuf>,
    /// Windows `%APPDATA%` override.
    pub app_data: Option<PathBuf>,
    /// Platform directory convention to apply.
    pub platform: Option<DiscoveryPlatform>,
}

impl DiscoveryRoots {
    /// Captures the active host environment's discovery roots.
    #[must_use]
    pub fn host_defaults() -> Self {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let config_dir = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let app_data = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            home,
            config_dir,
            app_data,
            platform: Some(DiscoveryPlatform::current()),
        }
    }

    /// Constructs explicit roots for deterministic temp-directory testing.
    #[must_use]
    pub fn for_testing(
        home: impl Into<PathBuf>,
        config_dir: Option<PathBuf>,
        app_data: Option<PathBuf>,
        platform: DiscoveryPlatform,
    ) -> Self {
        Self {
            home: Some(home.into()),
            config_dir,
            app_data,
            platform: Some(platform),
        }
    }

    fn effective_platform(&self) -> DiscoveryPlatform {
        self.platform.unwrap_or_else(DiscoveryPlatform::current)
    }

    fn app_config_base(&self) -> Option<PathBuf> {
        match self.effective_platform() {
            DiscoveryPlatform::MacOs => {
                if let Some(dir) = &self.config_dir {
                    return Some(dir.clone());
                }
                self.home
                    .as_ref()
                    .map(|h| h.join("Library").join("Application Support"))
            }
            DiscoveryPlatform::Linux => {
                if let Some(dir) = &self.config_dir {
                    return Some(dir.clone());
                }
                self.home.as_ref().map(|h| h.join(".config"))
            }
            DiscoveryPlatform::Windows => {
                if let Some(dir) = &self.app_data {
                    return Some(dir.clone());
                }
                self.config_dir.clone().or_else(|| {
                    self.home
                        .as_ref()
                        .map(|h| h.join("AppData").join("Roaming"))
                })
            }
        }
    }
}

/// Discovered local installation profile of an external VS Code-family editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalEditorSource {
    /// Editor family kind.
    pub kind: ExternalEditorKind,
    /// Human-readable display name.
    pub display_name: &'static str,
    /// Profile `User/` directory (contains `settings.json`, `keybindings.json`, `snippets/`).
    pub user_dir: PathBuf,
    /// Optional `extensions/` directory containing `extensions.json` and unpacked extensions.
    pub extensions_dir: Option<PathBuf>,
    /// Optional `argv.json` path storing `"locale"`.
    pub argv_path: Option<PathBuf>,
    /// Whether `User/settings.json` exists.
    pub has_settings: bool,
    /// Whether `User/keybindings.json` exists.
    pub has_keybindings: bool,
    /// Whether `User/snippets/` exists and contains snippet files.
    pub has_snippets: bool,
    /// Whether `extensions/extensions.json` exists.
    pub has_extensions: bool,
    /// Whether safe non-secret recent-folder storage (`globalStorage/storage.json`) exists.
    pub has_recents: bool,
}

impl ExternalEditorSource {
    /// Returns the path to `User/settings.json`.
    #[must_use]
    pub fn settings_path(&self) -> PathBuf {
        self.user_dir.join("settings.json")
    }

    /// Returns the path to `User/keybindings.json`.
    #[must_use]
    pub fn keybindings_path(&self) -> PathBuf {
        self.user_dir.join("keybindings.json")
    }

    /// Returns the path to `User/snippets/`.
    #[must_use]
    pub fn snippets_dir(&self) -> PathBuf {
        self.user_dir.join("snippets")
    }

    /// Returns the path to `User/globalStorage/storage.json` (read-only non-secret recents).
    #[must_use]
    pub fn storage_json_path(&self) -> PathBuf {
        self.user_dir.join("globalStorage").join("storage.json")
    }

    /// Returns a compact human summary of detected assets for picker details.
    #[must_use]
    pub fn detected_summary(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.has_settings {
            parts.push("settings");
        }
        if self.has_keybindings {
            parts.push("keybindings");
        }
        if self.has_snippets {
            parts.push("snippets");
        }
        if self.has_extensions {
            parts.push("extensions");
        }
        if self.has_recents {
            parts.push("recents");
        }
        if parts.is_empty() {
            "profile detected".to_owned()
        } else {
            parts.join(", ")
        }
    }
}

/// Discovers all valid external editor profiles existing on disk using the host defaults.
#[must_use]
pub fn discover_external_editors() -> Vec<ExternalEditorSource> {
    discover_external_editors_with_roots(&DiscoveryRoots::host_defaults())
}

/// Discovers all valid external editor profiles existing on disk under `roots`.
///
/// Only sources that actually exist on disk and contain at least one importable asset or
/// profile directory are returned.
#[must_use]
pub fn discover_external_editors_with_roots(roots: &DiscoveryRoots) -> Vec<ExternalEditorSource> {
    let app_base = roots.app_config_base();
    let mut found = Vec::new();

    for kind in ExternalEditorKind::ALL {
        let user_dir = app_base
            .as_ref()
            .map(|b| b.join(kind.config_dir_name()).join("User"));
        let dot_dir = roots.home.as_ref().map(|h| h.join(kind.dot_dir_name()));

        let user_exists = user_dir.as_ref().is_some_and(|p| p.is_dir());
        let dot_exists = dot_dir.as_ref().is_some_and(|p| p.is_dir());
        if !user_exists && !dot_exists {
            continue;
        }

        let resolved_user_dir = user_dir.unwrap_or_else(|| PathBuf::from(kind.config_dir_name()));
        let extensions_dir = dot_dir
            .as_ref()
            .map(|d| d.join("extensions"))
            .filter(|p| p.is_dir());
        let argv_path = dot_dir
            .as_ref()
            .map(|d| d.join("argv.json"))
            .filter(|p| p.is_file());

        let has_settings = user_exists && resolved_user_dir.join("settings.json").is_file();
        let has_keybindings = user_exists && resolved_user_dir.join("keybindings.json").is_file();
        let has_snippets = user_exists && dir_has_snippet_file(&resolved_user_dir.join("snippets"));
        let has_extensions = extensions_dir
            .as_ref()
            .is_some_and(|d| d.join("extensions.json").is_file());
        let has_recents = user_exists
            && resolved_user_dir
                .join("globalStorage")
                .join("storage.json")
                .is_file();

        // Require at least one concrete importable file/directory so empty leftover folders
        // do not clutter the wizard.
        if !has_settings
            && !has_keybindings
            && !has_snippets
            && !has_extensions
            && !has_recents
            && argv_path.is_none()
        {
            continue;
        }

        found.push(ExternalEditorSource {
            kind,
            display_name: kind.display_name(),
            user_dir: resolved_user_dir,
            extensions_dir,
            argv_path,
            has_settings,
            has_keybindings,
            has_snippets,
            has_extensions,
            has_recents,
        });
    }

    found
}

fn dir_has_snippet_file(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|entry| {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            return false;
        };
        entry.path().is_file()
            && (name_str.ends_with(".json") || name_str.ends_with(".code-snippets"))
    })
}
