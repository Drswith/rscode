//! Binary discovery and HTTPS download URL validation helpers for Tier 2
//! `extension.toml` toolchains.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use rscode_dap::strip_windows_verbatim_prefix;

use crate::ExtHostError;

/// Hosts permitted for Tier 2 GitHub Releases / Open VSX tool download templates.
const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "releases.githubusercontent.com",
    "open-vsx.org",
];

/// Validates that a download URL uses HTTPS and targets an approved host.
pub fn validate_download_url(url: &str) -> Result<(), ExtHostError> {
    if url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(disallowed_url(url, "contains whitespace or control bytes"));
    }
    let Some(after_scheme) = url.strip_prefix("https://") else {
        return Err(disallowed_url(url, "only https:// URLs are permitted"));
    };
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() {
        return Err(disallowed_url(url, "missing host"));
    }
    if authority.contains('@') {
        return Err(disallowed_url(
            url,
            "userinfo in URL authority is disallowed",
        ));
    }
    let host = match authority.split_once(':') {
        Some((h, port)) => {
            if port != "443" {
                return Err(disallowed_url(url, "only default HTTPS port 443 is allowed"));
            }
            h
        }
        None => authority,
    };
    let lower_host = host.to_ascii_lowercase();
    if ALLOWED_DOWNLOAD_HOSTS.contains(&lower_host.as_str()) {
        Ok(())
    } else {
        Err(disallowed_url(
            url,
            &format!("host `{lower_host}` is not in the allowed download host list"),
        ))
    }
}

/// Searches explicit `search_paths`, workspace-local `bin/` & `.rscode/bin/`,
/// and `path_env` (`PATH`) for an executable named `binary`.
///
/// Always strips Windows `\\?\` verbatim prefixes before returning.
#[must_use]
pub fn discover_binary(
    binary: &str,
    search_paths: &[String],
    workspace_root: Option<&Path>,
    path_env: Option<&OsStr>,
) -> Option<PathBuf> {
    if binary.trim().is_empty() {
        return None;
    }

    let clean_ws = workspace_root.map(strip_windows_verbatim_prefix);
    let binary_path = strip_windows_verbatim_prefix(Path::new(binary));
    if binary_path.is_absolute() || binary.contains('/') || binary.contains('\\') {
        let candidate = if binary_path.is_absolute() {
            binary_path
        } else if let Some(ws) = clean_ws.as_deref() {
            ws.join(&binary_path)
        } else {
            binary_path
        };
        return is_executable_file(&candidate).then(|| strip_windows_verbatim_prefix(&candidate));
    }

    let mut dirs: Vec<PathBuf> = Vec::new();
    for raw_dir in search_paths {
        let expanded = match clean_ws.as_deref() {
            Some(ws) => raw_dir.replace("${workspaceFolder}", &ws.to_string_lossy()),
            None => raw_dir.clone(),
        };
        if !expanded.trim().is_empty() {
            dirs.push(strip_windows_verbatim_prefix(Path::new(&expanded)));
        }
    }
    if let Some(ws) = clean_ws.as_deref() {
        dirs.push(ws.join(".rscode").join("bin"));
        dirs.push(ws.join("bin"));
    }
    if let Some(env_val) = path_env {
        for dir in std::env::split_paths(env_val) {
            dirs.push(strip_windows_verbatim_prefix(&dir));
        }
    }

    for dir in dirs {
        for candidate_name in executable_candidates(binary) {
            let candidate = dir.join(candidate_name);
            if is_executable_file(&candidate) {
                return Some(strip_windows_verbatim_prefix(&candidate));
            }
        }
    }
    None
}

fn disallowed_url(url: &str, reason: &str) -> ExtHostError {
    ExtHostError::DisallowedDownloadUrl {
        url: url.to_owned(),
        reason: reason.to_owned(),
    }
}

fn executable_candidates(binary: &str) -> Vec<String> {
    if cfg!(windows) {
        let lower = binary.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".cmd") || lower.ends_with(".bat") {
            vec![binary.to_owned()]
        } else {
            vec![
                format!("{binary}.exe"),
                format!("{binary}.cmd"),
                format!("{binary}.bat"),
                binary.to_owned(),
            ]
        }
    } else {
        vec![binary.to_owned()]
    }
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path).map(|meta| meta.is_file()).unwrap_or(false)
}
