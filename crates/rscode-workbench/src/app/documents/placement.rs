use crate::{EditorTab, SplitAxis, TabKind, WorkbenchApp};

impl WorkbenchApp {
    pub(in crate::app) fn editor_side_axis(&self) -> SplitAxis {
        if self
            .resolved_settings()
            .effective_value("workbench.editor.openSideBySideDirection", None)
            .is_some_and(|value| value == "down")
        {
            SplitAxis::Vertical
        } else {
            SplitAxis::Horizontal
        }
    }

    pub(crate) fn split_for_side_editor(&mut self) -> Option<u64> {
        if self.pending_close_group.is_some() {
            return None;
        }
        if self.editor_groups.modal.is_some() {
            self.dock_modal_json();
        }
        let id = self.editor_groups.split_active(SplitAxis::Horizontal);
        self.editor_group_count = self.editor_groups.leaf_count();
        Some(id)
    }

    // editorGroupFinder.ts: explicit targets and revealIfOpen precede useModal=all.
    pub(super) fn place_text_tab(
        &mut self,
        tab: EditorTab,
        preview: bool,
        target: Option<u64>,
    ) -> Option<u64> {
        if target.is_some()
            || !self
                .resolved_settings()
                .effective_value("workbench.editor.useModal", None)
                .is_some_and(|v| v == "all")
        {
            return self.open_grid_tab(tab, preview, target);
        }
        if self.pending_close_group.is_some() {
            return None;
        }
        if let Some(group) = self.editor_groups.modal.as_mut() {
            if group
                .active_tab_ref()
                .is_some_and(|t| t.rel_path == tab.rel_path)
            {
                group.open_or_focus(tab, preview);
                return Some(group.id);
            }
            // The floating host holds one text editor. Keep an unsaved document in the grid.
            if group.active_tab_ref().is_some_and(|t| t.is_dirty) {
                self.dock_modal_json();
            } else {
                self.close_modal_json();
            }
            self.editor_groups.modal.is_none().then_some(())?;
        }
        if self
            .resolved_settings()
            .effective_value("workbench.editor.revealIfOpen", None)
            .is_some_and(|v| v == true)
            && let Some(id) = self.editor_groups.opened_group(&tab)
        {
            self.editor_groups.focus_group(id);
            return self.open_grid_tab(tab, preview, Some(id));
        }
        self.show_modal_text(tab).then_some(())?;
        Some(self.editor_groups.modal.as_ref()?.id)
    }

    /// Only implicit opens choose and activate a group. An explicit target can be in the background.
    pub(crate) fn open_grid_tab(
        &mut self,
        tab: EditorTab,
        preview: bool,
        target: Option<u64>,
    ) -> Option<u64> {
        // The comparison canvas lives in the grid. Keep the text document beside it.
        if matches!(tab.kind, TabKind::Diff { .. }) && self.editor_groups.modal.is_some() {
            self.dock_modal_json();
            self.editor_groups.modal.is_none().then_some(())?;
        }
        let group_id = target.unwrap_or_else(|| {
            let active = self.editor_groups.active_group_id;
            if self
                .editor_groups
                .root
                .find_group(active)
                .is_some_and(|g| !g.is_locked)
            {
                return active;
            }
            let settings = self.resolved_settings();
            let reveal = settings
                .effective_value("workbench.editor.revealIfOpen", None)
                .is_some_and(|value| value.as_bool() == Some(true));
            let axis = self.editor_side_axis();
            self.editor_groups.implicit_target(&tab, reveal, axis)
        });
        self.editor_group_count = self.editor_groups.leaf_count();
        let group = self.editor_groups.find_group_mut(group_id)?;
        let first = group.tabs.is_empty();
        group.open_or_focus(tab, preview);
        self.tab_views
            .entry(group.active_tab_ref()?.id)
            .or_default();
        if first {
            self.auto_lock_first_editor(group_id);
        }
        Some(group_id)
    }

