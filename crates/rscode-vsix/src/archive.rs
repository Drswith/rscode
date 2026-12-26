//! Safe `.vsix` ZIP unpacker with zip-slip, symlink, and zip-bomb protections.

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use zip::ZipArchive;

use crate::{ExtensionId, InstalledVsixPackage, VsixContributes, VsixError, is_safe_id_segment};

/// Default maximum number of archive entries allowed in a single `.vsix` file.
pub const DEFAULT_MAX_ENTRIES: usize = 8_192;
/// Default maximum uncompressed size allowed for a single file inside a `.vsix` (32 MiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
/// Default maximum total uncompressed size allowed for an entire `.vsix` (256 MiB).
pub const DEFAULT_MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
/// Default maximum allowed uncompressed-to-compressed ratio per non-trivial entry.
pub const DEFAULT_MAX_COMPRESSION_RATIO: u64 = 200;

/// Resource limits enforced while unpacking `.vsix` archives to guard against zip bombs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchiveLimits {
    /// Maximum number of ZIP entries permitted.
    pub max_entries: usize,
    /// Maximum uncompressed bytes allowed for any single entry.
    pub max_file_bytes: u64,
    /// Maximum cumulative uncompressed bytes extracted from the archive.
    pub max_total_bytes: u64,
    /// Maximum uncompressed / compressed ratio for entries larger than 1 KiB.
    pub max_compression_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: DEFAULT_MAX_ENTRIES,
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
            max_compression_ratio: DEFAULT_MAX_COMPRESSION_RATIO,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPackageJson {
    #[serde(default)]
    name: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    main: Option<String>,
    #[serde(default)]
    browser: Option<String>,
    #[serde(default)]
    contributes: VsixContributes,
}

/// Validates a raw ZIP entry path against zip-slip traversal, absolute prefixes, backslashes,
/// NUL bytes, and Windows drive letters.
pub fn validate_entry_path(raw_name: &str) -> Result<PathBuf, VsixError> {
    if raw_name.is_empty() || raw_name.contains('\0') {
        return Err(VsixError::UnsafePath(raw_name.to_owned()));
    }
    if raw_name.contains('\\') {
        return Err(VsixError::UnsafePath(raw_name.to_owned()));
    }
    if raw_name.starts_with('/') {
        return Err(VsixError::UnsafePath(raw_name.to_owned()));
    }
    // Reject Windows drive prefixes such as `C:...`.
    let bytes = raw_name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(VsixError::UnsafePath(raw_name.to_owned()));
    }

    let mut clean = PathBuf::new();
    for component in Path::new(raw_name).components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(VsixError::UnsafePath(raw_name.to_owned()));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(VsixError::UnsafePath(raw_name.to_owned()));
    }
    Ok(clean)
}

/// Parses an `extension/package.json` JSONC document into declarative metadata.
pub fn parse_extension_manifest_jsonc(
    jsonc: &str,
    install_dir: PathBuf,
) -> Result<InstalledVsixPackage, VsixError> {
    let stripped = strip_jsonc_utf8(jsonc);
    let raw: RawPackageJson = serde_json::from_str(&stripped)?;
    let publisher = raw.publisher.trim();
    let name = raw.name.trim();
    if publisher.is_empty() || name.is_empty() {
        return Err(VsixError::InvalidManifest(
            "package.json must declare non-empty `publisher` and `name`".to_owned(),
        ));
    }
    if !is_safe_id_segment(publisher) || !is_safe_id_segment(name) {
        return Err(VsixError::InvalidManifest(format!(
            "unsafe publisher/name identifier: `{publisher}.{name}`"
        )));
    }
    let version = if raw.version.trim().is_empty() {
        "0.0.0".to_owned()
    } else {
        raw.version.trim().to_owned()
    };
    let display_name = raw
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
        .to_owned();

    let has_ignored_js_entrypoint = raw
        .main
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || raw
            .browser
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    Ok(InstalledVsixPackage {
        id: ExtensionId::new(publisher, name),
        version,
        display_name,
        install_dir,
        has_ignored_js_entrypoint,
        contributes: raw.contributes,
    })
}

