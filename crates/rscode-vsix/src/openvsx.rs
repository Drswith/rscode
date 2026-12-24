//! Open VSX REST API client enforcing the `ADR-0002` `open-vsx.org`-only domain policy.

use std::collections::HashMap;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::VsixError;

/// Canonical Eclipse Foundation Open VSX REST API root.
pub const OPEN_VSX_API_BASE: &str = "https://open-vsx.org/api";

/// Pluggable HTTP GET transport for [`OpenVsxClient`] (allows deterministic offline testing).
pub trait HttpTransport: Send + Sync {
    /// Fetches raw response bytes from `url`.
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError>;
}

/// Default live HTTPS transport backed by the system `curl` binary.
#[derive(Clone, Copy, Debug, Default)]
pub struct CurlTransport;

impl HttpTransport for CurlTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        validate_open_vsx_url(url)?;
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
    /// Download links map (contains `"download"` for the `.vsix` artifact).
    #[serde(default)]
    pub files: HashMap<String, String>,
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
}
