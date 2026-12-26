//! Headless zero-JS declarative `.vsix` unpacker, extension registry, and Open VSX client.
//!
//! Enforces `ADR-0002`:
//! - Never executes JavaScript (`main` / `browser` entrypoints are ignored and recorded).
//! - Connects strictly to `open-vsx.org` (never `visualstudio.com` hosts) or offline `.vsix` files.
//! - Rejects zip-slip traversal paths, symlinks, and zip-bomb extraction ratios.

#![forbid(unsafe_code)]

mod archive;
mod config_contrib;
mod icon;
mod lang_config;
pub mod localization;
mod menu_contrib;
mod openvsx;
mod registry;
mod snippets_loader;

pub use archive::{
    ArchiveLimits, extract_vsix_file, extract_vsix_reader, parse_extension_manifest_jsonc,
    parse_extension_manifest_jsonc_for_locale, validate_entry_path,
};
pub use config_contrib::{
    ConfigurationContribution, ConfigurationProperty, extract_configuration_contributions_jsonc,
};
pub use icon::{
    ExtensionIconFormat, ICON_CACHE_SUBDIR, MAX_EXTENSION_ICON_BYTES, cache_extension_icon,
    detect_icon_format, read_extension_description, read_extension_icon,
    validate_icon_relative_path,
};
pub use lang_config::{
    AutoClosingPair, CommentRule, LanguageConfiguration, load_language_configuration_jsonc,
    load_language_configuration_path,
};
pub use localization::{
    LanguagePack, LocalizationContribution, PackageNlsBundle, TranslationContribution,
    TranslationDictionary, apply_package_nls, load_language_pack, normalize_locale_id,
    resolve_extension_root,
};
pub use menu_contrib::{
    CommandContribution, MenuContributions, MenuItemContribution, MenuLocation, SubmenuContribution,
    parse_menu_group, resolve_command_title, resolve_submenu_label,
};
pub use openvsx::{
    CurlTransport, HttpTransport, OPEN_VSX_API_BASE, OpenVsxClient, OpenVsxExtensionDetail,
    OpenVsxExtensionSummary, OpenVsxSearchResponse, validate_open_vsx_icon_url,
    validate_open_vsx_url,
};
pub use registry::ExtensionRegistry;
pub use snippets_loader::{SnippetDefinition, load_snippets_jsonc, load_snippets_path};

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by `.vsix` unpacking, manifest parsing, registry management, and Open VSX requests.
#[derive(Debug, Error)]
pub enum VsixError {
    /// Filesystem or stream I/O failure.
    #[error("vsix I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// ZIP archive decoding error.
    #[error("vsix zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// JSON / JSONC parsing failure.
    #[error("vsix JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Archive entry attempted path traversal, absolute path, or symlink escape.
    #[error("unsafe zip entry rejected (zip-slip/symlink): {0}")]
    UnsafePath(String),
    /// Archive exceeded configured entry count, size, or compression ratio guard.
    #[error("vsix archive exceeded safety limit: {0}")]
    ZipBomb(String),
    /// Missing or invalid `extension/package.json` metadata.
    #[error("invalid vsix manifest: {0}")]
    InvalidManifest(String),
    /// Network or HTTP transport error.
    #[error("Open VSX transport error: {0}")]
    Transport(String),
    /// URL violated the `ADR-0002` `open-vsx.org`-only domain policy.
    #[error("forbidden extension host rejected by ADR-0002 policy: {0}")]
    ForbiddenHost(String),
    /// Requested extension ID is not installed.
    #[error("extension not installed: {0}")]
    NotInstalled(String),
}

/// Canonical `<publisher>.<name>` extension identifier (case-preserving display, lowercase key).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ExtensionId {
    /// Publisher namespace (e.g. `"zhuangtongfa"`).
    pub publisher: String,
    /// Extension package name (e.g. `"material-theme"`).
    pub name: String,
}

