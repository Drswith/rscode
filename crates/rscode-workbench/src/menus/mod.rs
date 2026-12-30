//! `WhenExpr`-driven 8-zone native context menus and `.vsix` `contributes.menus` mounting (`M10`).

pub mod builders;
pub mod ext_menus;
pub mod loader;
pub mod registry;
pub mod when_eval;

pub use loader::{global_menu_registry, load_registry_with_fallbacks};
pub use registry::{
    MenuId, MenuItemEntry, MenuRegistry, RefMenuContractReport, SubmenuId,
    load_registry_from_ref_menus, validate_ref_menus_json,
};
pub use when_eval::{MenuWhenEnv, eval_menu_when, is_filtered_internal_command};

use std::path::{Path, PathBuf};

use cpui::Ui;
use rscode_workspace::{CommandId, KeychordMachine, WhenContext, WorkspaceIndex};

use crate::tooltip::{DisplayChord, resolve_command_chord};
use crate::vsc_ui::VscMenuBuilder;
use crate::{PanelTab, WorkbenchApp};

/// Action emitted by Zone 1: Editor code canvas context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorContextAction {
    /// No action chosen.
    None,
    /// Jump to symbol definition (`F12`).
    GoToDefinition,
    /// Find all references (`Shift+F12`).
    FindReferences,
    /// Rename symbol (`F2`).
    RenameSymbol,
    /// Open Quick Fix code actions (`Cmd/Ctrl+.`).
    QuickFix,
    /// Format active document (`Shift+Alt+F`).
    FormatDocument,
    /// Cut selected text.
    Cut,
    /// Copy selected text.
    Copy,
    /// Paste clipboard text.
    Paste,
    /// Open Command Palette.
    CommandPalette,
    /// Resolve a built-in contribution at dispatch, separately from extension ownership.
    CatalogCommand(CommandId),
    /// Run a mounted extension menu command.
    ExtensionCommand(String),
}

/// Action emitted by Zone 2: Editor tab & group header context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabContextAction {
    /// No action chosen.
    None,
    /// Close this tab.
    Close,
    /// Quick Open in the invoking editor group.
    OpenFilePicker,
    /// Open editor settings, optionally limited to tabs.
    ConfigureEditors {
        /// Limit results to tab settings.
        tabs: bool,
    },
    /// Toggle single-click preview editors.
    TogglePreview,
    /// Close all other tabs in the group.
    CloseOthers,
    /// Close tabs to the right of this tab.
    CloseToRight,
    /// Close all unmodified tabs in the group.
    CloseSaved,
    /// Close all tabs in the group.
    CloseAll,
    /// Close the entire editor group.
    CloseGroup,
    /// Pin a preview tab so it stays open.
    KeepOpen,
    /// Toggle pinned state on the tab (`Pin` / `Unpin`).
    TogglePin,
    /// Split group horizontally (right).
    SplitRight,
    /// Split group vertically (down).
    SplitDown,
    /// Split group up.
    SplitUp,
    /// Split group left.
    SplitLeft,
    /// Move active tab into adjacent left group.
    MoveLeft,
    /// Move active tab into adjacent right group.
    MoveRight,
    /// Move active tab into above group.
    MoveAbove,
    /// Move active tab into below group.
    MoveBelow,
    /// Split editor in group.
    SplitInGroup,
    /// Join side-by-side editor in group.
    JoinInGroup,
    /// Copy absolute/full path.
    CopyPath,
    /// Copy workspace-relative path.
    CopyRelativePath,
    /// Copy breadcrumbs path.
    CopyBreadcrumbsPath,
    /// Reveal file in OS file manager.
    RevealInFinder,
    /// Reveal file in Explorer view.
    RevealInExplorerView,
    /// Open file chosen via `BreadcrumbPickerOverlay`.
    OpenBreadcrumbFile(PathBuf),
    /// Jump cursor to 1-based line chosen via `BreadcrumbPickerOverlay`.
    JumpBreadcrumbLine(u32),
    /// Resolve a built-in contribution at dispatch, separately from extension ownership.
    CatalogCommand(CommandId),
    /// Run a mounted extension menu command.
    ExtensionCommand(String),
}

