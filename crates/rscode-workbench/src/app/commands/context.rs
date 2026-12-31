//! Immutable command preconditions, shared by binding dispatch and workbench surfaces.
use crate::focus_zone::{FocusZone, current_focus_zone};
use crate::menus::MenuWhenEnv;
use crate::{
    CommandId, DebugSessionStatus, EditorGroup, EditorGroupNode, Platform, TabKind, WhenContext,
    WorkbenchApp,
};

impl WorkbenchApp {
    /// Snapshots command targets independently of the keyboard focus taken by a picker or menu.
    #[must_use]
    pub fn menu_when_env(&self) -> MenuWhenEnv {
        let group = self.editor_groups.active_group();
        let tab = group.and_then(EditorGroup::active_tab_ref);
        let entry = tab.and_then(|t| self.tab_buffer_entry(t));
        let base = self.compute_live_when_context(tab, entry);
        let mut env = MenuWhenEnv::for_workbench(base);
        env.is_macos = self.keymap.platform() == Platform::MacOs;
        env.is_multi_root_workspace = self.is_multi_root_mode();
        env.workspace_folder_count = self.multi_root().roots().len();
        env.can_navigate_back = self.nav_history.can_go_back();
        env.can_navigate_forward = self.nav_history.can_go_forward();
        env.git_available = self.git_scm_worker.is_some();
        env.debug_stopped = self.debug.status == DebugSessionStatus::Stopped;
        env.can_maximize_panel = self.panel_alignment == crate::layout::PanelAlignment::Center;
        env.panel_focus = base.contains(WhenContext::PANEL_VISIBLE)
            && !self.quick_input_open
            && !self.preferences_modal_open()
            && (current_focus_zone() == FocusZone::Panel
                || base.contains(WhenContext::TERMINAL_FOCUS))
            && !self.active_terminal_is_editor();
        env.terminal_tabs_singular = self.active_terminal().is_some();
        env.terminal_group_count = self
            .terminal_split_groups()
            .len()
            .max(usize::from(self.panel_terminal_idx().is_some()));
        env.split_terminal_tab_focused = self.active_terminal_group().is_some_and(|g| g.len() > 1);

        env.multiple_editor_groups =
            matches!(self.editor_groups.root, EditorGroupNode::Split { .. });
        env.multiple_tabs = group.is_some_and(|g| g.tabs.len() > 1);
        env.tabs_to_right = group.is_some_and(|g| g.active_tab + 1 < g.tabs.len());
        env.left_group =
            self.editor_groups.root.first_leaf_id() != self.editor_groups.active_group_id;
        let mut last = &self.editor_groups.root;
        while let EditorGroupNode::Split { second, .. } = last {
            last = second;
        }
        env.right_group = last.first_leaf_id() != self.editor_groups.active_group_id;
        env.editor_enable_preview = self.workbench_enable_preview;
        env.editor_is_preview = tab.is_some_and(|t| t.is_preview);
        env.editor_is_dirty = tab.is_some_and(|t| t.is_dirty);
        env.side_by_side_active = tab.is_some_and(|t| {
            matches!(t.kind, TabKind::Diff { diff_id } if self.diff_tabs.contains_key(&diff_id))
        });
        env.active_editor = tab.map(|t| match t.kind {
            TabKind::Text => "workbench.editors.files.textFileEditor",
            TabKind::Terminal { .. } => "terminalEditor",
            TabKind::Diff { .. } => "workbench.editors.textDiffEditor",
            TabKind::SettingsEditor => "workbench.editor.settings2",
            TabKind::KeybindingsEditor => "workbench.editor.keybindings",
            TabKind::ExtensionDetail { .. } => "workbench.editor.extension",
            TabKind::MarkdownPreview | TabKind::SvgPreview => "WebviewEditor",
        });
        env.is_filesystem_resource = tab.is_some_and(|t| {
            matches!(
                t.kind,
                TabKind::Text
                    | TabKind::Diff { .. }
                    | TabKind::MarkdownPreview
                    | TabKind::SvgPreview
            )
        });
        env.explorer_has_resource = env.is_filesystem_resource;
        env.explorer_selected_for_compare = self.comparison_path().is_some();
        env.explorer_language = tab
            .filter(|_| env.is_filesystem_resource)
            .map(|t| t.language);
        env.editor_buffer = entry.is_some()
            && (!self.preferences_modal_open() || self.editor_groups.modal.is_some())
            && tab.is_some_and(|t| t.kind == TabKind::Text || env.side_by_side_active);
        env.editor_writable = env.editor_buffer && !env.editor_read_only;
        env.empty_selection_clipboard = entry
            .map_or(&self.default_editor_settings, |e| self.editor_settings_for_lang(e.language))
            .empty_selection_clipboard;
        env.can_split_in_group = env.editor_buffer && !env.side_by_side_active;
        env.editor_has_available_ids = env.is_filesystem_resource;
        env.set_breadcrumbs(tab, entry);
        env.editor_has_diagnostics = tab.is_some_and(|t| {
            self.diagnostics
                .explorer_severities()
                .contains_key(&t.rel_path)
        });
        env
    }

