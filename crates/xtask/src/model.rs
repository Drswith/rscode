//! Core data types and single-source `VERSION` parsing for `cargo xtask dist`.

use std::fmt;
use std::fs;
use std::path::Path;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Canonical bundle / single-instance identifier for `rscode`.
pub const APP_IDENTIFIER: &str = "io.github.drswith.rscode";

/// Human-facing application name used in bundles and installers.
pub const APP_DISPLAY_NAME: &str = "RSCode";

/// Locked permanent WiX `UpgradeCode` GUID shared across all Windows releases.
///
/// Changing this GUID breaks in-place MSI upgrades (`ADR-0003`).
pub const WIX_UPGRADE_CODE: &str = "A7F3C2E1-8B4D-4E9A-9C12-6D5E4F3A2B10";

/// Minimum supported macOS deployment target.
pub const MACOS_MIN_SYSTEM_VERSION: &str = "13.0";

/// Maximum permitted `GLIBC` symbol version floor for desktop Linux binaries.
pub const LINUX_GLIBC_FLOOR: (u32, u32) = (2, 28);

/// Errors emitted while parsing versions, targets, or format selectors.
#[derive(Debug, Error)]
pub enum ModelError {
    /// Failed to read the root `VERSION` file.
    #[error("failed to read VERSION file `{path}`: {source}")]
    ReadVersion {
        /// Path that failed to load.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Root `VERSION` file was empty or not valid SemVer.
    #[error("invalid VERSION `{raw}`: {reason}")]
    InvalidVersion {
        /// Raw version text.
        raw: String,
        /// Specific validation failure.
        reason: &'static str,
    },
    /// Unsupported or malformed target triple.
    #[error("unsupported target triple `{0}`")]
    UnsupportedTarget(String),
    /// Unknown distribution format token.
    #[error("unknown distribution format `{0}`")]
    UnknownFormat(String),
    /// Format is incompatible with the chosen target triple.
    #[error("format `{format}` is not valid for target `{target}`")]
    IncompatibleFormat {
        /// Selected distribution format.
        format: String,
        /// Selected target triple.
        target: String,
    },
}

/// Parsed semantic version loaded from the root `VERSION` file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    /// Major version component.
    pub major: u64,
    /// Minor version component.
    pub minor: u64,
    /// Patch version component.
    pub patch: u64,
    /// Optional pre-release suffix (without leading `-`).
    pub prerelease: Option<String>,
    /// Optional build metadata suffix (without leading `+`).
    pub build: Option<String>,
}

impl Version {
    /// Returns the strictly numeric three-part version (`MAJOR.MINOR.PATCH`),
    /// stripping any pre-release or build metadata (required for WiX `ProductVersion`).
    #[must_use]
    pub fn numeric_triple(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.prerelease {
            write!(f, "-{pre}")?;
        }
        if let Some(build) = &self.build {
            write!(f, "+{build}")?;
        }
        Ok(())
    }
}

/// Implements SemVer 2.0.0 precedence ordering (build metadata is ignored).
impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)) {
            Ordering::Equal => match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_prerelease(a, b),
            },
            ord => ord,
        }
    }
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut a_parts = a.split('.');
    let mut b_parts = b.split('.');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                if x == y {
                    continue;
                }
                let x_num = x.bytes().all(|c| c.is_ascii_digit());
                let y_num = y.bytes().all(|c| c.is_ascii_digit());
                return match (x_num, y_num) {
                    (true, true) => x
                        .parse::<u128>()
                        .unwrap_or(u128::MAX)
                        .cmp(&y.parse::<u128>().unwrap_or(u128::MAX))
                        .then_with(|| x.cmp(y)),
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (false, false) => x.cmp(y),
                };
            }
        }
    }
}

