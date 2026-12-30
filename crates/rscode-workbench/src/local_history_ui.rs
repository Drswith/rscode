//! `Local History` UI state, background snapshot triggers, `TIMELINE` row context menu,
//! dual-pane Diff comparison (`Compare with File` / `Compare with Previous`), Restore, Delete,
//! and `QuickInputMode::LocalHistoryPicker` (`ADR-0007` Decision D / `DRS-339`).

use std::path::{Path, PathBuf};

use cpui::{CursorIcon, Style, Ui};
use rscode_core::BufferId;
use rscode_theme::{VsCodeIconTheme, WorkbenchColors};
use rscode_workspace::{
    LocalHistoryConfig, LocalHistoryEntry, LocalHistoryEvent, LocalHistoryWorker,
    default_local_history_root, format_history_timestamp,
};

use crate::editor_groups::EditorGroup;
use crate::quick_input::{QuickInputAction, QuickInputItem, QuickInputMode};
use crate::vsc_ui::vsc_context_menu;
use crate::{WorkbenchApp, WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Action emitted by rendering a `Local History` row inside the `TIMELINE` pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalHistoryRowAction {
    /// No action this frame.
    None,
    /// Open dual-pane Diff comparing snapshot `idx` against the live working tree.
    CompareWithFile(usize),
    /// Open dual-pane Diff comparing snapshot `idx` against the immediately older snapshot.
    CompareWithPrevious(usize),
    /// Restore snapshot `idx` into the active buffer and disk.
    RestoreContents(usize),
    /// Delete snapshot `idx` from disk.
    DeleteEntry(usize),
}

/// Non-blocking `Local History` state embedded inside [`crate::TimelineViewState`].
pub struct LocalHistoryUiState {
    history_root: PathBuf,
    config: LocalHistoryConfig,
    active_target: Option<PathBuf>,
    current_req_id: u64,
    entries: Vec<LocalHistoryEntry>,
    error: Option<String>,
    worker: LocalHistoryWorker,
}

impl Default for LocalHistoryUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalHistoryUiState {
    /// Creates default `LocalHistoryUiState` pointing at the OS-standard `User/History` directory.
    #[must_use]
    pub fn new() -> Self {
        Self {
            history_root: default_local_history_root(),
            config: LocalHistoryConfig::default(),
            active_target: None,
            current_req_id: 0,
            entries: Vec::new(),
            error: None,
            worker: LocalHistoryWorker::new(),
        }
    }

    /// Overrides the `User/History` root directory (for deterministic headless tests).
    pub fn set_history_root(&mut self, root: PathBuf) {
        self.history_root = root;
        self.active_target = None;
    }

    /// Returns the active `User/History` root directory.
    #[must_use]
    pub fn history_root(&self) -> &Path {
        &self.history_root
    }

    /// Updates cached `LocalHistoryConfig` from `ResolvedSettings`.
    pub fn set_config(&mut self, config: LocalHistoryConfig) {
        self.config = config;
    }

    /// Returns the active [`LocalHistoryConfig`].
    #[must_use]
    pub fn config(&self) -> &LocalHistoryConfig {
        &self.config
    }

    /// Returns cached newest-first snapshot entries without blocking or allocating.
    #[must_use]
    pub fn entries(&self) -> &[LocalHistoryEntry] {
        &self.entries
    }

    /// Returns the last error reported by the background `Local History` worker, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn matches_resource(&self, root: &Path, rel: &Path) -> bool {
        self.active_target.as_deref().and_then(|target| target.strip_prefix(root).ok()) == Some(rel)
    }

    /// Triggers a background list refresh when `target_path` changed or `force == true`.
    pub fn ensure_entries(
        &mut self,
        target_path: &Path,
        force: bool,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        if !force && self.active_target.as_deref() == Some(target_path) {
            return;
        }
        if self.active_target.as_deref() != Some(target_path) {
            self.entries.clear();
        }
        self.active_target = Some(target_path.to_path_buf());
        self.current_req_id =
            self.worker
                .spawn_list(self.history_root.clone(), target_path.to_path_buf(), wake);
    }

    /// Spawns a background save snapshot.
    pub fn spawn_save(
        &self,
        target_path: PathBuf,
        bytes: Vec<u8>,
        source: Option<String>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        self.worker.spawn_record_save(
            self.history_root.clone(),
            target_path,
            bytes,
            self.config.clone(),
            source,
            wake,
        );
    }

    /// Spawns a background rename migration preserving history across moves.
    pub fn spawn_rename(
        &self,
        old_path: PathBuf,
        new_path: PathBuf,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        self.worker
            .spawn_record_rename(self.history_root.clone(), old_path, new_path, wake);
    }

    /// Spawns loading snapshot `idx` for diff or restore.
    pub fn spawn_load(
        &self,
        idx: usize,
        compare_with_previous: bool,
        restore: bool,
        wake: Box<dyn Fn() + Send + Sync>,
    ) {
        let (Some(target), Some(entry)) = (
            self.active_target.clone(),
            self.entries.get(idx).cloned(),
        ) else {
            return;
        };
        let previous = if compare_with_previous {
            self.entries.get(idx + 1).cloned()
        } else {
            None
        };
        self.worker.spawn_load_entry(
            self.history_root.clone(),
            target,
            entry,
            previous,
            restore,
            wake,
        );
    }

    /// Spawns deleting snapshot `idx`.
    pub fn spawn_delete(&self, idx: usize, wake: Box<dyn Fn() + Send + Sync>) {
        let (Some(target), Some(entry)) = (
            self.active_target.clone(),
            self.entries.get(idx).cloned(),
        ) else {
            return;
        };
        self.worker
            .spawn_delete_entry(self.history_root.clone(), target, entry.id, wake);
    }

    /// Non-blocking drain of completed `Local History` events.
    pub fn drain_events(&mut self, out: &mut Vec<LocalHistoryEvent>) {
        let mut raw = Vec::new();
        self.worker.drain_events(&mut raw);
        out.clear();
        for evt in raw {
            match evt {
                LocalHistoryEvent::Entries {
                    request_id,
                    entries,
                    error,
                    ..
                } => {
                    if request_id == self.current_req_id {
                        self.entries = entries;
                        self.error = error;
                    }
                }
                LocalHistoryEvent::Mutated {
                    target_path,
                    error,
                } => {
                    if let Some(err) = error {
                        self.error = Some(err);
                    }
                    if self.active_target.is_none()
                        || self.active_target.as_deref() == Some(target_path.as_path())
                    {
                        out.push(LocalHistoryEvent::Mutated {
                            target_path,
                            error: None,
                        });
                    }
                }
                LocalHistoryEvent::SnapshotBytes { .. } => out.push(evt),
            }
        }
    }
}

