//! Multi-file `F2` Rename Preview modal, selective per-file checkboxes, line-by-line
//! before/after diff preview, and single-step atomic batch rollback (`M6-AC1`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use cpui::{CursorIcon, Key, Place, Style, Ui};
use rscode_core::{BufferId, LineEnding, TextBuffer};
use rscode_lsp::{PositionEncoding, apply_lsp_text_edits, uri_to_path};
use rscode_syntax::LanguageId;
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};

use crate::{BufferEntry, WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Single changed line preview shown inside the right pane of the Rename Preview modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameLineDiff {
    /// 1-based line number in the target file.
    pub line_1: u32,
    /// Original line content before the rename edit.
    pub before: String,
    /// Proposed line content after applying edits on this file.
    pub after: String,
}

/// Preview entry for one file affected by a multi-file rename operation.
#[derive(Clone, Debug)]
pub struct RenameFilePreview {
    /// Workspace-relative display path.
    pub rel_path: PathBuf,
    /// Canonical absolute path on disk.
    pub abs_path: PathBuf,
    /// Display string (`src/foo.rs`).
    pub display_path: String,
    /// Whether this file is included in the apply batch.
    pub checked: bool,
    /// Whether this file is currently open in an editor buffer.
    pub is_open: bool,
    /// Raw LSP text edits targeting this file.
    pub edits: Vec<lsp_types::TextEdit>,
    /// Line-by-line before/after diff previews.
    pub line_diffs: Vec<RenameLineDiff>,
}

/// Single-file undo snapshot captured before applying a rename batch.
#[derive(Clone, Debug)]
pub enum RenameRollbackEntry {
    /// Open buffer mutated via `apply_lsp_text_edits` (undone atomically via `buffer.undo()`).
    OpenBuffer {
        /// Identifier of the modified buffer.
        buffer_id: BufferId,
        /// Workspace-relative path for dirty state sync.
        rel_path: PathBuf,
        /// Whether the buffer was dirty *before* the rename edit.
        was_dirty: bool,
        /// Exact original UTF-8 text (safety fallback if undo stack diverged).
        original_text: String,
        /// Exact original line ending.
        original_line_ending: LineEnding,
    },
    /// Closed file on disk whose raw bytes (encoding/BOM/CRLF) are restored verbatim.
    ClosedFile {
        /// Canonical absolute path on disk.
        abs_path: PathBuf,
        /// Exact raw file bytes prior to the rename edit.
        original_bytes: Vec<u8>,
    },
}

/// Atomic single-step rollback record covering all files modified by one rename preview apply.
#[derive(Clone, Debug, Default)]
pub struct RenameRollbackBatch {
    /// Human-readable label (e.g. `"Rename to widget_v2"`).
    pub label: String,
    /// Snapshot of every file mutated by the batch.
    pub entries: Vec<RenameRollbackEntry>,
}

/// Action emitted by the dual-pane Rename Preview modal during `App::ui()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenamePreviewAction {
    /// No user action this frame.
    None,
    /// Apply all checked file edits atomically.
    Apply,
    /// Cancel and discard the rename preview without modifying any file.
    Cancel,
}

/// State backing the dual-pane multi-file Rename Preview modal (`M6-AC1`).
#[derive(Clone, Debug, Default)]
pub struct RenamePreviewState {
    /// Whether the preview modal is visible.
    pub open: bool,
    /// Replacement identifier text.
    pub new_name: String,
    /// Per-file preview entries with checkbox flags.
    pub files: Vec<RenameFilePreview>,
    /// Index into `files` shown in the right-hand diff preview pane.
    pub selected_file: usize,
    /// Undo/rollback stack for previously applied multi-file rename batches.
    pub rollback_stack: Vec<RenameRollbackBatch>,
}