    // The reference catalog includes commands with no provider in this installation.
    pub(crate) fn run_catalog_command(&mut self, id: CommandId) {
        use crate::notifications::{NotificationProgress, NotificationSeverity, NotificationSource};
        if self.command_enabled(id) {
            self.execute_command(id);
            return;
        }
        self.notifications.push(
            NotificationSeverity::Warning,
            format!("Command '{}' is unavailable in this context.", id.0),
            NotificationSource::System("Commands".into()),
            NotificationProgress::None,
            Vec::new(),
            Vec::new(),
            false,
            None,
        );
    }

    /// Checks the same preconditions again at dispatch in case a cached menu is stale.
    #[must_use]
    pub fn command_enabled(&self, id: CommandId) -> bool {
        match self.commands.get(id) {
            Some(desc) if desc.category == "Extension" => {
                self.ext_ui.has_supervisor() && self.extensions.menu_command_owners.contains_key(id.0)
            }
            None if !matches!(id, super::COMPARE_ACTIVE_FILE | CommandId("workbench.action.toggleMaximizedPanel")) => false,
            _ => self.editor_groups.lock_command_enabled(id)
                .unwrap_or_else(|| self.menu_when_env().command_enabled(id)),
        }
    }
}

impl MenuWhenEnv {
    pub(crate) fn can_copy_editor_text(&self) -> bool {
        self.editor_buffer
            && (self.empty_selection_clipboard || self.base.contains(WhenContext::EDITOR_HAS_SELECTION))
    }

