//! Persistent workbench settings (`settings.json`) with JSONC reading and atomic writes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rscode_theme::strip_jsonc;
use serde::{Deserialize, Serialize};

fn default_color_theme() -> String {
    "dark-modern".to_owned()
}

/// Persistent user settings loaded at startup and written only on explicit confirmation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchSettings {
    /// Active color theme identifier (`"dark-modern"`, `"light-modern"`, etc.).
    #[serde(
        rename = "workbench.colorTheme",
        alias = "colorTheme",
        alias = "color_theme",
        default = "default_color_theme"
    )]
    pub color_theme: String,
}

impl Default for WorkbenchSettings {
    fn default() -> Self {
        Self {
            color_theme: default_color_theme(),
        }
    }
}

/// Resolves the default user configuration path:
/// `$XDG_CONFIG_HOME/rscode/settings.json` or `$HOME/.config/rscode/settings.json`.
#[must_use]
pub fn default_settings_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("rscode").join("settings.json"));
    }
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("rscode")
                .join("settings.json")
        })
}

/// Reads and parses JSONC `settings.json` from `path`, falling back to defaults if absent or invalid.
#[must_use]
pub fn load_settings(path: &Path) -> WorkbenchSettings {
    let Ok(raw) = fs::read_to_string(path) else {
        return WorkbenchSettings::default();
    };
    parse_settings_jsonc(&raw).unwrap_or_default()
}

/// Parses JSONC settings text into `WorkbenchSettings`.
pub fn parse_settings_jsonc(raw: &str) -> Result<WorkbenchSettings, serde_json::Error> {
    let stripped = strip_jsonc(raw);
    serde_json::from_str(&stripped)
}

/// Atomically persists `settings` as pretty JSON to `path` using a sibling temp file + rename.
pub fn save_settings(path: &Path, settings: &WorkbenchSettings) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(settings)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));

    fs::write(&tmp_path, format!("{json}\n"))?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jsonc_settings_and_roundtrips_atomically() {
        let jsonc = r#"{
            // User prefers Light Modern
            "workbench.colorTheme": "light-modern",
        }"#;
        let parsed = parse_settings_jsonc(jsonc).unwrap();
        assert_eq!(parsed.color_theme, "light-modern");

        let dir = std::env::temp_dir().join(format!("rscode-settings-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_settings(&path, &parsed).unwrap();

        let reloaded = load_settings(&path);
        assert_eq!(reloaded, parsed);

        let _ = fs::remove_dir_all(&dir);
    }
}