/// Renders the `Local History` section rows inside the `TIMELINE` pane.
pub fn render_local_history_rows(
    ui: &mut Ui<'_>,
    entries: &[LocalHistoryEntry],
    colors: &WorkbenchColors,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> LocalHistoryRowAction {
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let accent = to_cpui_color(colors.editor_warning_fg);

    let mut action = LocalHistoryRowAction::None;
    for (idx, entry) in entries.iter().enumerate() {
        let label = entry.source.as_deref().unwrap_or("File Saved");
        let age = format_history_timestamp(entry.timestamp);
        let (_, resp) = ui.key(idx as u64 + 80_000, |ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .h(22.0)
                    .px(10)
                    .gap(6)
                    .items_center()
                    .justify_between()
                    .overflow_hidden(),
            )
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                ui.row().gap(5).items_center().children(|ui| {
                    render_codicon(ui, icons, font_kinds, "history", "↺", 12.0, accent);
                    ui.text(label).text_size(12).truncate().text_color(fg);
                });
                ui.text(age.as_str()).text_size(10).text_color(muted);
            })
        });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if resp.clicked() {
            action = LocalHistoryRowAction::CompareWithFile(idx);
        }
        let has_prev = idx + 1 < entries.len();
        let mut routes: Vec<(usize, LocalHistoryRowAction)> = Vec::new();
        let chosen = vsc_context_menu(ui, &resp, |menu| {
            routes.push((
                menu.item("Compare with File").id(),
                LocalHistoryRowAction::CompareWithFile(idx),
            ));
            let prev_id = menu
                .item("Compare with Previous")
                .disabled(!has_prev)
                .id();
            if has_prev {
                routes.push((prev_id, LocalHistoryRowAction::CompareWithPrevious(idx)));
            }
            menu.separator();
            routes.push((
                menu.item("Restore Contents").id(),
                LocalHistoryRowAction::RestoreContents(idx),
            ));
            menu.separator();
            routes.push((
                menu.item("Delete").danger().id(),
                LocalHistoryRowAction::DeleteEntry(idx),
            ));
        });
        if let Some(target_id) = chosen
            && let Some((_, act)) = routes.into_iter().find(|(id, _)| *id == target_id)
        {
            action = act;
        }
    }
    action
}

