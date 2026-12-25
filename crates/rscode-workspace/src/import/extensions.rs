//! Read-only discovery, classification, `open-vsx.org` URL guard, and clean offline static
//! copy for VS Code / Cursor / VSCodium extensions (`ADR-0002`, `ADR-0007` Decision C).
//!
//! Security guarantees:
//! - Strictly targets `open-vsx.org` (never `visualstudio.com` hosts).
//! - NEVER executes `.js`, `.mjs`, `.cjs`, or native addon code.
//! - Offline static copy allowlists declarative assets only, rejects symlinks & traversal,
//!   and strips private `__metadata` from `package.json`.
//! - NEVER reads `state.vscdb`, auth tokens, or publisher trust exemptions.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};

use crate::import::discover::ExternalEditorSource;
use crate::nls::{normalize_locale_tag, read_argv_locale_str};
use crate::settings::cst::parse_jsonc_object;
use crate::tasks::strip_windows_verbatim_prefix;

/// Known proprietary / AI / remote extensions that are honestly skipped during migration.
const PROPRIETARY_EXTENSION_PREFIXES: &[&str] = &[
    "github.copilot",
    "anysphere.",
    "cursor.",
    "ms-vscode-remote.",
    "ms-vscode.remote-",
    "ms-vsliveshare.",
    "tabnine.",
    "codeium.",
    "sourcegraph.cody",
    "continue.continue",
    "saoudrizwan.claude-dev",
    "openai.",
    "anthropic.",
];

/// Safe static declarative file extensions allowed during offline clean copy fallback.
const ALLOWED_STATIC_EXTENSIONS: &[&str] = &[
    "json",
    "jsonc",
    "tmlanguage",
    "tmtheme",
    "code-snippets",
    "svg",
    "png",
    "jpg",
    "jpeg",
    "webp",
    "gif",
    "ico",
    "woff",
    "woff2",
    "ttf",
    "otf",
    "md",
    "txt",
    "toml",
];

/// Safe extensionless filenames allowed during offline clean copy fallback.
const ALLOWED_STATIC_FILENAMES: &[&str] = &[
    "license",
    "license-mit",
    "license-apache",
    "notice",
    "readme",
    "changelog",
];

/// Classification of a discovered external editor extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionClassification {
    /// Pure declarative Tier-1 pack (themes, icon themes, language packs, grammars, snippets)
    /// with no JS entrypoint.
    Tier1Declarative,
    /// Has declarative Tier-1 contributions alongside an ignored `main`/`browser` JS entrypoint.
    Tier1WithIgnoredJs,
    /// Contains a pure-Rust/manifest Tier-2 `extension.toml`.
    Tier2ExtensionToml,
    /// JS-only runtime extension with no declarative contributions (honestly skipped).
    JsOnlySkipped,
    /// Proprietary AI / remote / vendor-locked extension (honestly skipped).
    ProprietarySkipped,
}

impl ExtensionClassification {
    /// Returns `true` if the extension has compatible declarative or Tier-2 assets to migrate.
    #[must_use]
    pub const fn is_compatible(self) -> bool {
        matches!(
            self,
            Self::Tier1Declarative | Self::Tier1WithIgnoredJs | Self::Tier2ExtensionToml
        )
    }

    /// Returns `true` if the extension is pure static declarative (safe for offline clean copy).
    #[must_use]
    pub const fn allows_offline_static_copy(self) -> bool {
        matches!(
            self,
            Self::Tier1Declarative | Self::Tier1WithIgnoredJs | Self::Tier2ExtensionToml
        )
    }
}

