//! Off-thread settings I/O worker (`std::thread` + bounded channels + `Waker::wake` +
//! drop-before-join `Drop`) so `App::ui()` performs zero disk I/O or JSONC CST parsing.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;

use rscode_core::{BufferId, TextBuffer};
use rscode_workspace::settings::{mutate_jsonc_setting, parse_jsonc_object};
use rscode_workspace::{ResolvedSettings, WorkspaceIndex, is_application_scoped, read_vscode_user_settings};
use serde_json::{Map, Value};

use super::SettingsScopeTab;
use super::workspace_file::{mutate_setting_for_path, parse_workspace_settings_map};

const REQ_CAP: usize = 32;
const EVT_CAP: usize = 32;

/// Request executed strictly on the background settings I/O thread.
pub(crate) enum SettingsIoRequest {
    MutateSetting {
        scope: SettingsScopeTab,
        target_path: Option<PathBuf>,
        user_path: Option<PathBuf>,
        workspace_path: Option<PathBuf>,
        folder_path: Option<PathBuf>,
        lang_override: Option<String>,
        key: String,
        value: Option<Value>,
        fallback_user_jsonc: String,
        fallback_ws_jsonc: String,
        fallback_folder_jsonc: String,
        is_multi_root: bool,
        open_buf_override: Option<String>,
    },
    ImportVsCode {
        user_path: Option<PathBuf>,
        workspace_path: Option<PathBuf>,
        fallback_user_jsonc: String,
        fallback_ws_jsonc: String,
        open_buf_override: Option<String>,
    },
    OpenSettingsJson {
        group_id: u64,
        buffer_id: BufferId,
        scope: SettingsScopeTab,
        target_path: PathBuf,
        fallback_jsonc: String,
    },
    SaveBuffers(Vec<(BufferId, PathBuf, String)>),
    Shutdown,
}

/// Completed I/O result drained non-blockingly inside `poll_background_updates()`.
pub(crate) enum SettingsIoEvent {
    LayersUpdated {
        written_path: Option<PathBuf>,
        written_text: Option<String>,
        scope: Option<SettingsScopeTab>,
        resolved: Box<ResolvedSettings>,
        status: Option<(bool, String)>,
    },
    SettingsFileReady {
        group_id: u64,
        buffer: Box<TextBuffer>,
        scope: SettingsScopeTab,
        path: PathBuf,
    },
    BuffersSaved {
        saved: Vec<BufferId>,
        errors: Vec<String>,
    },
    Error(String),
}

/// Non-blocking background worker owning all UI-initiated settings disk I/O & CST mutations.
pub(crate) struct SettingsIoWorker {
    req_tx: Option<mpsc::SyncSender<SettingsIoRequest>>,
    evt_rx: mpsc::Receiver<SettingsIoEvent>,
    worker: Option<thread::JoinHandle<()>>,
    // One reply per accepted request, including errors and non-setting operations.
    pending_keys: VecDeque<Option<String>>,
}

impl SettingsIoWorker {
    /// Spawns the worker thread immediately without performing any disk I/O on the caller thread.
    pub(crate) fn spawn(wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let (req_tx, req_rx) = mpsc::sync_channel::<SettingsIoRequest>(REQ_CAP);
        let (evt_tx, evt_rx) = mpsc::sync_channel::<SettingsIoEvent>(EVT_CAP);
        let wake_arc: Arc<dyn Fn() + Send + Sync> = Arc::from(wake);

        let worker = thread::Builder::new()
            .name("rscode-settings-io".to_owned())
            .spawn(move || {
                while let Ok(req) = req_rx.recv() {
                    let evt = match req {
                        SettingsIoRequest::MutateSetting {
                            scope,
                            target_path,
                            user_path,
                            workspace_path,
                            folder_path,
                            lang_override,
                            key,
                            value,
                            fallback_user_jsonc,
                            fallback_ws_jsonc,
                            fallback_folder_jsonc,
                            is_multi_root,
                            open_buf_override,
                        } => handle_mutate(
                            scope,
                            target_path.as_deref(),
                            user_path.as_deref(),
                            workspace_path.as_deref(),
                            folder_path.as_deref(),
                            lang_override.as_deref(),
                            &key,
                            value.as_ref(),
                            &fallback_user_jsonc,
                            &fallback_ws_jsonc,
                            &fallback_folder_jsonc,
                            is_multi_root,
                            open_buf_override.as_deref(),
                        ),
                        SettingsIoRequest::ImportVsCode {
                            user_path,
                            workspace_path,
                            fallback_user_jsonc,
                            fallback_ws_jsonc,
                            open_buf_override,
                        } => handle_import(
                            user_path.as_deref(),
                            workspace_path.as_deref(),
                            &fallback_user_jsonc,
                            &fallback_ws_jsonc,
                            open_buf_override.as_deref(),
                        ),
                        SettingsIoRequest::OpenSettingsJson {
                            group_id,
                            buffer_id,
                            scope,
                            target_path,
                            fallback_jsonc,
                        } => handle_open_json(group_id, buffer_id, scope, target_path, &fallback_jsonc),
                        SettingsIoRequest::SaveBuffers(items) => handle_save_buffers(items),
                        SettingsIoRequest::Shutdown => break,
                    };
                    if evt_tx.send(evt).is_err() {
                        break;
                    }
                    (wake_arc)();
                }
            })
            .ok();

        Self {
            req_tx: Some(req_tx),
            evt_rx,
            worker,
            pending_keys: VecDeque::new(),
        }
    }