impl ExtensionId {
    /// Creates a new [`ExtensionId`].
    #[must_use]
    pub fn new(publisher: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            publisher: publisher.into(),
            name: name.into(),
        }
    }

    /// Parses a `<publisher>.<name>` string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let (publisher, name) = raw.trim().split_once('.')?;
        if publisher.is_empty() || name.is_empty() || name.contains('.') {
            return None;
        }
        if !is_safe_id_segment(publisher) || !is_safe_id_segment(name) {
            return None;
        }
        Some(Self::new(publisher, name))
    }

    /// Returns the normalized lowercase filesystem directory key (`<publisher>.<name>`).
    #[must_use]
    pub fn dir_key(&self) -> String {
        format!(
            "{}.{}",
            self.publisher.to_ascii_lowercase(),
            self.name.to_ascii_lowercase()
        )
    }
}

impl fmt::Display for ExtensionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.publisher, self.name)
    }
}

pub(crate) fn is_safe_id_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Color theme contribution declared under `contributes.themes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeContribution {
    /// Optional theme identifier.
    #[serde(default)]
    pub id: Option<String>,
    /// Display label in the theme picker.
    #[serde(default)]
    pub label: String,
    /// VS Code UI base theme (`"vs"`, `"vs-dark"`, `"hc-black"`, `"hc-light"`).
    #[serde(default)]
    pub ui_theme: String,
    /// Path relative to the unpacked `extension/` directory.
    #[serde(default)]
    pub path: String,
}

/// File icon theme contribution declared under `contributes.iconThemes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconThemeContribution {
    /// Icon theme identifier.
    #[serde(default)]
    pub id: String,
    /// Display label.
    #[serde(default)]
    pub label: String,
    /// Path relative to the unpacked `extension/` directory.
    #[serde(default)]
    pub path: String,
}

/// Product icon theme contribution declared under `contributes.productIconThemes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductIconThemeContribution {
    /// Product icon theme identifier.
    #[serde(default)]
    pub id: String,
    /// Display label.
    #[serde(default)]
    pub label: String,
    /// Path relative to the unpacked `extension/` directory.
    #[serde(default)]
    pub path: String,
}

/// Language contribution declared under `contributes.languages`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageContribution {
    /// Canonical VS Code language ID (e.g. `"vue"`, `"prisma"`, `"wgsl"`).
    #[serde(default)]
    pub id: String,
    /// Optional aliases for display/search.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// File extensions including leading dot (e.g. `[".vue"]`).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Exact filenames (e.g. `["Dockerfile"]`).
    #[serde(default)]
    pub filenames: Vec<String>,
    /// First-line regex pattern for detection.
    #[serde(default)]
    pub first_line: Option<String>,
    /// Relative path to `language-configuration.json`.
    #[serde(default)]
    pub configuration: Option<String>,
}

/// TextMate grammar contribution declared under `contributes.grammars`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrammarContribution {
    /// Target VS Code language ID (optional for embedded injection grammars).
    #[serde(default)]
    pub language: Option<String>,
    /// Root TextMate scope name (e.g. `"source.prisma"`, `"text.html.vue"`).
    #[serde(default)]
    pub scope_name: String,
    /// Relative path to `.tmLanguage.json` or `.tmLanguage`.
    #[serde(default)]
    pub path: String,
}

/// Snippet contribution declared under `contributes.snippets`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetContribution {
    /// Target language ID (optional for global snippets).
    #[serde(default)]
    pub language: Option<String>,
    /// Relative path to snippet JSON file.
    #[serde(default)]
    pub path: String,
}

/// Keybinding contribution declared under `contributes.keybindings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeybindingContribution {
    /// Command identifier.
    #[serde(default)]
    pub command: String,
    /// Cross-platform keychord string.
    #[serde(default)]
    pub key: String,
    /// Optional macOS keychord override.
    #[serde(default)]
    pub mac: Option<String>,
    /// Optional Linux keychord override.
    #[serde(default)]
    pub linux: Option<String>,
    /// Optional Windows keychord override.
    #[serde(default)]
    pub win: Option<String>,
    /// Optional `when` context clause.
    #[serde(default)]
    pub when: Option<String>,
}

