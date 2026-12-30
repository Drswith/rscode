//! Terminal editor actions share the panel's session store. Moving a session changes
//! its host without respawning the shell or reusing the index as a tab identity.
use crate::{
    EditorGroupNode, EditorTab, LanguageId, LineEnding, PanelTab, SplitAxis, TabKind,
    ViewContainerId, ViewSlot, WorkbenchApp,
};
use rscode_workspace::{CommandDescriptor, CommandId, CommandRegistry};

pub(super) const CREATE: CommandId = CommandId("workbench.action.createTerminalEditor");
pub(crate) const SAME_GROUP: CommandId =
    CommandId("workbench.action.createTerminalEditorSameGroup");
pub(crate) const ICON: CommandId = CommandId("workbench.action.terminal.changeIcon");
pub(crate) const COLOR: CommandId = CommandId("workbench.action.terminal.changeColor");
pub(super) const CREATE_SIDE: CommandId = CommandId("workbench.action.createTerminalEditorSide");
pub(super) const MOVE_TO_EDITOR: CommandId = CommandId("workbench.action.terminal.moveToEditor");
pub(crate) const MOVE_TO_PANEL: CommandId =
    CommandId("workbench.action.terminal.moveToTerminalPanel");

// terminalActions.ts:606–692. The contextual move actions lack labels in the F1 dump.
pub(super) fn register(commands: &mut CommandRegistry) {
    for (id, title) in [
        (CREATE, "Create New Terminal in Editor Area"),
        (SAME_GROUP, "Create New Terminal in Editor Area"),
        (ICON, "Change Icon"),
        (COLOR, "Change Color"),
        (
            CREATE_SIDE,
            "Create New Terminal in Editor Area to the Side",
        ),
        (MOVE_TO_EDITOR, "Move Terminal into Editor Area"),
        (MOVE_TO_PANEL, "Move Terminal into Panel"),
    ] {
        commands.register(CommandDescriptor {
            id,
            category: "Terminal",
            title,
        });
    }
}

impl WorkbenchApp {
    pub(crate) fn terminal_editor_id(&self) -> Option<u64> {
        match self.editor_groups.active_group()?.active_tab_ref()?.kind {
            TabKind::Terminal { session_id } => Some(session_id),
            _ => None,
        }
    }

    pub(crate) fn active_terminal_is_editor(&self) -> bool {
        self.active_terminal()
            .is_some_and(|s| self.terminal_split.editor_ids.contains(&s.id))
    }

    fn terminal_tab(&self, id: u64) -> Option<(u64, usize)> {
        self.editor_groups.leaf_ids().into_iter().find_map(|gid| {
            let group = self.editor_groups.root.find_group(gid)?;
            group
                .tabs
                .iter()
                .position(|t| t.kind == TabKind::Terminal { session_id: id })
                .map(|index| (gid, index))
        })
    }

    pub(crate) fn focus_terminal_editor(&mut self, id: u64) {
        let Some(idx) = self.terminals.iter().position(|s| s.id == id) else {
            return;
        };
        if self.active_terminal_idx != idx {
            if !self.active_terminal_is_editor() {
                self.terminal_split.last_panel_id = self.active_terminal().map(|s| s.id);
            }
            self.active_terminal_idx = idx;
            self.terminal_selection = None;
        }
        crate::focus_zone::set_focus_zone(crate::focus_zone::FocusZone::Editor);
        self.editor_focused = false;
        self.focus_editor_pending = false;
        self.terminal_focused = true;
        self.focus_terminal_pending = true;
    }

    pub(crate) fn select_terminal(&mut self, index: usize) {
        let Some(id) = self.terminals.get(index).map(|s| s.id) else {
            return;
        };
        if let Some((gid, pos)) = self.terminal_tab(id) {
            self.editor_groups.focus_group(gid);
            if let Some(group) = self.editor_groups.active_group_mut() {
                group.active_tab = pos;
            }
            self.focus_terminal_editor(id);
            self.sync_active_metadata();
        } else {
            self.active_terminal_idx = index;
            self.focus_panel_terminal();
            self.panel_tab = PanelTab::Terminal;
            self.reveal_view_slot(&ViewContainerId::Terminal);
            self.editor_focused = false;
            self.focus_editor_pending = false;
            self.terminal_focused = true;
            self.focus_terminal_pending = true;
        }
    }

