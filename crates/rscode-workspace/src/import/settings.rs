//! Lossless JSONC CST `settings.json` merger with AI/telemetry/secret filtering.
//!
//! Preserves comments, blank lines, trailing commas, and formatting byte-for-byte via
//! `jsonc-parser` CST mutations (`ADR-0001`, `ADR-0004`, `ADR-0007` Decision C).

use std::fs;
use std::path::Path;

use jsonc_parser::cst::CstRootNode;
use serde_json::{Map, Value};

use crate::import::AssetReport;
use crate::settings::SettingsError;
use crate::settings::cst::{jsonc_parse_options, mutate_jsonc_setting, parse_jsonc_object};

/// Prefixes of AI, Copilot, Cursor-proprietary, telemetry, sync, auth, and trust keys that
/// are strictly excluded when importing from external editors.
const EXCLUDED_KEY_PREFIXES: &[&str] = &[
    // AI / Copilot / Cursor / third-party assistant proprietary keys
    "github.copilot",
    "cursor.",
    "cursorai.",
    "composer.",
    "aipopup.",
    "aichat.",
    "ai.",
    "tabnine.",
    "codeium.",
    "windsurf.",
    "cody.",
    "continue.",
    "chatgpt.",
    "openai.",
    "anthropic.",
    "inlineChat.",
    "chat.",
    "amp.",
    "supermaven.",
    // Telemetry / crash / experiments / cloud sync / updates
    "telemetry.",
    "crashReporter.",
    "workbench.cloudChanges.",
    "settingsSync.",
    "update.",
    "extensions.autoUpdate",
    "extensions.autoCheckUpdates",
    // Workspace trust / publisher trust exemptions / proxy credentials
    "security.workspace.trust.",
    "extensions.allowed",
    "extensions.trustedPublishers",
    "http.proxyAuthorization",
    // Internal rscode import marker (never inherited from external editor)
    "settingsImport.",
];

/// Exact top-level keys excluded during import.
const EXCLUDED_EXACT_KEYS: &[&str] = &[
    "workbench.enableExperiments",
    "security.promptForLocalFileProtocolHandling",
    "github.gitAuthentication",
    "github-enterprise.uri",
    "http.proxyStrictSSL",
];

/// Substrings indicating secret/credential property names (case-insensitive).
const SECRET_KEY_SUBSTRINGS: &[&str] = &[
    "apikey",
    "api_key",
    "api-key",
    "accesstoken",
    "access_token",
    "access-token",
    "authtoken",
    "auth_token",
    "auth-token",
    "refreshtoken",
    "refresh_token",
    "bearertoken",
    "secret",
    "password",
    "passwd",
    "credential",
    "cookie",
    "privatekey",
    "private_key",
    "sessionid",
    "authorization",
    "trustedpublisher",
];

/// Obvious secret value prefixes that must never be copied into `rscode`.
const SECRET_VALUE_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "sk-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "AKIA",
    "ASIA",
    "glpat-",
    "AIza",
    "Bearer ",
    "-----BEGIN ",
];

/// Returns `true` if `key` is excluded as AI/Copilot/Cursor-proprietary, telemetry, sync,
/// trust-exemption, or secret configuration.
#[must_use]
pub fn is_excluded_setting_key(key: &str) -> bool {
    if EXCLUDED_EXACT_KEYS.contains(&key) {
        return true;
    }
    if EXCLUDED_KEY_PREFIXES
        .iter()
        .any(|prefix| key.starts_with(prefix))
    {
        return true;
    }
    let lower = key.to_ascii_lowercase();
    SECRET_KEY_SUBSTRINGS
        .iter()
        .any(|needle| lower.contains(needle))
        || lower == "token"
        || lower.ends_with(".token")
        || lower.ends_with("_token")
}

/// Returns `true` if `value` (or any nested key/value inside it) looks like a secret/token.
#[must_use]
pub fn value_contains_secret(value: &Value) -> bool {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            SECRET_VALUE_PREFIXES
                .iter()
                .any(|prefix| trimmed.starts_with(prefix))
        }
        Value::Array(items) => items.iter().any(value_contains_secret),
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| is_excluded_setting_key(k) || value_contains_secret(v)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Result of merging a source `settings.json` JSONC document into a target JSONC document.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsMergeOutput {
    /// Updated JSONC text ready to persist atomically.
    pub merged_jsonc: String,
    /// Per-asset import/skip summary.
    pub report: AssetReport,
    /// Filtered source settings map (used to extract layout preferences cleanly).
    pub filtered_source: Map<String, Value>,
    /// Keys excluded by AI/telemetry/secret policy.
    pub filtered_keys: Vec<String>,
    /// `true` when `merged_jsonc` differs from the input `target_jsonc`.
    pub changed: bool,
}

