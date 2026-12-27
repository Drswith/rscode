//! Off-thread reload of User/Workspace JSONC layers when the Settings Editor opens.
//!
//! Disk reads stay on [`super::io_worker::SettingsIoWorker`]; `ui()` only drains the snapshot.

use rscode_workspace::ResolvedSettings;
use rscode_workspace::settings::parse_jsonc_object;
use serde_json::{Map, Value};

use super::SettingsScopeTab;
use super::io_worker::SettingsIoEvent;
use super::workspace_file::parse_workspace_settings_map;

pub(super) fn handle_reload_layers(
    user_path: Option<&std::path::Path>,
    workspace_path: Option<&std::path::Path>,
    fallback_user_jsonc: &str,
    fallback_ws_jsonc: &str,
) -> SettingsIoEvent {
    let user_src = read_or_fallback(user_path, fallback_user_jsonc);
    let ws_src = read_or_fallback(workspace_path, fallback_ws_jsonc);
    match resolve_pair(&user_src, &ws_src, workspace_path) {
        Ok(resolved) => SettingsIoEvent::LayersUpdated {
            written_path: None,
            written_text: None,
            scope: None,
            resolved: Box::new(resolved),
            status: None,
        },
        Err(err) => SettingsIoEvent::Error(err),
    }
}

fn read_or_fallback(path: Option<&std::path::Path>, fallback: &str) -> String {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| {
            if fallback.trim().is_empty() {
                "{\n}\n".to_owned()
            } else {
                fallback.to_owned()
            }
        })
}

fn resolve_pair(
    user_src: &str,
    ws_src: &str,
    ws_path: Option<&std::path::Path>,
) -> Result<ResolvedSettings, String> {
    let user_map: Map<String, Value> = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
    let ws_map = parse_workspace_settings_map(ws_src, ws_path)?;
    Ok(ResolvedSettings::from_maps(user_map, ws_map))
}

impl crate::WorkbenchApp {
    /// Reloads User/Workspace settings layers off the UI thread so scope indicators can
    /// see `<workspace>/.vscode/settings.json` (`settingsEditorSettingIndicators.ts`).
    pub(crate) fn enqueue_settings_layers_reload(&mut self) {
        let user_path = self.settings_file_path(SettingsScopeTab::User);
        let workspace_path = self.settings_file_path(SettingsScopeTab::Workspace);
        if user_path.is_none() && workspace_path.is_none() {
            return;
        }
        let fallback_user_jsonc = if self.settings_editor.memory_user_jsonc.trim().is_empty() {
            serde_json::to_string(self.resolved_settings.user_raw())
                .unwrap_or_else(|_| "{\n}\n".to_owned())
        } else {
            self.settings_editor.memory_user_jsonc.clone()
        };
        let fallback_ws_jsonc = if self.settings_editor.memory_workspace_jsonc.trim().is_empty() {
            serde_json::to_string(self.resolved_settings.workspace_raw())
                .unwrap_or_else(|_| "{\n}\n".to_owned())
        } else {
            self.settings_editor.memory_workspace_jsonc.clone()
        };
        let worker = self.ensure_settings_io_worker();
        worker.send(super::io_worker::SettingsIoRequest::ReloadLayers {
            user_path,
            workspace_path,
            fallback_user_jsonc,
            fallback_ws_jsonc,
        });
    }
}