    // editorGroupView.ts:1347–1357. A new first editor can lock a split, never a lone group.
    pub(in crate::app) fn auto_lock_first_editor(&mut self, id: u64) {
        if self.editor_groups.leaf_count() > 1
            && let Some(group) = self.editor_groups.root.find_group_mut(id)
            && let Some(tab) = group.active_tab_ref()
        {
            // editorConfiguration.ts enables auto-lock by default for terminalEditor.
            let (key, default) = match tab.kind {
                TabKind::Terminal { .. } => ("terminalEditor", true),
                TabKind::Text | TabKind::Diff { .. } => ("default", false),
                _ => return,
            };
            if self
                .resolved_settings
                .effective_value("workbench.editor.autoLockGroups", None)
                .and_then(|value| value[key].as_bool())
                .unwrap_or(default)
            {
                group.is_locked = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_groups::{LOCK_GROUP, TOGGLE_LOCK_GROUP, UNLOCK_GROUP};
    use crate::{CommandId, QuickInputAction, QuickInputMode};
    use std::path::Path;

    fn modal_app() -> WorkbenchApp {
        let mut app = WorkbenchApp::new(vec![env!("CARGO_MANIFEST_DIR").into()]);
        app.apply_settings_jsonc(Some(r#"{"workbench.editor.useModal":"all"}"#), None)
            .unwrap();
        app
    }

    #[test]
    fn explicit_side_targets_stay_in_the_grid_in_modal_mode() {
        let mut app = modal_app();
        let file = Path::new("Cargo.toml");
        assert!(app.open_file(Path::new("src/lib.rs"), false));
        assert!(app.preferences_modal_open());
        app.open_file_to_side(file);
        assert!(!app.preferences_modal_open());
        assert_eq!(app.editor_groups.leaf_count(), 2);
        let buffer = app.active_buffer_id().unwrap();
        app.open_location_to_side(file, 1, 0);
        assert!(!app.preferences_modal_open());
        assert_eq!(app.editor_groups.leaf_count(), 3);
        assert_eq!(app.active_buffer_id(), Some(buffer));
        assert_eq!(
            app.editor_groups
                .active_group()
                .unwrap()
                .active_tab_ref()
                .unwrap()
                .cursor_line,
            2
        );
    }

    #[test]
    fn opening_another_file_keeps_unsaved_text_accessible() {
        let mut app = modal_app();
        assert!(app.open_file(Path::new("Cargo.toml"), true));
        let id = app.active_buffer_id();
        assert!(app.apply_editor_command(crate::EditCommand::InsertText("unsaved".into())));
        assert!(app.open_file(Path::new("src/lib.rs"), false));
        assert_ne!(app.active_buffer_id(), id);
        app.close_preferences_modal();
        assert_eq!(app.active_buffer_id(), id);
        assert!(app.active_buffer_entry().unwrap().buffer.is_dirty());
    }

    #[test]
    fn dirty_modal_retains_its_buffer_on_switch_rename_and_close() {
        use crate::group_modal::DirtyGroupCloseAction;
        let mut app = modal_app();
        let file = Path::new("Cargo.toml");
        assert!(app.open_file(file, true));
        let id = app.active_buffer_id().unwrap();
        assert!(app.apply_editor_command(crate::EditCommand::InsertText("unsaved".into())));
        app.close_preferences_modal();
        assert!(app.pending_close_group.is_some());
        assert!(!app.open_file(Path::new("src/lib.rs"), false));
        app.resolve_pending_group_close(DirtyGroupCloseAction::Cancel);
        let renamed = Path::new("renamed.toml");
        app.rename_open_tabs(file, renamed, None);
        app.close_tabs_for_path(renamed);
        assert!(app.pending_close_group.is_some());
        app.resolve_pending_group_close(DirtyGroupCloseAction::Cancel);
        assert_eq!(app.active_buffer_id(), Some(id));
        assert!(
            app.active_buffer_entry()
                .unwrap()
                .buffer
                .text()
                .contains("unsaved")
        );
        app.close_preferences_modal();
        app.resolve_pending_group_close(DirtyGroupCloseAction::DontSave);
        assert!(!app.preferences_modal_open());
        assert!(!app.buffers.contains_key(&id));
    }

    #[test]
    fn lock_commands_and_palette_agree_after_unlocking_an_auto_locked_split() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.apply_settings_jsonc(
            Some(r#"{"workbench.editor.autoLockGroups":{"default":true}}"#),
            None,
        )
        .unwrap();
        app.open_memory_buffer("a".into(), "", false);
        app.execute_command(CommandId::SPLIT_EDITOR_DOWN);
        for locked in [true, false] {
            app.open_quick_input(QuickInputMode::Commands, ">".into());
            let items = app.quick_input_items();
            for (id, enabled) in [
                (LOCK_GROUP, !locked),
                (UNLOCK_GROUP, locked),
                (TOGGLE_LOCK_GROUP, true),
            ] {
                assert_eq!(app.command_enabled(id), enabled);
                let count = items
                    .iter()
                    .filter(|item| item.action == QuickInputAction::RunCommand(id))
                    .count();
                assert_eq!(count, usize::from(enabled), "{}", id.0);
            }
            app.close_quick_input(false);
            app.execute_command(UNLOCK_GROUP);
            assert!(app.open_file(Path::new("a"), false));
            assert!(!app.editor_groups.active_group().unwrap().is_locked);
        }
    }

    #[test]
    fn reveal_if_open_prefers_an_existing_editor_and_all_locks_split_in_the_requested_direction() {
        use crate::editor_groups::EditorGroupNode;

        let mut app = WorkbenchApp::new(Vec::new());
        app.apply_settings_jsonc(
            Some(r#"{"workbench.editor.revealIfOpen":true,"workbench.editor.openSideBySideDirection":"down"}"#),
            None,
        ).unwrap();
        app.open_memory_buffer("a".into(), "", false);
        let first = app.editor_groups.active_group_id;
        app.execute_command(LOCK_GROUP);
        app.open_memory_buffer("b".into(), "", false);
        assert!(matches!(
            app.editor_groups.root,
            EditorGroupNode::Split {
                axis: SplitAxis::Vertical,
                ..
            }
        ));
        let second = app.editor_groups.active_group_id;
        let third = app.editor_groups.split_active(SplitAxis::Horizontal);
        app.execute_command(LOCK_GROUP);
        assert!(app.open_file(Path::new("a"), true));
        assert_eq!(app.editor_groups.active_group_id, first);
        assert_eq!(
            app.editor_groups
                .root
                .find_group(second)
                .unwrap()
                .tabs
                .len(),
            1
        );
        assert!(app.editor_groups.root.find_group(third).unwrap().is_locked);
    }

    #[test]
    fn implicit_opens_use_recent_groups_and_explicit_opens_can_target_a_background_lock() {
        let mut app = WorkbenchApp::new(Vec::new());
        app.open_memory_buffer("a".into(), "", false);
        let first = app.editor_groups.active_group_id;
        let middle = app.editor_groups.split_active(SplitAxis::Horizontal);
        let last = app.editor_groups.split_active(SplitAxis::Horizontal);
        app.execute_command(LOCK_GROUP);
        let buffer = app.open_memory_buffer("b".into(), "", false);
        assert_eq!(app.editor_groups.active_group_id, middle);
        assert!(app.show_loaded_document_in_group(Path::new("b"), buffer, false, false, last));
        assert_eq!(app.editor_groups.active_group_id, middle);
        assert_eq!(
            app.editor_groups.root.find_group(last).unwrap().tabs.len(),
            2
        );
        app.editor_groups.focus_group(first);
        app.editor_groups.focus_group(last);
        app.open_memory_buffer("c".into(), "", false);
        assert_eq!(app.editor_groups.active_group_id, first);
    }
}
