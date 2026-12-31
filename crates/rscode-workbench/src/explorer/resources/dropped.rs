//! External editor drops open a pinned document in the hit group (workbench/browser/dnd.ts).
use super::{Outcome, Path, PathBuf, WorkbenchApp, WorkspaceIndex};
use crate::focus_zone::{self, FocusZone};
use crate::{BufferId, TextBuffer};

pub(super) struct FileDrop {
    workspace: Option<PathBuf>,
    path: PathBuf,
    group: u64,
    target_tab: Option<u64>,
    focus: DropFocus,
}

#[derive(PartialEq)]
struct DropFocus {
    group: u64,
    tab: Option<u64>,
    zone: FocusZone,
    terminal: bool,
}

impl WorkbenchApp {
    fn drop_focus(&self) -> DropFocus {
        DropFocus {
            group: self.editor_groups.active_group_id,
            tab: self
                .editor_groups
                .active_group()
                .and_then(|g| g.active_tab_ref())
                .map(|t| t.id),
            zone: focus_zone::current_focus_zone(),
            terminal: self.terminal_focused,
        }
    }

    fn editor_drop_blocked(&self) -> bool {
        self.pending_close_group.is_some()
            || self.preferences_modal_open()
            || self.quick_input_open
            || self.ext_ui.active_quick_pick.is_some()
    }

    pub(crate) fn drop_editor_file(&mut self, group: u64, file: &Path) {
        let Some(target) = self.editor_groups.root.find_group(group) else {
            return;
        };
        if !file.is_absolute() || self.editor_drop_blocked() {
            return;
        }
        let Some(parent) = file.parent() else { return };
        let drop = FileDrop {
            workspace: self
                .workspace_index
                .as_ref()
                .map(|idx| idx.root().to_owned()),
            path: self.normalize_to_workspace_rel(file),
            group,
            target_tab: target.active_tab_ref().map(|tab| tab.id),
            focus: self.drop_focus(),
        };
        if self.path_to_buffer.contains_key(&drop.path) {
            self.finish_editor_drop(drop, None);
            return;
        }
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let absolute = file.to_owned();
        self.explorer_job_at(parent.to_owned(), false, move |root| {
            let bytes = super::read_workspace_file(root, &absolute)?;
            let buffer = TextBuffer::from_bytes_auto_detect(id, Some(absolute), &bytes);
            Ok(Outcome::FileDropped(drop, Box::new(buffer)))
        });
    }

