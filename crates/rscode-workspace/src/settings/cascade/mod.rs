//! 5-layer settings cascade (`Default -> User -> Workspace -> Folder -> LanguageOverride`)
//! with strict `Application` and `Window` scope sandboxing (`ADR-0005` Decision G).

mod accessors;
mod multi_root;
mod paths;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::{Map, Value};

use super::SettingsError;
use super::cst::parse_jsonc_object;
use super::schema::{SETTING_DESCRIPTORS, is_application_scoped, is_window_scoped};

pub use accessors::{DEFAULT_EDITOR_FONT_FAMILY, DEFAULT_MONO_FONT_SIZE};
pub use multi_root::MultiRootSettings;
pub use paths::{
    default_user_settings_path, read_vscode_user_settings, vscode_user_settings_path,
};

/// Layer identifier in the 5-tier settings evaluation cascade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SettingsLayer {
    /// Built-in static defaults from [`SETTING_DESCRIPTORS`].
    Default,
    /// User-global `settings.json`.
    User,
    /// `.code-workspace` `"settings"` in multi-root mode, or `<root>/.vscode/settings.json`
    /// in single-folder mode.
    Workspace,
    /// Folder-local `<folder>/.vscode/settings.json` in multi-root mode (`Resource` and
    /// `LanguageOverridable` scopes only; `Application` and `Window` keys are blocked).
    Folder,
    /// Language-specific override block such as `"[rust]"`.
    LanguageOverride,
}

/// Structured warning emitted when a restricted key is blocked from a workspace or folder layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecurityWarning {
    /// Blocked setting key (e.g. `"git.path"`, `"workbench.colorTheme"`, or `"[rust].git.path"`).
    pub key: String,
    /// Layer that attempted to set the restricted key.
    pub layer: SettingsLayer,
    /// Human-readable reason explaining why the override was ignored.
    pub reason: String,
}

/// Strongly-typed value returned by [`ResolvedSettings::get_typed_value`] for every
/// [`super::SettingSupportTier::WiredAndTested`] descriptor.
#[derive(Clone, Debug, PartialEq)]
pub enum TypedSettingValue {
    /// Boolean value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Floating-point value.
    Float(f64),
    /// String value.
    String(String),
    /// List of strings.
    StringArray(Vec<String>),
    /// Structured JSON object or non-string array (e.g. `editor.rulers`).
    Json(Value),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct FolderLayer {
    raw: Map<String, Value>,
    top: Map<String, Value>,
    lang: BTreeMap<String, Map<String, Value>>,
}

/// Immutable resolved settings snapshot produced off the UI thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResolvedSettings {
    defaults: Map<String, Value>,
    user_raw: Map<String, Value>,
    workspace_raw: Map<String, Value>,
    user_top: Map<String, Value>,
    user_lang: BTreeMap<String, Map<String, Value>>,
    workspace_top: Map<String, Value>,
    workspace_lang: BTreeMap<String, Map<String, Value>>,
    folder: Option<Box<FolderLayer>>,
    security_warnings: Vec<SecurityWarning>,
}

impl ResolvedSettings {
    /// Builds a 4-layer [`ResolvedSettings`] snapshot from raw JSONC source strings
    /// (`Default -> User -> Workspace -> LanguageOverride`).
    pub fn from_jsonc_layers(
        user_jsonc: Option<&str>,
        workspace_jsonc: Option<&str>,
    ) -> Result<Self, SettingsError> {
        Self::from_jsonc_layers_5(user_jsonc, workspace_jsonc, None)
    }

    /// Builds a 5-layer [`ResolvedSettings`] snapshot from raw JSONC source strings
    /// (`Default -> User -> Workspace -> Folder -> LanguageOverride`).
    pub fn from_jsonc_layers_5(
        user_jsonc: Option<&str>,
        workspace_jsonc: Option<&str>,
        folder_jsonc: Option<&str>,
    ) -> Result<Self, SettingsError> {
        let user_map = parse_optional_jsonc(user_jsonc)?;
        let workspace_map = parse_optional_jsonc(workspace_jsonc)?;
        let folder_map = parse_optional_jsonc(folder_jsonc)?;
        Ok(Self::from_maps_5(user_map, workspace_map, folder_map))
    }

    /// Loads `User` and `Workspace` settings files from disk (missing files treated as empty).
    pub fn load_from_paths(
        user_path: Option<&Path>,
        workspace_root: Option<&Path>,
    ) -> Result<Self, SettingsError> {
        let user_src = read_optional_file(user_path)?;
        let ws_path = workspace_root.map(|r| r.join(".vscode").join("settings.json"));
        let ws_src = read_optional_file(ws_path.as_deref())?;
        Self::from_jsonc_layers(user_src.as_deref(), ws_src.as_deref())
    }

    /// Builds a 4-layer [`ResolvedSettings`] snapshot from pre-parsed layer objects.
    #[must_use]
    pub fn from_maps(user_raw: Map<String, Value>, workspace_raw: Map<String, Value>) -> Self {
        Self::from_maps_5(user_raw, workspace_raw, Map::new())
    }