/// Builds candidate items for `QuickInputMode::LocalHistoryPicker`.
#[must_use]
pub fn local_history_picker_items(app: &WorkbenchApp, needle_lower: &str) -> Vec<QuickInputItem> {
    let entries = app.timeline_state.local_history().entries();
    if entries.is_empty() {
        return vec![QuickInputItem::new(
            "No local history entries for active file",
            "Save the file to create a snapshot",
            "",
            QuickInputAction::CloseRemoteOrNoop,
        )];
    }
    entries
        .iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let label = entry.source.as_deref().unwrap_or("File Saved");
            let age = format_history_timestamp(entry.timestamp);
            if !needle_lower.is_empty()
                && !label.to_ascii_lowercase().contains(needle_lower)
                && !entry.id.to_ascii_lowercase().contains(needle_lower)
                && !age.to_ascii_lowercase().contains(needle_lower)
            {
                return None;
            }
            Some(QuickInputItem::new(
                format!("{label} ({age})"),
                entry.id.clone(),
                "Restore",
                QuickInputAction::RestoreLocalHistory(idx),
            ))
        })
        .collect()
}

impl WorkbenchApp {
    /// Overrides the `User/History` directory used by `Local History` (for deterministic tests).
    pub fn set_local_history_root_for_test(&mut self, root: PathBuf) {
        self.timeline_state.local_history_mut().set_history_root(root);
    }

    /// Resolves the canonical filesystem path used as the `Local History` resource key for `buf_id`.
    #[must_use]
    pub fn local_history_target_path(&self, buf_id: BufferId) -> Option<PathBuf> {
        let entry = self.buffers.get(&buf_id)?;
        let raw = entry.buffer.path()?;
        if raw.is_absolute() {
            Some(raw.to_path_buf())
        } else {
            self.workspace_index.as_ref().map(|i| i.root().join(raw))
        }
    }

