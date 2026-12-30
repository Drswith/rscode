//! A floating text editor shares the editor ID space but does not participate in the split tree.
use super::{EditorGroup, EditorGroups, EditorTab};

impl EditorGroups {
    pub(crate) fn active_grid_group_mut(&mut self) -> Option<&mut EditorGroup> {
        self.root.find_group_mut(self.active_group_id)
    }

    pub(crate) fn open_modal(&mut self, tab: EditorTab) -> bool {
        if self.modal.is_some() {
            return false;
        }
        self.modal = Some(EditorGroup {
            id: self.next_group_id,
            is_locked: false,
            tabs: vec![tab],
            active_tab: 0,
        });
        self.next_group_id += 1;
        true
    }

    /// Returns the foremost editor group.
    #[must_use]
    pub fn active_group(&self) -> Option<&EditorGroup> {
        self.modal.as_ref().or_else(|| self.root.find_group(self.active_group_id))
    }

    /// Returns a mutable reference to the foremost editor group.
    pub fn active_group_mut(&mut self) -> Option<&mut EditorGroup> {
        self.modal.as_mut().or_else(|| self.root.find_group_mut(self.active_group_id))
    }

    pub(crate) fn find_group(&self, id: u64) -> Option<&EditorGroup> {
        self.modal.as_ref().filter(|g| g.id == id).or_else(|| self.root.find_group(id))
    }

    pub(crate) fn find_group_mut(&mut self, id: u64) -> Option<&mut EditorGroup> {
        self.modal.as_mut().filter(|g| g.id == id).or_else(|| self.root.find_group_mut(id))
    }
}
