//! Lossless `.code-workspace` JSONC CST reader/writer and cross-platform path normalization.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use jsonc_parser::cst::{CstArray, CstInputValue, CstObject, CstRootNode};
use jsonc_parser::parse_to_value;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::MultiRootError;
use crate::settings::cst::{json_value_to_serde, jsonc_parse_options, serde_to_cst_input};
use crate::tasks::strip_windows_verbatim_prefix;

/// Single folder entry inside a `.code-workspace` file or untitled session snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceFolderEntry {
    /// Folder path string (relative to `.code-workspace` on disk when on the same volume,
    /// or normalized absolute path).
    pub path: String,
    /// Optional explicit display label override (`"name"` field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Serializable snapshot preserving an [`super::WorkspaceMode::UntitledMultiRoot`] workspace
/// in session storage until saved as a `.code-workspace` file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UntitledWorkspaceSession {
    /// Ordered folder entries (stored as normalized absolute paths).
    pub folders: Vec<WorkspaceFolderEntry>,
    /// Workspace-level `"settings"` object (Window and Resource scopes).
    #[serde(default)]
    pub settings: Map<String, Value>,
    /// Optional `"tasks"` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks: Option<Value>,
    /// Optional `"launch"` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<Value>,
    /// Optional `"extensions"` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Value>,
}

/// Parsed `.code-workspace` document retaining its raw JSONC text for lossless CST updates.
#[derive(Clone, Debug)]
pub struct CodeWorkspaceFile {
    raw_source: String,
    /// Ordered `folders` entries.
    pub folders: Vec<WorkspaceFolderEntry>,
    /// Parsed `"settings"` object (defaults to empty if omitted).
    pub settings: Map<String, Value>,
    /// Optional `"tasks"` JSON value.
    pub tasks: Option<Value>,
    /// Optional `"launch"` JSON value.
    pub launch: Option<Value>,
    /// Optional `"extensions"` JSON value.
    pub extensions: Option<Value>,
}

impl CodeWorkspaceFile {
    /// Reads and parses a `.code-workspace` file from disk.
    pub fn load_from_path(path: &Path) -> Result<Self, MultiRootError> {
        let raw = fs::read_to_string(path)?;
        Self::parse(&raw)
    }

    /// Parses a `.code-workspace` JSONC document from source text.
    pub fn parse(source: &str) -> Result<Self, MultiRootError> {
        let parsed = parse_to_value(source, &jsonc_parse_options())
            .map_err(|err| MultiRootError::Parse(err.to_string()))?;
        let Some(root_val) = parsed else {
            return Ok(Self {
                raw_source: source.to_owned(),
                folders: Vec::new(),
                settings: Map::new(),
                tasks: None,
                launch: None,
                extensions: None,
            });
        };
        let serde_val = json_value_to_serde(root_val)
            .map_err(|err| MultiRootError::Parse(err.to_string()))?;
        let Value::Object(root_map) = serde_val else {
            return Err(MultiRootError::Parse(
                "root value must be a JSON object".to_owned(),
            ));
        };

        let folders = match root_map.get("folders") {
            None => Vec::new(),
            Some(Value::Array(items)) => parse_folders_array(items)?,
            Some(_) => {
                return Err(MultiRootError::Parse(
                    "`folders` property must be an array".to_owned(),
                ));
            }
        };

        let settings = match root_map.get("settings") {
            None => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => {
                return Err(MultiRootError::Parse(
                    "`settings` property must be an object".to_owned(),
                ));
            }
        };

        Ok(Self {
            raw_source: source.to_owned(),
            folders,
            settings,
            tasks: root_map.get("tasks").cloned(),
            launch: root_map.get("launch").cloned(),
            extensions: root_map.get("extensions").cloned(),
        })
    }

    /// Returns the original JSONC source text backing this document.
    #[must_use]
    pub fn raw_source(&self) -> &str {
        &self.raw_source
    }

    /// Applies updated `folders` and `settings` onto the original JSONC CST while preserving
    /// comments, blank lines, trailing commas, `tasks`, `launch`, `extensions`, and unknown keys.
    pub fn update_lossless(
        &self,
        folders: &[WorkspaceFolderEntry],
        settings: &Map<String, Value>,
    ) -> Result<String, MultiRootError> {
        let root = CstRootNode::parse(&self.raw_source, &jsonc_parse_options())
            .map_err(|err| MultiRootError::Parse(err.to_string()))?;

        let root_obj = match root.value() {
            None => root.object_value_or_set(),
            Some(node) => node.as_object().ok_or_else(|| {
                MultiRootError::Parse("root value must be a JSON object".to_owned())
            })?,
        };

        let folders_arr = root_obj.array_value_or_set("folders");
        update_folders_cst(&folders_arr, folders);

        if settings != &self.settings {
            if let Some(settings_obj) = root_obj.object_value("settings") {
                update_settings_cst(&settings_obj, &self.settings, settings);
            } else if !settings.is_empty() {
                let settings_obj = root_obj.object_value_or_set("settings");
                update_settings_cst(&settings_obj, &self.settings, settings);
            }
        }

        Ok(root.to_string())
    }