/// Parses `extension/package.json` and substitutes `%key%` placeholders from
/// `package.nls.<locale>.json` (falling back to `package.nls.json`) inside `install_dir`.
pub fn parse_extension_manifest_jsonc_for_locale(
    jsonc: &str,
    install_dir: PathBuf,
    locale: &str,
) -> Result<InstalledVsixPackage, VsixError> {
    let mut pkg = parse_extension_manifest_jsonc(jsonc, install_dir)?;
    let bundle = crate::localization::PackageNlsBundle::load_for_locale(&pkg.install_dir, locale)?;
    if !bundle.is_empty() {
        pkg.display_name = bundle.substitute(&pkg.display_name);
        crate::localization::apply_package_nls(&mut pkg.contributes, &bundle);
    }
    Ok(pkg)
}

/// Safely unpacks a `.vsix` file on disk into `dest_dir` using default [`ArchiveLimits`].
pub fn extract_vsix_file(
    vsix_path: &Path,
    dest_dir: &Path,
    limits: ArchiveLimits,
) -> Result<InstalledVsixPackage, VsixError> {
    let file = File::open(vsix_path)?;
    extract_vsix_reader(file, dest_dir, limits)
}

/// Safely unpacks a `.vsix` ZIP stream into `dest_dir`, validating all entries before returning.
pub fn extract_vsix_reader<R: Read + Seek>(
    reader: R,
    dest_dir: &Path,
    limits: ArchiveLimits,
) -> Result<InstalledVsixPackage, VsixError> {
    let mut archive = ZipArchive::new(reader)?;
    let entry_count = archive.len();
    if entry_count > limits.max_entries {
        return Err(VsixError::ZipBomb(format!(
            "entry count {entry_count} exceeds max {}",
            limits.max_entries
        )));
    }

    // Pre-validate every entry name, symlink flag, and declared sizes before writing anything.
    let mut declared_total: u64 = 0;
    for idx in 0..entry_count {
        let entry = archive.by_index(idx)?;
        let raw_name = entry.name()?;
        if entry.is_symlink() || entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(VsixError::UnsafePath(format!("symlink entry: {raw_name}")));
        }
        // Directory trailing slash entries still must pass traversal checks.
        if !raw_name.ends_with('/') {
            let _ = validate_entry_path(&raw_name)?;
        } else {
            let trimmed = raw_name.trim_end_matches('/');
            if !trimmed.is_empty() {
                let _ = validate_entry_path(trimmed)?;
            }
        }
        let uncomp = entry.size();
        if uncomp > limits.max_file_bytes {
            return Err(VsixError::ZipBomb(format!(
                "entry `{raw_name}` uncompressed size {uncomp} exceeds max {}",
                limits.max_file_bytes
            )));
        }
        check_compression_ratio(&raw_name, uncomp, entry.compressed_size(), limits)?;
        declared_total = declared_total
            .checked_add(uncomp)
            .ok_or_else(|| VsixError::ZipBomb("cumulative uncompressed size overflow".to_owned()))?;
        if declared_total > limits.max_total_bytes {
            return Err(VsixError::ZipBomb(format!(
                "total uncompressed size {declared_total} exceeds max {}",
                limits.max_total_bytes
            )));
        }
    }

    if dest_dir.exists() {
        fs::remove_dir_all(dest_dir)?;
    }
    fs::create_dir_all(dest_dir)?;
    let canonical_dest = fs::canonicalize(dest_dir)?;

    let extract_res = (|| -> Result<InstalledVsixPackage, VsixError> {
        let mut actual_total: u64 = 0;
        for idx in 0..entry_count {
            let entry = archive.by_index(idx)?;
            let raw_name = entry.name()?.into_owned();
            if raw_name.ends_with('/') {
                let trimmed = raw_name.trim_end_matches('/');
                if !trimmed.is_empty() {
                    let rel = validate_entry_path(trimmed)?;
                    let target = canonical_dest.join(rel);
                    fs::create_dir_all(&target)?;
                }
                continue;
            }
            let rel = validate_entry_path(&raw_name)?;
            let target = canonical_dest.join(&rel);
            if !target.starts_with(&canonical_dest) {
                return Err(VsixError::UnsafePath(raw_name));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }

            let compressed_size = entry.compressed_size();
            let remaining = limits.max_total_bytes.saturating_sub(actual_total);
            let per_entry_cap = limits.max_file_bytes.min(remaining);
            let mut limited = entry.take(per_entry_cap.saturating_add(1));
            let mut out = File::create(&target)?;
            let written = io::copy(&mut limited, &mut out)?;
            if written > limits.max_file_bytes {
                return Err(VsixError::ZipBomb(format!(
                    "entry `{raw_name}` exceeded per-file byte limit during extraction"
                )));
            }
            actual_total = actual_total.saturating_add(written);
            if actual_total > limits.max_total_bytes {
                return Err(VsixError::ZipBomb(
                    "total extracted bytes exceeded limit".to_owned(),
                ));
            }
            check_compression_ratio(&raw_name, written, compressed_size, limits)?;
        }

        let manifest_path = canonical_dest.join("extension").join("package.json");
        if !manifest_path.is_file() {
            return Err(VsixError::InvalidManifest(
                "missing extension/package.json inside .vsix archive".to_owned(),
            ));
        }
        let manifest_text = fs::read_to_string(&manifest_path)?;
        let pkg = parse_extension_manifest_jsonc(&manifest_text, canonical_dest.clone())?;
        let stripped = strip_jsonc_utf8(&manifest_text);
        if let Ok(raw) = serde_json::from_str::<RawPackageJson>(&stripped)
            && let Some(icon_rel) = raw.icon.as_deref()
            && !icon_rel.trim().is_empty()
        {
            let _ = crate::icon::cache_extension_icon(&canonical_dest, icon_rel)?;
        }
        Ok(pkg)
    })();

    if extract_res.is_err() {
        let _ = fs::remove_dir_all(&canonical_dest);
    }
    extract_res
}