/// Action emitted by Zone 3 (blank area): Explorer directory blank-area context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplorerBlankAction {
    /// Dispatch a registered Explorer action against the workspace root.
    Command(String),
    /// No action chosen.
    None,
    /// Create a new file at workspace root.
    NewFile,
    /// Create a new folder at workspace root.
    NewFolder,
    /// Reveal workspace root in file manager.
    RevealInFileManager,
    /// Open integrated terminal at workspace root.
    OpenInTerminal,
}

/// Action emitted by Zone 4a: Source Control change row context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmRowContextAction {
    /// No action chosen.
    None,
    /// Open diff tab for this resource.
    OpenChanges,
    /// Open working-tree file directly.
    OpenFile,
    /// Stage resource changes.
    Stage,
    /// Unstage resource changes.
    Unstage,
    /// Review the selected resource at HEAD.
    OpenHead,
    /// Prepare the selected resource's literal ignore pattern.
    Ignore,
    /// Select the resource in Explorer.
    RevealInExplorer,
    /// Select the resource in Finder.
    RevealInFinder,
    /// Request discard confirmation for unstaged changes.
    Discard,
    /// Run a mounted extension menu command.
    ExtensionCommand(String),
}

/// Action emitted by Zone 4b: Dual-pane Diff canvas context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffContextAction {
    /// No action chosen.
    None,
    /// Open the diff's underlying file.
    OpenFile {
        /// Workspace-relative file path.
        rel_path: PathBuf,
    },
    /// Jump to previous hunk (`Shift+F7`).
    PrevChange,
    /// Jump to next hunk (`F7`).
    NextChange,
    /// Toggle side-by-side vs inline view.
    ToggleInline,
    /// Open Command Palette.
    CommandPalette,
    /// Run a mounted extension menu command.
    ExtensionCommand(String),
}

/// Action emitted by Zone 5: Problems diagnostic row context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemContextAction {
    /// No action chosen.
    None,
    /// Copy full diagnostic entry (`path [line:col]: message`).
    Copy,
    /// Copy diagnostic message text only.
    CopyMessage,
    /// Jump to diagnostic location and invoke Quick Fix.
    QuickFix,
}

/// Action emitted by Zone 6: Integrated Terminal canvas context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalContextAction {
    /// No action chosen.
    None,
    /// Activate the pane that opened the menu, keeping only its own selection.
    FocusPane {
        /// The invoking pane already owns a non-empty selection.
        has_selection: bool,
    },
    /// Copy active terminal selection.
    Copy,
    /// Copy the selection as escaped HTML.
    CopyAsHtml,
    /// Toggle terminal content sizing.
    SizeToContentWidth,
    /// Paste clipboard into active terminal.
    Paste,
    /// Select entire visible terminal grid.
    SelectAll,
    /// Clear active terminal output.
    Clear,
    /// Open an additional terminal instance.
    SplitTerminal,
    /// Kill active terminal instance.
    KillTerminal,
}