impl RenamePreviewState {
    /// Populates the preview modal from an LSP `WorkspaceEdit`, respecting workspace boundaries.
    pub fn open_from_workspace_edit(
        &mut self,
        new_name: String,
        edit: &lsp_types::WorkspaceEdit,
        workspace_root: Option<&Path>,
        buffers: &HashMap<BufferId, BufferEntry>,
        path_to_buffer: &HashMap<PathBuf, BufferId>,
        encoding_for: impl Fn(LanguageId) -> PositionEncoding,
    ) {
        let grouped = collect_workspace_edit_groups(edit);
        let canon_root = workspace_root.and_then(|r| r.canonicalize().ok());
        let mut files = Vec::new();

        for (uri, edits) in grouped {
            if edits.is_empty() {
                continue;
            }
            let Some(abs_path) = uri_to_path(&uri) else {
                continue;
            };
            let Ok(canon_target) = abs_path.canonicalize() else {
                continue;
            };
            let rel_path = match &canon_root {
                Some(root) => match canon_target.strip_prefix(root) {
                    Ok(rel) => rel.to_path_buf(),
                    Err(_) => continue,
                },
                None => continue,
            };
            let lang = LanguageId::from_path(&canon_target);
            let enc = encoding_for(lang);
            let is_open = path_to_buffer.contains_key(&rel_path);
            let before_text = if let Some(&buf_id) = path_to_buffer.get(&rel_path)
                && let Some(entry) = buffers.get(&buf_id)
            {
                entry.buffer.text()
            } else if let Ok(bytes) = fs::read(&canon_target) {
                let tmp = TextBuffer::from_bytes_auto_detect(
                    BufferId(u64::MAX),
                    Some(canon_target.clone()),
                    &bytes,
                );
                tmp.text()
            } else {
                continue;
            };

            let mut after_buf = TextBuffer::from_str(BufferId(u64::MAX), &before_text);
            let _ = apply_lsp_text_edits(&mut after_buf, &edits, enc);
            let after_text = after_buf.text();
            let line_diffs = compute_line_diffs(&before_text, &after_text);
            let display_path = rel_path.to_string_lossy().replace('\\', "/");

            files.push(RenameFilePreview {
                rel_path,
                abs_path: canon_target,
                display_path,
                checked: true,
                is_open,
                edits,
                line_diffs,
            });
        }

        files.sort_by(|a, b| a.display_path.cmp(&b.display_path));
        self.new_name = new_name;
        self.files = files;
        self.selected_file = 0;
        self.open = !self.files.is_empty();
    }

    /// Returns the number of files currently checked for application.
    #[must_use]
    pub fn checked_count(&self) -> usize {
        self.files.iter().filter(|f| f.checked).count()
    }

    /// Dismisses the modal without modifying any files.
    pub fn close(&mut self) {
        self.open = false;
        self.new_name.clear();
        self.files.clear();
        self.selected_file = 0;
    }

    /// Toggles the checkbox on file `idx`.
    pub fn toggle_file(&mut self, idx: usize) {
        if let Some(f) = self.files.get_mut(idx) {
            f.checked = !f.checked;
        }
    }
}

/// Applies all checked files in `preview`, returning a [`RenameRollbackBatch`] for atomic undo.
pub fn apply_rename_preview(
    preview: &RenamePreviewState,
    buffers: &mut HashMap<BufferId, BufferEntry>,
    path_to_buffer: &HashMap<PathBuf, BufferId>,
    encoding_for: impl Fn(LanguageId) -> PositionEncoding,
) -> (RenameRollbackBatch, Vec<(BufferId, rscode_core::EditDelta)>, Vec<PathBuf>) {
    let mut batch = RenameRollbackBatch {
        label: format!("Rename to {}", preview.new_name),
        entries: Vec::new(),
    };
    let mut buffer_deltas = Vec::new();
    let mut dirty_paths = Vec::new();

    for file in &preview.files {
        if !file.checked || file.edits.is_empty() {
            continue;
        }
        let lang = LanguageId::from_path(&file.abs_path);
        let enc = encoding_for(lang);

        if let Some(&buf_id) = path_to_buffer.get(&file.rel_path)
            && let Some(entry) = buffers.get_mut(&buf_id)
        {
            let was_dirty = entry.buffer.is_dirty();
            let original_text = entry.buffer.text();
            let original_line_ending = entry.buffer.line_ending();
            if let Some(delta) = apply_lsp_text_edits(&mut entry.buffer, &file.edits, enc)
                && delta.changed
            {
                entry.refresh_gutter_diff();
                batch.entries.push(RenameRollbackEntry::OpenBuffer {
                    buffer_id: buf_id,
                    rel_path: file.rel_path.clone(),
                    was_dirty,
                    original_text,
                    original_line_ending,
                });
                buffer_deltas.push((buf_id, delta));
                dirty_paths.push(file.rel_path.clone());
            }
        } else if let Ok(original_bytes) = fs::read(&file.abs_path) {
            let mut temp = TextBuffer::from_bytes_auto_detect(
                BufferId(u64::MAX),
                Some(file.abs_path.clone()),
                &original_bytes,
            );
            if let Some(delta) = apply_lsp_text_edits(&mut temp, &file.edits, enc)
                && delta.changed
                && temp.save_atomic(Some(&file.abs_path)).is_ok()
            {
                batch.entries.push(RenameRollbackEntry::ClosedFile {
                    abs_path: file.abs_path.clone(),
                    original_bytes,
                });
            }
        }
    }

    (batch, buffer_deltas, dirty_paths)
}