/// Summary of a discovered installed extension in the source editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionCandidate {
    /// Canonical lowercase `<publisher>.<name>` key.
    pub id: String,
    /// Publisher namespace.
    pub publisher: String,
    /// Package name.
    pub name: String,
    /// Installed version string (if known).
    pub version: String,
    /// Optional absolute path to the unpacked extension root directory.
    pub install_dir: Option<PathBuf>,
    /// Compatibility classification.
    pub classification: ExtensionClassification,
    /// Whether this extension contributes a color theme.
    pub has_themes: bool,
    /// Whether this extension contributes a file/product icon theme.
    pub has_icon_themes: bool,
    /// Whether this extension contributes a localization language pack.
    pub has_localizations: bool,
    /// Normalized locale IDs contributed (if any, e.g. `["zh-cn"]`).
    pub locales: Vec<String>,
    /// Whether this extension contributes grammars or language configs.
    pub has_grammars_or_languages: bool,
    /// Whether this extension contributes snippets.
    pub has_snippets: bool,
}

/// Outcome of an offline clean static copy attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticCopyOutcome {
    /// Cleanly copied static assets with `__metadata` stripped.
    Copied,
    /// Target extension directory already exists (idempotent no-op).
    SkippedAlreadyInstalled,
}

/// Validates that `url` strictly uses HTTPS targeting `open-vsx.org` (or a subdomain) and
/// never connects to `visualstudio.com` hosts (`ADR-0002`).
pub fn validate_open_vsx_import_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return Err(format!("rejected non-HTTPS extension URL: {trimmed}"));
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err(format!("rejected invalid extension URL authority: {trimmed}"));
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if host == "visualstudio.com" || host.ends_with(".visualstudio.com") {
        return Err(format!(
            "forbidden extension host rejected by ADR-0002 policy: {host}"
        ));
    }
    if host == "open-vsx.org" || host.ends_with(".open-vsx.org") {
        return Ok(());
    }
    Err(format!(
        "forbidden extension host rejected by ADR-0002 policy: {host}"
    ))
}

/// Builds a validated `open-vsx.org` API URL for `<publisher>.<name>`.
pub fn open_vsx_extension_api_url(publisher: &str, name: &str) -> Result<String, String> {
    let url = format!("https://open-vsx.org/api/{publisher}/{name}");
    validate_open_vsx_import_url(&url)?;
    Ok(url)
}

/// Reads the normalized `"locale"` setting from the source editor's `argv.json`, if present.
#[must_use]
pub fn read_source_locale(source: &ExternalEditorSource) -> Option<String> {
    let path = source.argv_path.as_deref()?;
    let raw = fs::read_to_string(path).ok()?;
    let locale = read_argv_locale_str(&raw).ok().flatten()?;
    let norm = normalize_locale_tag(&locale);
    (!norm.is_empty()).then_some(norm)
}

/// Scans `source.extensions_dir/extensions.json` read-only and classifies each enabled extension.
#[must_use]
pub fn discover_source_extensions(source: &ExternalEditorSource) -> Vec<ExtensionCandidate> {
    let Some(ext_root) = source.extensions_dir.as_deref() else {
        return Vec::new();
    };
    let manifest_path = ext_root.join("extensions.json");
    let Ok(raw) = fs::read_to_string(&manifest_path) else {
        return Vec::new();
    };
    let obsolete = read_obsolete_set(ext_root);
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };

    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        // Skip explicitly disabled or obsolete extensions without touching state.vscdb.
        if obj
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let raw_id = obj
            .get("identifier")
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let Some((publisher, name)) = split_extension_id(raw_id) else {
            continue;
        };
        let dir_key = format!(
            "{}.{}",
            publisher.to_ascii_lowercase(),
            name.to_ascii_lowercase()
        );
        if !seen_ids.insert(dir_key.clone()) {
            continue;
        }

        let rel_loc = obj
            .get("relativeLocation")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !rel_loc.is_empty() && obsolete.contains(rel_loc) {
            continue;
        }

        let install_dir = resolve_extension_install_dir(ext_root, obj, rel_loc);
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        let candidate = classify_extension(
            dir_key,
            publisher.to_owned(),
            name.to_owned(),
            version,
            install_dir,
        );
        out.push(candidate);
    }

    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// Cleanly copies static declarative assets of an unpacked extension into
