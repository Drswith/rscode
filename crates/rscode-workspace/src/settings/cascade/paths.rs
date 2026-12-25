//! Platform settings path resolution and read-only host VS Code import.

use std::fs;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::settings::SettingsError;
use crate::settings::cst::parse_jsonc_object;

/// Resolves `rscode`'s default user `settings.json` path (`$XDG_CONFIG_HOME/rscode/settings.json`
/// or platform config directory).
#[must_use]
pub fn default_user_settings_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("rscode").join("settings.json"));
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("rscode").join("settings.json"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("rscode")
                    .join("settings.json")
            })
    }
}

/// Resolves the host VS Code user `settings.json` path for read-only import.
///
/// Never writes to VS Code's configuration directory.
#[must_use]
pub fn vscode_user_settings_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Code")
                    .join("User")
                    .join("settings.json")
            })
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| {
                PathBuf::from(dir)
                    .join("Code")
                    .join("User")
                    .join("settings.json")
            })
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(PathBuf::from(xdg).join("Code").join("User").join("settings.json"));
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("Code")
                    .join("User")
                    .join("settings.json")
            })
    }
}

/// Reads and parses the host VS Code user `settings.json` strictly read-only.
///
/// Returns `Ok(None)` when the host VS Code settings file does not exist.
pub fn read_vscode_user_settings() -> Result<Option<Map<String, Value>>, SettingsError> {
    let Some(path) = vscode_user_settings_path() else {
        return Ok(None);
    };
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)?;
    parse_jsonc_object(&raw).map(Some)
}