fn check_compression_ratio(
    entry_name: &str,
    uncompressed: u64,
    compressed: u64,
    limits: ArchiveLimits,
) -> Result<(), VsixError> {
    if uncompressed <= 1024 {
        return Ok(());
    }
    if compressed == 0 {
        return Err(VsixError::ZipBomb(format!(
            "entry `{entry_name}` has non-trivial size {uncompressed} with zero compressed size"
        )));
    }
    let ratio = uncompressed / compressed;
    if ratio > limits.max_compression_ratio {
        return Err(VsixError::ZipBomb(format!(
            "entry `{entry_name}` compression ratio {ratio}:1 exceeds max {}:1",
            limits.max_compression_ratio
        )));
    }
    Ok(())
}

/// UTF-8-safe JSONC stripper removing `//` line comments, `/* ... */` block comments, and
/// trailing commas before `}` or `]` while preserving all Unicode string contents verbatim.
pub(crate) fn strip_jsonc_utf8(input: &str) -> String {
    let mut no_comments = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;

    while let Some(ch) = chars.next() {
        if in_string {
            no_comments.push(ch);
            if ch == '\\' {
                if let Some(escaped) = chars.next() {
                    no_comments.push(escaped);
                }
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
            no_comments.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'/') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if next == '\n' {
                    no_comments.push('\n');
                    break;
                }
            }
        } else if ch == '/' && chars.peek() == Some(&'*') {
            let _ = chars.next();
            let mut prev = '\0';
            for next in chars.by_ref() {
                if next == '\n' {
                    no_comments.push('\n');
                }
                if prev == '*' && next == '/' {
                    break;
                }
                prev = next;
            }
        } else {
            no_comments.push(ch);
        }
    }

    // Second pass: drop trailing commas before `}` or `]` outside string literals.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut i = 0;
    let mut in_str = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == ',' {
            let mut look = i + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if !(look < chars.len() && matches!(chars[look], '}' | ']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}