    /// Checks target availability. Registration and row-specific actions belong to their providers.
    #[must_use]
    pub fn command_enabled(&self, id: CommandId) -> bool {
        if !self.base.contains(WhenContext::FROZEN_VIEWS_ENABLED) && frozen_command(id.0) {
            return false;
        }
        match id {
            super::COMPARE_ACTIVE_FILE => {
                self.editor_buffer && !self.side_by_side_active && self.workspace_folder_count > 0
            }
            CommandId("editor.action.clipboardCopyAction") => self.can_copy_editor_text(),
            CommandId("editor.action.clipboardCutAction") => self.editor_writable && self.can_copy_editor_text(),
            CommandId("editor.action.clipboardPasteAction")
            | CommandId::SAVE
            | CommandId::UNDO
            | CommandId::REDO
            | CommandId::MOVE_LINES_UP
            | CommandId::MOVE_LINES_DOWN
            | CommandId::COMMENT_LINE
            | CommandId::REPLACE_IN_FILE
            | CommandId::RENAME_SYMBOL
            | CommandId::FORMAT_DOCUMENT
            | CommandId::TRIGGER_SUGGEST
            | CommandId::QUICK_FIX => self.editor_writable,
            CommandId::SELECT_ALL
            | CommandId::ADD_NEXT_FIND_MATCH
            | CommandId::GOTO_LINE
            | CommandId::FIND_IN_FILE
            | CommandId::FIND_NEXT
            | CommandId::FIND_PREV
            | CommandId::SHOW_HOVER
            | CommandId::REVEAL_DEFINITION
            | CommandId::FIND_REFERENCES
            | CommandId::TOGGLE_BREAKPOINT => self.editor_buffer,
            CommandId::PREVIEW_MARKDOWN
            | CommandId::PREVIEW_MARKDOWN_SIDE
            | CommandId::COPY_RELATIVE_FILE_PATH => self.is_filesystem_resource,
            CommandId::DIFF_NEXT_CHANGE
            | CommandId::DIFF_PREV_CHANGE
            | CommandId::DIFF_TOGGLE_INLINE => self.side_by_side_active,
            CommandId::CLOSE_ACTIVE_EDITOR
            | CommandId::CLOSE_EDITOR_GROUP
            | CommandId::CLOSE_ALL_EDITORS
            | CommandId::CLOSE_ALL_GROUPS => {
                self.active_editor.is_some() || self.multiple_editor_groups
            }
            CommandId::KEEP_EDITOR => self.editor_is_preview,
            CommandId::PIN_EDITOR => self.active_editor.is_some() && !self.editor_is_pinned,
            CommandId::UNPIN_EDITOR => self.editor_is_pinned,
            CommandId::CLOSE_OTHER_EDITORS => self.multiple_tabs,
            CommandId::CLOSE_EDITORS_TO_THE_RIGHT => self.tabs_to_right,
            CommandId::CLOSE_SAVED_EDITORS => self.active_editor.is_some(),
            CommandId::JOIN_ALL_GROUPS => self.multiple_editor_groups,
            CommandId::MOVE_EDITOR_LEFT_GROUP => self.active_editor.is_some() && self.left_group,
            CommandId::MOVE_EDITOR_RIGHT_GROUP => {
                self.active_editor.is_some() && (self.right_group || self.multiple_tabs)
            }
            CommandId::NAVIGATE_BACK => self.can_navigate_back,
            CommandId::NAVIGATE_FORWARD => self.can_navigate_forward,
            crate::app::terminal::MOVE_TO_PANEL => self.active_editor == Some("terminalEditor"),
            crate::app::terminal::MOVE_TO_EDITOR => self.terminal_group_count > 0,
            crate::app::terminal::ICON | crate::app::terminal::COLOR
            | CommandId::TERMINAL_KILL | CommandId::TERMINAL_CLEAR => self.terminal_tabs_singular,
            CommandId::GIT_STAGE_ALL | CommandId::GIT_UNSTAGE_ALL => self.git_available,
            CommandId::DEBUG_STEP_OVER | CommandId::DEBUG_STEP_INTO | CommandId::DEBUG_STEP_OUT => {
                self.debug_stopped
            }
            CommandId::DEBUG_STOP => self.base.contains(WhenContext::DEBUG_IN_PROGRESS),
            CommandId("workbench.action.toggleMaximizedPanel") => self.can_maximize_panel,
            CommandId::RENAME_FILE | CommandId::MOVE_FILE_TO_TRASH => false,
            _ => true,
        }
    }
}