    /// Builds a 5-layer [`ResolvedSettings`] snapshot from pre-parsed layer objects with strict
    /// scope sandboxing:
    /// - `Application` keys are rejected in both `Workspace` and `Folder` layers (and their
    ///   language overrides).
    /// - `Window` keys are allowed in `Workspace` (`.code-workspace` or single-folder root)
    ///   but rejected in multi-root `Folder` `<folder>/.vscode/settings.json` (and its language
    ///   overrides).
    #[must_use]
    pub fn from_maps_5(
        user_raw: Map<String, Value>,
        workspace_raw: Map<String, Value>,
        folder_raw: Map<String, Value>,
    ) -> Self {
        let mut defaults = Map::new();
        for desc in SETTING_DESCRIPTORS {
            if let Ok(val) = serde_json::from_str::<Value>(desc.default_json) {
                defaults.insert(desc.key.to_owned(), val);
            }
        }

        let (user_top, user_lang) = split_language_overrides(user_raw.clone());
        let (raw_ws_top, raw_ws_lang) = split_language_overrides(workspace_raw.clone());

        let mut security_warnings = Vec::new();
        let workspace_top =
            filter_workspace_layer(raw_ws_top, SettingsLayer::Workspace, false, &mut security_warnings);
        let workspace_lang = filter_lang_overrides(
            raw_ws_lang,
            false,
            "workspace language override",
            &mut security_warnings,
        );
        let folder = if folder_raw.is_empty() {
            None
        } else {
            let (raw_folder_top, raw_folder_lang) = split_language_overrides(folder_raw.clone());
            let top = filter_workspace_layer(
                raw_folder_top,
                SettingsLayer::Folder,
                true,
                &mut security_warnings,
            );
            let lang = filter_lang_overrides(
                raw_folder_lang,
                true,
                "folder language override",
                &mut security_warnings,
            );
            Some(Box::new(FolderLayer {
                raw: folder_raw,
                top,
                lang,
            }))
        };

        Self {
            defaults,
            user_raw,
            workspace_raw,
            user_top,
            user_lang,
            workspace_top,
            workspace_lang,
            folder,
            security_warnings,
        }
    }

    /// Returns the pre-parsed raw `User` JSONC object (zero disk I/O / parsing on UI thread).
    #[must_use]
    pub fn user_raw(&self) -> &Map<String, Value> {
        &self.user_raw
    }

    /// Returns the pre-parsed raw `Workspace` JSONC object (zero disk I/O / parsing on UI thread).
    #[must_use]
    pub fn workspace_raw(&self) -> &Map<String, Value> {
        &self.workspace_raw
    }

    /// Returns the pre-parsed raw `Folder` JSONC object (empty in single-folder mode).
    #[must_use]
    pub fn folder_raw(&self) -> Option<&Map<String, Value>> {
        self.folder.as_deref().map(|f| &f.raw)
    }

    /// Returns any security/scope warnings generated while filtering `Workspace` or `Folder`
    /// settings.
    #[must_use]
    pub fn security_warnings(&self) -> &[SecurityWarning] {
        &self.security_warnings
    }

    /// Evaluates the effective JSON value for `key` (optionally scoped to `lang_id`).
    ///
    /// Precedence order:
    /// `Default -> User -> Workspace -> Folder -> User[lang] -> Workspace[lang] -> Folder[lang]`.
    /// Scalars and arrays replace lower layers; JSON objects shallow-merge across layers
    /// (e.g. `files.exclude`, `workbench.colorCustomizations`).
    #[must_use]
    pub fn effective_value(&self, key: &str, lang_id: Option<&str>) -> Option<Value> {
        let mut acc: Option<Value> = None;

        if let Some(def) = self.defaults.get(key) {
            merge_layer(&mut acc, def);
        }
        if let Some(user_val) = self.user_top.get(key) {
            merge_layer(&mut acc, user_val);
        }
        if let Some(ws_val) = self.workspace_top.get(key) {
            merge_layer(&mut acc, ws_val);
        }
        if let Some(folder_val) = self.folder.as_deref().and_then(|f| f.top.get(key)) {
            merge_layer(&mut acc, folder_val);
        }

        if let Some(lang) = lang_id.map(normalize_lang_id) {
            if let Some(val) = self.user_lang.get(&lang).and_then(|m| m.get(key)) {
                merge_layer(&mut acc, val);
            }
            if let Some(val) = self.workspace_lang.get(&lang).and_then(|m| m.get(key)) {
                merge_layer(&mut acc, val);
            }
            if let Some(val) = self
                .folder
                .as_deref()
                .and_then(|f| f.lang.get(&lang))
                .and_then(|m| m.get(key))
            {
                merge_layer(&mut acc, val);
            }
        }

        acc
    }