    /// Serializes a brand-new `.code-workspace` JSONC document with clean formatting.
    pub fn serialize_new(
        folders: &[WorkspaceFolderEntry],
        settings: &Map<String, Value>,
        tasks: Option<&Value>,
        launch: Option<&Value>,
        extensions: Option<&Value>,
    ) -> Result<String, MultiRootError> {
        let mut root = Map::new();
        let folders_val: Vec<Value> = folders
            .iter()
            .map(|entry| {
                let mut obj = Map::new();
                obj.insert("path".to_owned(), Value::String(entry.path.clone()));
                if let Some(ref name) = entry.name {
                    obj.insert("name".to_owned(), Value::String(name.clone()));
                }
                Value::Object(obj)
            })
            .collect();
        root.insert("folders".to_owned(), Value::Array(folders_val));
        root.insert("settings".to_owned(), Value::Object(settings.clone()));
        if let Some(t) = tasks {
            root.insert("tasks".to_owned(), t.clone());
        }
        if let Some(l) = launch {
            root.insert("launch".to_owned(), l.clone());
        }
        if let Some(e) = extensions {
            root.insert("extensions".to_owned(), e.clone());
        }
        let mut text = serde_json::to_string_pretty(&Value::Object(root))
            .map_err(|err| MultiRootError::Parse(err.to_string()))?;
        text.push('\n');
        Ok(text)
    }
}

fn parse_folders_array(items: &[Value]) -> Result<Vec<WorkspaceFolderEntry>, MultiRootError> {
    let mut folders = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let Value::Object(obj) = item else {
            return Err(MultiRootError::Parse(format!(
                "`folders[{idx}]` must be an object"
            )));
        };
        let Some(path) = obj.get("path").and_then(Value::as_str) else {
            return Err(MultiRootError::Parse(format!(
                "`folders[{idx}].path` must be a string"
            )));
        };
        let name = match obj.get("name") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                return Err(MultiRootError::Parse(format!(
                    "`folders[{idx}].name` must be a string"
                )));
            }
        };
        folders.push(WorkspaceFolderEntry {
            path: path.to_owned(),
            name,
        });
    }
    Ok(folders)
}

fn update_folders_cst(arr: &CstArray, desired: &[WorkspaceFolderEntry]) {
    let existing = arr.elements();
    let shared = existing.len().min(desired.len());

    for i in 0..shared {
        let entry = &desired[i];
        if let Some(obj) = existing[i].as_object() {
            let path_matches = obj
                .get("path")
                .and_then(|p| p.value())
                .and_then(|v| v.as_string_lit())
                .and_then(|s| s.decoded_value().ok())
                .is_some_and(|s| s == entry.path);
            if !path_matches {
                let cst_path = CstInputValue::String(entry.path.clone());
                if let Some(prop) = obj.get("path") {
                    prop.set_value(cst_path);
                } else {
                    obj.append("path", cst_path);
                }
            }

            let existing_name = obj
                .get("name")
                .and_then(|p| p.value())
                .and_then(|v| v.as_string_lit())
                .and_then(|s| s.decoded_value().ok());
            match (&existing_name, &entry.name) {
                (Some(old), Some(new)) if old == new => {}
                (None, None) => {}
                (_, Some(new)) => {
                    let cst_name = CstInputValue::String(new.clone());
                    if let Some(prop) = obj.get("name") {
                        prop.set_value(cst_name);
                    } else {
                        obj.append("name", cst_name);
                    }
                }
                (Some(_), None) => {
                    if let Some(prop) = obj.get("name") {
                        prop.remove();
                    }
                }
            }
        } else {
            existing[i].clone().remove();
            arr.insert(i, folder_entry_to_cst(entry));
        }
    }

    for elem in existing.into_iter().skip(shared).rev() {
        elem.remove();
    }

    if desired.len() > shared {
        for entry in &desired[shared..] {
            arr.append(folder_entry_to_cst(entry));
        }
        arr.ensure_multiline();
    }
}

fn folder_entry_to_cst(entry: &WorkspaceFolderEntry) -> CstInputValue {
    let mut props = vec![("path".to_owned(), CstInputValue::String(entry.path.clone()))];
    if let Some(ref name) = entry.name {
        props.push(("name".to_owned(), CstInputValue::String(name.clone())));
    }
    CstInputValue::Object(props)
}