/// Reads and validates the single-source root `VERSION` file inside `workspace_root`.
pub fn read_workspace_version(workspace_root: &Path) -> Result<Version, ModelError> {
    let path = workspace_root.join("VERSION");
    let raw = fs::read_to_string(&path).map_err(|source| ModelError::ReadVersion {
        path: path.display().to_string(),
        source,
    })?;
    parse_version(&raw)
}

/// Parses a single-line SemVer string (ignoring trailing newline whitespace).
pub fn parse_version(raw: &str) -> Result<Version, ModelError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "version must not be empty",
        });
    }
    if trimmed.contains(char::is_whitespace) {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "version must be a single line without whitespace",
        });
    }
    let trimmed = trimmed.strip_prefix('v').unwrap_or(trimmed);

    let (without_build, build) = match trimmed.split_once('+') {
        Some((core, meta)) if !meta.is_empty() => (core, Some(meta.to_owned())),
        Some(_) => {
            return Err(ModelError::InvalidVersion {
                raw: raw.to_owned(),
                reason: "build metadata after `+` must not be empty",
            });
        }
        None => (trimmed, None),
    };

    let (core, prerelease) = match without_build.split_once('-') {
        Some((c, pre)) if !pre.is_empty() => (c, Some(pre.to_owned())),
        Some(_) => {
            return Err(ModelError::InvalidVersion {
                raw: raw.to_owned(),
                reason: "pre-release suffix after `-` must not be empty",
            });
        }
        None => (without_build, None),
    };

    if let Some(pre) = &prerelease
        && !pre
            .split('.')
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "pre-release identifiers must be non-empty ASCII alphanumeric or hyphen",
        });
    }

    if let Some(meta) = &build
        && !meta
            .split('.')
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "build metadata identifiers must be non-empty ASCII alphanumeric or hyphen",
        });
    }

    let mut parts = core.split('.');
    let major = parse_numeric_part(parts.next(), raw)?;
    let minor = parse_numeric_part(parts.next(), raw)?;
    let patch = parse_numeric_part(parts.next(), raw)?;
    if parts.next().is_some() {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "expected exactly three numeric core components (MAJOR.MINOR.PATCH)",
        });
    }

    Ok(Version {
        major,
        minor,
        patch,
        prerelease,
        build,
    })
}

fn parse_numeric_part(part: Option<&str>, raw: &str) -> Result<u64, ModelError> {
    let Some(seg) = part else {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "expected MAJOR.MINOR.PATCH",
        });
    };
    if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "version core components must be ASCII digits",
        });
    }
    if seg.len() > 1 && seg.starts_with('0') {
        return Err(ModelError::InvalidVersion {
            raw: raw.to_owned(),
            reason: "numeric core components must not have leading zeros",
        });
    }
    seg.parse::<u64>().map_err(|_| ModelError::InvalidVersion {
        raw: raw.to_owned(),
        reason: "numeric core component overflows u64",
    })
}

/// Strips any pre-release or build metadata from a SemVer string, returning `MAJOR.MINOR.PATCH`.
pub fn strip_prerelease_numeric(raw: &str) -> Result<String, ModelError> {
    Ok(parse_version(raw)?.numeric_triple())
}

/// Supported OS target families for `cargo xtask dist`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TargetPlatform {
    /// macOS desktop (`aarch64-apple-darwin`, `x86_64-apple-darwin`).
    MacOs,
    /// Windows MSVC desktop (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`).
    Windows,
    /// Linux GNU desktop (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`).
    LinuxGnu,
    /// Linux headless static musl (`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`).
    LinuxMusl,
}

impl TargetPlatform {
    /// Classifies a Rust target triple into its distribution platform family.
    pub fn from_triple(triple: &str) -> Result<Self, ModelError> {
        match triple {
            "aarch64-apple-darwin" | "x86_64-apple-darwin" => Ok(Self::MacOs),
            "x86_64-pc-windows-msvc" | "aarch64-pc-windows-msvc" => Ok(Self::Windows),
            "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu" => Ok(Self::LinuxGnu),
            "x86_64-unknown-linux-musl" | "aarch64-unknown-linux-musl" => Ok(Self::LinuxMusl),
            other => Err(ModelError::UnsupportedTarget(other.to_owned())),
        }
    }