    /// Reports whether `key` was explicitly configured in `layer` (and accepted by scope sandbox).
    #[must_use]
    pub fn is_modified_in(&self, layer: SettingsLayer, key: &str) -> bool {
        match layer {
            SettingsLayer::Default => false,
            SettingsLayer::User => self.user_top.contains_key(key),
            SettingsLayer::Workspace => self.workspace_top.contains_key(key),
            SettingsLayer::Folder => self
                .folder
                .as_deref()
                .is_some_and(|f| f.top.contains_key(key)),
            SettingsLayer::LanguageOverride => {
                self.user_lang.values().any(|m| m.contains_key(key))
                    || self.workspace_lang.values().any(|m| m.contains_key(key))
                    || self
                        .folder
                        .as_deref()
                        .is_some_and(|f| f.lang.values().any(|m| m.contains_key(key)))
            }
        }
    }

    /// Returns the highest-priority layer providing a value for `key`.
    #[must_use]
    pub fn layer_source(&self, key: &str, lang_id: Option<&str>) -> SettingsLayer {
        if let Some(lang) = lang_id.map(normalize_lang_id)
            && (self
                .folder
                .as_deref()
                .and_then(|f| f.lang.get(&lang))
                .is_some_and(|m| m.contains_key(key))
                || self.workspace_lang.get(&lang).is_some_and(|m| m.contains_key(key))
                || self.user_lang.get(&lang).is_some_and(|m| m.contains_key(key)))
        {
            return SettingsLayer::LanguageOverride;
        }
        if self
            .folder
            .as_deref()
            .is_some_and(|f| f.top.contains_key(key))
        {
            return SettingsLayer::Folder;
        }
        if self.workspace_top.contains_key(key) {
            return SettingsLayer::Workspace;
        }
        if self.user_top.contains_key(key) {
            return SettingsLayer::User;
        }
        SettingsLayer::Default
    }
}

pub(super) fn parse_optional_jsonc(src: Option<&str>) -> Result<Map<String, Value>, SettingsError> {
    match src {
        Some(text) => parse_jsonc_object(text),
        None => Ok(Map::new()),
    }
}

pub(super) fn read_optional_file(path: Option<&Path>) -> Result<Option<String>, SettingsError> {
    match path {
        Some(p) if p.is_file() => Ok(Some(fs::read_to_string(p)?)),
        _ => Ok(None),
    }
}

fn filter_workspace_layer(
    raw: Map<String, Value>,
    layer: SettingsLayer,
    reject_window: bool,
    warnings: &mut Vec<SecurityWarning>,
) -> Map<String, Value> {
    let label = if reject_window {
        "folder settings.json"
    } else {
        "workspace settings.json"
    };
    let mut out = Map::new();
    for (key, value) in raw {
        if is_application_scoped(&key) {
            warnings.push(SecurityWarning {
                key,
                layer,
                reason: format!("Application-scoped setting ignored in {label}"),
            });
            continue;
        }
        if reject_window && is_window_scoped(&key) {
            warnings.push(SecurityWarning {
                key,
                layer,
                reason: format!("Window-scoped setting ignored in {label}"),
            });
            continue;
        }
        out.insert(key, value);
    }
    out
}

fn filter_lang_overrides(
    raw: BTreeMap<String, Map<String, Value>>,
    reject_window: bool,
    label: &str,
    warnings: &mut Vec<SecurityWarning>,
) -> BTreeMap<String, Map<String, Value>> {
    let mut out = BTreeMap::new();
    for (lang_id, overrides) in raw {
        let mut filtered = Map::new();
        for (key, value) in overrides {
            if is_application_scoped(&key) {
                warnings.push(SecurityWarning {
                    key: format!("[{lang_id}].{key}"),
                    layer: SettingsLayer::LanguageOverride,
                    reason: format!("Application-scoped setting ignored in {label}"),
                });
                continue;
            }
            if reject_window && is_window_scoped(&key) {
                warnings.push(SecurityWarning {
                    key: format!("[{lang_id}].{key}"),
                    layer: SettingsLayer::LanguageOverride,
                    reason: format!("Window-scoped setting ignored in {label}"),
                });
                continue;
            }
            filtered.insert(key, value);
        }
        if !filtered.is_empty() {
            out.insert(lang_id, filtered);
        }
    }
    out
}

fn split_language_overrides(
    raw: Map<String, Value>,
) -> (Map<String, Value>, BTreeMap<String, Map<String, Value>>) {
    let mut top = Map::new();
    let mut lang_overrides = BTreeMap::new();
    for (key, value) in raw {
        if let Some(inner) = key.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
            && let Value::Object(map) = value
        {
            let lang = normalize_lang_id(inner);
            let entry = lang_overrides.entry(lang).or_insert_with(Map::new);
            for (k, v) in map {
                entry.insert(k, v);
            }
            continue;
        }
        top.insert(key, value);
    }
    (top, lang_overrides)
}

fn normalize_lang_id(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase()
}

fn merge_layer(acc: &mut Option<Value>, incoming: &Value) {
    match (acc.as_mut(), incoming) {
        (Some(Value::Object(base)), Value::Object(overlay)) => {
            for (k, v) in overlay {
                base.insert(k.clone(), v.clone());
            }
        }
        _ => *acc = Some(incoming.clone()),
    }
}
