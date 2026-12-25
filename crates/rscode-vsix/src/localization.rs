//! Zero-JS declarative language pack (`contributes.localizations`) and `package.nls` loader.
//!
//! Enforces `ADR-0002` and `ADR-0007`:
//! - Never executes JavaScript; reads only static JSON/JSONC translation bundles.
//! - Validates all relative translation paths against traversal / zip-slip escapes.
//! - Supports `translations/main.i18n.json` and built-in extension `.i18n.json` bundles.
//! - Supports `package.nls.<locale>.json` with fallback to `package.nls.json` and `%key%`
//!   placeholder substitution across declarative `contributes` sections.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{VsixContributes, VsixError, validate_entry_path};

/// Single translation file mapping inside `contributes.localizations[*].translations`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationContribution {
    /// Target identifier (`"vscode"` for core workbench `main.i18n.json`, or built-in ext ID).
    #[serde(default)]
    pub id: String,
    /// Relative path inside `extension/` (e.g. `"./translations/main.i18n.json"`).
    #[serde(default)]
    pub path: String,
}

/// Language pack contribution declared under `contributes.localizations`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalizationContribution {
    /// Normalized VS Code language ID (e.g. `"zh-cn"`, `"ja"`, `"de"`).
    #[serde(default)]
    pub language_id: String,
    /// English language name (e.g. `"Chinese Simplified"`).
    #[serde(default)]
    pub language_name: Option<String>,
    /// Native localized language name (e.g. `"中文(简体)"`).
    #[serde(default)]
    pub localized_language_name: Option<String>,
    /// Translation bundle mappings referencing static `.i18n.json` files.
    #[serde(default)]
    pub translations: Vec<TranslationContribution>,
}

/// Parsed two-level `contents.<module_path>.<nls_key> -> String` translation dictionary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TranslationDictionary {
    /// Optional schema version declared by the bundle (typically `"1.0.0"`).
    pub version: Option<String>,
    /// Module-path to `(nls_key -> localized_string)` translation table.
    pub contents: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize)]
struct RawI18nFile {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    contents: BTreeMap<String, BTreeMap<String, String>>,
}

impl TranslationDictionary {
    /// Parses a VS Code `.i18n.json` document (`main.i18n.json` or extension bundle).
    pub fn parse_json(raw: &str) -> Result<Self, VsixError> {
        let stripped = crate::archive::strip_jsonc_utf8(raw);
        let parsed: RawI18nFile = serde_json::from_str(&stripped)?;
        Ok(Self {
            version: parsed.version,
            contents: parsed.contents,
        })
    }

    /// Reads and parses a VS Code `.i18n.json` file from disk.
    pub fn load_file(path: &Path) -> Result<Self, VsixError> {
        let raw = fs::read_to_string(path)?;
        Self::parse_json(&raw)
    }

    /// Looks up `(module_path, nls_key)` without allocating.
    #[must_use]
    pub fn get(&self, module: &str, key: &str) -> Option<&str> {
        self.contents
            .get(module)
            .and_then(|table| table.get(key))
            .map(String::as_str)
    }

    /// Returns total number of localized `(module, key)` entries.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.contents.values().map(BTreeMap::len).sum()
    }

    /// Returns `true` when no localized entries are present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.contents.values().all(BTreeMap::is_empty)
    }

    /// Merges entries from `other`, overwriting duplicates with `other`'s values.
    pub fn merge_from(&mut self, other: Self) {
        if self.version.is_none() {
            self.version = other.version;
        }
        for (module, kv) in other.contents {
            self.contents.entry(module).or_default().extend(kv);
        }
    }
}

/// Loaded static language pack containing metadata, core `vscode` translations, and extension bundles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanguagePack {
    /// Declared `contributes.localizations` entry for this pack.
    pub localization: LocalizationContribution,
    /// Core workbench translations from the entry where `id == "vscode"`.
    pub main_translations: TranslationDictionary,
    /// Built-in extension translation bundles keyed by bundle `id` (e.g. `"vscode.git"`).
    pub extension_translations: BTreeMap<String, TranslationDictionary>,
}

impl LanguagePack {
    /// Looks up a core workbench translation entry (`id == "vscode"`).
    #[must_use]
    pub fn get_main(&self, module: &str, key: &str) -> Option<&str> {
        self.main_translations.get(module, key)
    }