    /// Returns the default output formats for this target platform.
    #[must_use]
    pub fn default_formats(self) -> &'static [DistFormat] {
        match self {
            Self::MacOs => &[DistFormat::MacAppBundle, DistFormat::MacDmg],
            Self::Windows => &[
                DistFormat::WinPortableZip,
                DistFormat::WinMsi,
                DistFormat::WinNsisSetup,
            ],
            Self::LinuxGnu => &[
                DistFormat::LinuxTarGz,
                DistFormat::LinuxDeb,
                DistFormat::LinuxRpm,
                DistFormat::LinuxAppImage,
            ],
            Self::LinuxMusl => &[DistFormat::RemoteServerMusl],
        }
    }

    /// Returns the executable file name produced by Cargo for `rscode`.
    #[must_use]
    pub fn binary_name(self) -> &'static str {
        match self {
            Self::Windows => "rscode.exe",
            Self::LinuxMusl => "rscode-server",
            Self::MacOs | Self::LinuxGnu => "rscode",
        }
    }
}

/// Supported cross-platform distribution artifact formats (`ADR-0003`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistFormat {
    /// macOS `RSCode.app` bundle directory.
    MacAppBundle,
    /// macOS compressed `.dmg` disk image.
    MacDmg,
    /// Windows portable `.zip` archive with `bin/` CLI shims.
    WinPortableZip,
    /// Windows machine-wide WiX `.msi` installer.
    WinMsi,
    /// Windows per-user NSIS `setup.exe` installer.
    WinNsisSetup,
    /// Linux desktop `.tar.gz` archive with `rscode.desktop` and `hicolor` icons.
    LinuxTarGz,
    /// Linux Debian/Ubuntu `.deb` package layout.
    LinuxDeb,
    /// Linux Fedora/RHEL `.rpm` package layout.
    LinuxRpm,
    /// Linux fuse-free `.AppImage` bundle layout.
    LinuxAppImage,
    /// Headless static `musl` remote daemon archive (`M9` `rscode-server`).
    RemoteServerMusl,
}

impl DistFormat {
    /// Returns the canonical CLI token for this format.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacAppBundle => "mac_app_bundle",
            Self::MacDmg => "mac_dmg",
            Self::WinPortableZip => "win_portable_zip",
            Self::WinMsi => "win_msi",
            Self::WinNsisSetup => "win_nsis_setup",
            Self::LinuxTarGz => "linux_tar_gz",
            Self::LinuxDeb => "linux_deb",
            Self::LinuxRpm => "linux_rpm",
            Self::LinuxAppImage => "linux_app_image",
            Self::RemoteServerMusl => "remote_server_musl",
        }
    }

    /// Returns whether this format is compatible with `platform`.
    #[must_use]
    pub fn supports_platform(self, platform: TargetPlatform) -> bool {
        matches!(
            (self, platform),
            (Self::MacAppBundle | Self::MacDmg, TargetPlatform::MacOs)
                | (
                    Self::WinPortableZip | Self::WinMsi | Self::WinNsisSetup,
                    TargetPlatform::Windows
                )
                | (
                    Self::LinuxTarGz | Self::LinuxDeb | Self::LinuxRpm | Self::LinuxAppImage,
                    TargetPlatform::LinuxGnu
                )
                | (Self::RemoteServerMusl, TargetPlatform::LinuxMusl)
        )
    }

    /// Returns the release artifact filename for a given version and target triple.
    #[must_use]
    pub fn artifact_filename(self, version: &Version, target_triple: &str) -> String {
        match self {
            Self::MacAppBundle => format!("RSCode-{version}-{target_triple}.app.tar.gz"),
            Self::MacDmg => format!("RSCode-{version}-{target_triple}.dmg"),
            Self::WinPortableZip => format!("rscode-{version}-{target_triple}-portable.zip"),
            Self::WinMsi => format!("rscode-{version}-{target_triple}.msi"),
            Self::WinNsisSetup => format!("rscode-{version}-{target_triple}-setup.exe"),
            Self::LinuxTarGz => format!("rscode-{version}-{target_triple}.tar.gz"),
            Self::LinuxDeb => format!("rscode-{version}-{target_triple}.deb"),
            Self::LinuxRpm => format!("rscode-{version}-{target_triple}.rpm"),
            Self::LinuxAppImage => format!("rscode-{version}-{target_triple}.AppImage"),
            Self::RemoteServerMusl => format!("rscode-server-v{version}-{target_triple}.tar.gz"),
        }
    }
}