// The palette also contains reference-only commands without a local descriptor.
fn frozen_command(id: &str) -> bool {
    matches!(id, "workbench.view.debug" | "activityBarContext.run.and.debug"
        | "statusBarContext.remote.host" | "closeBreakpointWidget" | "npm.debugScript"
        | "workbench.extensions.actions.installLocalExtensionsInRemote"
        | "workbench.mcp.openRemoteUserMcpJson" | "testing.callStack.debug")
        || [
            "workbench.action.debug.", "workbench.debug.", "editor.debug.", "debug.",
            "breakpointWidget.", "repl.", "testing.debug", "extension.js-debug.",
            "extension.node-debug.", "extension.pwa-node-debug.", "workbench.action.remote.",
            "workbench.action.openRemoteSettings", "workbench.remote.", "remote.",
            "remoteExplorer.", "opensshremotes.",
        ].iter().any(|prefix| id.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActivityView, PanelTab, focus_zone::set_focus_zone, menus::eval_menu_when};

    #[test]
    fn tab_menu_requires_outline_crumbs_in_the_active_pane() {
        use crate::menus::{MenuId, global_menu_registry};

        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        let has_copy = |app: &WorkbenchApp| {
            global_menu_registry()
                .eval_menu_with_env(MenuId::EditorTitleContext, &app.menu_when_env())
                .iter()
                .any(|entry| entry.command_id == "breadcrumbs.copyPath")
        };
        let snapshot = std::sync::Arc::make_mut(&mut app.active_buffer_entry_mut().unwrap().syntax);
        snapshot.symbols.push(rscode_syntax::SymbolBreadcrumb {
            name: "main".into(),
            kind_codicon: "symbol-function",
            line_range: 0..=1,
        });
        assert!(has_copy(&app));
        let group = app.editor_groups.active_group_mut().unwrap();
        group.active_tab_mut().unwrap().kind = TabKind::Diff { diff_id: 1 };
        assert!(!has_copy(&app));
    }

    #[test]
    fn secondary_selection_updates_commands_without_a_text_edit() {
        use crate::{Selection, SelectionSet};

        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        let version = app.active_buffer_entry().unwrap().buffer.version();
        for end in [2, 1] {
            let selections = SelectionSet::from_selections(
                vec![Selection::caret(0), Selection::range(1, end)],
                0,
            );
            app.active_buffer_entry_mut().unwrap().buffer.set_selections(selections);
            let flags = app.when_context();
            assert!(flags.contains(WhenContext::HAS_MULTI_CURSOR));
            assert_eq!(flags.contains(WhenContext::EDITOR_HAS_SELECTION), end == 2);
            assert_eq!(app.menu_when_env().base, flags);
            assert_eq!(app.active_buffer_entry().unwrap().buffer.version(), version);
        }
    }

    #[test]
    fn native_edit_actions_cannot_modify_the_editor_behind_a_picker() {
        use crate::menubar::MenubarAction;
        let mut app = WorkbenchApp::default();
        let original = app.active_buffer_entry().unwrap().buffer.rope().to_string();
        app.clipboard_mirror = Some("unrelated".into());
        app.execute_command(CommandId::QUICK_OPEN);
        for action in [MenubarAction::EditCopy, MenubarAction::EditCut, MenubarAction::EditPaste] {
            app.execute_menubar_action(None, action);
            assert_eq!(app.active_buffer_entry().unwrap().buffer.rope().to_string(), original);
            assert_eq!(app.clipboard_mirror.as_deref(), Some("unrelated"));
        }
    }

    #[test]
    fn picker_retains_the_target_but_preview_and_preferences_cannot_edit_it() {
        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        app.execute_command(CommandId::SELECT_ALL);
        app.execute_command(CommandId::SHOW_COMMANDS);
        let env = app.menu_when_env();
        assert!(eval_menu_when(
            Some("inQuickOpen && !editorTextFocus && editorHasSelection"),
            &env
        ));
        assert!(env.command_enabled(CommandId("editor.action.clipboardCutAction")));
        assert!(env.command_enabled(CommandId::COMMENT_LINE));
        app.close_quick_input(false);
        app.execute_command(CommandId::OPEN_SETTINGS);
        assert!(!app.command_enabled(CommandId::COMMENT_LINE));
        app.close_preferences_modal();
        app.execute_command(CommandId::PREVIEW_MARKDOWN);
        let version = app.active_buffer_entry().unwrap().buffer.version();
        let env = app.menu_when_env();
        assert!(eval_menu_when(
            Some("editorReadonly && !He.writable && !editorHasSelection"),
            &env
        ));
        app.execute_command(CommandId::COMMENT_LINE);
        assert_eq!(app.active_buffer_entry().unwrap().buffer.version(), version);
        assert_eq!(app.last_command, Some(CommandId::PREVIEW_MARKDOWN));
    }

    #[test]
    fn focus_follows_search_panel_and_terminal_without_leaking_editor_bindings() {
        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        app.activity_view = ActivityView::Search;
        app.search_view.input_focused = true;
        assert!(!app.when_context().contains(WhenContext::EDITOR_FOCUS));
        app.search_view.input_focused = false;
        set_focus_zone(FocusZone::Panel);
        app.panel_visible = true;
        app.panel_tab = PanelTab::Output;
        let panel = app.menu_when_env().with_view("workbench.panel.output");
        assert!(eval_menu_when(
            Some("panelFocus && inOutput && !editorTextFocus"),
            &panel
        ));
        app.execute_command(CommandId::TOGGLE_TERMINAL);
        assert!(app.when_context().contains(WhenContext::TERMINAL_FOCUS));
        app.execute_command(CommandId::TOGGLE_PANEL);
        set_focus_zone(FocusZone::Editor);
        assert!(app.when_context().contains(WhenContext::EDITOR_FOCUS));
        let row = app.menu_when_env().for_search_row(true, true);
        assert!(eval_menu_when(
            Some("sn.MatchFocusKey && sn.ReplaceActiveKey && !sn.FileFocusKey"),
            &row
        ));
    }

    #[test]
    fn empty_groups_and_navigation_use_live_targets() {
        let mut app = WorkbenchApp::default();
        app.execute_command(CommandId::CLOSE_ALL_EDITORS);
        app.resolve_pending_group_close(crate::DirtyGroupCloseAction::DontSave);
        assert!(!app.menu_when_env().lookup_bool("resourceSet"));
        assert!(!app.command_enabled(CommandId::SAVE));
        assert!(!app.command_enabled(CommandId::NAVIGATE_BACK));
        assert!(!app.command_enabled(CommandId::JOIN_ALL_GROUPS));
        app.execute_command(CommandId::SPLIT_EDITOR);
        assert!(app.command_enabled(CommandId::JOIN_ALL_GROUPS));
        app.execute_command(CommandId::JOIN_ALL_GROUPS);
        assert_eq!(app.editor_groups.leaf_count(), 1);
    }

    #[test]
    fn only_registered_handlers_and_explicit_panel_action_dispatch() {
        let mut app = WorkbenchApp::default();
        assert!(!app.command_enabled(CommandId::VIEW_DEBUG));
        assert!(!app.command_enabled(CommandId::DEBUG_START_CONTINUE));
        app.apply_settings_jsonc(
            Some(r#"{"workbench.experimental.enableFrozenViews":true}"#),
            None,
        ).unwrap();
        for id in [
            CommandId::VIEW_DEBUG,
            CommandId::DEBUG_START_CONTINUE,
            CommandId::PREVIEW_MARKDOWN,
            crate::notifications::CMD_SHOW_LIST,
            crate::notifications::CMD_TOGGLE_DND,
        ] {
            assert!(app.command_enabled(id), "{}", id.0);
        }
        app.panel_visible = false;
        let maximize = CommandId("workbench.action.toggleMaximizedPanel");
        app.execute_command(maximize);
        assert!(app.panel_visible && app.is_panel_maximized());
        let unknown = CommandId("test.unknown");
        app.execute_command(unknown);
        assert_eq!(app.last_command, Some(maximize));
        app.commands.register(rscode_workspace::CommandDescriptor {
            id: unknown,
            title: "A disconnected extension",
            category: "Extension",
        });
        app.execute_command(unknown);
        assert_eq!(app.last_command, Some(maximize));
        let unread = app.notifications.unread_count();
        app.run_catalog_command(unknown);
        assert_eq!(app.notifications.unread_count(), unread + 1);
        app.invoke_extension_command(unknown.0);
        assert_eq!(app.last_command, Some(maximize));
        assert!(app.ext_ui.last_invoked_command.is_none());
    }
}