/// Merges `source_jsonc` into `target_jsonc` losslessly using `jsonc-parser` CST.
///
/// - When `target_jsonc` is absent or empty/comment-only, excluded keys are removed directly
///   from the parsed source CST so the user's own comments and formatting survive verbatim.
/// - When `target_jsonc` already contains a JSON object, missing filtered keys are appended
///   via [`mutate_jsonc_setting`] while preserving all existing target comments and values.
/// - Repeating the same import adds `0` keys and leaves `merged_jsonc` unchanged.
pub fn merge_settings_jsonc(
    source_jsonc: &str,
    target_jsonc: Option<&str>,
) -> Result<SettingsMergeOutput, SettingsError> {
    let source_map = parse_jsonc_object(source_jsonc)?;
    let mut filtered_source = Map::new();
    let mut filtered_keys = Vec::new();
    let mut report = AssetReport::default();

    for (key, value) in &source_map {
        if is_excluded_setting_key(key) || value_contains_secret(value) {
            filtered_keys.push(key.clone());
            report.skipped += 1;
        } else {
            filtered_source.insert(key.clone(), value.clone());
        }
    }

    let target_raw = target_jsonc.unwrap_or("");
    let target_map = parse_jsonc_object(target_raw)?;
    let target_is_empty = target_map.is_empty();

    if target_is_empty && target_raw.trim().is_empty() {
        let merged_jsonc = strip_keys_from_source_cst(source_jsonc, &filtered_keys)?;
        report.imported = filtered_source.len();
        if !filtered_keys.is_empty() {
            report.details.push(format!(
                "Filtered {} AI/telemetry/secret key(s)",
                filtered_keys.len()
            ));
        }
        let changed = target_jsonc.is_none() || merged_jsonc != target_raw;
        return Ok(SettingsMergeOutput {
            merged_jsonc,
            report,
            filtered_source,
            filtered_keys,
            changed,
        });
    }

    let mut merged = target_raw.to_owned();
    let mut already_present = 0usize;
    for (key, value) in &filtered_source {
        if target_map.contains_key(key) {
            already_present += 1;
            report.skipped += 1;
            continue;
        }
        let next = mutate_jsonc_setting(&merged, &[key.as_str()], Some(value))?;
        merged = next;
        report.imported += 1;
    }

    if already_present > 0 {
        report
            .details
            .push(format!("Kept {already_present} existing setting(s)"));
    }
    if !filtered_keys.is_empty() {
        report.details.push(format!(
            "Filtered {} AI/telemetry/secret key(s)",
            filtered_keys.len()
        ));
    }

    let changed = merged != target_raw;
    Ok(SettingsMergeOutput {
        merged_jsonc: merged,
        report,
        filtered_source,
        filtered_keys,
        changed,
    })
}

/// Reads `source_path`, merges into `target_path` losslessly, and writes atomically if changed.
pub fn merge_settings_files(
    source_path: &Path,
    target_path: &Path,
) -> Result<SettingsMergeOutput, SettingsError> {
    let source_raw = fs::read_to_string(source_path)?;
    let target_raw = if target_path.is_file() {
        Some(fs::read_to_string(target_path)?)
    } else {
        None
    };
    let output = merge_settings_jsonc(&source_raw, target_raw.as_deref())?;
    if output.changed {
        write_atomic(target_path, &output.merged_jsonc)?;
    }
    Ok(output)
}

fn strip_keys_from_source_cst(
    source_jsonc: &str,
    keys_to_remove: &[String],
) -> Result<String, SettingsError> {
    let root = CstRootNode::parse(source_jsonc, &jsonc_parse_options())
        .map_err(|err| SettingsError::Parse(err.to_string()))?;
    if let Some(obj) = root.value().and_then(|n| n.as_object()) {
        for key in keys_to_remove {
            if let Some(prop) = obj.get(key) {
                prop.remove();
            }
        }
    }
    Ok(root.to_string())
}

pub(crate) fn write_atomic(path: &Path, content: &str) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.json");
    let tmp = path.with_file_name(format!(
        ".{file_name}.tmp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    fs::write(&tmp, content)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}