    /// Looks up a built-in extension translation entry by bundle `id`.
    #[must_use]
    pub fn get_extension(&self, bundle_id: &str, module: &str, key: &str) -> Option<&str> {
        self.extension_translations
            .get(bundle_id)
            .and_then(|dict| dict.get(module, key))
    }
}

/// Resolves the `extension/` directory inside an unpacked `.vsix` install root or direct folder.
#[must_use]
pub fn resolve_extension_root(dir: &Path) -> PathBuf {
    let nested = dir.join("extension");
    if nested.join("package.json").is_file() {
        nested
    } else {
        dir.to_path_buf()
    }
}

/// Normalizes a locale tag for case-insensitive matching against `languageId` and `package.nls.*`.
#[must_use]
pub fn normalize_locale_id(raw: &str) -> String {
    raw.trim().replace('_', "-").to_ascii_lowercase()
}

/// Loads a language pack from an unpacked `.vsix` directory matching `target_locale` (when given).
///
/// Returns `Ok(None)` when the package does not declare `contributes.localizations` or none of its
/// entries match `target_locale`.
pub fn load_language_pack(
    package_dir: &Path,
    target_locale: Option<&str>,
) -> Result<Option<LanguagePack>, VsixError> {
    let ext_root = resolve_extension_root(package_dir);
    let manifest_path = ext_root.join("package.json");
    if !manifest_path.is_file() {
        return Ok(None);
    }
    let manifest_raw = fs::read_to_string(&manifest_path)?;
    let pkg = crate::parse_extension_manifest_jsonc(&manifest_raw, package_dir.to_path_buf())?;
    if pkg.contributes.localizations.is_empty() {
        return Ok(None);
    }

    let wanted = target_locale.map(normalize_locale_id);
    let localization = pkg.contributes.localizations.into_iter().find(|loc| {
        match &wanted {
            Some(target) => normalize_locale_id(&loc.language_id) == *target,
            None => !loc.language_id.trim().is_empty(),
        }
    });
    let Some(localization) = localization else {
        return Ok(None);
    };

    let canonical_root = fs::canonicalize(&ext_root)?;
    let mut main_translations = TranslationDictionary::default();
    let mut extension_translations = BTreeMap::new();

    for entry in &localization.translations {
        let rel = validate_entry_path(entry.path.trim())?;
        let candidate = canonical_root.join(&rel);
        if !candidate.is_file() {
            continue;
        }
        let resolved = fs::canonicalize(&candidate)?;
        if !resolved.starts_with(&canonical_root) {
            return Err(VsixError::UnsafePath(entry.path.clone()));
        }
        let dict = TranslationDictionary::load_file(&resolved)?;
        if entry.id == "vscode" {
            main_translations.merge_from(dict);
        } else if !entry.id.trim().is_empty() {
            extension_translations
                .entry(entry.id.clone())
                .or_insert_with(TranslationDictionary::default)
                .merge_from(dict);
        }
    }

    Ok(Some(LanguagePack {
        localization,
        main_translations,
        extension_translations,
    }))
}

/// Flattened `package.nls.<locale>.json` / `package.nls.json` string table for `%key%` substitution.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageNlsBundle {
    entries: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawNlsValue {
    Plain(String),
    Object { message: String },
}

impl RawNlsValue {
    fn into_message(self) -> String {
        match self {
            Self::Plain(s) => s,
            Self::Object { message } => message,
        }
    }
}

impl PackageNlsBundle {
    /// Parses a single `package.nls*.json` JSONC document into a bundle.
    pub fn parse_jsonc(raw: &str) -> Result<Self, VsixError> {
        let stripped = crate::archive::strip_jsonc_utf8(raw);
        let parsed: BTreeMap<String, RawNlsValue> = serde_json::from_str(&stripped)?;
        let entries = parsed
            .into_iter()
            .map(|(k, v)| (k, v.into_message()))
            .collect();
        Ok(Self { entries })
    }

