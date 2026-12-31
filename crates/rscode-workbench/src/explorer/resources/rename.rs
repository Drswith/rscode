//! Only apply an inline rename once the worker succeeded and the workspace still matches.
use super::{NotificationSeverity, Outcome, PathBuf, WorkbenchApp, WorkspaceIndex};

impl WorkbenchApp {
    pub(in crate::explorer) fn rename_explorer_resource(&mut self, old: PathBuf, new: PathBuf) {
        let Some(index) = &self.workspace_index else {
            return;
        };
        let roots = self.multi_root.workspace.roots();
        if roots.len() > 1 || roots.first().is_some_and(|r| r.root_path != index.root()) {
            self.explorer_notice(NotificationSeverity::Warning, "The workspace changed.".into());
            return;
        }
        // A deleted destination can still have an unsaved buffer. Keep its path mapping intact.
        if self.path_to_buffer.keys().any(|path| path.starts_with(&new)) {
            self.explorer_notice(NotificationSeverity::Warning, "The destination is open in an editor.".into());
            return;
        }
        self.explorer_job_at(index.root().to_owned(), true, move |root| {
            let result = WorkspaceIndex::rename_entry_on_disk(root, &old, &new)
                .map(|_| (old, new))
                .map_err(|e| e.to_string());
            Ok(Outcome::Rename(result))
        });
    }

    pub(super) fn finish_explorer_rename(&mut self, result: Result<(PathBuf, PathBuf), String>) {
        let (old, new) = match result {
            Ok(paths) => paths,
            Err(message) => {
                self.last_settings_error = Some(message.clone());
                self.explorer_notice(NotificationSeverity::Error, message);
                return;
            }
        };
        let Some(index) = &mut self.workspace_index else {
            return;
        };
        index.rename_entry_in_memory(&old, &new);
        index.expand_ancestors(&new);
        let old_abs = index.root().join(&old);
        let new_abs = index.root().join(&new);
        self.rename_open_tabs(&old, &new, Some(new_abs.clone()));
        self.record_local_history_on_rename(old_abs, new_abs);
        self.explorer_panes.ux.invalidate_filter_cache();
        self.explorer_panes.ux.pending_reveal = Some(new);
        if self.git_scm_worker.is_some() {
            self.refresh_git_scm();
        }
    }
}

#[test]
fn rename_preserves_the_open_buffer_of_a_deleted_destination() {
    let mut app = WorkbenchApp::new(Vec::new());
    let root = std::env::temp_dir().join(format!("rscode-unsaved-{}", std::process::id()));
    app.workspace_index = Some(WorkspaceIndex::from_relative_paths(root, vec!["missing.txt".into()]));
    let dest = PathBuf::from("unsaved.txt");
    let id = app.open_memory_buffer(dest.clone(), "unsaved", false);
    app.rename_explorer_resource(PathBuf::from("missing.txt"), dest.clone());
    assert!(app.multi_root.explorer_job.is_none());
    assert_eq!(app.path_to_buffer.get(&dest), Some(&id));
}