    pub(super) fn new_terminal_editor(&mut self, axis: Option<SplitAxis>, same_group: bool) {
        let id = self.spawn_editor_session();
        self.open_terminal_editor(id, axis, same_group);
    }

    pub(crate) fn move_terminal_to_editor(&mut self, index: usize) {
        let Some(id) = self.terminals.get(index).map(|s| s.id) else {
            return;
        };
        if self.terminal_split.editor_ids.contains(&id) {
            self.select_terminal(index);
            return;
        }
        self.move_session_to_editor(index);
        if self.panel_terminal_idx().is_none()
            && self.panel_tab == PanelTab::Terminal
            && self.view_containers.slot_of(&ViewContainerId::Terminal) == ViewSlot::Panel
        {
            self.panel_visible = false;
        }
        self.open_terminal_editor(id, None, false);
    }

    fn open_terminal_editor(&mut self, session_id: u64, axis: Option<SplitAxis>, same_group: bool) {
        let tab = EditorTab {
            id: self.editor_groups.alloc_tab_id(),
            title: self.active_terminal().unwrap().process_title().to_owned(),
            rel_path: format!("vscode-terminal:/{session_id}").into(),
            language: LanguageId::PlainText,
            kind: TabKind::Terminal { session_id },
            is_preview: false,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: Vec::new(),
        };
        if let Some(axis) = axis {
            self.editor_groups.split_with_tab(axis, None);
        }
        let target = same_group.then_some(self.editor_groups.active_group_id);
        self.open_grid_tab(tab, false, target);
        self.focus_terminal_editor(session_id);
        self.sync_active_metadata();
    }

    pub(super) fn move_terminal_to_panel(&mut self) {
        if let Some(id) = self.terminal_editor_id()
            && let Some(index) = self.terminals.iter().position(|s| s.id == id)
        {
            self.move_session_to_panel(index);
            self.remove_terminal_tab(id);
            self.select_terminal(index);
        }
    }

    pub(crate) fn remove_terminal_tab(&mut self, id: u64) {
        let Some((gid, index)) = self.terminal_tab(id) else {
            return;
        };
        let active = self.terminal_editor_id() == Some(id);
        if let Some(group) = self.editor_groups.root.find_group(gid) {
            self.tab_views.remove(&group.tabs[index].id);
        }
        self.editor_groups
            .close_tab_in_group_with_policy(gid, index, self.close_empty_groups);
        if active {
            self.terminal_focused = false;
            self.focus_terminal_pending = false;
            self.focus_editor_pending = true;
        }
        self.sync_active_metadata();
    }

    pub(super) fn sync_terminal_titles(&mut self) {
        if self.terminal_split.editor_ids.is_empty() {
            return;
        }
        fn update(node: &mut EditorGroupNode, sessions: &[rscode_terminal::TerminalSession]) {
            match node {
                EditorGroupNode::Leaf(group) => {
                    for tab in &mut group.tabs {
                        if let TabKind::Terminal { session_id } = tab.kind
                            && let Some(session) = sessions.iter().find(|s| s.id == session_id)
                            && tab.title != session.process_title()
                        {
                            tab.title.clear();
                            tab.title.push_str(session.process_title());
                        }
                    }
                }
                EditorGroupNode::Split { first, second, .. } => {
                    update(first, sessions);
                    update(second, sessions);
                }
            }
        }
        update(&mut self.editor_groups.root, &self.terminals);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick_input::{QuickInputAction, QuickInputMode};
    use crate::session::SessionGroupNode;

    #[test]
    fn palette_resolves_the_public_command_with_or_without_category() {
        let mut app = WorkbenchApp::new(Vec::new());
        for prefix in ["", "Terminal: "] {
            app.open_quick_input(
                QuickInputMode::Commands,
                format!(">{prefix}Create New Terminal in Editor Area"),
            );
            let rows = app.quick_input_items();
            assert_eq!(rows[0].action, QuickInputAction::RunCommand(CREATE));
            assert!(
                !rows
                    .iter()
                    .any(|r| r.action == QuickInputAction::RunCommand(SAME_GROUP))
            );
        }
    }

    #[test]
    fn moving_and_closing_only_affects_the_target_session() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.execute_command(CommandId::TOGGLE_TERMINAL);
        assert_eq!(app.terminals.len(), 1);
        let panel = app.active_terminal().unwrap().id;
        app.execute_command(CREATE);
        let id = app.terminal_editor_id().unwrap();
        assert_ne!(panel, id);
        assert!(app.panel_visible);
        let idx = app.panel_terminal_idx().unwrap();
        assert_eq!(app.terminals[idx].id, panel);
        app.active_terminal_mut().unwrap().feed_output(b"test");
        let cursor = app.active_terminal().unwrap().cursor_state();
        app.execute_command(MOVE_TO_PANEL);
        assert_eq!(app.active_terminal().unwrap().id, id);
        assert!(app.terminal_editor_id().is_none());
        app.execute_command(MOVE_TO_EDITOR);
        assert_eq!(app.terminal_editor_id(), Some(id));
        assert_eq!(app.active_terminal().unwrap().cursor_state(), cursor);
        assert!(app.panel_visible);
        app.apply_terminal_panel_action(crate::TerminalPanelAction::KillActive);
        assert!(app.panel_terminal_idx().is_none());
        assert_eq!(app.terminal_editor_id(), Some(id));
        app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
        assert!(app.terminals().iter().all(|s| s.id != id && s.id != panel));
    }