/// `<target_registry_dir>/<dir_key>/extension/`, stripping private `__metadata` from
/// `package.json` and refusing to copy any JavaScript/native binaries or symlinks.
pub fn copy_static_extension_clean(
    src_ext_dir: &Path,
    target_registry_dir: &Path,
    dir_key: &str,
) -> io::Result<StaticCopyOutcome> {
    if !is_safe_dir_key(dir_key) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsafe extension dir key: {dir_key}"),
        ));
    }
    let final_dir = target_registry_dir.join(dir_key);
    if final_dir.exists() {
        return Ok(StaticCopyOutcome::SkippedAlreadyInstalled);
    }

    let pkg_path = src_ext_dir.join("package.json");
    if !pkg_path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("missing package.json in {}", src_ext_dir.display()),
        ));
    }

    let raw_pkg = fs::read_to_string(&pkg_path)?;
    let mut pkg_map = parse_jsonc_object(&raw_pkg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    // Strip source editor private metadata and JS runtime hints.
    strip_private_manifest_fields(&mut pkg_map);

    fs::create_dir_all(target_registry_dir)?;
    let staging = target_registry_dir.join(format!(
        ".staging-import-{}-{}",
        dir_key,
        std::process::id()
    ));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    let staging_ext = staging.join("extension");
    fs::create_dir_all(&staging_ext)?;

    let copy_res = copy_allowed_static_tree(src_ext_dir, &staging_ext);
    if let Err(err) = copy_res {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    let cleaned_json = serde_json::to_string_pretty(&Value::Object(pkg_map))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if let Err(err) = fs::write(staging_ext.join("package.json"), format!("{cleaned_json}\n")) {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    if let Err(err) = fs::rename(&staging, &final_dir) {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }
    Ok(StaticCopyOutcome::Copied)
}

fn strip_private_manifest_fields(map: &mut Map<String, Value>) {
    map.remove("__metadata");
    map.remove("scripts");
    map.remove("devDependencies");
}

fn copy_allowed_static_tree(src_dir: &Path, dst_dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(src_dir)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        // Skip node_modules, hidden files, and build/dist directories with JS payloads.
        if name_str.starts_with('.')
            || name_str.eq_ignore_ascii_case("node_modules")
            || name_str.eq_ignore_ascii_case("package.json")
        {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst_dir.join(name_str);
        if file_type.is_dir() {
            fs::create_dir_all(&dst_path)?;
            copy_allowed_static_tree(&src_path, &dst_path)?;
            // Prune empty directories left after skipping disallowed files (e.g. `out/*.js`).
            if fs::read_dir(&dst_path).is_ok_and(|mut it| it.next().is_none()) {
                let _ = fs::remove_dir(&dst_path);
            }
        } else if file_type.is_file() && is_allowed_static_filename(name_str) {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn is_allowed_static_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if ALLOWED_STATIC_FILENAMES.contains(&lower.as_str()) {
        return true;
    }
    if lower.ends_with(".js")
        || lower.ends_with(".mjs")
        || lower.ends_with(".cjs")
        || lower.ends_with(".node")
        || lower.ends_with(".so")
        || lower.ends_with(".dylib")
        || lower.ends_with(".dll")
        || lower.ends_with(".exe")
        || lower.ends_with(".sh")
        || lower.ends_with(".bat")
        || lower.ends_with(".ps1")
        || lower.ends_with(".vsixmanifest")
    {
        return false;
    }
    Path::new(&lower)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ALLOWED_STATIC_EXTENSIONS.contains(&ext))
}

fn classify_extension(
    id: String,
    publisher: String,
    name: String,
    version: String,
    install_dir: Option<PathBuf>,
) -> ExtensionCandidate {
    let is_proprietary = PROPRIETARY_EXTENSION_PREFIXES
        .iter()
        .any(|p| id.starts_with(p));

    let mut has_themes = false;
    let mut has_icon_themes = false;
    let mut has_localizations = false;
    let mut locales = Vec::new();
    let mut has_grammars_or_languages = false;
    let mut has_snippets = false;
    let mut has_js_entrypoint = false;
    let mut has_extension_toml = false;
    let mut has_declarative = false;

    if let Some(dir) = &install_dir {
        has_extension_toml = dir.join("extension.toml").is_file();
        let pkg_path = dir.join("package.json");
        if let Ok(raw) = fs::read_to_string(&pkg_path)
            && let Ok(map) = parse_jsonc_object(&raw)
        {
            has_js_entrypoint = map
                .get("main")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
                || map
                    .get("browser")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());

            if let Some(contrib) = map.get("contributes").and_then(Value::as_object) {
                has_themes = non_empty_array(contrib, "themes");
                has_icon_themes = non_empty_array(contrib, "iconThemes")
                    || non_empty_array(contrib, "productIconThemes");
                has_grammars_or_languages =
                    non_empty_array(contrib, "grammars") || non_empty_array(contrib, "languages");
                has_snippets = non_empty_array(contrib, "snippets");
                if let Some(locs) = contrib.get("localizations").and_then(Value::as_array) {
                    for loc in locs {
                        if let Some(lang_id) = loc.get("languageId").and_then(Value::as_str) {
                            let norm = normalize_locale_tag(lang_id);
                            if !norm.is_empty() && !locales.contains(&norm) {
                                locales.push(norm);
                            }
                        }
                    }
                    has_localizations = !locales.is_empty();
                }
                has_declarative = has_themes
                    || has_icon_themes
                    || has_localizations
                    || has_grammars_or_languages
                    || has_snippets
                    || non_empty_array(contrib, "keybindings")
                    || contrib.get("configuration").is_some();
            }
        }
    } else if !is_proprietary {
        // Without a local manifest, keep candidate eligible for Open VSX lookup.
        has_declarative = true;
    }

    let classification = if is_proprietary {
        ExtensionClassification::ProprietarySkipped
    } else if has_extension_toml {
        ExtensionClassification::Tier2ExtensionToml
    } else if has_declarative && !has_js_entrypoint {
        ExtensionClassification::Tier1Declarative
    } else if has_declarative {
        ExtensionClassification::Tier1WithIgnoredJs
    } else {
        ExtensionClassification::JsOnlySkipped
    };

    ExtensionCandidate {
        id,
        publisher,
        name,
        version,
        install_dir,
        classification,
        has_themes,
        has_icon_themes,
        has_localizations,
        locales,
        has_grammars_or_languages,
        has_snippets,
    }
}

fn non_empty_array(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key)
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
}

fn read_obsolete_set(ext_root: &Path) -> HashSet<String> {
    let path = ext_root.join(".obsolete");
    let Ok(raw) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else {
        return HashSet::new();
    };
    map.into_iter()
        .filter(|(_, v)| v.as_bool().unwrap_or(false))
        .map(|(k, _)| k)
        .collect()
}

fn resolve_extension_install_dir(
    ext_root: &Path,
    obj: &Map<String, Value>,
    rel_loc: &str,
) -> Option<PathBuf> {
    if !rel_loc.is_empty() && is_safe_relative_name(rel_loc) {
        let candidate = ext_root.join(rel_loc);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Some(fs_path) = obj
        .get("location")
        .and_then(|v| v.get("fsPath").or_else(|| v.get("path")))
        .and_then(Value::as_str)
    {
        let p = strip_windows_verbatim_prefix(Path::new(fs_path));
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

fn split_extension_id(raw: &str) -> Option<(&str, &str)> {
    let (pub_name, pkg_name) = raw.split_once('.')?;
    if pub_name.is_empty() || pkg_name.is_empty() || pkg_name.contains('.') {
        return None;
    }
    if !is_safe_id_segment(pub_name) || !is_safe_id_segment(pkg_name) {
        return None;
    }
    Some((pub_name, pkg_name))
}

fn is_safe_dir_key(key: &str) -> bool {
    split_extension_id(key).is_some()
}

fn is_safe_id_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn is_safe_relative_name(rel: &str) -> bool {
    let mut comps = Path::new(rel).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}
