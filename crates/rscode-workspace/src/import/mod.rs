//! One-click lossless import from VS Code, VS Code Insiders, Cursor, and VSCodium
//! (`ADR-0007` Decision C / `DRS-338`).
//!
//! Strictly read-only on source editor directories; filters AI/Copilot/Cursor/telemetry/secret
//! keys; enforces `open-vsx.org`-only extension URLs; strips `__metadata` on clean offline static
//! extension copies; and guarantees idempotent re-imports.

pub mod discover;
pub mod extensions;
pub mod keybindings;
pub mod recents;
pub mod settings;
pub mod snippets;

use std::path::PathBuf;

pub use discover::{
    DiscoveryPlatform, DiscoveryRoots, ExternalEditorKind, ExternalEditorSource,
    discover_external_editors, discover_external_editors_with_roots,
};
pub use extensions::{
    ExtensionCandidate, ExtensionClassification, StaticCopyOutcome, copy_static_extension_clean,
    discover_source_extensions, open_vsx_extension_api_url, read_source_locale,
    validate_open_vsx_import_url,
};
pub use keybindings::{
    KeybindingsMergeOutput, is_excluded_keybinding_command, merge_keybindings_files,
    merge_keybindings_jsonc,
};
pub use recents::{
    LayoutPreferences, RecentsMergeOutput, import_recents_from_storage_json,
    merge_recents_from_storage_str, parse_local_file_uri,
};
pub use settings::{
    SettingsMergeOutput, is_excluded_setting_key, merge_settings_files, merge_settings_jsonc,
    value_contains_secret,
};
pub use snippets::import_user_snippets;

/// The five importable asset categories presented in the import wizard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImportAssetKind {
    /// Lossless `settings.json` CST merge (excluding AI/telemetry/secrets).
    Settings,
    /// Deduplicated `keybindings.json` merge (including `-command` unbindings).
    Keybindings,
    /// Incremental `snippets/*.json` copy without overwriting local edits.
    Snippets,
    /// Compatible Tier-1/Tier-2 extensions, themes, icons, and language packs.
    Extensions,
    /// Local `file://` recent folders/workspaces and user layout preferences.
    RecentsAndLayout,
}

impl ImportAssetKind {
    /// All five categories in wizard display order.
    pub const ALL: [Self; 5] = [
        Self::Settings,
        Self::Keybindings,
        Self::Snippets,
        Self::Extensions,
        Self::RecentsAndLayout,
    ];

    /// Human-readable label shown in the multi-select picker.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Settings => "Settings (settings.json)",
            Self::Keybindings => "Keyboard Shortcuts (keybindings.json)",
            Self::Snippets => "User Snippets (snippets/*.json)",
            Self::Extensions => "Extensions, Themes, Icons & Language Packs",
            Self::RecentsAndLayout => "Recent Folders & Layout Preferences",
        }
    }
}

/// User checkbox selection controlling which asset categories are imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportSelection {
    /// Import `settings.json`.
    pub settings: bool,
    /// Import `keybindings.json`.
    pub keybindings: bool,
    /// Import `snippets/*.json`.
    pub snippets: bool,
    /// Import compatible extensions, themes, icons, and language packs.
    pub extensions: bool,
    /// Import local `file://` recents and user layout preferences.
    pub recents_and_layout: bool,
}

impl Default for ImportSelection {
    fn default() -> Self {
        Self::all()
    }
}

impl ImportSelection {
    /// Selects all five asset categories.
    #[must_use]
    pub const fn all() -> Self {
        Self {
            settings: true,
            keybindings: true,
            snippets: true,
            extensions: true,
            recents_and_layout: true,
        }
    }

    /// Returns whether `kind` is selected.
    #[must_use]
    pub const fn is_enabled(self, kind: ImportAssetKind) -> bool {
        match kind {
            ImportAssetKind::Settings => self.settings,
            ImportAssetKind::Keybindings => self.keybindings,
            ImportAssetKind::Snippets => self.snippets,
            ImportAssetKind::Extensions => self.extensions,
            ImportAssetKind::RecentsAndLayout => self.recents_and_layout,
        }
    }

    /// Toggles `kind` in place.
    pub fn toggle(&mut self, kind: ImportAssetKind) {
        match kind {
            ImportAssetKind::Settings => self.settings = !self.settings,
            ImportAssetKind::Keybindings => self.keybindings = !self.keybindings,
            ImportAssetKind::Snippets => self.snippets = !self.snippets,
            ImportAssetKind::Extensions => self.extensions = !self.extensions,
            ImportAssetKind::RecentsAndLayout => {
                self.recents_and_layout = !self.recents_and_layout;
            }
        }
    }

    /// Returns `true` if at least one asset category is enabled.
    #[must_use]
    pub const fn any_enabled(self) -> bool {
        self.settings
            || self.keybindings
            || self.snippets
            || self.extensions
            || self.recents_and_layout
    }
}

/// Target `rscode` filesystem locations written during import.
#[derive(Clone, Debug, Default)]
pub struct ImportTargets {
    /// Destination `settings.json`.
    pub settings_path: Option<PathBuf>,
    /// Destination `keybindings.json`.
    pub keybindings_path: Option<PathBuf>,
    /// Destination `snippets/` directory.
    pub snippets_dir: Option<PathBuf>,
    /// Destination declarative extensions registry directory.
    pub extensions_registry_dir: Option<PathBuf>,
    /// Destination `argv.json` (for imported `"locale"`).
    pub argv_path: Option<PathBuf>,
    /// Existing `rscode` recent folder/workspace paths (newly imported paths are appended after).
    pub existing_recents: Vec<PathBuf>,
}