/// Buffer edit deltas and dirty-flag updates produced by [`rollback_rename_batch`].
pub type RollbackOutcome = (Vec<(BufferId, rscode_core::EditDelta)>, Vec<(PathBuf, bool)>);

/// Atomically rolls back every open buffer and closed disk file recorded in `batch`.
///
/// Closed files are restored from their exact original raw bytes via temp-sibling + rename,
/// guaranteeing zero encoding, BOM, or CRLF/LF drift.
pub fn rollback_rename_batch(
    batch: &RenameRollbackBatch,
    buffers: &mut HashMap<BufferId, BufferEntry>,
) -> RollbackOutcome {
    let mut deltas = Vec::new();
    let mut dirty_updates = Vec::new();

    for entry in batch.entries.iter().rev() {
        match entry {
            RenameRollbackEntry::OpenBuffer {
                buffer_id,
                rel_path,
                was_dirty,
                original_text,
                original_line_ending,
            } => {
                if let Some(buf_entry) = buffers.get_mut(buffer_id) {
                    if let Some(delta) = buf_entry.buffer.undo()
                        && buf_entry.buffer.text() == *original_text
                    {
                        buf_entry.buffer.set_line_ending(*original_line_ending);
                        buf_entry.refresh_gutter_diff();
                        deltas.push((*buffer_id, delta));
                        dirty_updates.push((rel_path.clone(), *was_dirty));
                        continue;
                    }
                    // Fallback exact replacement if undo stack had been altered.
                    let len = buf_entry.buffer.rope().len_chars();
                    let delta = buf_entry.buffer.apply_edit(rscode_core::EditCommand::ReplaceRanges {
                        edits: vec![(0..len, original_text.clone())],
                    });
                    buf_entry.buffer.set_line_ending(*original_line_ending);
                    if !*was_dirty {
                        buf_entry.buffer.mark_saved();
                    }
                    buf_entry.refresh_gutter_diff();
                    deltas.push((*buffer_id, delta));
                    dirty_updates.push((rel_path.clone(), *was_dirty));
                }
            }
            RenameRollbackEntry::ClosedFile {
                abs_path,
                original_bytes,
            } => {
                let _ = write_bytes_atomic(abs_path, original_bytes);
            }
        }
    }

    (deltas, dirty_updates)
}

fn write_bytes_atomic(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "tmp".to_owned());
    let tmp_path = parent.join(format!(".{file_name}.rscode-rollback-{}", std::process::id()));
    fs::write(&tmp_path, bytes)?;
    fs::rename(&tmp_path, target)
}

fn collect_workspace_edit_groups(
    edit: &lsp_types::WorkspaceEdit,
) -> Vec<(lsp_types::Uri, Vec<lsp_types::TextEdit>)> {
    let mut grouped = Vec::new();
    if let Some(doc_changes) = &edit.document_changes {
        match doc_changes {
            lsp_types::DocumentChanges::Edits(list) => {
                for doc_edit in list {
                    let edits = doc_edit
                        .edits
                        .iter()
                        .map(|e| match e {
                            lsp_types::OneOf::Left(te) => te.clone(),
                            lsp_types::OneOf::Right(ate) => ate.text_edit.clone(),
                        })
                        .collect();
                    grouped.push((doc_edit.text_document.uri.clone(), edits));
                }
            }
            lsp_types::DocumentChanges::Operations(ops) => {
                for op in ops {
                    if let lsp_types::DocumentChangeOperation::Edit(doc_edit) = op {
                        let edits = doc_edit
                            .edits
                            .iter()
                            .map(|e| match e {
                                lsp_types::OneOf::Left(te) => te.clone(),
                                lsp_types::OneOf::Right(ate) => ate.text_edit.clone(),
                            })
                            .collect();
                        grouped.push((doc_edit.text_document.uri.clone(), edits));
                    }
                }
            }
        }
    } else if let Some(changes) = &edit.changes {
        for (uri, edits) in changes {
            grouped.push((uri.clone(), edits.clone()));
        }
    }
    grouped
}