/// View contribution declared under `contributes.views.<containerId>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewContribution {
    /// Unique view identifier.
    #[serde(default)]
    pub id: String,
    /// Display name (supports `%key%` placeholders).
    #[serde(default)]
    pub name: String,
    /// Optional contextual title shown when view is moved (supports `%key%` placeholders).
    #[serde(default)]
    pub contextual_title: Option<String>,
    /// Optional `when` visibility expression.
    #[serde(default)]
    pub when: Option<String>,
    /// Optional view type (e.g. `"tree"`, `"webview"`).
    #[serde(default, rename = "type")]
    pub view_type: Option<String>,
}

/// View container contribution declared under `contributes.viewsContainers.{activitybar, panel}`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewContainerContribution {
    /// Unique container identifier.
    #[serde(default)]
    pub id: String,
    /// Display title (supports `%key%` placeholders).
    #[serde(default)]
    pub title: String,
    /// Optional relative icon path or Codicon reference.
    #[serde(default)]
    pub icon: Option<String>,
}

/// Container groups declared under `contributes.viewsContainers`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewsContainersContribution {
    /// Activity bar containers.
    #[serde(default)]
    pub activitybar: Vec<ViewContainerContribution>,
    /// Bottom panel containers.
    #[serde(default)]
    pub panel: Vec<ViewContainerContribution>,
}

/// Declarative `contributes` section extracted from `extension/package.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VsixContributes {
    /// Contributed color themes.
    #[serde(default)]
    pub themes: Vec<ThemeContribution>,
    /// Contributed file icon themes.
    #[serde(default)]
    pub icon_themes: Vec<IconThemeContribution>,
    /// Contributed product icon themes.
    #[serde(default)]
    pub product_icon_themes: Vec<ProductIconThemeContribution>,
    /// Contributed language metadata and configuration paths.
    #[serde(default)]
    pub languages: Vec<LanguageContribution>,
    /// Contributed TextMate grammars.
    #[serde(default)]
    pub grammars: Vec<GrammarContribution>,
    /// Contributed code snippets.
    #[serde(default)]
    pub snippets: Vec<SnippetContribution>,
    /// Contributed declarative keybindings.
    #[serde(default)]
    pub keybindings: Vec<KeybindingContribution>,
    /// Contributed commands (used to resolve menu item display titles).
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    /// Contributed context menu items (`editor/context`, `explorer/context`, etc.).
    #[serde(default)]
    pub menus: MenuContributions,
    /// Contributed submenu labels referenced by `contributes.menus`.
    #[serde(default)]
    pub submenus: Vec<SubmenuContribution>,
    /// Contributed sidebar/panel views keyed by container ID.
    #[serde(default)]
    pub views: BTreeMap<String, Vec<ViewContribution>>,
    /// Contributed view containers (`activitybar`, `panel`).
    #[serde(default)]
    pub views_containers: ViewsContainersContribution,
    /// Contributed extension configuration schemas (single object or array in `package.json`).
    #[serde(default, deserialize_with = "config_contrib::deserialize_configuration")]
    pub configuration: Vec<ConfigurationContribution>,
    /// Contributed static language packs (`translations/main.i18n.json` + extension bundles).
    #[serde(default)]
    pub localizations: Vec<LocalizationContribution>,
}

/// Installed declarative `.vsix` package metadata tracked by [`ExtensionRegistry`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVsixPackage {
    /// Extension `<publisher>.<name>` identifier.
    pub id: ExtensionId,
    /// Package semantic version string.
    pub version: String,
    /// Human-readable display name (falls back to `id.name` when absent).
    pub display_name: String,
    /// Directory containing unpacked `extension/` assets.
    pub install_dir: PathBuf,
    /// `true` when `package.json` declared a `main` or `browser` JS entrypoint that was ignored.
    pub has_ignored_js_entrypoint: bool,
    /// Parsed declarative contributions.
    pub contributes: VsixContributes,
}
