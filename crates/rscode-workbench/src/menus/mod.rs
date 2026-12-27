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
use rscode_core::EditCommand;
use rscode_workspace::{CommandId, KeychordMachine, WhenContext, WorkspaceIndex};

use crate::tooltip::{DisplayChord, resolve_command_chord};
use crate::vsc_ui::VscMenuBuilder;
use crate::{PanelTab, QuickInputMode, WorkbenchApp};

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
    /// Run a mounted extension menu command.
    ExtensionCommand(String),
}

/// Action emitted by Zone 3 (blank area): Explorer directory blank-area context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplorerBlankAction {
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
    /// Copy active terminal selection.
    Copy,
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
    /// Focus one of the Activity Bar views.
    FocusView(CommandId),
    /// Move or hide the Activity Bar.
    SetActivityLocation(crate::ActivityBarLocation),
    /// Move the primary side bar to the opposite edge.
    MoveSideBar,
    /// Dock the panel on a window edge.
    SetPanelLocation(crate::PanelLocation),
    /// Align the horizontal panel with the editor or adjacent side bars.
    SetPanelAlignment(crate::PanelAlignment),
}

/// Action emitted by Zone 8: Activity Bar bottom-left Manage Gear menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageGearAction {
    /// No action chosen.
    None,
    /// Open Command Palette.
    CommandPalette,
    /// Open Settings entry.
    Settings,
    /// Open Keyboard Shortcuts entry.
    KeyboardShortcuts,
    /// Open Extensions view.
    Extensions,
    /// Open Color Theme picker.
    ColorTheme,
    /// Open File Icon Theme command filter.
    FileIconTheme,
}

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
        if action == EditorContextAction::None {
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
            EditorContextAction::Cut => {
                if let Some(text) = self.selected_text_in_active_buffer() {
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text);
                    let _ = self.apply_editor_command(EditCommand::Backspace);
                }
            }
            EditorContextAction::Copy => {
                if let Some(text) = self.selected_text_in_active_buffer() {
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text);
                }
            }
            EditorContextAction::Paste => {
                if let Some(clip) = ui
                    .clipboard_text()
                    .or_else(|| self.clipboard_mirror.clone())
                    && !clip.is_empty()
                {
                    let _ = self.apply_editor_command(EditCommand::InsertText(clip));
                }
            }
            EditorContextAction::CommandPalette => self.execute_command(CommandId::SHOW_COMMANDS),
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
        self.editor_groups.focus_group(group_id);
        if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
            && tab_idx < group.tabs.len()
        {
            group.active_tab = tab_idx;
        }
        let rel_path = self
            .editor_groups
            .root
            .find_group(group_id)
            .and_then(|g| g.tabs.get(tab_idx))
            .map(|t| t.rel_path.clone());
        match action {
            TabContextAction::None => {}
            TabContextAction::Close => self.execute_command(CommandId::CLOSE_ACTIVE_EDITOR),
            TabContextAction::CloseOthers => self.execute_command(CommandId::CLOSE_OTHER_EDITORS),
            TabContextAction::CloseToRight => {
                self.execute_command(CommandId::CLOSE_EDITORS_TO_THE_RIGHT);
            }
            TabContextAction::CloseSaved => self.execute_command(CommandId::CLOSE_SAVED_EDITORS),
            TabContextAction::CloseAll => self.execute_command(CommandId::CLOSE_ALL_EDITORS),
            TabContextAction::CloseGroup => self.request_close_editor_group(group_id),
            TabContextAction::KeepOpen | TabContextAction::TogglePin => {
                if let Some(group) = self.editor_groups.root.find_group_mut(group_id)
                    && let Some(tab) = group.tabs.get_mut(tab_idx)
                {
                    tab.pin();
                }
            }
            TabContextAction::SplitRight | TabContextAction::SplitLeft => {
                self.execute_command(CommandId::SPLIT_EDITOR);
            }
            TabContextAction::SplitDown | TabContextAction::SplitUp => {
                self.execute_command(CommandId::SPLIT_EDITOR_DOWN);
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
                if let Some(crumbs) = self
                    .editor_groups
                    .root
                    .find_group(group_id)
                    .and_then(|g| g.tabs.get(tab_idx))
                    .map(|t| t.breadcrumbs.join(" > "))
                {
                    ui.copy_text(&crumbs);
                    self.clipboard_mirror = Some(crumbs.clone());
                    self.last_copied_rel_path = Some(crumbs);
                }
            }
            TabContextAction::RevealInFinder => {
                if let Some(rel) = rel_path {
                    self.reveal_rel_path_in_status(&rel);
                }
            }
            TabContextAction::RevealInExplorerView => {
                self.side_bar_visible = true;
                self.activity_view = crate::ActivityView::Explorer;
                if let Some(rel) = rel_path
                    && let Some(idx) = &mut self.workspace_index
                {
                    idx.expand_ancestors(&rel);
                }
            }
            TabContextAction::OpenBreadcrumbFile(rel) => {
                let _ = self.open_file(&rel, false);
            }
            TabContextAction::JumpBreadcrumbLine(line_1) => {
                self.goto_line_in_active_tab(line_1, Some(1));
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
            TerminalContextAction::Copy => {
                if let Some(sel) = self.terminal_selection.filter(|s| s.is_non_empty())
                    && let Some(sess) = self.terminals.get(self.active_terminal_idx)
                {
                    let (start, end) = sel.normalized();
                    let text = sess.selection_text(start, end);
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text);
                }
            }
            TerminalContextAction::Paste => {
                if let Some(clip) = ui
                    .clipboard_text()
                    .or_else(|| self.clipboard_mirror.clone())
                    && !clip.is_empty()
                    && let Some(sess) = self.terminals.get_mut(self.active_terminal_idx)
                {
                    self.cursor_blink.notify_activity();
                    if sess.bracketed_paste() {
                        let _ = sess.write_input(b"\x1b[200~");
                        let _ = sess.write_input(clip.as_bytes());
                        let _ = sess.write_input(b"\x1b[201~");
                    } else {
                        let _ = sess.write_input(clip.as_bytes());
                    }
                    sess.scroll_to_bottom();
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

    pub(crate) fn apply_chrome_context_action(&mut self, action: ChromeContextAction) {
        match action {
            ChromeContextAction::None => {}
            ChromeContextAction::ToggleSideBar => self.execute_command(CommandId::TOGGLE_SIDEBAR),
            ChromeContextAction::TogglePanel => self.execute_command(CommandId::TOGGLE_PANEL),
            ChromeContextAction::ToggleStatusBar => {
                self.status_bar_visible = !self.status_bar_visible;
            }
            ChromeContextAction::FocusView(cmd) => self.execute_command(cmd),
            ChromeContextAction::SetActivityLocation(location) => self.activity_bar_location = location,
            ChromeContextAction::MoveSideBar => {
                use crate::SideBarLocation::{Left, Right};
                self.side_bar_location = if self.side_bar_location == Left { Right } else { Left };
            }
            ChromeContextAction::SetPanelLocation(location) => self.panel_location = location,
            ChromeContextAction::SetPanelAlignment(alignment) => self.panel_alignment = alignment,
            ChromeContextAction::SelectPanelTab(tab) => {
                let id = crate::view_containers::ViewContainerId::from_panel_tab(tab);
                self.panel_tab = tab;
                self.view_containers.set_active(&id);
                match self.view_containers.slot_of(&id) {
                    crate::view_containers::ViewSlot::PrimarySideBar => self.side_bar_visible = true,
                    crate::view_containers::ViewSlot::SecondarySideBar => self.auxiliary_bar_visible = true,
                    crate::view_containers::ViewSlot::Panel => self.panel_visible = true,
                }
                self.terminal_focused = tab == PanelTab::Terminal;
                if tab == PanelTab::Terminal {
                    self.ensure_terminal_for_panel();
                    self.focus_terminal_pending = true;
                }
            }
        }
    }

    /// Applies an action emitted by the Manage Gear menu.
    pub fn apply_manage_gear_action(&mut self, action: ManageGearAction) {
        match action {
            ManageGearAction::None => {}
            ManageGearAction::CommandPalette => self.execute_command(CommandId::SHOW_COMMANDS),
            ManageGearAction::Settings => {
                self.execute_command(CommandId::OPEN_SETTINGS);
            }
            ManageGearAction::KeyboardShortcuts => {
                self.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
            }
            ManageGearAction::Extensions => self.execute_command(CommandId::VIEW_EXTENSIONS),
            ManageGearAction::ColorTheme => self.execute_command(CommandId::SELECT_THEME),
            ManageGearAction::FileIconTheme => {
                self.open_quick_input(QuickInputMode::Commands, ">Icon Theme".into());
            }
        }
    }

    pub(crate) fn open_terminal_at_rel_path(&mut self, rel_path: &Path) {
        self.panel_visible = true;
        self.panel_tab = PanelTab::Terminal;
        self.ensure_terminal_for_panel();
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

    pub(crate) fn reveal_rel_path_in_status(&mut self, rel_path: &Path) {
        let label = self
            .workspace_index
            .as_ref()
            .map_or_else(|| rel_path.to_path_buf(), |idx| idx.root().join(rel_path));
        self.last_copied_rel_path = Some(label.to_string_lossy().into_owned());
        self.lsp_status_message = Some(format!("Reveal: {}", label.display()));
    }

    pub(crate) fn open_file_to_side(&mut self, rel_path: &Path) {
        let split_id = self.editor_groups.split_active(crate::SplitAxis::Horizontal);
        self.editor_groups.focus_group(split_id);
        let _ = self.open_file(rel_path, false);
        self.editor_group_count = self.editor_groups.leaf_count();
    }
}