    #[test]
    fn closing_a_terminal_targets_the_revealed_tab_even_when_a_panel_session_is_newer() {
        for close in [CommandId::CLOSE_ACTIVE_EDITOR, CommandId::TERMINAL_KILL] {
            let mut app = WorkbenchApp::new(Vec::new());
            app.open_memory_buffer("draft.txt".into(), "original", false);
            app.execute_command(SAME_GROUP);
            let first = app.terminal_editor_id().unwrap();
            app.new_terminal();
            let panel = app.active_terminal().unwrap().id;
            app.execute_command(SAME_GROUP);
            assert_ne!(app.terminal_editor_id(), Some(first));
            app.execute_command(close);
            assert_eq!(app.terminal_editor_id(), Some(first));
            assert_eq!(app.active_terminal().unwrap().id, first);
            assert!(app.terminal_focused);
            app.execute_command(CommandId::TERMINAL_KILL);
            assert!(app.terminals().iter().any(|s| s.id == panel));
            assert!(app.terminal_editor_id().is_none());
            assert!(!app.terminal_focused);
        }
    }

    #[test]
    fn each_split_gets_a_distinct_shell_and_explicit_group_ignores_the_lock() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.execute_command(CREATE_SIDE);
        let right = app.editor_groups.active_group_id;
        let first = app.terminal_editor_id().unwrap();
        assert!(app.editor_groups.active_group().unwrap().is_locked);
        app.execute_command(SAME_GROUP);
        assert_eq!(app.editor_groups.active_group_id, right);
        let second = app.terminal_editor_id().unwrap();
        assert_ne!(first, second);
        app.execute_command(CommandId::SPLIT_EDITOR);
        let third = app.terminal_editor_id().unwrap();
        assert_ne!(third, second);
        app.execute_command(CommandId::TERMINAL_KILL);
        assert!(app.terminals().iter().all(|s| s.id != third));
        for id in [first, second] {
            assert!(app.terminal_tab(id).is_some());
        }
    }

    #[test]
    fn default_location_only_applies_to_untargeted_new_terminal() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.apply_settings_jsonc(Some(r#"{"terminal.integrated.defaultLocation":"editor"}"#), None)
            .unwrap();
        app.execute_command(CommandId::TERMINAL_NEW);
        let id = app.terminal_editor_id().unwrap();
        assert!(!app.panel_visible);
        assert!(app.terminal_split_groups().is_empty());
        app.apply_terminal_panel_action(crate::TerminalPanelAction::NewTerminal);
        assert!(app.panel_visible);
        assert_ne!(app.active_terminal().unwrap().id, id);
        assert!(app.terminal_tab(id).is_some());
    }

    #[test]
    fn restoring_file_tabs_skips_transient_terminal_ids() {
        let mut app = WorkbenchApp::new(Vec::new());
        let count = app.editor_groups.active_group().unwrap().tabs.len();
        app.execute_command(CREATE);
        let SessionGroupNode::Leaf {
            tabs, active_tab, ..
        } = app.snapshot_session().editor_groups
        else {
            panic!("unexpected split");
        };
        assert_eq!(tabs.len(), count);
        assert!(active_tab < count);
        assert!(
            tabs.iter()
                .all(|tab| !tab.rel_path.starts_with("vscode-terminal:"))
        );
    }
}
