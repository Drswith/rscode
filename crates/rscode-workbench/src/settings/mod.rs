//! Persistent workbench settings (`settings.json`) with JSONC reading and atomic writes.

pub mod runtime;
mod wiring;

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rscode_lsp::LanguageServerSpec;
use rscode_syntax::LanguageId;
use rscode_theme::strip_jsonc;
use serde::{Deserialize, Serialize};

fn default_color_theme() -> String {
    "dark-modern".to_owned()
}

/// Optional per-language LSP server launch override in `settings.json` (`lsp.servers`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspServerOverride {
    /// Executable name (resolved via `PATH`) or absolute path.
    pub command: String,
    /// Optional command-line arguments passed to the language server.
    #[serde(default)]
    pub args: Vec<String>,
    /// Optional JSON payload forwarded as `InitializeParams.initialization_options`.
    #[serde(
        rename = "initializationOptions",
        alias = "initialization_options",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub initialization_options: Option<serde_json::Value>,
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
    /// Whether saving a document automatically runs LSP formatting before completing save.
    #[serde(
        rename = "editor.formatOnSave",
        alias = "formatOnSave",
        alias = "format_on_save",
        default
    )]
    pub format_on_save: bool,
    /// Optional per-language LSP server command overrides keyed by VS Code language ID
    /// (`"rust"`, `"typescript"`, `"python"`, `"toml"`, etc.).
    #[serde(
        rename = "lsp.servers",
        alias = "lspServers",
        alias = "lsp_servers",
        default,
        skip_serializing_if = "HashMap::is_empty"
    )]
    pub lsp_servers: HashMap<String, LspServerOverride>,
}

impl Default for WorkbenchSettings {
    fn default() -> Self {
        Self {
            color_theme: default_color_theme(),
            format_on_save: false,
            lsp_servers: HashMap::new(),
        }
    }
}

impl WorkbenchSettings {
    /// Resolves effective [`LanguageServerSpec`] entries by applying `lsp.servers` overrides
    /// on top of [`LanguageServerSpec::default_specs()`].
    #[must_use]
    pub fn build_lsp_specs(&self) -> Vec<LanguageServerSpec> {
        let mut specs = LanguageServerSpec::default_specs();
        for (lang_key, ov) in &self.lsp_servers {
            if ov.command.trim().is_empty() {
                continue;
            }
            let Some(lang) = language_id_from_setting_key(lang_key) else {
                continue;
            };
            let spec = LanguageServerSpec {
                language: lang,
                program: ov.command.clone(),
                args: ov.args.clone(),
                initialization_options: ov.initialization_options.clone(),
            };
            if let Some(existing) = specs.iter_mut().find(|s| s.language == lang) {
                *existing = spec;
            } else {
                specs.push(spec);
            }
        }
        specs
    }
}

fn language_id_from_setting_key(key: &str) -> Option<LanguageId> {
    match key.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => Some(LanguageId::Rust),
        "typescript" | "ts" => Some(LanguageId::TypeScript),
        "tsx" | "typescriptreact" => Some(LanguageId::Tsx),
        "javascript" | "js" | "javascriptreact" => Some(LanguageId::JavaScript),
        "python" | "py" => Some(LanguageId::Python),
        "toml" => Some(LanguageId::Toml),
        "json" | "jsonc" => Some(LanguageId::Json),
        "markdown" | "md" => Some(LanguageId::Markdown),
        "bash" | "sh" | "shellscript" => Some(LanguageId::Bash),
        "css" => Some(LanguageId::Css),
        "html" => Some(LanguageId::Html),
        _ => None,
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
        assert!(!parsed.format_on_save);
        assert!(parsed.lsp_servers.is_empty());

        let dir = std::env::temp_dir().join(format!("rscode-settings-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        save_settings(&path, &parsed).unwrap();

        let reloaded = load_settings(&path);
        assert_eq!(reloaded, parsed);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_format_on_save_and_lsp_server_overrides() {
        let jsonc = r#"{
            "workbench.colorTheme": "dark-modern",
            "editor.formatOnSave": true,
            "lsp.servers": {
                "rust": {
                    "command": "/usr/local/bin/mock-rust-lsp",
                    "args": ["--stdio"],
                    "initializationOptions": { "checkOnSave": false }
                }
            }
        }"#;
        let parsed = parse_settings_jsonc(jsonc).unwrap();
        assert!(parsed.format_on_save);
        let specs = parsed.build_lsp_specs();
        let rust_spec = specs
            .iter()
            .find(|s| s.language == LanguageId::Rust)
            .expect("rust spec present");
        assert_eq!(rust_spec.program, "/usr/local/bin/mock-rust-lsp");
        assert_eq!(rust_spec.args, vec!["--stdio"]);
        assert!(rust_spec.initialization_options.is_some());
    }
}