    pub(super) fn finish_editor_drop(&mut self, drop: FileDrop, buffer: Option<TextBuffer>) {
        let Some(group) = self.editor_groups.root.find_group(drop.group) else {
            return;
        };
        if self.workspace_index.as_ref().map(WorkspaceIndex::root) != drop.workspace.as_deref()
            || group.active_tab_ref().map(|tab| tab.id) != drop.target_tab
        {
            return;
        }
        // A later user action wins. A surviving background group can still receive its file.
        let activate = drop.focus == self.drop_focus()
            && !self.editor_drop_blocked()
            && !self.text_input_owns_focus()
            && self.window_focused();
        if !activate && self.editor_groups.active_group_id == drop.group {
            return;
        }
        let id = if let Some(buf) = buffer {
            self.cache_loaded_document(&drop.path, buf)
        } else if let Some(&id) = self.path_to_buffer.get(&drop.path) {
            id
        } else {
            return;
        };
        if activate {
            self.editor_groups.focus_group(drop.group);
            self.focus_terminal_pending = false;
            focus_zone::set_focus_zone(FocusZone::Editor);
        }
        self.show_loaded_document_in_group(&drop.path, id, false, activate, drop.group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SplitAxis;
    use cpui_test::{Harness, Setup};
    use std::time::{Duration, Instant};

    fn workspace() -> (WorkbenchApp, PathBuf) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/explorer/resources");
        let app = WorkbenchApp {
            workspace_index: Some(WorkspaceIndex::from_relative_paths(
                root.clone(),
                vec!["editor.rs".into()],
            )),
            ..Default::default()
        };
        (app, root.join("editor.rs"))
    }

    fn finish(app: &mut WorkbenchApp) {
        assert!(app.multi_root.explorer_job.is_some());
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.multi_root.explorer_job.is_some() {
            assert!(Instant::now() < deadline);
            cpui::doctest::update(|ctx| cpui::App::update(app, ctx));
            std::thread::yield_now();
        }
    }

    #[test]
    fn drop_hits_inactive_locked_group_and_reuses_the_dirty_workspace_buffer() {
        let (mut app, file) = workspace();
        app.open_memory_buffer("draft.txt".into(), "", false);
        let left = app.editor_groups.active_group_id;
        app.editor_groups.active_group_mut().unwrap().is_locked = true;
        let right = app.editor_groups.split_active(SplitAxis::Horizontal);
        let mut h = Harness::with(Setup::new().size(1280, 800).motion(false), app);
        h.settle();
        let rect = h.app.last_layout.editor_rect;
        h.move_to((rect.x + rect.w * 0.25, rect.y + rect.h * 0.5));
        h.ctx.input.dropped.push(file.clone());
        h.frame();
        assert_eq!(h.app.editor_groups.active_group_id, right);
        finish(&mut h.app);
        let group = h.app.editor_groups.active_group().unwrap();
        assert_eq!(group.id, left);
        let tab = group.active_tab_ref().unwrap();
        assert_eq!(tab.rel_path, Path::new("editor.rs"));
        assert!(!tab.is_preview);
        let id = h.app.active_buffer_id().unwrap();
        assert_eq!(
            h.app.buffers[&id].buffer.rope(),
            include_str!("editor.rs")
        );
        assert!(
            h.app
                .apply_edit_for_test(rscode_core::EditCommand::InsertText("modified".into()))
        );
        h.app.drop_editor_file(right, &file);
        assert_eq!(h.app.editor_groups.active_group_id, right);
        assert!(h.app.multi_root.explorer_job.is_none());
        assert_eq!(h.app.active_buffer_id(), Some(id));
        assert!(h.app.buffers[&id].buffer.is_dirty());
        assert!(
            h.app.buffers[&id]
                .buffer
                .rope()
                .to_string()
                .starts_with("modified")
        );
    }

    #[test]
    fn late_drop_does_not_redirect_after_group_close_or_steal_terminal_focus() {
        for close in [false, true] {
            let (mut app, file) = workspace();
            let left = app.editor_groups.active_group_id;
            let right = app.editor_groups.split_active(SplitAxis::Horizontal);
            app.drop_editor_file(right, &file);
            app.editor_groups.focus_group(left);
            if close {
                app.editor_groups.close_group(right);
            }
            app.terminal_focused = true;
            app.focus_editor_pending = false;
            finish(&mut app);
            assert_eq!(app.editor_groups.active_group_id, left);
            assert!(app.terminal_focused && !app.focus_editor_pending);
            assert_eq!(
                app.path_to_buffer.contains_key(Path::new("editor.rs")),
                !close
            );
            if !close {
                let group = app.editor_groups.root.find_group(right).unwrap();
                assert_eq!(
                    group.active_tab_ref().unwrap().rel_path,
                    Path::new("editor.rs")
                );
            }
        }
    }

    #[test]
    fn rejects_directories_and_stale_workspace_or_tab() {
        let (mut app, file) = workspace();
        let group = app.editor_groups.active_group_id;
        app.drop_editor_file(group, file.parent().unwrap());
        finish(&mut app);
        assert!(!app.path_to_buffer.contains_key(Path::new("")));
        app.drop_editor_file(group, &file);
        let draft = app.open_memory_buffer("draft.txt".into(), "draft", false);
        finish(&mut app);
        assert_eq!(app.active_buffer_id(), Some(draft));
        app.drop_editor_file(group, &file);
        app.workspace_index = None;
        finish(&mut app);
        assert_eq!(app.active_buffer_id(), Some(draft));
        assert!(!app.path_to_buffer.contains_key(Path::new("editor.rs")));
    }
}