/// Action emitted by Zone 7: Activity Bar / Status Bar / Panel tab visibility toggles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChromeContextAction {
    /// No action chosen.
    None,
    /// Toggle primary side bar visibility.
    ToggleSideBar,
    /// Toggle bottom panel visibility.
    TogglePanel,
    /// Toggle status bar visibility.
    ToggleStatusBar,
    /// Switch active bottom panel tab and ensure panel is visible.
    SelectPanelTab(PanelTab),
    /// Pin or unpin a panel composite.
    TogglePanelPin(PanelTab),
    /// Show or hide the Ports tab.
    TogglePorts,
    /// Switch between labels and icons on the panel bar.
    TogglePanelLabels,
    /// Toggle the Accounts entry on the Activity Bar.
    ToggleAccounts,
    /// Focus one of the Activity Bar views.
    FocusView(CommandId),
    /// Move or hide the Activity Bar.
    SetActivityLocation(crate::ActivityBarLocation),
    /// Set compact density for the vertical activity bar.
    SetActivityCompact(bool),
    /// Move the primary side bar to the opposite edge.
    MoveSideBar,
    /// Dock the panel on a window edge.
    SetPanelLocation(crate::PanelLocation),
    /// Align the horizontal panel with the editor or adjacent side bars.
    SetPanelAlignment(crate::PanelAlignment),
}

pub use builders::ManageGearAction;

/// Appends a `VscFloatingMenu` item whose right-aligned shortcut is resolved from `keymap`
/// under `when_ctx`. Returns the assigned numeric item ID.
pub fn vsc_menu_item_for_cmd(
    menu: &mut VscMenuBuilder,
    label: &str,
    cmd: Option<CommandId>,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    enabled: bool,
) -> usize {
    let mut handle = menu.item(label).disabled(!enabled);
    if let Some(command) = cmd
        && let Some(chord) = resolve_command_chord(keymap, command, when_ctx)
    {
        handle = handle.shortcut(DisplayChord::new(chord, keymap.platform()).to_string());
    }
    handle.id()
}

impl WorkbenchApp {
    pub(crate) fn apply_editor_context_action(
        &mut self,
        ui: &mut Ui<'_>,
        group_id: u64,
        action: EditorContextAction,
    ) {
        if action == EditorContextAction::None || self.editor_groups.find_group(group_id).is_none() {
            return;
        }
        self.editor_groups.focus_group(group_id);
        match action {
            EditorContextAction::None => {}
            EditorContextAction::GoToDefinition => self.execute_command(CommandId::REVEAL_DEFINITION),
            EditorContextAction::FindReferences => self.execute_command(CommandId::FIND_REFERENCES),
            EditorContextAction::RenameSymbol => self.execute_command(CommandId::RENAME_SYMBOL),
            EditorContextAction::QuickFix => self.execute_command(CommandId::QUICK_FIX),
            EditorContextAction::FormatDocument => self.execute_command(CommandId::FORMAT_DOCUMENT),
            EditorContextAction::Cut => self.copy_editor_text(Some(ui), true),
            EditorContextAction::Copy => self.copy_editor_text(Some(ui), false),
            EditorContextAction::Paste => self.paste_editor_text(ui.clipboard_text()),
            EditorContextAction::CommandPalette => self.execute_command(CommandId::SHOW_COMMANDS),
            EditorContextAction::CatalogCommand(id) => self.run_catalog_command(id),
            EditorContextAction::ExtensionCommand(cmd) => self.invoke_extension_command(&cmd),
        }
    }