    /// Enqueues a request without blocking the UI thread.
    fn send(&mut self, req: SettingsIoRequest) {
        let key = match &req {
            SettingsIoRequest::MutateSetting { key, .. } => Some(key.clone()),
            _ => None,
        };
        if let Some(tx) = &self.req_tx
            && tx.try_send(req).is_ok()
        {
            self.pending_keys.push_back(key);
        }
    }

    pub(crate) fn is_pending(&self, key: &str) -> bool {
        self.pending_keys.iter().any(|k| k.as_deref() == Some(key))
    }

    /// Non-blocking drain returning one completed event if ready (zero alloc when idle).
    fn poll(&mut self) -> Option<SettingsIoEvent> {
        let event = self.evt_rx.try_recv().ok()?;
        self.pending_keys.pop_front();
        Some(event)
    }
}

impl Drop for SettingsIoWorker {
    fn drop(&mut self) {
        if let Some(tx) = self.req_tx.take() {
            let _ = tx.try_send(SettingsIoRequest::Shutdown);
            drop(tx);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_mutate(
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

fn handle_import(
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

fn handle_open_json(
    group_id: u64,
    buffer_id: BufferId,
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
    let bytes = match fs::read(&target_path) {
        Ok(bytes) => bytes,
        Err(err) => return SettingsIoEvent::Error(format!("failed to read {}: {err}", target_path.display())),
    };
    let buffer = TextBuffer::from_bytes_auto_detect(buffer_id, Some(target_path.clone()), &bytes);
    SettingsIoEvent::SettingsFileReady {
        group_id,
        buffer: Box::new(buffer),
        scope,
        path: target_path,
    }
}

fn handle_save_buffers(items: Vec<(BufferId, PathBuf, String)>) -> SettingsIoEvent {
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

impl crate::WorkbenchApp {
    fn ensure_settings_io_worker(&mut self) -> &mut SettingsIoWorker {
        if self.settings_io_worker.is_none() {
            self.settings_io_worker = Some(SettingsIoWorker::spawn(self.make_wake_cb()));
        }
        self.settings_io_worker.as_mut().expect("just initialized")
    }

    /// Enqueues an async settings mutation on the background I/O worker (zero UI-thread I/O).
    pub(crate) fn enqueue_setting_mutation(
        &mut self,
        scope: SettingsScopeTab,
        lang_override: Option<String>,
        key: String,
        value: Option<Value>,
    ) {
        let target_path = self.settings_file_path(scope);
        let user_path = self.settings_file_path(SettingsScopeTab::User);
        let workspace_path = self.settings_file_path(SettingsScopeTab::Workspace);
        let folder_path = self.settings_file_path(SettingsScopeTab::Folder);
        let open_buf_override = target_path
            .as_deref()
            .and_then(|p| self.open_buffer_text_for_path(p));
        let fallback_user_jsonc = self.settings_editor.memory_user_jsonc.clone();
        let fallback_ws_jsonc = if self.multi_root.workspace.is_multi_root_mode() {
            serde_json::to_string_pretty(self.multi_root.workspace.workspace_settings())
                .unwrap_or_else(|_| "{\n}\n".to_owned())
        } else {
            self.settings_editor.memory_workspace_jsonc.clone()
        };
        let fallback_folder_jsonc = self.settings_editor.memory_folder_jsonc.clone();
        let is_multi_root = self.multi_root.workspace.is_multi_root_mode();
        let worker = self.ensure_settings_io_worker();
        worker.send(SettingsIoRequest::MutateSetting {
            scope,
            target_path,
            user_path,
            workspace_path,
            folder_path,
            lang_override,
            key,
            value,
            fallback_user_jsonc,
            fallback_ws_jsonc,
            fallback_folder_jsonc,
            is_multi_root,
            open_buf_override,
        });
    }

    /// Enqueues read-only host VS Code import on the background I/O worker (zero UI-thread I/O).
    pub(crate) fn import_vscode_settings_async(&mut self) {
        let user_path = self.settings_file_path(SettingsScopeTab::User);
        let workspace_path = self.settings_file_path(SettingsScopeTab::Workspace);
        let open_buf_override = user_path
            .as_deref()
            .and_then(|p| self.open_buffer_text_for_path(p));
        let fallback_user_jsonc = self.settings_editor.memory_user_jsonc.clone();
        let fallback_ws_jsonc = self.settings_editor.memory_workspace_jsonc.clone();
        let worker = self.ensure_settings_io_worker();
        worker.send(SettingsIoRequest::ImportVsCode {
            user_path,
            workspace_path,
            fallback_user_jsonc,
            fallback_ws_jsonc,
            open_buf_override,
        });
    }

    /// Enqueues creating/opening target `settings.json` off the UI thread.
    pub(crate) fn open_settings_json_async(&mut self, scope: SettingsScopeTab) {
        self.cancel_preferences_json_request();
        let Some(target_path) = self.settings_file_path(scope) else {
            self.settings_editor.status_banner = Some((
                true,
                match scope {
                    SettingsScopeTab::User => "No user settings.json path configured".to_owned(),
                    SettingsScopeTab::Workspace => "No workspace folder open".to_owned(),
                    SettingsScopeTab::Folder => "No workspace folder selected".to_owned(),
                },
            ));
            return;
        };
        let buffer_id = if scope == SettingsScopeTab::User {
            let modal = self.settings_json_modal();
            if self.open_cached_preferences_json(&target_path, modal).is_some() {
                return;
            }
            self.request_preferences_json(modal)
        } else {
            let id = BufferId(self.next_buffer_id);
            self.next_buffer_id += 1;
            id
        };
        let fallback_jsonc = match scope {
            SettingsScopeTab::User => self.settings_editor.memory_user_jsonc.clone(),
            SettingsScopeTab::Workspace => self.settings_editor.memory_workspace_jsonc.clone(),
            SettingsScopeTab::Folder => self.settings_editor.memory_folder_jsonc.clone(),
        };
        let group_id = self.editor_groups.active_group_id;
        self.ensure_settings_io_worker().send(SettingsIoRequest::OpenSettingsJson {
            group_id,
            buffer_id,
            scope,
            target_path,
            fallback_jsonc,
        });
    }

    /// Enqueues saving dirty open buffers on window blur without blocking `App::ui()`.
    pub(crate) fn enqueue_blur_auto_save(&mut self) {
        let mut items = Vec::new();
        for (&buf_id, entry) in &self.buffers {
            if !entry.buffer.is_dirty() || !self.auto_save_buffer_allowed(buf_id) {
                continue;
            }
            let Some(abs_path) = self.buffer_abs_path(buf_id) else {
                continue;
            };
            items.push((buf_id, abs_path, entry.buffer.rope().to_string()));
        }
        if items.is_empty() {
            return;
        }
        let worker = self.ensure_settings_io_worker();
        worker.send(SettingsIoRequest::SaveBuffers(items));
    }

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
                    if let (Some(path), Some(text)) = (written_path.as_deref(), written_text.as_deref()) {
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
                SettingsIoEvent::SettingsFileReady { group_id, buffer, scope, path } => {
                    if scope == SettingsScopeTab::User {
                        if self.settings_path.as_ref() == Some(&path) && self.finish_preferences_json(&path, *buffer) {
                            self.settings_editor.status_banner = None;
                        }
                        continue;
                    }
                    // A late reply belongs to its initiating group. Never target a replacement.
                    if self.editor_groups.root.find_group(group_id).is_none() {
                        continue;
                    }
                    let tab_path = if scope == SettingsScopeTab::Workspace
                        && let Some(root) = self.workspace_index.as_ref().map(WorkspaceIndex::root)
                        && let Ok(rel) = path.strip_prefix(root)
                    {
                        rel.to_path_buf()
                    } else {
                        path.clone()
                    };
                    let opened = if self.workspace_index.is_some() {
                        let id = self.cache_loaded_document(&tab_path, *buffer);
                        if group_id == self.editor_groups.active_group_id {
                            self.open_file(&tab_path, false)
                        } else {
                            self.show_loaded_document_in_group(&tab_path, id, false, false, group_id)
                        }
                    } else {
                        self.show_external_settings_buffer(&path, *buffer, group_id, false)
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

#[cfg(test)]
mod tests;
