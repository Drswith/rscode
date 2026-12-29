//! Keep the confirmation bound to the workspace and item that were clicked.
use std::path::{Component, Path, PathBuf};

use super::{
    CONFIRM, NotificationSeverity, Outcome, WorkbenchApp, WorkspaceIndex, identity, script,
};

#[derive(PartialEq)]
pub(super) struct Request {
    relative: PathBuf,
    root: (u64, u64),
    item: (u64, u64),
}

impl Request {
    fn prepare(root: &Path, relative: PathBuf) -> Result<Self, String> {
        if relative.as_os_str().is_empty()
            || !relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err("Choose an item inside the workspace.".into());
        }
        let path = root.join(&relative);
        let canonical = |p: &Path| p.canonicalize().map_err(|e| e.to_string());
        if canonical(&path)? != canonical(root)?.join(&relative) {
            return Err("Use Finder to move symbolic links to Trash.".into());
        }
        Ok(Self {
            relative,
            root: identity(root)?,
            item: identity(&path)?,
        })
    }

    fn execute(self, root: &Path) -> Result<Outcome, String> {
        if Self::prepare(root, self.relative.clone())? != self {
            return Err("Move to Trash cancelled because the workspace or item changed.".into());
        }
        WorkspaceIndex::trash_entry(root, &self.relative).map_err(|e| e.to_string())?;
        Ok(Outcome::Trashed(self.relative))
    }
}

impl WorkbenchApp {
    pub(in crate::explorer) fn request_explorer_trash(&mut self, relative: PathBuf) {
        if self.has_unsaved_resource(&relative) {
            self.explorer_notice(
                NotificationSeverity::Warning,
                "Save the affected files before moving this item to Trash.".into(),
            );
            return;
        }
        let confirm = self.explorer_confirm_delete;
        self.explorer_job(move |root| {
            let request = Request::prepare(root, relative)?;
            if confirm {
                let prompt = format!(
                    "Move {} to the Trash?",
                    root.join(&request.relative).display()
                );
                if script(CONFIRM, &[&prompt, "Move to Trash"])?.is_none() {
                    return Ok(Outcome::Done);
                }
            }
            Ok(Outcome::TrashConfirmed(request))
        });
    }

    fn has_unsaved_resource(&self, relative: &Path) -> bool {
        let Some(index) = &self.workspace_index else {
            return true;
        };
        let matches = |path: &Path| {
            path.strip_prefix(index.root())
                .unwrap_or(path)
                .starts_with(relative)
        };
        self.buffers
            .values()
            .any(|entry| entry.buffer.is_dirty() && entry.buffer.path().is_some_and(matches))
            || self.path_to_buffer.iter().any(|(path, id)| {
                matches(path)
                    && self
                        .buffers
                        .get(id)
                        .is_some_and(|entry| entry.buffer.is_dirty())
            })
    }

    pub(super) fn submit_explorer_trash(&mut self, request: Request) {
        if self.has_unsaved_resource(&request.relative) {
            self.explorer_notice(
                NotificationSeverity::Warning,
                "Move to Trash cancelled. This item has unsaved changes.".into(),
            );
            return;
        }
        self.explorer_job(move |root| request.execute(root));
    }

    pub(super) fn finish_explorer_trash(&mut self, relative: &Path) {
        // A later edit must survive even if the OS has already moved the file.
        if self.has_unsaved_resource(relative) {
            self.explorer_notice(
                NotificationSeverity::Warning,
                "The item is in Trash. Unsaved edits remain open.".into(),
            );
        } else if let Some(index) = &self.workspace_index {
            let root = index.root();
            let paths: Vec<_> = self
                .path_to_buffer
                .keys()
                .filter(|p| p.strip_prefix(root).unwrap_or(p).starts_with(relative))
                .cloned()
                .collect();
            for path in paths {
                self.close_tabs_for_path(&path);
            }
        }
        self.explorer_panes.ux.invalidate_filter_cache();
        self.refresh_git_scm();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trash_rejects_stale_identity_and_never_follows_links() {
        let root = std::env::temp_dir().join(format!("rscode-trash-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let target = root.join("draft");
        std::fs::write(&target, "original").unwrap();
        let request = Request::prepare(&root, "draft".into()).unwrap();
        std::fs::rename(&target, root.join("saved")).unwrap();
        std::fs::write(&target, "replacement").unwrap();
        assert!(request.execute(&root).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "replacement");
        std::os::unix::fs::symlink(&target, root.join("link")).unwrap();
        for path in ["", ".", "..", "link"] {
            assert!(Request::prepare(&root, path.into()).is_err());
        }
        assert!(WorkspaceIndex::trash_entry(&root, Path::new("link")).is_err());
        assert!(target.exists() && root.join("link").is_symlink());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn late_edit_blocks_trash_for_both_leaf_and_ancestor() {
        let mut app = WorkbenchApp {
            workspace_index: Some(WorkspaceIndex::from_relative_paths(
                "/workspace".into(),
                vec![],
            )),
            ..Default::default()
        };
        app.open_memory_buffer("src/draft".into(), "original", false);
        assert!(!app.has_unsaved_resource(Path::new("src")));
        app.apply_edit_for_test(rscode_core::EditCommand::InsertText("dirty".into()));
        for path in ["src", "src/draft"] {
            assert!(app.has_unsaved_resource(Path::new(path)));
            app.submit_explorer_trash(Request {
                relative: path.into(),
                root: (0, 0),
                item: (0, 0),
            });
            assert!(app.multi_root.explorer_job.is_none());
        }
        assert!(!app.has_unsaved_resource(Path::new("src2")));
    }
}