/// Applies an LSP [`lsp_types::WorkspaceEdit`] directly across open buffers and closed disk files.
pub(crate) fn apply_workspace_edit_direct(
    app: &mut crate::WorkbenchApp,
    edit: &lsp_types::WorkspaceEdit,
) {
    let grouped = collect_workspace_edit_groups(edit);
    let canon_root = app
        .workspace_index
        .as_ref()
        .and_then(|i| i.root().canonicalize().ok());
    for (uri, edits) in grouped {
        if edits.is_empty() {
            continue;
        }
        let Some(abs_path) = uri_to_path(&uri) else {
            continue;
        };
        let Ok(canon_target) = abs_path.canonicalize() else {
            continue;
        };
        let rel_path = match &canon_root {
            Some(root) => match canon_target.strip_prefix(root) {
                Ok(rel) => rel.to_path_buf(),
                Err(_) => continue,
            },
            None => continue,
        };
        if let Some(&buf_id) = app.path_to_buffer.get(&rel_path) {
            let _ = app.apply_lsp_edits_to_buffer(buf_id, &edits);
        } else if let Ok(bytes) = fs::read(&canon_target) {
            let lang = LanguageId::from_path(&canon_target);
            let enc = app
                .lsp_supervisor
                .as_ref()
                .map_or(PositionEncoding::Utf16, |s| s.position_encoding(lang));
            let mut temp = TextBuffer::from_bytes_auto_detect(
                BufferId(u64::MAX),
                Some(canon_target.clone()),
                &bytes,
            );
            if let Some(delta) = apply_lsp_text_edits(&mut temp, &edits, enc)
                && delta.changed
            {
                let _ = temp.save_atomic(Some(&canon_target));
            }
        }
    }
}

fn compute_line_diffs(before: &str, after: &str) -> Vec<RenameLineDiff> {
    let b_lines: Vec<&str> = before.lines().collect();
    let a_lines: Vec<&str> = after.lines().collect();
    let max_len = b_lines.len().max(a_lines.len());
    let mut diffs = Vec::new();
    for i in 0..max_len {
        let bl = b_lines.get(i).copied().unwrap_or("");
        let al = a_lines.get(i).copied().unwrap_or("");
        if bl != al {
            diffs.push(RenameLineDiff {
                line_1: (i as u32) + 1,
                before: bl.to_owned(),
                after: al.to_owned(),
            });
        }
    }
    diffs
}

