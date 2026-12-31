mod clipboard;
mod context;
mod layout;

pub(super) use layout::register as register_layout;

use super::terminal;
use crate::group_modal::CloseTarget;
use crate::editor_groups::{LOCK_GROUP, TOGGLE_LOCK_GROUP, UNLOCK_GROUP};
use crate::{
    ActivityView, CommandId, EditCommand, EditorGroup, ExplorerInlineEdit, FindWidgetAction,
    InlineEditKind, PanelTab, PathBuf, QuickInputMode, SplitAxis, ViewContainerId, ViewSlot,
    WorkbenchApp, settings_editor,
};

const SHOW_REMOTE_MENU: CommandId = CommandId("workbench.action.remote.showMenu");
const COMPARE_ACTIVE_FILE: CommandId = CommandId("workbench.files.action.compareFileWith");

impl WorkbenchApp {
    /// Executes a resolved `CommandId` against workbench state.
    pub fn execute_command(&mut self, id: CommandId) {
        if !self.command_enabled(id) {
            return;
        }
        if self.editor_groups.modal.is_some() {
            match id {
                CommandId::CLOSE_EDITOR_GROUP | CommandId::CLOSE_ALL_EDITORS | CommandId::CLOSE_ALL_GROUPS => {
                    self.close_modal_json();
                    return;
                }
                CommandId::CLOSE_OTHER_EDITORS | CommandId::CLOSE_SAVED_EDITORS
                | CommandId::CLOSE_EDITORS_TO_THE_RIGHT | CommandId::PIN_EDITOR
                | CommandId::UNPIN_EDITOR | CommandId::KEEP_EDITOR => return,
                CommandId::SPLIT_EDITOR | CommandId::SPLIT_EDITOR_DOWN => self.dock_modal_json(),
                _ => {}
            }
        }
        self.last_command = Some(id);
        if self.request_part_focus(id) || self.execute_m8_command(id) || self.execute_notification_command(id) { return; }
        match id {
            CommandId::SHOW_COMMANDS => {
                self.open_quick_input(QuickInputMode::Commands, ">".to_owned());
            }
            CommandId::QUICK_OPEN => {
                self.open_quick_input(QuickInputMode::Files, String::new());
            }
            SHOW_REMOTE_MENU => self.open_quick_input(QuickInputMode::RemotePicker, String::new()),
            COMPARE_ACTIVE_FILE => self.pick_file_to_compare(),
            CommandId::GOTO_LINE => {
                self.open_quick_input(QuickInputMode::GotoLine, ":".to_owned());
            }
            CommandId::TOGGLE_SIDEBAR => {
                self.side_bar_visible = !self.side_bar_visible;
            }
            CommandId("workbench.action.toggleMaximizedPanel") => {
                // panelActions.ts opens a hidden panel maximized.
                if self.panel_visible || !self.is_panel_maximized() {
                    self.toggle_panel_maximized();
                }
                self.panel_visible = true;
            }
            CommandId::TOGGLE_PANEL => {
                self.panel_visible = !self.panel_visible;
                if self.panel_visible {
                    if self.view_containers.slot_of(&ViewContainerId::Terminal) == ViewSlot::Panel
                        && self.view_visible(&ViewContainerId::Terminal)
                    {
                        self.ensure_terminal_for_panel();
                        if self.live_pty_enabled {
                            self.focus_panel_terminal();
                            self.terminal_focused = true;
                            self.focus_terminal_pending = true;
                        }
                    }
                } else {
                    self.terminal_focused = false;
                }
            }
            CommandId::TOGGLE_TERMINAL => {
                let editor_terminal = self.active_terminal_is_editor();
                let slot = self.view_containers.slot_of(&ViewContainerId::Terminal);
                self.view_containers.collapsed.remove(&ViewContainerId::Terminal);
                self.view_containers.set_active(&ViewContainerId::Terminal);
                let visible = match slot {
                    ViewSlot::PrimarySideBar => &mut self.side_bar_visible,
                    ViewSlot::SecondarySideBar => &mut self.auxiliary_bar_visible,
                    ViewSlot::Panel => &mut self.panel_visible,
                };
                if !*visible || !self.terminal_focused || editor_terminal
                    || (slot == ViewSlot::Panel && self.panel_tab != PanelTab::Terminal)
                {
                    *visible = true;
                    if slot == ViewSlot::Panel {
                        self.panel_tab = PanelTab::Terminal;
                    }
                    self.ensure_terminal_for_panel();
                    self.focus_panel_terminal();
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                } else {
                    *visible = false;
                    self.terminal_focused = false;
                }
            }
            terminal::CREATE | terminal::SAME_GROUP => self.new_terminal_editor(None, id == terminal::SAME_GROUP),
            terminal::CREATE_SIDE => self.new_terminal_editor(Some(self.editor_side_axis()), false),
            terminal::ICON => self.pick_terminal_icon(),
            terminal::COLOR => self.pick_terminal_color(),
            terminal::MOVE_TO_EDITOR => {
                if let Some(index) = self.panel_terminal_idx() {
                    self.move_terminal_to_editor(index);
                }
            }
            terminal::MOVE_TO_PANEL => self.move_terminal_to_panel(),
            CommandId::TERMINAL_NEW => {
                // terminalActions.ts resolves defaultLocation only for untargeted requests.
                if self.resolved_settings().effective_value("terminal.integrated.defaultLocation", None)
                    .is_some_and(|v| v == "editor")
                {
                    self.new_terminal_editor(None, false);
                } else {
                    self.new_terminal();
                }
            }
            CommandId::TERMINAL_SPLIT if self.active_terminal_is_editor() => {
                self.new_terminal_editor(Some(self.editor_side_axis()), false);
            }
            CommandId::TERMINAL_SPLIT => self.split_terminal(None),
            CommandId::TERMINAL_KILL => {
                self.kill_active_terminal();
            }
            CommandId::TERMINAL_CLEAR => {
                self.clear_active_terminal();
            }
            CommandId::VIEW_EXPLORER => {
                self.activity_view = ActivityView::Explorer;
                self.reveal_view_slot(&ViewContainerId::Explorer);
            }
            CommandId::VIEW_SEARCH => {
                self.activity_view = ActivityView::Search;
                self.reveal_view_slot(&ViewContainerId::Search);
                self.search_view.focus_query_pending = true;
                self.terminal_focused = false;
            }
            CommandId::REPLACE_IN_FILES => {
                self.activity_view = ActivityView::Search;
                self.reveal_view_slot(&ViewContainerId::Search);
                self.search_view.replace_expanded = true;
                self.search_view.focus_query_pending = self.search_view.query.is_empty();
                self.search_view.focus_replace_pending = !self.search_view.query.is_empty();
                self.terminal_focused = false;
            }
            CommandId::VIEW_SCM => {
                self.activity_view = ActivityView::SourceControl;
                self.reveal_view_slot(&ViewContainerId::SourceControl);
                self.scm_view.focus_commit_pending = true;
                self.terminal_focused = false;
                self.refresh_git_scm();
            }
            CommandId::VIEW_EXTENSIONS => {
                self.focus_extensions_view();
            }
            CommandId::INSTALL_FROM_VSIX => {
                self.open_quick_input(QuickInputMode::InstallVsixPath, String::new());
            }
            CommandId::DIFF_NEXT_CHANGE => {
                if let Some(state) = self.active_diff_tab_mut() {
                    let _ = state.next_change();
                }
            }
            CommandId::DIFF_PREV_CHANGE => {
                if let Some(state) = self.active_diff_tab_mut() {
                    let _ = state.prev_change();
                }
            }
            CommandId::DIFF_TOGGLE_INLINE => {
                if let Some(state) = self.active_diff_tab_mut() {
                    state.toggle_inline();
                }
            }
            CommandId::GIT_COMMIT => {
                let msg = self.scm_view.commit_message.trim().to_owned();
                if msg.is_empty() {
                    self.scm_view.error_message =
                        Some("Commit message must not be empty".to_owned());
                    self.scm_view.status_message = None;
                } else if let Some(worker) = &self.git_scm_worker {
                    self.scm_view.error_message = None;
                    worker.commit(self.scm_view.commit_message.clone());
                    self.scm_view.commit_message.clear();
                    self.scm_view.status_message = Some("Commit submitted...".to_owned());
                } else {
                    self.scm_view.error_message = Some("No Git repository open".to_owned());
                }
            }
            CommandId::GIT_STAGE_ALL => {
                if let Some(worker) = &self.git_scm_worker {
                    self.scm_view.error_message = None;
                    worker.stage_all();
                }
            }
            CommandId::GIT_UNSTAGE_ALL => {
                if let Some(worker) = &self.git_scm_worker {
                    self.scm_view.error_message = None;
                    worker.unstage_all();
                }
            }
            CommandId::GIT_REFRESH => {
                self.refresh_git_scm();
            }
            LOCK_GROUP | TOGGLE_LOCK_GROUP | UNLOCK_GROUP => {
                self.editor_groups.apply_lock_command(self.editor_groups.active_group_id, id);
            }
            CommandId::SPLIT_EDITOR | CommandId::SPLIT_EDITOR_DOWN => {
                let axis = if id == CommandId::SPLIT_EDITOR_DOWN {
                    SplitAxis::Vertical
                } else {
                    SplitAxis::Horizontal
                };
                if self.terminal_editor_id().is_some() {
                    self.new_terminal_editor(Some(axis), false);
                    return;
                }
                let group_id = self.editor_groups.split_active(axis);
                self.auto_lock_first_editor(group_id);
                if let Some(tab) = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                {
                    self.tab_views.entry(tab.id).or_default();
                }
                self.focus_editor_pending = true;
                self.sync_active_metadata();
            }
            CommandId::CLOSE_EDITOR_GROUP => self.request_close_editor_group(self.editor_groups.active_group_id),
            CommandId::PIN_EDITOR | CommandId::UNPIN_EDITOR | CommandId::KEEP_EDITOR => {
                if let Some(group) = self.editor_groups.active_group_mut() {
                    if id == CommandId::KEEP_EDITOR {
                        if let Some(tab) = group.active_tab_mut() { tab.pin(); }
                    } else {
                        group.set_sticky(group.active_tab, id == CommandId::PIN_EDITOR);
                    }
                }
            }
            CommandId::CLOSE_ALL_EDITORS | CommandId::CLOSE_ALL_GROUPS => {
                let target = if id == CommandId::CLOSE_ALL_GROUPS { CloseTarget::Group } else { CloseTarget::All };
                self.request_close(&self.editor_groups.leaf_ids(), target);
            }
            CommandId::CLOSE_OTHER_EDITORS => self.request_close(&[self.editor_groups.active_group_id], CloseTarget::Others),
            CommandId::CLOSE_SAVED_EDITORS => self.request_close(&[self.editor_groups.active_group_id], CloseTarget::Saved),
            CommandId::CLOSE_EDITORS_TO_THE_RIGHT => self.request_close(&[self.editor_groups.active_group_id], CloseTarget::Right),
            CommandId::JOIN_ALL_GROUPS => {
                self.editor_groups.join_all_groups();
                self.group_more_menu_open = None;
                self.focus_editor_pending = true;
                self.sync_active_metadata();
            }
            CommandId::MOVE_EDITOR_LEFT_GROUP => {
                if self
                    .editor_groups
                    .move_active_tab_to_adjacent_group(-1, self.close_empty_groups)
                {
                    self.focus_editor_pending = true;
                    self.sync_active_metadata();
                }
            }
            CommandId::MOVE_EDITOR_RIGHT_GROUP => {
                if self
                    .editor_groups
                    .move_active_tab_to_adjacent_group(1, self.close_empty_groups)
                {
                    self.focus_editor_pending = true;
                    self.sync_active_metadata();
                }
            }
            CommandId::CLOSE_ACTIVE_EDITOR => self.close_active_editor(),
            CommandId::OPEN_SETTINGS => self.open_settings_editor(),
            CommandId::OPEN_GLOBAL_KEYBINDINGS => self.open_keybindings_editor(),
            CommandId::OPEN_KEYBINDINGS_JSON => self.open_keybindings_json_command(),
            CommandId::IMPORT_VSCODE_KEYBINDINGS => self.import_vscode_keybindings_command(),
            CommandId::OPEN_SETTINGS_JSON => {
                if self.in_ui_frame {
                    self.open_settings_json_async(settings_editor::SettingsScopeTab::User);
                } else {
                    let _ = self.open_settings_json(settings_editor::SettingsScopeTab::User);
                }
            }
            CommandId::OPEN_WORKSPACE_SETTINGS_JSON => {
                if self.in_ui_frame {
                    self.open_settings_json_async(settings_editor::SettingsScopeTab::Workspace);
                } else {
                    let _ = self.open_settings_json(settings_editor::SettingsScopeTab::Workspace);
                }
            }
            CommandId::IMPORT_VSCODE_SETTINGS => {
                if self.in_ui_frame {
                    self.import_vscode_settings_async();
                } else {
                    let _ = self.import_vscode_settings();
                }
            }
            CommandId::CONFIGURE_LOCALE => self.open_configure_locale_picker(),
            CommandId::LOCAL_HISTORY_FIND_ENTRY => self.open_local_history_picker(),
            CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR => self.open_settings_import_wizard(),
            CommandId::TOGGLE_ZEN_MODE => self.zen_mode = !self.zen_mode,
            CommandId::TOGGLE_AUXILIARY_BAR => self.auxiliary_bar_visible = !self.auxiliary_bar_visible,
            CommandId::CUSTOMIZE_LAYOUT => {
                if self.quick_input_open && self.quick_input_mode == QuickInputMode::CustomizeLayout {
                    self.close_quick_input(true);
                } else {
                    self.open_quick_input(QuickInputMode::CustomizeLayout, String::new());
                }
            }
            layout::MOVE_VIEW => self.open_quick_input(QuickInputMode::MoveView, String::new()),
            layout::MOVE_PANEL => self.move_panel_views(ViewSlot::Panel, ViewSlot::SecondarySideBar),
            layout::MOVE_SECONDARY => self.move_panel_views(ViewSlot::SecondarySideBar, ViewSlot::Panel),
            CommandId::RESET_VIEW_LOCATIONS => self.reset_view_locations(),
            CommandId::CENTERED_LAYOUT => self.centered_layout = !self.centered_layout,
            CommandId::ADD_ROOT_FOLDER
            | CommandId::REMOVE_ROOT_FOLDER
            | CommandId::OPEN_WORKSPACE
            | CommandId::SAVE_WORKSPACE_AS
            | CommandId::OPEN_WORKSPACE_CONFIG_FILE => {
                self.execute_multi_root_command(id);
            }
            CommandId::SELECT_THEME => {
                self.open_quick_input(QuickInputMode::ThemePicker, String::new());
                let all = self.theme_registry.all();
                let alt_idx = all
                    .iter()
                    .position(|t| t.is_dark != self.is_dark_theme)
                    .or_else(|| all.iter().position(|t| t.id != self.committed_theme_id)).unwrap_or(0);
                self.quick_input_selected = alt_idx;
                if let Some(target) = all.get(alt_idx) {
                    let preview_id = target.id.clone();
                    self.preview_theme(&preview_id);
                }
            }
            CommandId::SAVE => {
                let _ = self.save_active_buffer();
            }
            CommandId::UNDO => {
                self.undo_active_buffer();
            }
            CommandId::REDO => {
                self.redo_active_buffer();
            }
            CommandId::SELECT_ALL => {
                if let Some(entry) = self.active_buffer_entry_mut() {
                    entry.buffer.select_all();
                }
                self.sync_active_metadata();
            }
            CommandId::ADD_NEXT_FIND_MATCH => {
                if let Some(entry) = self.active_buffer_entry_mut()
                    && entry.buffer.add_next_match_selection()
                {
                    self.scroll_primary_caret_into_view();
                    self.sync_active_metadata();
                }
            }
            CommandId::MOVE_LINES_UP => {
                let _ = self.apply_editor_command(EditCommand::MoveLinesUp);
            }
            CommandId::MOVE_LINES_DOWN => {
                let _ = self.apply_editor_command(EditCommand::MoveLinesDown);
            }
            CommandId::COMMENT_LINE => {
                self.toggle_comment_active();
            }
            CommandId::FIND_IN_FILE => {
                self.open_find_widget(false);
            }
            CommandId::REPLACE_IN_FILE => {
                self.open_find_widget(true);
            }
            CommandId::FIND_NEXT => {
                if !self.find_widget.open {
                    self.open_find_widget(false);
                } else {
                    self.apply_find_action(FindWidgetAction::NextMatch);
                }
            }
            CommandId::FIND_PREV => {
                if !self.find_widget.open {
                    self.open_find_widget(false);
                } else {
                    self.apply_find_action(FindWidgetAction::PrevMatch);
                }
            }
            CommandId::EXPLORER_NEW_FILE => {
                self.activity_view = ActivityView::Explorer;
                self.side_bar_visible = true;
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFile,
                    base_dir: PathBuf::new(),
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            CommandId::EXPLORER_NEW_FOLDER => {
                self.activity_view = ActivityView::Explorer;
                self.side_bar_visible = true;
                self.explorer_inline = Some(ExplorerInlineEdit {
                    kind: InlineEditKind::NewFolder,
                    base_dir: PathBuf::new(),
                    target_rel: PathBuf::new(),
                    input: String::new(),
                    autofocus_pending: true,
                    focused: true,
                });
            }
            CommandId::COPY_RELATIVE_FILE_PATH => {
                if let Some(tab) = self
                    .editor_groups
                    .active_group()
                    .and_then(EditorGroup::active_tab_ref)
                {
                    let rel = tab.rel_path.to_string_lossy().into_owned();
                    self.clipboard_mirror = Some(rel.clone());
                    self.last_copied_rel_path = Some(rel);
                }
            }
            CommandId::TRIGGER_SUGGEST => {
                self.trigger_completion();
            }
            CommandId::SHOW_HOVER => {
                self.trigger_hover();
            }
            CommandId::REVEAL_DEFINITION => {
                self.trigger_definition();
            }
            CommandId::FIND_REFERENCES => {
                self.trigger_references();
            }
            CommandId::RENAME_SYMBOL => {
                self.trigger_rename();
            }
            CommandId::FORMAT_DOCUMENT => {
                self.trigger_format_document();
            }
            CommandId::TOGGLE_OUTPUT => {
                let id = ViewContainerId::Output;
                let slot = self.view_containers.slot_of(&id);
                let visible = match slot {
                    ViewSlot::PrimarySideBar => &mut self.side_bar_visible,
                    ViewSlot::SecondarySideBar => &mut self.auxiliary_bar_visible,
                    ViewSlot::Panel => &mut self.panel_visible,
                };
                if *visible && self.view_containers.active_view(slot) == Some(self.view_containers.container_of(&id))
                    && !self.view_containers.collapsed.contains(&id)
                {
                    *visible = false;
                } else {
                    self.reveal_view_slot(&id);
                    self.sync_legacy_view_fields_from_registry();
                    self.terminal_focused = false;
                }
            }
            CommandId::VIEW_PROBLEMS => {
                self.panel_tab = PanelTab::Problems;
                self.reveal_view_slot(&ViewContainerId::Problems);
                self.terminal_focused = false;
            }
            CommandId::NAVIGATE_BACK => {
                self.navigate_back();
            }
            CommandId::NAVIGATE_FORWARD => {
                self.navigate_forward();
            }
            CommandId::QUICK_FIX => {
                self.trigger_code_actions();
            }
            CommandId::GOTO_WORKSPACE_SYMBOL => {
                self.open_quick_input(QuickInputMode::WorkspaceSymbols, "#".to_owned());
                if let Some(sup) = &self.lsp_supervisor {
                    self.pending_workspace_symbols_req_id =
                        sup.request_workspace_symbols(String::new());
                }
            }
            CommandId::RUN_BUILD_TASK => {
                let _ = self.run_default_build_task();
            }
            CommandId::RUN_TASK => {
                self.open_task_picker();
            }
            CommandId::TOGGLE_INLAY_HINTS => {
                self.toggle_inlay_hints();
            }
            CommandId::INSTALL_PATH_COMMAND => {
                let _ = self.install_path_command();
            }
            _ if self.commands.get(id).is_some_and(|desc| desc.category == "Extension") => {
                self.invoke_extension_command(id.0);
            }
            _ => {
                if let Some(action) = layout::action(id) {
                    self.apply_chrome_context_action(action);
                }
            }
        }
    }
}
