//! Open VSX REST API client enforcing the `ADR-0002` `open-vsx.org`-only domain policy.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::icon::{MAX_EXTENSION_ICON_BYTES, detect_icon_format};
use crate::VsixError;

/// Canonical Eclipse Foundation Open VSX REST API root.
pub const OPEN_VSX_API_BASE: &str = "https://open-vsx.org/api";

/// Pluggable HTTP GET transport for [`OpenVsxClient`] (allows deterministic offline testing).
pub trait HttpTransport: Send + Sync {
    /// Fetches raw response bytes from `url`.
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError>;

    /// Fetches raw extension icon bytes from `url` validated via [`validate_open_vsx_icon_url`].
    fn get_icon_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        validate_open_vsx_icon_url(url)?;
        self.get_bytes(url)
    }
}

/// Default live HTTPS transport backed by the system `curl` binary.
#[derive(Clone, Copy, Debug, Default)]
pub struct CurlTransport;

impl CurlTransport {
    fn fetch_https_bytes(url: &str) -> Result<Vec<u8>, VsixError> {
        let output = Command::new("curl")
            .args([
                "-fsSL",
                "--max-time",
                "30",
                "--proto",
                "=https",
                "--tlsv1.2",
                "--",
                url,
            ])
            .output()
            .map_err(|e| VsixError::Transport(format!("failed to launch curl: {e}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(VsixError::Transport(format!(
                "curl failed ({}): {}",
                output.status,
                stderr.trim()
            )));
        }
        Ok(output.stdout)
    }
}

impl HttpTransport for CurlTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        validate_open_vsx_url(url)?;
        Self::fetch_https_bytes(url)
    }

    fn get_icon_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        validate_open_vsx_icon_url(url)?;
        if url.trim().starts_with("http://") {
            let output = Command::new("curl")
                .args([
                    "-fsSL",
                    "--max-time",
                    "10",
                    "--proto",
                    "=http",
                    "--",
                    url,
                ])
                .output()
                .map_err(|e| VsixError::Transport(format!("failed to launch curl: {e}")))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(VsixError::Transport(format!(
                    "curl failed ({}): {}",
                    output.status,
                    stderr.trim()
                )));
            }
            return Ok(output.stdout);
        }
        Self::fetch_https_bytes(url)
    }
}

/// Search hit returned by Open VSX `GET /api/-/search`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenVsxExtensionSummary {
    /// Publisher namespace.
    #[serde(default)]
    pub namespace: String,
    /// Extension package name.
    #[serde(default)]
    pub name: String,
    /// Latest version string.
    #[serde(default)]
    pub version: String,
    /// Human-readable display name.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Short description.
    #[serde(default)]
    pub description: Option<String>,
    /// Total download count.
    #[serde(default)]
    pub download_count: u64,
    /// Download links map (contains `"download"` for the `.vsix` artifact and optional `"icon"`).
    #[serde(default)]
    pub files: HashMap<String, String>,
}

impl OpenVsxExtensionSummary {
    /// Returns the extension icon URL (`files.icon`) if present.
    #[must_use]
    pub fn icon_url(&self) -> Option<&str> {
        self.files.get("icon").map(String::as_str).filter(|s| !s.trim().is_empty())
    }
}

/// Response envelope returned by Open VSX `GET /api/-/search`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenVsxSearchResponse {
    /// Total matching extensions.
    #[serde(default)]
    pub total_size: u64,
    /// Page of matching extension summaries.
    #[serde(default)]
    pub extensions: Vec<OpenVsxExtensionSummary>,
}

/// Extension version detail returned by Open VSX `GET /api/<namespace>/<name>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenVsxExtensionDetail {
    /// Publisher namespace.
    #[serde(default)]
    pub namespace: String,
    /// Extension package name.
    #[serde(default)]
    pub name: String,
    /// Resolved version string.
    #[serde(default)]
    pub version: String,
    /// Human-readable display name.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Short description.
    #[serde(default)]
    pub description: Option<String>,
    /// Download URL map (`"download"` points to the `.vsix` bundle).
    #[serde(default)]
    pub files: HashMap<String, String>,
}

