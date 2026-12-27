//! Drain completed settings I/O events without blocking `App::ui()`.

use rscode_workspace::WorkspaceIndex;

use super::io_worker::SettingsIoEvent;
use super::SettingsScopeTab;
use crate::WorkbenchApp;

impl WorkbenchApp {
    /// Non-blockingly drains completed events from `settings_io_worker`.
    pub(crate) fn poll_settings_io_events(&mut self) {
        loop {
            let evt = match &mut self.settings_io_worker {
                Some(w) => w.poll(),
                None => return,
            };
            let Some(evt) = evt else {
                return;
            };
            match evt {
                SettingsIoEvent::LayersUpdated {
                    written_path,
                    written_text,
                    scope,
                    resolved,
                    status,
                } => {
                    if let (Some(path), Some(text)) = (written_path.as_deref(), written_text.as_deref())
                    {
                        self.refresh_open_settings_buffer(path, text);
                    } else if let (Some(sc), Some(text)) = (scope, written_text) {
                        match sc {
                            SettingsScopeTab::User => self.settings_editor.memory_user_jsonc = text,
                            SettingsScopeTab::Workspace => {
                                self.settings_editor.memory_workspace_jsonc = text;
                            }
                            SettingsScopeTab::Folder => {
                                self.settings_editor.memory_folder_jsonc = text;
                            }
                        }
                    }
                    if scope == Some(SettingsScopeTab::Folder)
                        && let Some(folder_map) = resolved.folder_raw()
                    {
                        self.settings_editor.folder_raw = folder_map.clone();
                        if let Some(rid) = self.settings_editor.active_folder_root {
                            self.multi_root.folder_settings_raw.insert(rid, folder_map.clone());
                        }
                    } else if scope == Some(SettingsScopeTab::Workspace) {
                        let ws_raw = resolved.workspace_raw().clone();
                        self.settings_editor.workspace_raw = ws_raw.clone();
                        if self.multi_root.workspace.is_multi_root_mode() {
                            self.multi_root.workspace.replace_workspace_settings(ws_raw);
                        }
                    }
                    self.apply_resolved_settings(*resolved);
                    self.last_settings_error = None;
                    self.settings_editor.status_banner = status;
                }
                SettingsIoEvent::WorkspaceRawLoaded { map } => {
                    self.settings_editor.workspace_raw = map;
                    self.settings_editor.mark_dirty();
                }
                SettingsIoEvent::SettingsFileReady { scope, path } => {
                    let tab_path = if scope == SettingsScopeTab::Workspace
                        && let Some(root) = self.workspace_index.as_ref().map(WorkspaceIndex::root)
                        && let Ok(rel) = path.strip_prefix(root)
                    {
                        rel.to_path_buf()
                    } else {
                        path.clone()
                    };
                    let opened = if self.workspace_index.is_some() {
                        self.open_file(&tab_path, false)
                    } else {
                        self.open_external_settings_buffer(&path)
                    };
                    if opened {
                        self.settings_editor.status_banner = None;
                    }
                }
                SettingsIoEvent::BuffersSaved { saved, errors } => {
                    for buf_id in saved {
                        if let Some(entry) = self.buffers.get_mut(&buf_id) {
                            entry.buffer.mark_saved();
                            entry.external_conflict = None;
                            entry.refresh_gutter_diff();
                        }
                        let rel = self
                            .path_to_buffer
                            .iter()
                            .find(|(_, id)| **id == buf_id)
                            .map(|(p, _)| p.clone());
                        if let Some(rel) = rel {
                            self.set_dirty_for_path(&rel, false);
                        }
                        self.sync_settings_on_buffer_save(buf_id);
                    }
                    if let Some(err) = errors.into_iter().next() {
                        self.last_settings_error = Some(err);
                    }
                    self.refresh_git_scm();
                    self.sync_active_metadata();
                }
                SettingsIoEvent::Error(msg) => {
                    self.last_settings_error = Some(msg.clone());
                    self.settings_editor.status_banner = Some((true, msg));
                }
            }
        }
    }
}
