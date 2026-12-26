//! Safe extension icon path validation, format detection, and local disk caching.
//!
//! Enforces strict clean-room & traversal protections:
//! - Only relative `.png` or `.svg` paths inside `extension/` are accepted.
//! - Rejects `..`, absolute paths, backslashes, Windows drive letters, URLs, and symlinks.
//! - Caps individual icon payloads at [`MAX_EXTENSION_ICON_BYTES`] (2 MiB).

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::archive::strip_jsonc_utf8;
use crate::localization::PackageNlsBundle;
use crate::VsixError;

/// Maximum permitted raw icon payload size (2 MiB).
pub const MAX_EXTENSION_ICON_BYTES: u64 = 2 * 1024 * 1024;
/// Subdirectory created inside an unpacked extension directory to store its validated icon cache.
pub const ICON_CACHE_SUBDIR: &str = ".rscode-icons";

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Supported extension icon payload formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionIconFormat {
    /// Raster PNG icon.
    Png,
    /// Vector SVG icon.
    Svg,
}

impl ExtensionIconFormat {
    /// Canonical lowercase file extension without leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

/// Validates a `package.json` `"icon"` relative path against traversal, URLs, and unsupported extensions.
pub fn validate_icon_relative_path(raw: &str) -> Result<PathBuf, VsixError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(VsixError::UnsafePath(raw.to_owned()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
    {
        return Err(VsixError::UnsafePath(raw.to_owned()));
    }
    if trimmed.contains('\\') || trimmed.starts_with('/') {
        return Err(VsixError::UnsafePath(raw.to_owned()));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(VsixError::UnsafePath(raw.to_owned()));
    }

    let mut clean = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(VsixError::UnsafePath(raw.to_owned()));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(VsixError::UnsafePath(raw.to_owned()));
    }
    let ext = clean
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    if !matches!(ext.as_deref(), Some("png" | "svg")) {
        return Err(VsixError::InvalidManifest(format!(
            "unsupported extension icon format: `{raw}`"
        )));
    }
    Ok(clean)
}

/// Sniffs whether `bytes` starts with a valid PNG signature or SVG root markup.
#[must_use]
pub fn detect_icon_format(bytes: &[u8]) -> Option<ExtensionIconFormat> {
    if bytes.len() >= PNG_SIGNATURE.len() && &bytes[..PNG_SIGNATURE.len()] == PNG_SIGNATURE {
        return Some(ExtensionIconFormat::Png);
    }
    let prefix_len = bytes.len().min(1024);
    let head = std::str::from_utf8(&bytes[..prefix_len]).ok()?;
    let mut rest = head.trim_start_matches('\u{feff}').trim_start();
    loop {
        if let Some(after) = rest.strip_prefix("<?") {
            let end = after.find("?>")?;
            rest = after[end + 2..].trim_start();
        } else if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->")?;
            rest = after[end + 3..].trim_start();
        } else if let Some(after) = rest.strip_prefix("<!") {
            let end = after.find('>')?;
            rest = after[end + 1..].trim_start();
        } else {
            break;
        }
    }
    let lower = rest.to_ascii_lowercase();
    if lower.starts_with("<svg")
        && lower
            .as_bytes()
            .get(4)
            .is_none_or(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
    {
        return Some(ExtensionIconFormat::Svg);
    }
    None
}

/// Validates and copies `extension/<icon_rel>` into `<install_dir>/.rscode-icons/icon.<ext>`.
///
/// Returns `Ok(None)` when the declared icon file does not exist or fails format/size checks,
/// and returns `Err(VsixError::UnsafePath)` if `icon_rel` attempts traversal or escapes via symlink.
pub fn cache_extension_icon(
    install_dir: &Path,
    icon_rel: &str,
) -> Result<Option<PathBuf>, VsixError> {
    let rel = validate_icon_relative_path(icon_rel)?;
    let ext_root = install_dir.join("extension");
    let candidate = ext_root.join(&rel);
    if !candidate.exists() {
        return Ok(None);
    }
    let sym_meta = fs::symlink_metadata(&candidate)?;
    if sym_meta.file_type().is_symlink() {
        return Err(VsixError::UnsafePath(format!("symlink icon: {icon_rel}")));
    }
    if !sym_meta.is_file() || sym_meta.len() > MAX_EXTENSION_ICON_BYTES {
        return Ok(None);
    }
    let canon_ext = fs::canonicalize(&ext_root)?;
    let canon_candidate = fs::canonicalize(&candidate)?;
    if !canon_candidate.starts_with(&canon_ext) {
        return Err(VsixError::UnsafePath(format!(
            "icon escapes extension root: {icon_rel}"
        )));
    }
    let bytes = fs::read(&canon_candidate)?;
    let Some(format) = detect_icon_format(&bytes) else {
        return Ok(None);
    };
    let cache_dir = install_dir.join(ICON_CACHE_SUBDIR);
    fs::create_dir_all(&cache_dir)?;
    let target = cache_dir.join(format!("icon.{}", format.extension()));
    fs::write(&target, &bytes)?;
    Ok(Some(target))
}

/// Reads an unpacked extension's cached icon bytes (or falls back to reading `extension/<icon>`
/// declared in `extension/package.json` for pre-existing unpacked directories).
#[must_use]
pub fn read_extension_icon(install_dir: &Path) -> Option<(ExtensionIconFormat, Vec<u8>)> {
    let cache_dir = install_dir.join(ICON_CACHE_SUBDIR);
    for (filename, fmt) in [
        ("icon.png", ExtensionIconFormat::Png),
        ("icon.svg", ExtensionIconFormat::Svg),
    ] {
        let p = cache_dir.join(filename);
        if let Ok(meta) = fs::symlink_metadata(&p)
            && !meta.file_type().is_symlink()
            && meta.is_file()
            && meta.len() <= MAX_EXTENSION_ICON_BYTES
            && let Ok(bytes) = fs::read(&p)
            && detect_icon_format(&bytes) == Some(fmt)
        {
            return Some((fmt, bytes));
        }
    }

    let meta = read_manifest_display_meta(install_dir)?;
    let icon_rel = meta.icon?;
    let rel = validate_icon_relative_path(&icon_rel).ok()?;
    let ext_root = install_dir.join("extension");
    let candidate = ext_root.join(&rel);
    let sym_meta = fs::symlink_metadata(&candidate).ok()?;
    if sym_meta.file_type().is_symlink()
        || !sym_meta.is_file()
        || sym_meta.len() > MAX_EXTENSION_ICON_BYTES
    {
        return None;
    }
    let canon_ext = fs::canonicalize(&ext_root).ok()?;
    let canon_candidate = fs::canonicalize(&candidate).ok()?;
    if !canon_candidate.starts_with(&canon_ext) {
        return None;
    }
    let bytes = fs::read(&canon_candidate).ok()?;
    let fmt = detect_icon_format(&bytes)?;
    Some((fmt, bytes))
}

#[derive(Debug, Default, Deserialize)]
struct ManifestDisplayMeta {
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    icon: Option<String>,
}

fn read_manifest_display_meta(install_dir: &Path) -> Option<ManifestDisplayMeta> {
    let manifest_path = install_dir.join("extension").join("package.json");
    let raw = fs::read_to_string(&manifest_path).ok()?;
    let stripped = strip_jsonc_utf8(&raw);
    serde_json::from_str::<ManifestDisplayMeta>(&stripped).ok()
}

/// Reads the optional `description` field from `extension/package.json` (applying `package.nls`
/// substitutions when present).
#[must_use]
pub fn read_extension_description(install_dir: &Path) -> Option<String> {
    let meta = read_manifest_display_meta(install_dir)?;
    let desc = meta.description?;
    let trimmed = desc.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('%')
        && let Ok(bundle) = PackageNlsBundle::load_for_locale(install_dir, "en")
        && !bundle.is_empty()
    {
        return Some(bundle.substitute(trimmed));
    }
    Some(trimmed.to_owned())
}
