//! SCMViewPane.revealResource checks the working tree before the index.
use std::path::Path;

use super::{GitScmSnapshot, ScmViewState};

pub(super) const STAGED: u64 = 10_000;
pub(super) const WORKING: u64 = 20_000;

impl ScmViewState {
    // scmViewPane.ts focus() restores tree focus when a resource was revealed.
    pub(crate) fn enter_sidebar(&mut self) {
        if !self.is_multi_repo() && self.focused_row_key.is_some() {
            self.mouse_focus = !self.focus_commit_pending;
            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Scm);
        }
    }

    pub(crate) fn reveal_editor(&mut self, editor: Option<(u64, &Path)>) {
        let id = editor.map(|(id, _)| id);
        if self.is_multi_repo() || self.last_editor == id {
            return;
        }
        self.last_editor = id;
        let (Some((_, path)), Some(snap)) = (editor, &self.snapshot) else {
            return;
        };
        self.focus_only = false;
        if let Some(i) = snap.working_tree.iter().position(|e| e.rel_path == path) {
            self.changes_expanded = true;
            self.focused_row_key = Some(WORKING + i as u64);
        } else if let Some(i) = snap.staged.iter().position(|e| e.rel_path == path) {
            self.staged_expanded = true;
            self.focused_row_key = Some(STAGED + i as u64);
        } else {
            // A clean editor leaves the tree cursor in place without selecting a resource.
            self.focus_only = self.focused_row_key.is_some();
        }
    }

    pub(super) fn remap_focus(&mut self, next: &GitScmSnapshot) {
        if self.is_multi_repo() {
            return;
        }
        self.focused_row_key = self.focused_row_key.and_then(|key| {
            let old = self.snapshot.as_ref()?;
            let (base, before, after) = if key >= WORKING {
                (WORKING, &old.working_tree, &next.working_tree)
            } else {
                (STAGED, &old.staged, &next.staged)
            };
            let entry = before.get(key.checked_sub(base)? as usize)?;
            let i = after.iter().position(|e| e.rel_path == entry.rel_path)?;
            Some(base + i as u64)
        });
        if self.focused_row_key.is_none() {
            self.last_editor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rscode_workspace::{GitFileStatus, ScmFileEntry};

    #[test]
    fn reveal_prefers_working_changes_and_preserves_the_path_on_refresh() {
        let entry = |name: &str, staged| ScmFileEntry {
            rel_path: name.into(),
            old_path: None,
            status: GitFileStatus::Modified,
            staged,
        };
        let mut view = ScmViewState::default();
        let mut snap = GitScmSnapshot::default();
        snap.staged.push(entry("b", true));
        snap.working_tree.push(entry("b", false));
        view.set_snapshot(snap.clone());
        view.reveal_editor(Some((1, Path::new("b"))));
        view.reveal_editor(Some((2, Path::new("clean"))));
        assert_eq!(view.focused_row_key, Some(WORKING));
        assert!(view.focus_only);
        view.changes_expanded = false;
        snap.working_tree.insert(0, entry("a", false));
        view.set_snapshot(snap.clone());
        assert_eq!(view.focused_row_key, Some(WORKING + 1));
        view.reveal_editor(Some((2, Path::new("clean"))));
        assert!(!view.changes_expanded);
        snap.working_tree.pop();
        view.set_snapshot(snap);
        assert_eq!(view.focused_row_key, None);
    }
}
