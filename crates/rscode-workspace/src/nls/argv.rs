//! Lossless JSONC CST reader/writer for `rscode`'s `argv.json` runtime configuration.
//!
//! Reuses `settings::cst` (`jsonc-parser`) so all `//` / `/* */` comments, blank lines,
//! trailing commas, and unrelated keys are preserved byte-for-byte across locale updates.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::settings::SettingsError;
use crate::settings::cst::{mutate_jsonc_setting, read_jsonc_setting};

/// Resolves `rscode`'s default `argv.json` path (`$XDG_CONFIG_HOME/rscode/argv.json` or
/// platform config directory).
#[must_use]
pub fn default_argv_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("rscode").join("argv.json"));
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("rscode").join("argv.json"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("rscode")
                    .join("argv.json")
            })
    }
}

/// Reads the `"locale"` string property from an `argv.json` JSONC document.
///
/// Returns `Ok(None)` when `"locale"` is absent, `null`, non-string, or blank.
pub fn read_argv_locale_str(jsonc: &str) -> Result<Option<String>, SettingsError> {
    let value = read_jsonc_setting(jsonc, &["locale"])?;
    Ok(value
        .as_ref()
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned))
}

/// Updates or removes `"locale"` inside an `argv.json` JSONC document without disturbing
/// comments, indentation, trailing commas, or unrelated properties.
pub fn write_argv_locale_str(
    jsonc: &str,
    locale: Option<&str>,
) -> Result<String, SettingsError> {
    let normalized = locale
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_owned()));
    mutate_jsonc_setting(jsonc, &["locale"], normalized.as_ref())
}

/// Reads `"locale"` from `path` on disk. Returns `Ok(None)` if the file does not exist.
pub fn read_argv_locale(path: &Path) -> Result<Option<String>, SettingsError> {
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)?;
    read_argv_locale_str(&raw)
}

/// Losslessly writes or removes `"locale"` in `path`, creating parent directories when needed.
pub fn write_argv_locale(path: &Path, locale: Option<&str>) -> Result<(), SettingsError> {
    let existing = if path.is_file() {
        fs::read_to_string(path)?
    } else {
        String::new()
    };
    let updated = write_argv_locale_str(&existing, locale)?;
    if updated == existing && path.is_file() {
        return Ok(());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, updated)?;
    Ok(())
}