    /// Loads `package.nls.json` as fallback and overlays `package.nls.<locale>.json` when present.
    pub fn load_for_locale(package_dir: &Path, locale: &str) -> Result<Self, VsixError> {
        let ext_root = resolve_extension_root(package_dir);
        let mut bundle = Self::default();

        let base_path = ext_root.join("package.nls.json");
        if base_path.is_file() {
            let raw = fs::read_to_string(&base_path)?;
            bundle.overlay(Self::parse_jsonc(&raw)?);
        }

        let trimmed = locale.trim();
        let normalized = normalize_locale_id(trimmed);
        let is_safe_segment = |s: &str| {
            !s.is_empty()
                && !s.contains('/')
                && !s.contains('\\')
                && !s.contains("..")
                && !s.contains('\0')
        };
        if is_safe_segment(&normalized) && normalized != "en" {
            let mut candidates = vec![format!("package.nls.{normalized}.json")];
            if is_safe_segment(trimmed) {
                let raw_candidate = format!("package.nls.{trimmed}.json");
                if raw_candidate != candidates[0] {
                    candidates.push(raw_candidate);
                }
            }
            for filename in candidates {
                let localized_path = ext_root.join(&filename);
                if localized_path.is_file() {
                    let raw = fs::read_to_string(&localized_path)?;
                    bundle.overlay(Self::parse_jsonc(&raw)?);
                    break;
                }
            }
        }

        Ok(bundle)
    }

    /// Creates a bundle directly from key-value pairs (useful in tests and callers).
    #[must_use]
    pub fn from_entries(entries: BTreeMap<String, String>) -> Self {
        Self { entries }
    }

    /// Returns the localized message for `key`, if present.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Returns `true` if the bundle contains no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the number of entries in this bundle.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Overlays `other`'s entries on top of `self`.
    pub fn overlay(&mut self, other: Self) {
        self.entries.extend(other.entries);
    }

    /// Substitutes all known `%key%` placeholders in `input`; unknown tokens remain verbatim.
    #[must_use]
    pub fn substitute(&self, input: &str) -> String {
        if self.entries.is_empty() || !input.contains('%') {
            return input.to_owned();
        }
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut cursor = 0;

        while cursor < bytes.len() {
            let Some(rel_start) = input[cursor..].find('%') else {
                out.push_str(&input[cursor..]);
                break;
            };
            let start = cursor + rel_start;
            out.push_str(&input[cursor..start]);

            let after_open = start + 1;
            let Some(rel_end) = input[after_open..].find('%') else {
                out.push_str(&input[start..]);
                break;
            };
            let end = after_open + rel_end;
            let candidate_key = &input[after_open..end];

            if !candidate_key.is_empty()
                && !candidate_key.chars().any(char::is_whitespace)
                && let Some(replacement) = self.entries.get(candidate_key)
            {
                out.push_str(replacement);
                cursor = end + 1;
            } else {
                // Keep the opening `%` and keep scanning so e.g. `"100% %title%"` still resolves.
                out.push('%');
                cursor = after_open;
            }
        }

        out
    }
}

/// Applies `%key%` placeholder substitution across declarative `contributes` sections.
///
/// Substitutes human-readable strings in:
/// - `commands` (`title`, `category`)
/// - `submenus` (`label`)
/// - `configuration` (`title`, `description`, `markdown_description`, `enum_descriptions`, `deprecation_message`)
/// - `views` (`name`, `contextual_title`)
/// - `views_containers` (`activitybar[*].title`, `panel[*].title`)
/// - `themes`, `icon_themes`, `product_icon_themes` (`label`)
///
/// `menus` and `keybindings` intentionally keep command IDs, keychords, and `when` clauses
/// untouched; their display titles resolve from localized `commands` and `submenus`.
pub fn apply_package_nls(contributes: &mut VsixContributes, bundle: &PackageNlsBundle) {
    if bundle.is_empty() {
        return;
    }
    let replacer = |s: &str| bundle.substitute(s);

    for cmd in &mut contributes.commands {
        cmd.substitute_nls(&replacer);
    }
    for sub in &mut contributes.submenus {
        sub.substitute_nls(&replacer);
    }
    for cfg in &mut contributes.configuration {
        cfg.substitute_nls(&replacer);
    }
    for view_list in contributes.views.values_mut() {
        for view in view_list {
            view.name = replacer(&view.name);
            if let Some(title) = view.contextual_title.as_mut() {
                *title = replacer(title);
            }
        }
    }
    for container in contributes
        .views_containers
        .activitybar
        .iter_mut()
        .chain(contributes.views_containers.panel.iter_mut())
    {
        container.title = replacer(&container.title);
    }
    for theme in &mut contributes.themes {
        theme.label = replacer(&theme.label);
    }
    for icon_theme in &mut contributes.icon_themes {
        icon_theme.label = replacer(&icon_theme.label);
    }
    for product_theme in &mut contributes.product_icon_themes {
        product_theme.label = replacer(&product_theme.label);
    }
}
