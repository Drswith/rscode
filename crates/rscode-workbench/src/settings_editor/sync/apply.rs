//! Apply parsed User/Workspace/Folder JSONC maps into the Settings Editor.

use rscode_workspace::ResolvedSettings;
use rscode_workspace::settings::parse_jsonc_object;

use crate::settings_editor::workspace_file::parse_workspace_settings_map;
use crate::settings_editor::SettingsScopeTab;
use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(in crate::settings_editor) fn apply_layers_and_sync_editor(
        &mut self,
        user_src: &str,
        ws_src: &str,
    ) -> Result<(), String> {
        let user_map = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
        let ws_map = parse_jsonc_object(ws_src).map_err(|e| e.to_string())?;
        let resolved = ResolvedSettings::from_maps(user_map.clone(), ws_map.clone());
        self.settings_editor.user_raw = user_map;
        self.settings_editor.workspace_raw = ws_map;
        self.settings_editor.mark_dirty();
        self.apply_resolved_settings(resolved);
        Ok(())
    }

    pub(in crate::settings_editor) fn apply_layers_5_and_sync_editor(
        &mut self,
        user_src: &str,
        ws_src: &str,
        folder_src: &str,
    ) -> Result<(), String> {
        let ws_path = self.settings_file_path(SettingsScopeTab::Workspace);
        let user_map = parse_jsonc_object(user_src).map_err(|e| e.to_string())?;
        let ws_map = parse_workspace_settings_map(ws_src, ws_path.as_deref())?;
        let folder_map = parse_jsonc_object(folder_src).map_err(|e| e.to_string())?;
        let resolved = ResolvedSettings::from_maps_5(
            user_map.clone(),
            ws_map.clone(),
            folder_map.clone(),
        );
        self.settings_editor.user_raw = user_map;
        self.settings_editor.workspace_raw = ws_map.clone();
        if self.multi_root.workspace.is_multi_root_mode() {
            self.multi_root.workspace.replace_workspace_settings(ws_map);
        }
        self.settings_editor.folder_raw = folder_map.clone();
        if let Some(rid) = self.settings_editor.active_folder_root {
            self.multi_root.folder_settings_raw.insert(rid, folder_map);
            self.multi_root
                .folder_settings_jsonc
                .insert(rid, folder_src.to_owned());
        }
        self.settings_editor.mark_dirty();
        self.apply_resolved_settings(resolved);
        Ok(())
    }
}
