//! Background settings I/O handlers extracted from [`super::io_worker`].

use std::fs;
use std::path::{Path, PathBuf};

use rscode_core::BufferId;
use rscode_workspace::settings::{mutate_jsonc_setting, parse_jsonc_object};
use rscode_workspace::{ResolvedSettings, is_application_scoped, read_vscode_user_settings};
use serde_json::{Map, Value};

use super::SettingsScopeTab;
use super::io_worker::SettingsIoEvent;
use super::workspace_file::{mutate_setting_for_path, parse_workspace_settings_map};

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_mutate(
    scope: SettingsScopeTab,
    target_path: Option<&Path>,
    user_path: Option<&Path>,
    workspace_path: Option<&Path>,
    folder_path: Option<&Path>,
    lang_override: Option<&str>,
    key: &str,
    value: Option<&Value>,
    fallback_user_jsonc: &str,
    fallback_ws_jsonc: &str,
    fallback_folder_jsonc: &str,
    is_multi_root: bool,
    open_buf_override: Option<&str>,
) -> SettingsIoEvent {
    if scope == SettingsScopeTab::Workspace && is_application_scoped(key) {
        return SettingsIoEvent::Error(format!(
            "`{key}` has Application scope and cannot be set in Workspace settings"
        ));
    }
    if scope == SettingsScopeTab::Folder
        && (is_application_scoped(key) || rscode_workspace::is_window_scoped(key))
    {
        return SettingsIoEvent::Error(format!(
            "`{key}` is not supported in Folder scope"
        ));
    }

    let source = open_buf_override
        .map(ToOwned::to_owned)
        .or_else(|| target_path.and_then(|p| fs::read_to_string(p).ok()))
        .unwrap_or_else(|| match scope {
            SettingsScopeTab::User => fallback_user_jsonc.to_owned(),
            SettingsScopeTab::Workspace => fallback_ws_jsonc.to_owned(),
            SettingsScopeTab::Folder => fallback_folder_jsonc.to_owned(),
        });

    let updated = match mutate_setting_for_path(&source, target_path, lang_override, key, value) {
        Ok(text) => text,
        Err(err) => return SettingsIoEvent::Error(err),
    };

    if let Some(path) = target_path
        && let Err(err) = write_atomic_file(path, &updated)
    {
        return SettingsIoEvent::Error(err.to_string());
    }

    let user_src = if scope == SettingsScopeTab::User {
        updated.clone()
    } else {
        read_or_fallback(user_path, fallback_user_jsonc)
    };
    let ws_src = if scope == SettingsScopeTab::Workspace {
        updated.clone()
    } else {
        read_or_fallback(workspace_path, fallback_ws_jsonc)
    };

    let resolved_res = if is_multi_root {
        let folder_src = if scope == SettingsScopeTab::Folder {
            updated.clone()
        } else {
            read_or_fallback(folder_path, fallback_folder_jsonc)
        };
        resolve_triple_5(&user_src, &ws_src, workspace_path, &folder_src)
    } else {
        resolve_pair(&user_src, &ws_src)
    };

    match resolved_res {
        Ok(resolved) => SettingsIoEvent::LayersUpdated {
            written_path: target_path.map(Path::to_path_buf),
            written_text: Some(updated),
            scope: Some(scope),
            resolved: Box::new(resolved),
            status: None,
        },
        Err(err) => SettingsIoEvent::Error(err),
    }
}

pub(super) fn handle_import(
    user_path: Option<&Path>,
    workspace_path: Option<&Path>,
    fallback_user_jsonc: &str,
    fallback_ws_jsonc: &str,
    open_buf_override: Option<&str>,
) -> SettingsIoEvent {
    let imported = match read_vscode_user_settings() {
        Ok(Some(map)) => map,
        Ok(None) => {
            return SettingsIoEvent::Error("No host VS Code settings.json found".to_owned());
        }
        Err(err) => return SettingsIoEvent::Error(err.to_string()),
    };

    let mut text = open_buf_override
        .map(ToOwned::to_owned)
        .or_else(|| user_path.and_then(|p| fs::read_to_string(p).ok()))
        .unwrap_or_else(|| fallback_user_jsonc.to_owned());
    let mut count = 0_usize;
    for (k, v) in &imported {
        match mutate_jsonc_setting(&text, &[k.as_str()], Some(v)) {
            Ok(next) => {
                text = next;
                count += 1;
            }
            Err(err) => return SettingsIoEvent::Error(err.to_string()),
        }
    }
    if let Some(path) = user_path
        && let Err(err) = write_atomic_file(path, &text)
    {
        return SettingsIoEvent::Error(err.to_string());
    }
    let ws_src = read_or_fallback(workspace_path, fallback_ws_jsonc);
    match resolve_pair(&text, &ws_src) {
        Ok(resolved) => SettingsIoEvent::LayersUpdated {
            written_path: user_path.map(Path::to_path_buf),
            written_text: Some(text),
            scope: Some(SettingsScopeTab::User),
            resolved: Box::new(resolved),
            status: Some((false, format!("Imported {count} setting(s) from VS Code"))),
        },
        Err(err) => SettingsIoEvent::Error(err),
    }
}

pub(super) fn handle_open_json(
    scope: SettingsScopeTab,
    target_path: PathBuf,
    fallback_jsonc: &str,
) -> SettingsIoEvent {
    if !target_path.is_file() {
        let initial = if fallback_jsonc.trim().is_empty() {
            "{\n}\n"
        } else {
            fallback_jsonc
        };
        if let Err(err) = write_atomic_file(&target_path, initial) {
            return SettingsIoEvent::Error(err.to_string());
        }
    }
    SettingsIoEvent::SettingsFileReady {
        scope,
        path: target_path,
    }
}

pub(super) fn handle_save_buffers(items: Vec<(BufferId, PathBuf, String)>) -> SettingsIoEvent {
    let mut saved = Vec::new();
    let mut errors = Vec::new();
    for (buf_id, abs_path, content) in items {
        match write_atomic_file(&abs_path, &content) {
            Ok(()) => saved.push(buf_id),
            Err(err) => errors.push(err.to_string()),
        }
    }
    SettingsIoEvent::BuffersSaved { saved, errors }
}

fn read_or_fallback(path: Option<&Path>, fallback: &str) -> String {
    path.and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_else(|| {
            if fallback.trim().is_empty() {
                "{\n}\n".to_owned()
            } else {
                fallback.to_owned()
            }
        })
}

fn resolve_pair(user_src: &str, ws_src: &str) -> Result<ResolvedSettings, String> {
    let user_map: Map<String, Value> = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
    let ws_map: Map<String, Value> = parse_jsonc_object(ws_src).map_err(|e| e.to_string())?;
    Ok(ResolvedSettings::from_maps(user_map, ws_map))
}

fn resolve_triple_5(
    user_src: &str,
    ws_src: &str,
    ws_path: Option<&Path>,
    folder_src: &str,
) -> Result<ResolvedSettings, String> {
    let user_map: Map<String, Value> = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
    let ws_map = parse_workspace_settings_map(ws_src, ws_path)?;
    let folder_map: Map<String, Value> = parse_jsonc_object(folder_src).map_err(|e| e.to_string())?;
    Ok(ResolvedSettings::from_maps_5(user_map, ws_map, folder_map))
}

pub(super) fn write_atomic_file(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    fs::write(&tmp_path, text)?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}
