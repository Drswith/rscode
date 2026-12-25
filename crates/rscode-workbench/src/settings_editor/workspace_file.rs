//! Helpers for reading and mutating `"settings"` inside `.code-workspace` JSONC files (`DRS-330`).

use std::path::Path;

use rscode_workspace::settings::{mutate_jsonc_setting, parse_jsonc_object};
use serde_json::{Map, Value};

/// Returns `true` when `path` ends in `.code-workspace` (case-insensitive).
#[must_use]
pub(super) fn is_code_workspace_path(path: Option<&Path>) -> bool {
    path.and_then(Path::extension)
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("code-workspace"))
}

/// Applies a lossless CST mutation to either a regular `settings.json` root or the nested
/// `"settings"` object of a `.code-workspace` file.
pub(super) fn mutate_setting_for_path(
    source: &str,
    target_path: Option<&Path>,
    lang_override: Option<&str>,
    key: &str,
    value: Option<&Value>,
) -> Result<String, String> {
    let section_owned = lang_override.map(|l| format!("[{l}]"));
    let in_ws_file = is_code_workspace_path(target_path);
    let res = match (in_ws_file, section_owned.as_deref()) {
        (true, Some(section)) => mutate_jsonc_setting(source, &["settings", section, key], value),
        (true, None) => mutate_jsonc_setting(source, &["settings", key], value),
        (false, Some(section)) => mutate_jsonc_setting(source, &[section, key], value),
        (false, None) => mutate_jsonc_setting(source, &[key], value),
    };
    res.map_err(|e| e.to_string())
}

/// Parses the effective workspace settings map, extracting `"settings"` when `ws_path` is a
/// `.code-workspace` file.
pub(super) fn parse_workspace_settings_map(
    ws_src: &str,
    ws_path: Option<&Path>,
) -> Result<Map<String, Value>, String> {
    let obj = parse_jsonc_object(ws_src).map_err(|e| e.to_string())?;
    if is_code_workspace_path(ws_path) {
        Ok(obj
            .get("settings")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default())
    } else {
        Ok(obj)
    }
}