    /// Resolves the canonical `Local History` resource key for the active editor tab.
    #[must_use]
    pub fn active_local_history_target(&self) -> Option<PathBuf> {
        let rel = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.as_path())?;
        if rel.is_absolute() {
            Some(rel.to_path_buf())
        } else {
            self.workspace_index.as_ref().map(|i| i.root().join(rel))
        }
    }

    /// Spawns a background `Local History` snapshot immediately after saving `buf_id`.
    pub(crate) fn record_local_history_after_save(&mut self, buf_id: BufferId) {
        let Some(target_path) = self.local_history_target_path(buf_id) else {
            return;
        };
        let Some(bytes) = self
            .buffers
            .get(&buf_id)
            .map(|e| e.buffer.rope().to_string().into_bytes())
        else {
            return;
        };
        let wake = self.make_wake_cb();
        self.timeline_state
            .local_history()
            .spawn_save(target_path, bytes, Some("File Saved".to_owned()), wake);
    }

    /// Spawns background `Local History` migration when an Explorer file is renamed or moved.
    pub(crate) fn record_local_history_on_rename(&mut self, old_abs: PathBuf, new_abs: PathBuf) {
        let wake = self.make_wake_cb();
        self.timeline_state
            .local_history()
            .spawn_rename(old_abs, new_abs, wake);
    }

    /// Opens the `Local History: Find Entry to Restore` Quick Input picker.
    pub fn open_local_history_picker(&mut self) {
        if let Some(target) = self.active_local_history_target() {
            let wake = self.make_wake_cb();
            self.timeline_state
                .local_history_mut()
                .ensure_entries(&target, true, wake);
        }
        self.open_quick_input(QuickInputMode::LocalHistoryPicker, String::new());
    }

    /// Applies completed `Local History` worker events (refreshes, diff tabs, restores).
    pub(crate) fn poll_local_history_updates(&mut self) {
        let mut events = Vec::new();
        self.timeline_state
            .local_history_mut()
            .drain_events(&mut events);
        for evt in events {
            match evt {
                LocalHistoryEvent::Mutated { target_path, .. } => {
                    let wake = self.make_wake_cb();
                    self.timeline_state
                        .local_history_mut()
                        .ensure_entries(&target_path, true, wake);
                }
                LocalHistoryEvent::SnapshotBytes {
                    target_path,
                    entry_id,
                    source,
                    timestamp,
                    previous_bytes,
                    bytes,
                    restore,
                    previous_label,
                    error,
                } => {
                    if let Some(err) = error {
                        self.last_settings_error = Some(err);
                        continue;
                    }
                    if restore {
                        self.restore_local_history_bytes(&target_path, &bytes);
                    } else {
                        let label = source
                            .unwrap_or_else(|| format_history_timestamp(timestamp));
                        self.open_local_history_diff_tab(
                            &target_path,
                            &entry_id,
                            &label,
                            &bytes,
                            previous_bytes.as_deref(),
                            previous_label.as_deref(),
                        );
                    }
                }
                LocalHistoryEvent::Entries { .. } => {}
            }
        }
    }

    /// Opens a pure-CPU dual-pane Diff tab comparing a `Local History` snapshot against either
    /// the live working tree (`previous_bytes == None`) or the previous snapshot.
    pub fn open_local_history_diff_tab(
        &mut self,
        target_path: &Path,
        entry_id: &str,
        label: &str,
        snapshot_bytes: &[u8],
        previous_bytes: Option<&[u8]>,
        previous_label: Option<&str>,
    ) -> Option<u64> {
        let rel_path = self
            .workspace_index
            .as_ref()
            .and_then(|i| target_path.strip_prefix(i.root()).ok())
            .map_or_else(|| target_path.to_path_buf(), Path::to_path_buf);

        let (left_rope, right_rope, left_label, right_label, right_ver) =
            if let Some(prev) = previous_bytes {
                let l = String::from_utf8_lossy(prev).replace("\r\n", "\n");
                let r = String::from_utf8_lossy(snapshot_bytes).replace("\r\n", "\n");
                (
                    ropey::Rope::from_str(&l),
                    ropey::Rope::from_str(&r),
                    previous_label.unwrap_or("Previous").to_owned(),
                    label.to_owned(),
                    1_u64,
                )
            } else {
                let l = String::from_utf8_lossy(snapshot_bytes).replace("\r\n", "\n");
                let (r_rope, r_ver) = self
                    .path_to_buffer
                    .get(&rel_path)
                    .or_else(|| self.path_to_buffer.get(target_path))
                    .and_then(|id| self.buffers.get(id))
                    .map(|e| (e.buffer.rope().clone(), e.buffer.version()))
                    .unwrap_or_else(|| {
                        let disk = std::fs::read_to_string(target_path).unwrap_or_default();
                        (ropey::Rope::from_str(&disk), 1)
                    });
                (
                    ropey::Rope::from_str(&l),
                    r_rope,
                    format!("{label} ({entry_id})"),
                    "Working Tree".to_owned(),
                    r_ver,
                )
            };

        let diff_id = self.next_diff_id;
        self.next_diff_id += 1;
        let mut state = crate::DiffTabState::new(
            diff_id,
            rel_path.clone(),
            crate::DiffSource::Timeline,
            left_label.clone(),
            right_label.clone(),
            left_rope,
            Some(right_rope.clone()),
            Some(&right_rope),
        );
        state.recompute_if_needed(Some(&right_rope), right_ver);
        self.diff_tabs.insert(diff_id, state);
        let file_name = rel_path.file_name().and_then(|n| n.to_str()).unwrap_or("diff");
        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = crate::EditorTab {
            id: tab_id,
            title: format!("{file_name} (History)"),
            rel_path: rel_path.clone(),
            language: rscode_syntax::LanguageId::from_path(&rel_path),
            kind: crate::TabKind::Diff { diff_id },
            is_preview: true,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: rscode_core::LineEnding::Lf,
            breadcrumbs: vec![
                rel_path.to_string_lossy().into_owned(),
                format!("{left_label} ↔ {right_label}"),
            ],
        };
        self.tab_views.entry(tab_id).or_default();
        if let Some(group) = self.editor_groups.active_grid_group_mut() {
            group.open_or_focus(tab, true);
        }
        self.prune_unreferenced_diff_tabs();
        self.terminal_focused = false;
        self.editor_focused = false;
        self.diff_focused = true;
        self.focus_diff_pending = true;
        Some(diff_id)
    }

    /// Restores snapshot `bytes` into the matching open buffer (marking dirty/saved) and disk.
    pub fn restore_local_history_bytes(&mut self, target_path: &Path, bytes: &[u8]) -> bool {
        let text = String::from_utf8_lossy(bytes).into_owned();
        let rel_path = self
            .workspace_index
            .as_ref()
            .and_then(|i| target_path.strip_prefix(i.root()).ok())
            .map_or_else(|| target_path.to_path_buf(), Path::to_path_buf);

        if let Some(&buf_id) = self
            .path_to_buffer
            .get(&rel_path)
            .or_else(|| self.path_to_buffer.get(target_path))
            && let Some(entry) = self.buffers.get_mut(&buf_id)
        {
            let end = entry.buffer.rope().len_chars();
            entry.buffer.apply_edit(rscode_core::EditCommand::ReplaceRanges {
                edits: vec![(0..end, text)],
            });
            let saved = entry.buffer.save_atomic(Some(target_path));
            if let Err(err) = saved {
                self.last_settings_error = Some(err.to_string());
                return false;
            }
            entry.external_conflict = None;
            entry.refresh_gutter_diff();
            self.set_dirty_for_path(&rel_path, false);
            self.sync_active_metadata();
            return true;
        }
        if let Err(err) = std::fs::write(target_path, bytes) {
            self.last_settings_error = Some(err.to_string());
            return false;
        }
        true
    }
}