impl fmt::Display for DistFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DistFormat {
    type Err = ModelError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let normalized = s.trim().to_ascii_lowercase().replace('-', "_");
        match normalized.as_str() {
            "app" | "mac_app" | "mac_app_bundle" => Ok(Self::MacAppBundle),
            "dmg" | "mac_dmg" => Ok(Self::MacDmg),
            "zip" | "portable" | "portable_zip" | "win_portable_zip" => Ok(Self::WinPortableZip),
            "msi" | "win_msi" => Ok(Self::WinMsi),
            "nsis" | "setup" | "win_nsis_setup" => Ok(Self::WinNsisSetup),
            "tar_gz" | "tgz" | "tar.gz" | "linux_tar_gz" => Ok(Self::LinuxTarGz),
            "deb" | "linux_deb" => Ok(Self::LinuxDeb),
            "rpm" | "linux_rpm" => Ok(Self::LinuxRpm),
            "appimage" | "app_image" | "linux_app_image" => Ok(Self::LinuxAppImage),
            "musl" | "remote_server" | "remote_server_musl" => Ok(Self::RemoteServerMusl),
            _ => Err(ModelError::UnknownFormat(s.trim().to_owned())),
        }
    }
}

/// Parses a comma-separated list of distribution formats and validates target compatibility.
pub fn parse_formats_csv(
    csv: &str,
    target_triple: &str,
    platform: TargetPlatform,
) -> Result<Vec<DistFormat>, ModelError> {
    let mut out = Vec::new();
    for token in csv.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let format = DistFormat::from_str(token)?;
        if !format.supports_platform(platform) {
            return Err(ModelError::IncompatibleFormat {
                format: format.as_str().to_owned(),
                target: target_triple.to_owned(),
            });
        }
        if !out.contains(&format) {
            out.push(format);
        }
    }
    if out.is_empty() {
        return Err(ModelError::UnknownFormat(csv.to_owned()));
    }
    Ok(out)
}

/// Metadata record describing a staged or signed release artifact (`M6-AC5` / `M9`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedReleaseAsset {
    /// Archive or bundle file name relative to the release directory.
    pub filename: String,
    /// Rust target triple for which the artifact was built.
    pub target_triple: String,
    /// Distribution format identifier.
    pub format: DistFormat,
    /// Exact byte length of the artifact.
    pub size_bytes: u64,
    /// Lowercase hexadecimal SHA-256 digest computed via pure-Rust `sha2`.
    pub sha256_hex: String,
    /// Optional base64-encoded Ed25519 signature (populated in `M9` `DRS-309`).
    pub ed25519_signature_b64: Option<String>,
}

/// Returns the best-effort host Rust target triple inferred from compile-time `cfg`.
#[must_use]
pub fn default_host_target() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "aarch64-apple-darwin"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "x86_64-apple-darwin"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "x86_64-pc-windows-msvc"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "aarch64-pc-windows-msvc"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "x86_64-unknown-linux-gnu"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "aarch64-unknown-linux-gnu"
    }
}
