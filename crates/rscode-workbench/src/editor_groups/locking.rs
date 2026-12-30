//! Group locks apply to implicit editor placement, never to an explicit move or drop.
use super::{EditorGroup, EditorGroups, EditorTab, SplitAxis};
use rscode_workspace::CommandId;

pub(crate) const TOGGLE_LOCK_GROUP: CommandId = CommandId("workbench.action.toggleEditorGroupLock");
pub(crate) const LOCK_GROUP: CommandId = CommandId("workbench.action.lockEditorGroup");
pub(crate) const UNLOCK_GROUP: CommandId = CommandId("workbench.action.unlockEditorGroup");

impl EditorGroup {
    pub(super) fn index_of(&self, tab: &EditorTab) -> Option<usize> {
        self.tabs.iter().position(|candidate| {
            candidate.rel_path == tab.rel_path
                && std::mem::discriminant(&candidate.kind) == std::mem::discriminant(&tab.kind)
        })
    }
}

impl EditorGroups {
    pub(crate) fn lock_command_enabled(&self, id: CommandId) -> Option<bool> {
        if !matches!(id, LOCK_GROUP | UNLOCK_GROUP | TOGGLE_LOCK_GROUP) {
            return None;
        }
        Some(
            self.modal.is_none()
                && self.active_group().is_some_and(|group| match id {
                    LOCK_GROUP => !group.is_locked,
                    UNLOCK_GROUP => group.is_locked,
                    _ => true,
                }),
        )
    }

    // editorCommands.ts: setEditorGroupLock uses the group supplied by the title menu.
    pub(crate) fn apply_lock_command(&mut self, group_id: u64, id: CommandId) {
        if let Some(group) = self.root.find_group_mut(group_id) {
            group.is_locked = match id {
                LOCK_GROUP => true,
                UNLOCK_GROUP => false,
                TOGGLE_LOCK_GROUP => !group.is_locked,
                _ => return,
            };
        }
    }

    pub(super) fn activate(&mut self, id: u64) {
        if self.active_group_id == id {
            return;
        }
        self.group_mru
            .retain(|&old| old != id && self.root.find_group(old).is_some());
        self.group_mru.push(id);
        self.active_group_id = id;
    }

    fn recent_groups(&self) -> impl Iterator<Item = &EditorGroup> {
        let active = self.active_group_id;
        std::iter::once(active)
            .chain(
                self.group_mru
                    .iter()
                    .rev()
                    .copied()
                    .filter(move |&id| id != active),
            )
            .filter_map(|id| self.root.find_group(id))
    }

    pub(crate) fn opened_group(&self, tab: &EditorTab) -> Option<u64> {
        let mut opened = None;
        for group in self.recent_groups() {
            if let Some(index) = group.index_of(tab) {
                if index == group.active_tab {
                    return Some(group.id);
                }
                opened.get_or_insert(group.id);
            }
        }
        opened
    }

    // editorGroupFinder.ts:184–267. A locked group may still reveal its own editor.
    pub(crate) fn implicit_target(
        &mut self,
        tab: &EditorTab,
        reveal: bool,
        axis: SplitAxis,
    ) -> u64 {
        let opened = if reveal { self.opened_group(tab) } else { None };
        let available = opened.or_else(|| {
            self.recent_groups()
                .find(|group| !group.is_locked || group.index_of(tab).is_some())
                .map(|group| group.id)
        });
        let id = available.unwrap_or_else(|| {
            // A normal split clones the current tab. A lock fallback starts empty.
            let active = self.active_group_id;
            let id = self.next_group_id;
            self.next_group_id += 1;
            if self.root.split_group(active, axis, id, None) {
                id
            } else {
                active
            }
        });
        self.activate(id);
        id
    }
}
