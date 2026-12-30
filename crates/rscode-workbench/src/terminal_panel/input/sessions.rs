//! A session keeps its identity and grid when its host changes. Only the panel
//! participates in split groups. Editor tabs and view visibility belong to callers.

use std::path::PathBuf;

use crate::terminal_panel::{profiles::Shell, seed_headless_terminal};
use crate::{PanelTab, ViewContainerId, WorkbenchApp};
use rscode_terminal::TerminalPalette;

impl WorkbenchApp {
    pub(crate) fn panel_terminal_idx(&self) -> Option<usize> {
        let state = &self.terminal_split;
        let panel = |id| !state.editor_ids.contains(&id);
        if self
            .terminals
            .get(self.active_terminal_idx)
            .is_some_and(|s| panel(s.id))
        {
            return Some(self.active_terminal_idx);
        }
        state
            .last_panel_id
            .and_then(|id| self.terminals.iter().position(|s| s.id == id && panel(id)))
            .or_else(|| self.terminals.iter().position(|s| panel(s.id)))
    }

    pub(crate) fn focus_panel_terminal(&mut self) {
        if let Some(index) = self.panel_terminal_idx() {
            self.active_terminal_idx = index;
            self.terminal_split.last_panel_id = Some(self.terminals[index].id);
            self.terminal_selection = None;
        }
    }

    pub(crate) fn spawn_editor_session(&mut self) -> u64 {
        // The editor does not reveal the panel or materialize its initial group.
        self.terminal_split.last_panel_id = self.panel_terminal_idx().map(|i| self.terminals[i].id);
        let id = self.create_terminal_session(None, None, true);
        self.terminal_split.editor_ids.push(id);
        self.active_terminal_idx = self.terminals.len() - 1;
        self.terminal_selection = None;
        id
    }

    fn detach_panel_session(&mut self, id: u64) {
        self.terminal_split_pairs
            .retain(|&(a, b)| a != id && b != id);
        let state = &mut self.terminal_split;
        if state.last_panel_id == Some(id) {
            state.last_panel_id = state
                .groups
                .iter()
                .find(|group| group.contains(id))
                .and_then(|group| group.session_ids.iter().copied().find(|other| *other != id));
        }
        if state
            .rename
            .as_ref()
            .is_some_and(|(target, ..)| *target == id)
        {
            state.rename = None;
        }
        state.remove_session(id);
    }

    pub(crate) fn move_session_to_editor(&mut self, index: usize) {
        let Some(id) = self.terminals.get(index).map(|s| s.id) else {
            return;
        };
        if !self.terminal_split.editor_ids.contains(&id) {
            self.terminal_split.sync_with_sessions(&self.terminals);
            self.terminal_split.last_panel_id =
                self.panel_terminal_idx().map(|i| self.terminals[i].id);
            self.detach_panel_session(id);
            self.terminal_split.editor_ids.push(id);
        }
        self.active_terminal_idx = index;
        self.terminal_selection = None;
    }

    pub(crate) fn move_session_to_panel(&mut self, index: usize) {
        let Some(id) = self.terminals.get(index).map(|s| s.id) else {
            return;
        };
        self.terminal_split.editor_ids.retain(|&other| other != id);
        self.terminal_split.sync_with_sessions(&self.terminals);
        self.active_terminal_idx = index;
        self.focus_panel_terminal();
    }

    pub(in crate::terminal_panel) fn spawn_terminal_internal(
        &mut self,
        parent_id: Option<u64>,
        profile: Option<Shell>,
    ) {
        self.spawn_terminal_at(parent_id, profile, None);
    }

    pub(crate) fn spawn_terminal_at(
        &mut self,
        parent_id: Option<u64>,
        profile: Option<Shell>,
        cwd: Option<PathBuf>,
    ) {
        self.terminal_split.sync_with_sessions(&self.terminals);
        let id = self.create_terminal_session(profile, cwd, false);
        if let Some(pid) =
            parent_id.filter(|pid| self.terminal_split.group_index_of(*pid).is_some())
        {
            self.terminal_split_pairs.push((pid, id));
            self.terminal_split.record_split(pid, id);
        } else {
            self.terminal_split.record_new_standalone(id);
        }
        self.active_terminal_idx = self.terminals.len() - 1;
        self.focus_panel_terminal();
        self.panel_visible = true;
        self.panel_tab = PanelTab::Terminal;
        self.terminal_focused = true;
        self.focus_terminal_pending = true;
    }

    pub(crate) fn ensure_terminal_for_panel(&mut self) {
        if self.panel_terminal_idx().is_some() || !self.view_visible(&ViewContainerId::Terminal) {
            return;
        }
        // A passive panel reveal must not redirect keystrokes or clear an editor selection.
        let id = if !self.live_pty_enabled && self.next_terminal_id == 1 {
            let palette = TerminalPalette::from_workbench_colors(&self.colors);
            let id = self.next_terminal_id;
            self.next_terminal_id += 1;
            self.terminals.push(seed_headless_terminal(id, palette));
            id
        } else {
            let id = self.create_terminal_session(
                None,
                None,
                !self.terminal_split.editor_ids.is_empty(),
            );
            self.terminal_split.record_new_standalone(id);
            id
        };
        self.terminal_split.last_panel_id = Some(id);
        self.terminal_split.sync_with_sessions(&self.terminals);
    }

    /// Kills and removes the currently active terminal session.
    pub fn kill_active_terminal(&mut self) {
        self.kill_terminal_at(self.active_terminal_idx);
    }

    /// Kills and removes the terminal session at `index`.
    pub fn kill_terminal_at(&mut self, index: usize) {
        if index >= self.terminals.len() {
            return;
        }
        let removed = self.terminals.remove(index);
        let id = removed.id;
        self.terminal_split.appearance.remove(&id);
        let was_editor = self.terminal_split.editor_ids.contains(&id);
        self.terminal_split.editor_ids.retain(|&other| other != id);
        self.detach_panel_session(id);
        self.retire_terminal(removed);
        let was_active = self.active_terminal_idx == index;
        if was_active {
            self.terminal_selection = None;
            self.active_terminal_idx = index.min(self.terminals.len().saturating_sub(1));
            if !was_editor {
                self.focus_panel_terminal();
            }
        } else if self.active_terminal_idx > index {
            self.active_terminal_idx -= 1;
        }
        if self.terminals.is_empty() {
            self.terminal_focused = false;
            self.focus_terminal_pending = false;
        }
        if was_editor {
            self.remove_terminal_tab(id);
            // Editor close and terminal kill can remove the tab in either order.
            if was_active {
                self.focus_group_content();
            }
        }
    }
}