    pub(crate) fn apply_tab_context_action(
        &mut self,
        ui: &mut Ui<'_>,
        group_id: u64,
        tab_idx: usize,
        action: TabContextAction,
    ) {
        if action == TabContextAction::None {
            return;
        }
        let Some(group) = self.editor_groups.find_group_mut(group_id) else {
            return;
        };
        if tab_idx >= group.tabs.len() {
            return;
        }
        if !matches!(action, TabContextAction::TogglePin | TabContextAction::KeepOpen
            | TabContextAction::CopyBreadcrumbsPath
            | TabContextAction::Close | TabContextAction::CloseSaved
            | TabContextAction::CloseAll | TabContextAction::CloseGroup) {
            group.active_tab = tab_idx;
            self.editor_groups.focus_group(group_id);
        }
        let rel_path = self
            .editor_groups
            .find_group(group_id)
            .and_then(|g| g.tabs.get(tab_idx))
            .map(|t| t.rel_path.clone());
        match action {
            TabContextAction::None => {}
            TabContextAction::Close => self.request_close(&[group_id], crate::group_modal::CloseTarget::Tab(tab_idx)),
            TabContextAction::CloseOthers => self.execute_command(CommandId::CLOSE_OTHER_EDITORS),
            TabContextAction::CloseToRight => {
                self.execute_command(CommandId::CLOSE_EDITORS_TO_THE_RIGHT);
            }
            TabContextAction::CloseSaved => self.request_close(&[group_id], crate::group_modal::CloseTarget::Saved),
            TabContextAction::CloseAll => self.request_close(&[group_id], crate::group_modal::CloseTarget::All),
            TabContextAction::CloseGroup => self.request_close_editor_group(group_id),
            TabContextAction::OpenFilePicker => self.execute_command(CommandId::QUICK_OPEN),
            TabContextAction::ConfigureEditors { tabs } => {
                self.open_settings_editor();
                self.settings_editor.query = if tabs { "workbench.editor tab" } else { "workbench.editor" }.into();
                self.settings_editor.mark_dirty();
            }
            TabContextAction::TogglePreview => {
                self.workbench_enable_preview = !self.workbench_enable_preview;
                self.enqueue_setting_mutation(
                    crate::settings_editor::SettingsScopeTab::User,
                    None,
                    "workbench.editor.enablePreview".into(),
                    Some(self.workbench_enable_preview.into()),
                );
            }
            TabContextAction::KeepOpen | TabContextAction::TogglePin => {
                if let Some(group) = self.editor_groups.find_group_mut(group_id) {
                    if action == TabContextAction::TogglePin {
                        group.set_sticky(tab_idx, !group.tabs[tab_idx].is_sticky);
                    } else {
                        group.tabs[tab_idx].pin();
                    }
                }
            }
            TabContextAction::SplitRight | TabContextAction::SplitLeft
            | TabContextAction::SplitDown | TabContextAction::SplitUp => {
                let vertical = matches!(action, TabContextAction::SplitDown | TabContextAction::SplitUp);
                self.execute_command(if vertical { CommandId::SPLIT_EDITOR_DOWN } else { CommandId::SPLIT_EDITOR });
                if matches!(action, TabContextAction::SplitLeft | TabContextAction::SplitUp) {
                    builders::place_split_before(&mut self.editor_groups.root, self.editor_groups.active_group_id);
                }
            }
            TabContextAction::MoveLeft | TabContextAction::MoveAbove => {
                self.execute_command(CommandId::MOVE_EDITOR_LEFT_GROUP);
            }
            TabContextAction::MoveRight | TabContextAction::MoveBelow => {
                self.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
            }
            TabContextAction::SplitInGroup => self.execute_command(CommandId::SPLIT_EDITOR),
            TabContextAction::JoinInGroup => self.execute_command(CommandId::JOIN_ALL_GROUPS),
            TabContextAction::CopyPath => {
                if let Some(rel) = rel_path {
                    let full = self
                        .workspace_index
                        .as_ref()
                        .map_or_else(|| rel.clone(), |idx| idx.root().join(&rel));
                    let text = full.to_string_lossy().into_owned();
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text.clone());
                    self.last_copied_rel_path = Some(text);
                }
            }
            TabContextAction::CopyRelativePath => {
                if let Some(rel) = rel_path {
                    let text = rel.to_string_lossy().into_owned();
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text.clone());
                    self.last_copied_rel_path = Some(text);
                }
            }
            TabContextAction::CopyBreadcrumbsPath => {
                let Some(tab) = self.editor_groups.find_group(group_id)
                    .and_then(|g| g.active_tab_ref()) else { return };
                let Some(entry) = self.tab_buffer_entry(tab) else { return };
                let line = tab.cursor_line.saturating_sub(1);
                // breadcrumbsControl.ts copies the outline chain, never the file or picker label.
                let labels: Vec<_> = entry.syntax.symbols.iter()
                    .take_while(|s| *s.line_range.start() <= line)
                    .filter(|s| s.line_range.contains(&line) && !s.name.is_empty())
                    .map(|s| s.name.as_str())
                    .collect();
                if !labels.is_empty() {
                    let lang = crate::language_id_to_setting_key(tab.language);
                    let sep = self.resolved_settings.effective_value("breadcrumbs.symbolPathSeparator", Some(lang));
                    let text = labels.join(sep.as_ref().and_then(|v| v.as_str()).unwrap_or("."));
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text.clone());
                    self.last_copied_rel_path = Some(text);
                }
            }
            TabContextAction::RevealInFinder => {
                if let Some(rel) = rel_path {
                    self.reveal_rel_path_in_status(&rel);
                }
            }
            TabContextAction::RevealInExplorerView => {
                if let Some(rel) = rel_path {
                    self.reveal_explorer_resource(&rel);
                }
            }
            TabContextAction::OpenBreadcrumbFile(rel) => {
                let _ = self.open_file(&rel, false);
            }
            TabContextAction::JumpBreadcrumbLine(line_1) => {
                self.goto_line_in_active_tab(line_1, Some(1));
            }
            TabContextAction::CatalogCommand(CommandId("workbench.action.reopenWithEditor")) => {
                if let Some(path) = rel_path { self.open_editor_picker(path); }
            }
            TabContextAction::CatalogCommand(id) => {
                if matches!(id, crate::app::terminal::COLOR | crate::app::terminal::ICON)
                    && let Some(session) = self.terminal_editor_id()
                {
                    self.focus_terminal_editor(session);
                }
                self.run_catalog_command(id);
            }
            TabContextAction::ExtensionCommand(cmd) => self.invoke_extension_command(&cmd),
        }
    }

    pub(crate) fn apply_diff_context_action(
        &mut self,
        group_id: u64,
        diff_id: u64,
        action: DiffContextAction,
    ) {
        if action == DiffContextAction::None {
            return;
        }
        self.editor_groups.focus_group(group_id);
        match action {
            DiffContextAction::None => {}
            DiffContextAction::OpenFile { rel_path } => {
                let _ = self.open_file(&rel_path, false);
            }
            DiffContextAction::PrevChange => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    let _ = state.prev_change();
                }
            }
            DiffContextAction::NextChange => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    let _ = state.next_change();
                }
            }
            DiffContextAction::ToggleInline => {
                if let Some(state) = self.diff_tabs.get_mut(&diff_id) {
                    state.toggle_inline();
                }
            }
            DiffContextAction::CommandPalette => self.execute_command(CommandId::SHOW_COMMANDS),
            DiffContextAction::ExtensionCommand(cmd) => self.invoke_extension_command(&cmd),
        }
    }

    pub(crate) fn apply_terminal_context_action(
        &mut self,
        ui: &mut Ui<'_>,
        action: TerminalContextAction,
    ) {
        match action {
            TerminalContextAction::None => {}
            TerminalContextAction::FocusPane { has_selection } => {
                self.terminal_focused = true;
                if !has_selection {
                    self.terminal_selection = None;
                }
                ui.request_repaint();
            }
            TerminalContextAction::Copy | TerminalContextAction::CopyAsHtml => {
                self.copy_terminal_selection(ui, action == TerminalContextAction::CopyAsHtml);
            }
            TerminalContextAction::SizeToContentWidth => self.terminal_width_notice(),
            TerminalContextAction::Paste => {
                if let Some(clip) = ui
                    .clipboard_text()
                    .or_else(|| self.clipboard_mirror.clone())
                    && !clip.is_empty()
                    && let Some(sess) = self.terminals.get_mut(self.active_terminal_idx)
                {
                    self.cursor_blink.notify_activity();
                    let bracketed = sess.bracketed_paste();
                    sess.scroll_to_bottom();
                    let index = self.active_terminal_idx;
                    if bracketed { self.write_terminal_input(index, b"\x1b[200~"); }
                    self.write_terminal_input(index, clip.as_bytes());
                    if bracketed { self.write_terminal_input(index, b"\x1b[201~"); }
                }
            }
            TerminalContextAction::SelectAll => {
                if let Some(sess) = self.terminals.get(self.active_terminal_idx) {
                    let cols = sess.cols.saturating_sub(1);
                    let rows = i32::from(sess.rows.saturating_sub(1));
                    self.terminal_selection = Some(crate::TerminalSelection {
                        start: (0, 0),
                        end: (rows, cols),
                        dragging: false,
                    });
                }
            }
            TerminalContextAction::Clear => self.clear_active_terminal(),
            TerminalContextAction::SplitTerminal => self.split_terminal(None),
            TerminalContextAction::KillTerminal => self.kill_active_terminal(),
        }
    }

    pub(crate) fn open_terminal_at_rel_path(&mut self, rel_path: &Path) {
        self.panel_visible = true;
        self.panel_tab = PanelTab::Terminal;
        self.ensure_terminal_for_panel();
        self.focus_panel_terminal();
        self.terminal_focused = true;
        self.focus_terminal_pending = true;
        if let Some(root) = self.workspace_index.as_ref().map(WorkspaceIndex::root) {
            let abs = root.join(rel_path);
            let dir = if abs.is_dir() {
                abs
            } else {
                abs.parent().map_or_else(|| root.to_path_buf(), Path::to_path_buf)
            };
            self.lsp_status_message = Some(format!("Terminal cwd: {}", dir.display()));
        }
    }

    pub(crate) fn reveal_explorer_resource(&mut self, rel: &Path) {
        use crate::explorer::ExplorerPaneId;
        self.execute_command(CommandId::VIEW_EXPLORER);
        self.explorer_panes.set_visible(ExplorerPaneId::Folders, true);
        self.explorer_panes.set_expanded(ExplorerPaneId::Folders, true);
        if let Some(index) = &mut self.workspace_index {
            let ux = &mut self.explorer_panes.ux;
            if ux.filter.open && let (Some(paths), _) = ux.filter.close_and_restore() {
                index.set_expanded_paths(paths);
            }
            index.expand_ancestors(rel);
            ux.invalidate_filter_cache();
            ux.pending_reveal = Some(rel.to_owned());
        }
        crate::focus_zone::set_focus_zone(crate::focus_zone::FocusZone::Explorer);
    }

    pub(crate) fn reveal_rel_path_in_status(&mut self, rel_path: &Path) {
        let label = self
            .workspace_index
            .as_ref()
            .map_or_else(|| rel_path.to_path_buf(), |idx| idx.root().join(rel_path));
        self.last_copied_rel_path = Some(label.to_string_lossy().into_owned());
        self.lsp_status_message = Some(format!("Reveal: {}", label.display()));
        #[cfg(target_os = "macos")]
        if self.native_menubar_active && label.is_absolute() {
            let result = std::thread::Builder::new().name("finder-reveal".into()).spawn(move || {
                match std::process::Command::new("/usr/bin/open").arg("-R").arg(label).status() {
                    Ok(status) if status.success() => {}
                    Ok(status) => eprintln!("Reveal in Finder failed ({status})"),
                    Err(err) => eprintln!("Reveal in Finder failed: {err}"),
                }
            });
            if let Err(err) = result {
                self.lsp_status_message = Some(format!("Reveal in Finder failed: {err}"));
            }
        }
    }

    pub(crate) fn open_file_to_side(&mut self, rel_path: &Path) {
        let split_id = self.editor_groups.split_active(crate::SplitAxis::Horizontal);
        self.editor_groups.focus_group(split_id);
        let _ = self.open_file(rel_path, false);
        self.editor_group_count = self.editor_groups.leaf_count();
    }
}
