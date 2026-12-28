//! Explorer sidebar module: virtual file tree, vertical accordion `PaneView` stack,
//! optional `Open Editors` pane, and inline rename/create handlers (`ADR-0005` Decision F).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! `src/vs/workbench/contrib/files/browser/explorerViewlet.ts`.

pub mod compact;
pub(crate) mod resources;
pub mod filter;
pub mod multi_root;
pub mod open_editors;
pub mod pane_stack;
mod pane_state;
pub(crate) mod row;
pub mod toolbar;
pub mod tree;

use std::path::{Path, PathBuf};

use cpui::Ui;

pub use compact::ExplorerUxState;
pub use filter::{TreeFilterMode, TreeFilterState, TypeNavState};
pub use open_editors::render_open_editors_pane;
pub use pane_stack::{ExplorerPaneId, ExplorerPaneState, render_explorer_header_more_menu};
pub use tree::{ExplorerRowGeom, begin_explorer_geom_capture, take_explorer_geom_capture};
pub(crate) use pane_stack::render_explorer_pane_stack;
pub(crate) fn format_lsp_status_message(
    language: rscode_syntax::LanguageId,
    msg: &str,
) -> Option<String> {
    let is_not_found = msg.contains("failed to spawn")
        && (msg.contains("os error 2") || msg.contains("No such file or directory"));
    if is_not_found {
        None
    } else {
        Some(format!("LSP {}: {msg}", language.display_name()))
    }
}
pub use toolbar::{ExplorerHeaderToolbarAction, render_explorer_header_toolbar};
pub use tree::{ExplorerAction, ExplorerInlineEdit, InlineEditKind, render_explorer_tree};