impl OpenVsxExtensionDetail {
    /// Returns the `.vsix` artifact download URL if present in `files`.
    #[must_use]
    pub fn download_url(&self) -> Option<&str> {
        self.files.get("download").map(String::as_str)
    }

    /// Returns the extension icon URL (`files.icon`) if present.
    #[must_use]
    pub fn icon_url(&self) -> Option<&str> {
        self.files.get("icon").map(String::as_str).filter(|s| !s.trim().is_empty())
    }
}

/// Validates an Open VSX `files.icon` URL against `ADR-0002`.
///
/// Permits:
/// - `https://open-vsx.org/...` and `https://*.open-vsx.org/...`
/// - `https://openvsxorg.blob.core.windows.net/...` (official Open VSX static storage host)
/// - `http://127.0.0.1[:port]/...`, `http://localhost[:port]/...`, `http://[::1][:port]/...`
///   strictly for local unit tests.
///
/// Rejects `visualstudio.com`, `vsassets.io`, userinfo (`@`), and any other host.
pub fn validate_open_vsx_icon_url(url: &str) -> Result<(), VsixError> {
    let trimmed = url.trim();
    if let Some(after_http) = trimmed.strip_prefix("http://") {
        let authority = after_http
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return Err(VsixError::ForbiddenHost(trimmed.to_owned()));
        }
        let host = if let Some(rest) = authority.strip_prefix('[') {
            rest.split(']').next().unwrap_or_default()
        } else {
            authority.split(':').next().unwrap_or_default()
        }
        .to_ascii_lowercase();
        if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
            return Ok(());
        }
        return Err(VsixError::ForbiddenHost(host));
    }

    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return Err(VsixError::ForbiddenHost(trimmed.to_owned()));
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err(VsixError::ForbiddenHost(trimmed.to_owned()));
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();

    if host == "visualstudio.com"
        || host.ends_with(".visualstudio.com")
        || host == "vsassets.io"
        || host.ends_with(".vsassets.io")
    {
        return Err(VsixError::ForbiddenHost(host));
    }
    if host == "open-vsx.org"
        || host.ends_with(".open-vsx.org")
        || host == "openvsxorg.blob.core.windows.net"
    {
        return Ok(());
    }
    Err(VsixError::ForbiddenHost(host))
}

/// Validates that `url` uses HTTPS, targets `open-vsx.org` (or a subdomain), and never points
/// at a `visualstudio.com` host (`ADR-0002`).
pub fn validate_open_vsx_url(url: &str) -> Result<(), VsixError> {
    let trimmed = url.trim();
    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return Err(VsixError::ForbiddenHost(trimmed.to_owned()));
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    // Reject embedded userinfo (`user@host`) and strip optional port.
    if authority.is_empty() || authority.contains('@') {
        return Err(VsixError::ForbiddenHost(trimmed.to_owned()));
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();

    if host == "visualstudio.com" || host.ends_with(".visualstudio.com") {
        return Err(VsixError::ForbiddenHost(host));
    }
    if host == "open-vsx.org" || host.ends_with(".open-vsx.org") {
        return Ok(());
    }
    Err(VsixError::ForbiddenHost(host))
}

/// Minimal URL percent-encoder for Open VSX search query parameters.
fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                out.push('%');
                out.push(hex_upper(byte >> 4));
                out.push(hex_upper(byte & 0x0f));
            }
        }
    }
    out
}

const fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

/// Client for searching and downloading `.vsix` bundles from Open VSX.
pub struct OpenVsxClient<T: HttpTransport = CurlTransport> {
    api_base: String,
    transport: T,
}

impl OpenVsxClient<CurlTransport> {
    /// Creates a client targeting `https://open-vsx.org/api` backed by [`CurlTransport`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            api_base: OPEN_VSX_API_BASE.to_owned(),
            transport: CurlTransport,
        }
    }
}

