//! Sticky tabs form a contiguous prefix (editorGroupModel.ts, doStick/doUnstick).
use super::{EditorGroup, EditorTab};

impl EditorGroup {
    pub(crate) fn sticky_count(&self) -> usize {
        self.tabs.partition_point(|tab| tab.is_sticky)
    }

    /// Moves the tab to the boundary between sticky and ordinary tabs without changing focus.
    pub fn set_sticky(&mut self, index: usize, sticky: bool) {
        if self
            .tabs
            .get(index)
            .is_none_or(|tab| tab.is_sticky == sticky)
        {
            return;
        }
        let active = self.active_tab_ref().map(|tab| tab.id);
        let mut tab = self.tabs.remove(index);
        tab.pin();
        tab.is_sticky = sticky;
        self.tabs.insert(self.sticky_count(), tab);
        self.active_tab = active
            .and_then(|id| self.tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(0);
    }

    /// Merges duplicate editors when joining groups or moving a tab into this group.
    pub(super) fn merge_tab(&mut self, tab: EditorTab) {
        if let Some(index) = self.tabs.iter().position(|t| {
            t.rel_path == tab.rel_path
                && std::mem::discriminant(&t.kind) == std::mem::discriminant(&tab.kind)
        }) {
            self.active_tab = index;
            if tab.is_dirty {
                self.tabs[index].mark_dirty();
            }
            if !tab.is_preview {
                self.tabs[index].pin();
            }
            if tab.is_sticky {
                self.set_sticky(index, true);
            }
        } else {
            self.insert_tab(tab);
        }
    }

    pub(super) fn insert_tab(&mut self, tab: EditorTab) {
        self.active_tab = if tab.is_sticky {
            self.sticky_count()
        } else {
            self.tabs.len()
        };
        self.tabs.insert(self.active_tab, tab);
    }
}