/// Per-asset imported/skipped counters and diagnostic notes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetReport {
    /// Count of newly imported items.
    pub imported: usize,
    /// Count of skipped items (duplicates, existing files, filtered AI/secret/JS items).
    pub skipped: usize,
    /// Optional human-readable notes describing skips.
    pub details: Vec<String>,
}

/// Complete report returned after running a local headless import pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Source editor name (e.g. `"VS Code"`).
    pub source_name: String,
    /// `settings.json` report.
    pub settings: AssetReport,
    /// `keybindings.json` report.
    pub keybindings: AssetReport,
    /// `snippets/` report.
    pub snippets: AssetReport,
    /// Extensions report (populated by workbench worker with Open VSX + offline copy counts).
    pub extensions: AssetReport,
    /// Recents report.
    pub recents: AssetReport,
    /// Newly appended local `file://` recent paths.
    pub added_recents: Vec<PathBuf>,
    /// Extracted user layout & theme preferences (when settings/recents requested).
    pub layout_prefs: LayoutPreferences,
    /// Detected normalized locale from source `argv.json` (e.g. `"zh-cn"`).
    pub detected_locale: Option<String>,
    /// Discovered extension candidates (ready for Open VSX resolution or offline copy).
    pub extension_candidates: Vec<ExtensionCandidate>,
    /// Any non-fatal errors encountered per asset.
    pub errors: Vec<String>,
}

impl ImportReport {
    /// Formats a concise one-line notification toast summary.
    #[must_use]
    pub fn summary_line(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.settings.imported > 0 || self.settings.skipped > 0 {
            parts.push(format!(
                "{} setting(s) ({} skipped)",
                self.settings.imported, self.settings.skipped
            ));
        }
        if self.keybindings.imported > 0 || self.keybindings.skipped > 0 {
            parts.push(format!(
                "{} keybinding(s) ({} skipped)",
                self.keybindings.imported, self.keybindings.skipped
            ));
        }
        if self.snippets.imported > 0 || self.snippets.skipped > 0 {
            parts.push(format!(
                "{} snippet(s) ({} skipped)",
                self.snippets.imported, self.snippets.skipped
            ));
        }
        if self.extensions.imported > 0 || self.extensions.skipped > 0 {
            parts.push(format!(
                "{} extension(s) ({} skipped)",
                self.extensions.imported, self.extensions.skipped
            ));
        }
        if self.recents.imported > 0 || self.recents.skipped > 0 {
            parts.push(format!(
                "{} recent(s) ({} skipped)",
                self.recents.imported, self.recents.skipped
            ));
        }
        if parts.is_empty() {
            format!("Import from {} complete: nothing new to import.", self.source_name)
        } else {
            format!("Imported from {}: {}.", self.source_name, parts.join(", "))
        }
    }
}

/// Returns `true` for forbidden secret/credential filenames that import logic must NEVER read.
#[must_use]
pub fn is_forbidden_secret_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "state.vscdb"
            | "state.vscdb.backup"
            | "cookies"
            | "cookies-journal"
            | "login data"
            | "web data"
            | "trustedpublishers.json"
            | "keychain"
    ) || lower.ends_with(".key")
        || lower.ends_with(".pem")
        || lower.ends_with(".token")
}

/// Runs the local headless import pipeline (settings, keybindings, snippets, recents/layout)
/// and discovers source extensions + `argv.json` locale for the caller's Open VSX / offline step.
#[must_use]
pub fn run_local_import(
    source: &ExternalEditorSource,
    targets: &ImportTargets,
    selection: ImportSelection,
) -> ImportReport {
    let mut report = ImportReport {
        source_name: source.display_name.to_owned(),
        ..ImportReport::default()
    };

    if selection.settings
        && source.has_settings
        && let Some(target_settings) = targets.settings_path.as_deref()
    {
        match merge_settings_files(&source.settings_path(), target_settings) {
            Ok(out) => {
                report.layout_prefs = LayoutPreferences::from_settings_map(&out.filtered_source);
                report.settings = out.report;
            }
            Err(err) => report.errors.push(format!("settings: {err}")),
        }
    }

    if selection.keybindings
        && source.has_keybindings
        && let Some(target_kb) = targets.keybindings_path.as_deref()
    {
        match merge_keybindings_files(&source.keybindings_path(), target_kb) {
            Ok(out) => report.keybindings = out.report,
            Err(err) => report.errors.push(format!("keybindings: {err}")),
        }
    }

    if selection.snippets
        && source.has_snippets
        && let Some(target_snippets) = targets.snippets_dir.as_deref()
    {
        match import_user_snippets(&source.snippets_dir(), target_snippets) {
            Ok(r) => report.snippets = r,
            Err(err) => report.errors.push(format!("snippets: {err}")),
        }
    }

    if selection.extensions {
        report.detected_locale = read_source_locale(source);
        report.extension_candidates = discover_source_extensions(source);
    }

    if selection.recents_and_layout {
        if source.has_recents {
            let merged = import_recents_from_storage_json(
                &source.storage_json_path(),
                &targets.existing_recents,
            );
            report.added_recents = merged.newly_added;
            report.recents = merged.report;
        }
        // Extract layout prefs even if `settings` checkbox was unchecked.
        if report.layout_prefs.is_empty()
            && source.has_settings
            && let Ok(raw) = std::fs::read_to_string(source.settings_path())
            && let Ok(out) = merge_settings_jsonc(&raw, Some("{}"))
        {
            report.layout_prefs = LayoutPreferences::from_settings_map(&out.filtered_source);
        }
    }

    report
}