impl Default for OpenVsxClient<CurlTransport> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: HttpTransport> OpenVsxClient<T> {
    /// Creates a client with a custom [`HttpTransport`] targeting `https://open-vsx.org/api`.
    #[must_use]
    pub fn with_transport(transport: T) -> Self {
        Self {
            api_base: OPEN_VSX_API_BASE.to_owned(),
            transport,
        }
    }

    /// Creates a client with a custom API base URL (validated against [`validate_open_vsx_url`]).
    pub fn with_base_and_transport(api_base: impl Into<String>, transport: T) -> Result<Self, VsixError> {
        let base = api_base.into();
        let trimmed = base.trim_end_matches('/').to_owned();
        validate_open_vsx_url(&trimmed)?;
        Ok(Self {
            api_base: trimmed,
            transport,
        })
    }

    /// Searches Open VSX extensions matching `query`.
    pub fn search(&self, query: &str, size: usize) -> Result<OpenVsxSearchResponse, VsixError> {
        let url = format!(
            "{}/-/search?query={}&size={size}",
            self.api_base,
            encode_query_component(query)
        );
        validate_open_vsx_url(&url)?;
        let bytes = self.transport.get_bytes(&url)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Fetches metadata for `<namespace>.<name>` (optionally pinned to `version`).
    pub fn extension_detail(
        &self,
        namespace: &str,
        name: &str,
        version: Option<&str>,
    ) -> Result<OpenVsxExtensionDetail, VsixError> {
        let ns = encode_query_component(namespace);
        let nm = encode_query_component(name);
        let url = match version {
            Some(ver) => format!("{}/{ns}/{nm}/{}", self.api_base, encode_query_component(ver)),
            None => format!("{}/{ns}/{nm}", self.api_base),
        };
        validate_open_vsx_url(&url)?;
        let bytes = self.transport.get_bytes(&url)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Downloads raw `.vsix` bytes from `download_url`, enforcing the `open-vsx.org` host policy.
    pub fn download_vsix(&self, download_url: &str) -> Result<Vec<u8>, VsixError> {
        validate_open_vsx_url(download_url)?;
        self.transport.get_bytes(download_url)
    }

    /// Fetches and caches an Open VSX `files.icon` asset into `cache_dir/<dir_key>.<ext>`.
    ///
    /// Reuses an existing cached file without hitting the network. Validates URL host via
    /// [`validate_open_vsx_icon_url`], enforces [`MAX_EXTENSION_ICON_BYTES`], and sniffs PNG/SVG
    /// magic bytes before writing atomically.
    pub fn fetch_and_cache_icon(
        &self,
        icon_url: &str,
        cache_dir: &Path,
        dir_key: &str,
    ) -> Result<PathBuf, VsixError> {
        validate_open_vsx_icon_url(icon_url)?;
        if dir_key.is_empty()
            || !dir_key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            || dir_key.contains("..")
        {
            return Err(VsixError::UnsafePath(dir_key.to_owned()));
        }
        for ext in ["png", "svg"] {
            let existing = cache_dir.join(format!("{dir_key}.{ext}"));
            if existing.is_file() {
                return Ok(existing);
            }
        }
        let bytes = self.transport.get_icon_bytes(icon_url)?;
        if bytes.len() as u64 > MAX_EXTENSION_ICON_BYTES {
            return Err(VsixError::ZipBomb(format!(
                "extension icon exceeds max {} bytes",
                MAX_EXTENSION_ICON_BYTES
            )));
        }
        let format = detect_icon_format(&bytes).ok_or_else(|| {
            VsixError::InvalidManifest(format!("extension icon is not valid PNG or SVG: {icon_url}"))
        })?;
        fs::create_dir_all(cache_dir)?;
        let final_path = cache_dir.join(format!("{dir_key}.{}", format.extension()));
        let tmp_path = cache_dir.join(format!(
            ".{dir_key}.{}.tmp",
            std::process::id()
        ));
        fs::write(&tmp_path, &bytes)?;
        fs::rename(&tmp_path, &final_path)?;
        Ok(final_path)
    }
}