use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(crate) fn auto_reveal_in_explorer(&mut self, rel_path: &Path) {
        if let Some(index) = &mut self.workspace_index
            && let Some(parent) = rel_path.parent()
            && !parent.as_os_str().is_empty()
        {
            index.expand_ancestors(rel_path);
            self.explorer_panes.ux.invalidate_filter_cache();
        }
    }

    pub(crate) fn apply_explorer_action(&mut self, action: ExplorerAction, ui: &mut Ui<'_>) {
        match action {
            ExplorerAction::None => {}
            ExplorerAction::ToggleDir { node_id } => {
                if let Some(index) = &mut self.workspace_index {
                    index.toggle_dir(node_id);
                } else if let Some(node) = self.explorer_nodes.iter_mut().find(|n| n.id == node_id)
                {
                    node.expanded = !node.expanded;
                }
            }
            ExplorerAction::OpenFile { rel_path, preview } => {
                self.open_file(&rel_path, preview);
            }
            ExplorerAction::BeginCreateFile { parent_dir } => {
                if let Some(index) = &mut self.workspace_index {
                    index.expand_ancestors(&parent_dir);
                }
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFile,
                    base_dir: parent_dir,
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerAction::BeginCreateFolder { parent_dir } => {
                if let Some(index) = &mut self.workspace_index {
                    index.expand_ancestors(&parent_dir);
                }
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFolder,
                    base_dir: parent_dir,
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerAction::BeginRename {
                rel_path,
                current_name,
            } => {
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::Rename,
                    base_dir: rel_path.parent().map_or_else(PathBuf::new, Path::to_path_buf),
                    target_rel: rel_path,
                    input: current_name,
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerAction::OpenWith(path) => self.open_editor_picker(path),
            ExplorerAction::Compare(path, complete) => self.compare_resource(path, complete),
            ExplorerAction::Clipboard(path, cut) => self.copy_explorer_resource(path, cut, ui),
            ExplorerAction::Paste(dir) => self.paste_explorer_resource(dir),
            ExplorerAction::PreviewImages(path, folder) => self.preview_explorer_media(path, folder),
            ExplorerAction::Timeline(path, folder) => self.open_explorer_timeline(path, folder),
            ExplorerAction::AddFolder => self.choose_explorer_folder(),
            ExplorerAction::RemoveFolder => self.confirm_explorer_removal(),
            ExplorerAction::FolderSettings => {
                self.settings_editor.scope_tab = crate::settings_editor::SettingsScopeTab::Workspace;
                self.open_settings_editor();
            }
            ExplorerAction::CopyPath { rel_path } => {
                if let Some(index) = &self.workspace_index {
                    let text = if rel_path.as_os_str().is_empty() { index.root().to_owned() } else { index.root().join(rel_path) }.to_string_lossy().into_owned();
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text);
                }
            }
            ExplorerAction::FindInFolder { rel_path } => {
                self.search_view.include_globs = if rel_path.as_os_str().is_empty() {
                    String::new()
                } else {
                    format!("{}/**", rel_path.display())
                };
                self.search_view.filters_expanded = true;
                self.search_view.only_open_editors = false;
                self.execute_command(rscode_workspace::CommandId::VIEW_SEARCH);
            }
            ExplorerAction::CopyRelativePath { rel_path } => {
                let text = if rel_path.as_os_str().is_empty() {
                    ".".to_owned()
                } else {
                    rel_path.to_string_lossy().into_owned()
                };
                ui.copy_text(&text);
                self.clipboard_mirror = Some(text.clone());
                self.last_copied_rel_path = Some(text);
            }
            ExplorerAction::MoveToTrash { rel_path } => {
                #[cfg(target_os = "macos")]
                self.request_explorer_trash(rel_path);
                #[cfg(not(target_os = "macos"))]
                if self.explorer_confirm_delete {
                    self.pending_explorer_delete = Some(rel_path);
                } else {
                    self.execute_explorer_delete(&rel_path);
                }
            }
            ExplorerAction::OpenToSide { rel_path } => {
                self.open_file_to_side(&rel_path);
            }
            ExplorerAction::RevealInFileManager { rel_path } => {
                self.reveal_rel_path_in_status(&rel_path);
            }
            ExplorerAction::OpenInTerminal { rel_path } => {
                self.open_terminal_at_rel_path(&rel_path);
            }
            ExplorerAction::ExtensionCommand(cmd) => {
                self.invoke_extension_command(&cmd);
            }
            ExplorerAction::CancelInline => {
                self.explorer_inline = None;
                self.focus_editor_pending = true;
            }
            ExplorerAction::SubmitInline => {
                self.commit_explorer_inline();
            }
        }
    }

    /// Executes an action emitted by the Explorer root header 4-button hover toolbar.
    pub(crate) fn apply_explorer_header_toolbar_action(
        &mut self,
        act: ExplorerHeaderToolbarAction,
    ) {
        match act {
            ExplorerHeaderToolbarAction::None => {}
            ExplorerHeaderToolbarAction::NewFile => {
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFile,
                    base_dir: PathBuf::new(),
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerHeaderToolbarAction::NewFolder => {
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFolder,
                    base_dir: PathBuf::new(),
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            ExplorerHeaderToolbarAction::Refresh => {
                if let Some(prev) = self.workspace_index.as_ref() {
                    let root = prev.root().to_path_buf();
                    let expanded = prev.expanded_paths();
                    if let Ok(mut next) =
                        rscode_workspace::WorkspaceIndex::open(root, self.make_wake_cb())
                    {
                        next.set_expanded_paths(expanded);
                        self.workspace_index = Some(next);
                        self.explorer_panes.ux.invalidate_filter_cache();
                    }
                }
                self.refresh_git_scm();
            }
            ExplorerHeaderToolbarAction::CollapseAll => {
                if let Some(index) = &mut self.workspace_index {
                    index.set_expanded_paths(Vec::new());
                    self.explorer_panes.ux.invalidate_filter_cache();
                } else {
                    for node in &mut self.explorer_nodes {
                        if node.is_dir {
                            node.expanded = false;
                        }
                    }
                }
                let root_ids: Vec<_> = self
                    .multi_root
                    .workspace
                    .roots()
                    .iter()
                    .map(|r| r.id)
                    .collect();
                for rid in root_ids {
                    if let Some(root) = self.multi_root.workspace.root_mut(rid)
                        && let Some(idx) = &mut root.index
                    {
                        idx.set_expanded_paths(Vec::new());
                    }
                }
            }
        }
    }

    pub(crate) fn commit_explorer_inline(&mut self) {
        let Some(edit) = self.explorer_inline.take() else {
            return;
        };
        let name = edit.input.trim();
        if name.is_empty() {
            return;
        }
        let Some(index) = &mut self.workspace_index else {
            return;
        };
        match edit.kind {
            InlineEditKind::NewFile => {
                let new_rel = if edit.base_dir.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    edit.base_dir.join(name)
                };
                match index.create_file(&new_rel) {
                    Ok(_) => {
                        let _ = self.open_file(&new_rel, false);
                        self.refresh_git_scm();
                    }
                    Err(err) => self.last_settings_error = Some(err.to_string()),
                }
            }
            InlineEditKind::NewFolder => {
                let new_rel = if edit.base_dir.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    edit.base_dir.join(name)
                };
                if let Err(err) = index.create_dir(&new_rel) {
                    self.last_settings_error = Some(err.to_string());
                } else {
                    self.refresh_git_scm();
                }
            }
            InlineEditKind::Rename => {
                let new_rel = if edit.base_dir.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    edit.base_dir.join(name)
                };
                let old_rel = edit.target_rel;
                if new_rel == old_rel {
                    return;
                }
                match index.rename_entry(&old_rel, &new_rel) {
                    Ok(_) => {
                        let (abs_old, abs_new) = self
                            .workspace_index
                            .as_ref()
                            .map(|i| (i.root().join(&old_rel), i.root().join(&new_rel)))
                            .unzip();
                        self.rename_open_tabs(&old_rel, &new_rel, abs_new.clone());
                        if let (Some(old_p), Some(new_p)) = (abs_old, abs_new) {
                            self.record_local_history_on_rename(old_p, new_p);
                        }
                        self.refresh_git_scm();
                    }
                    Err(err) => self.last_settings_error = Some(err.to_string()),
                }
            }
        }
    }
}