/// Renders the dual-pane Rename Preview modal with per-file checkboxes and line diff view.
pub fn render_rename_preview_modal(
    ui: &mut Ui<'_>,
    state: &mut RenamePreviewState,
    window_size: (f32, f32),
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> RenamePreviewAction {
    if !state.open {
        return RenamePreviewAction::None;
    }

    if ui.take_key(Key::Escape) {
        return RenamePreviewAction::Cancel;
    }
    if ui.take_key(Key::Enter) {
        return RenamePreviewAction::Apply;
    }

    let colors = &theme.colors;
    let bg = to_cpui_color(colors.quick_input_bg);
    let fg = to_cpui_color(colors.quick_input_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let border = to_cpui_color(colors.side_bar_border);
    let sel_bg = to_cpui_color(colors.quick_input_list_focus_bg);
    let sel_fg = to_cpui_color(colors.quick_input_list_focus_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let del_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0xFF000028)
    } else {
        Rgba8::rgba(0xFF000018)
    });
    let add_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0x9BB95528)
    } else {
        Rgba8::rgba(0x9BB95522)
    });

    let modal_w = 780.0_f32.min((window_size.0 - 48.0).max(400.0));
    let modal_h = 420.0_f32.min((window_size.1 - 80.0).max(240.0));
    let x = ((window_size.0 - modal_w) * 0.5).max(16.0);
    let y = ((window_size.1 - modal_h) * 0.42).max(40.0);

    let mut action = RenamePreviewAction::None;
    let checked_count = state.checked_count();
    let total_files = state.files.len();

    ui.overlay(Place::At(x, y))
        .size(modal_w, modal_h)
        .bg(bg)
        .border(1, border)
        .rounded(6)
        .shadow(crate::vsc_ui::SHADOW_LG_BLUR, crate::vsc_ui::SHADOW_LG_OFFSET, crate::vsc_ui::vsc_widget_shadow())
        .p(10)
        .gap(8)
        .children(|ui| {
            // Header
            ui.row()
                .w_fill()
                .h(26)
                .items_center()
                .justify_between()
                .children(|ui| {
                    ui.text(format_args!(
                        "Rename Preview -> '{}' ({checked_count}/{total_files} files)",
                        state.new_name
                    ))
                    .text_sm()
                    .font_semibold()
                    .truncate()
                    .w_fill()
                    .text_color(fg);
                    ui.row().gap(6).items_center().children(|ui| {
                        use crate::vsc_ui::{VscButton, VscButtonKind};
                        if VscButton::show(ui, "Cancel", VscButtonKind::Secondary, true).clicked() {
                            action = RenamePreviewAction::Cancel;
                        }
                        if VscButton::show(ui, "Apply", VscButtonKind::Primary, true).clicked() {
                            action = RenamePreviewAction::Apply;
                        }
                    });
                });

            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});

            // Dual pane body
            ui.container(Style::row().fill().gap(8).overflow_hidden())
                .children(|ui| {
                    // Left pane: file checkboxes
                    ui.container(
                        Style::column()
                            .w(260)
                            .h_fill()
                            .border(1, border)
                            .rounded(4)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                            ui.column().w_fill().py(2).children(|ui| {
                                for idx in 0..state.files.len() {
                                    let is_sel = idx == state.selected_file;
                                    let checked = state.files[idx].checked;
                                    let display_path = state.files[idx].display_path.clone();
                                    let edit_count = state.files[idx].edits.len();
                                    let row_fg = if is_sel { sel_fg } else { fg };
                                    let row_muted = if is_sel { sel_fg.alpha(0.8) } else { muted };
                                    let (_, resp) = ui.key(idx as u64, |ui| {
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .h(24)
                                                .px(6)
                                                .gap(6)
                                                .items_center()
                                                .justify_between()
                                                .overflow_hidden()
                                                .bg(if is_sel { sel_bg } else { transparent() }),
                                        )
                                        .hover(|s| if is_sel { s } else { s.bg(hover_bg) })
                                        .children_with_response(|ui| {
                                            let (_, cb_resp) = ui
                                                .container(Style::row().size(16, 16).center())
                                                .children_with_response(|ui| {
                                                    render_codicon(
                                                        ui,
                                                        icons,
                                                        font_kinds,
                                                        if checked { "check" } else { "circle-large-outline" },
                                                        if checked { "☑" } else { "☐" },
                                                        12.0,
                                                        row_fg,
                                                    );
                                                });
                                            if cb_resp.clicked() {
                                                state.toggle_file(idx);
                                            }
                                            ui.text(display_path.as_str())
                                                .text_size(12)
                                                .truncate()
                                                .w_fill()
                                                .text_color(row_fg);
                                            ui.text(format_args!("{edit_count}"))
                                                .text_size(11)
                                                .text_color(row_muted);
                                        })
                                    });
                                    if resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if resp.clicked() {
                                        state.selected_file = idx;
                                    }
                                }
                            });
                        });
                    });

                    // Right pane: before/after line diff preview
                    ui.container(
                        Style::column()
                            .fill()
                            .border(1, border)
                            .rounded(4)
                            .p(6)
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        let Some(file) = state.files.get(state.selected_file) else {
                            ui.text("Select a file to preview changes.")
                                .text_sm()
                                .text_color(muted);
                            return;
                        };
                        ui.text(file.display_path.as_str())
                            .text_size(11)
                            .font_semibold()
                            .truncate()
                            .w_fill()
                            .text_color(muted);
                        crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                            ui.column().w_fill().gap(4).py(4).children(|ui| {
                                for (di, d) in file.line_diffs.iter().enumerate() {
                                    ui.key(di as u64, |ui| {
                                        ui.column().w_fill().gap(1).children(|ui| {
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .h(20)
                                                    .px(6)
                                                    .gap(6)
                                                    .bg(del_bg)
                                                    .items_center()
                                                    .overflow_hidden(),
                                            )
                                            .children(|ui| {
                                                ui.text(format_args!("- {:>4}", d.line_1))
                                                    .mono()
                                                    .text_size(11)
                                                    .text_color(muted);
                                                ui.text(d.before.as_str())
                                                    .mono()
                                                    .text_size(12)
                                                    .truncate()
                                                    .w_fill()
                                                    .text_color(fg);
                                            });
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .h(20)
                                                    .px(6)
                                                    .gap(6)
                                                    .bg(add_bg)
                                                    .items_center()
                                                    .overflow_hidden(),
                                            )
                                            .children(|ui| {
                                                ui.text(format_args!("+ {:>4}", d.line_1))
                                                    .mono()
                                                    .text_size(11)
                                                    .text_color(muted);
                                                ui.text(d.after.as_str())
                                                    .mono()
                                                    .text_size(12)
                                                    .truncate()
                                                    .w_fill()
                                                    .text_color(fg);
                                            });
                                        });
                                    });
                                }
                            });
                        });
                    });
                });
        });

    action
}