fn update_settings_cst(
    obj: &CstObject,
    original: &Map<String, Value>,
    desired: &Map<String, Value>,
) {
    let desired_keys: HashSet<&str> = desired.keys().map(String::as_str).collect();
    for prop in obj.properties() {
        if let Some(name) = prop.decoded_name()
            && !desired_keys.contains(name.as_str())
        {
            prop.remove();
        }
    }
    for (key, value) in desired {
        if let Some(prop) = obj.get(key) {
            if original.get(key) != Some(value) {
                prop.set_value(serde_to_cst_input(value));
            }
        } else {
            obj.append(key, serde_to_cst_input(value));
        }
    }
}

/// Resolves a `.code-workspace` folder entry `raw_path` relative to `workspace_file`'s parent
/// directory and lexically normalizes `.` and `..` segments.
#[must_use]
pub fn resolve_folder_path(raw_path: &str, workspace_file: &Path) -> PathBuf {
    let cleaned = strip_windows_verbatim_prefix(Path::new(raw_path));
    if cleaned.is_absolute() {
        return lexical_normalize(&cleaned);
    }
    let clean_ws = strip_windows_verbatim_prefix(workspace_file);
    let base = clean_ws.parent().unwrap_or_else(|| Path::new("."));
    lexical_normalize(&base.join(cleaned))
}

/// Normalizes `folder_abs` relative to `workspace_file`'s parent directory when both live on the
/// same volume/root, formatting separators as `/` for portable `.code-workspace` files.
///
/// Strips Windows `\\?\` verbatim prefixes before comparison. Falls back to the normalized
/// absolute path when roots reside on different drives/volumes.
#[must_use]
pub fn normalize_folder_path_for_save(folder_abs: &Path, workspace_file: &Path) -> String {
    let clean_folder = lexical_normalize(&strip_windows_verbatim_prefix(folder_abs));
    let clean_ws = strip_windows_verbatim_prefix(workspace_file);
    let Some(base_dir) = clean_ws.parent() else {
        return path_to_posix_string(&clean_folder);
    };
    let clean_base = lexical_normalize(base_dir);

    if let Some(rel) = compute_relative_same_volume(&clean_base, &clean_folder) {
        if rel.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            path_to_posix_string(&rel)
        }
    } else {
        path_to_posix_string(&clean_folder)
    }
}

/// Lexically normalizes `.` and `..` components without touching the filesystem.
#[must_use]
pub fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    None | Some(Component::ParentDir)
                ) && !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_))
                ) {
                    out.pop();
                } else if !out.is_absolute() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn compute_relative_same_volume(base: &Path, target: &Path) -> Option<PathBuf> {
    if !base.is_absolute() || !target.is_absolute() {
        return None;
    }
    let base_comps: Vec<Component<'_>> = base.components().collect();
    let target_comps: Vec<Component<'_>> = target.components().collect();

    // Ensure matching Windows drive/UNC prefix (no-op on Unix where RootDir matches).
    match (base_comps.first(), target_comps.first()) {
        (Some(Component::Prefix(a)), Some(Component::Prefix(b))) if a == b => {}
        (Some(Component::Prefix(_)), _) | (_, Some(Component::Prefix(_))) => return None,
        _ => {}
    }

    let mut common = 0usize;
    while common < base_comps.len()
        && common < target_comps.len()
        && base_comps[common] == target_comps[common]
    {
        common += 1;
    }

    let mut rel = PathBuf::new();
    for comp in &base_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            rel.push("..");
        }
    }
    for comp in &target_comps[common..] {
        rel.push(comp.as_os_str());
    }
    Some(rel)
}

fn path_to_posix_string(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        raw.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

pub(super) fn disambiguate_parent_suffixes(paths: &[&Path]) -> Vec<String> {
    let parent_parts: Vec<Vec<String>> = paths
        .iter()
        .map(|p| {
            p.parent()
                .map(|par| {
                    par.components()
                        .filter_map(|c| match c {
                            Component::Normal(os) => Some(os.to_string_lossy().into_owned()),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    let max_depth = parent_parts.iter().map(Vec::len).max().unwrap_or(0);
    for take in 1..=max_depth {
        let candidates: Vec<String> = parent_parts
            .iter()
            .map(|parts| parts[parts.len().saturating_sub(take)..].join("/"))
            .collect();
        let unique: HashSet<&str> = candidates.iter().map(String::as_str).collect();
        if unique.len() == candidates.len() {
            return candidates;
        }
    }
    parent_parts.into_iter().map(|parts| parts.join("/")).collect()
}

pub(super) fn write_file_atomic(path: &Path, bytes: &[u8]) -> Result<(), MultiRootError> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "workspace".to_owned());
    let tmp = path.with_file_name(format!(".{name}.rscode.tmp"));
    fs::write(&tmp, bytes)?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(MultiRootError::Io(err));
    }
    Ok(())
}
