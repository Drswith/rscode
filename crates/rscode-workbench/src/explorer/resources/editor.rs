//! Explorer Open With and tab Reopen With share the same deferred document choice.
use super::{NotificationSeverity, Outcome, Path, PathBuf, WorkbenchApp, WorkspaceIndex};
use crate::quick_input::{EditorPicker, QuickInputAction, QuickInputItem, QuickInputMode};
use crate::{BufferId, LanguageId, TabKind, TextBuffer};

fn preview_label(path: &Path) -> Option<&'static str> {
    if LanguageId::from_path(path) == LanguageId::Markdown {
        Some("Markdown Preview")
    } else if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        Some("SVG Preview")
    } else {
        None
    }
}

impl WorkbenchApp {
    pub(crate) fn open_editor_picker(&mut self, rel_path: PathBuf) {
        let path = self.normalize_to_workspace_rel(&rel_path);
        if path.as_os_str().is_empty()
            || !path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            self.explorer_notice(
                NotificationSeverity::Warning,
                "Choose a file inside this workspace.".into(),
            );
            return;
        }
        self.explorer_panes.ux.editor_picker = Some(EditorPicker {
            root: self.workspace_index.as_ref().map(|i| i.root().to_owned()),
            path,
            group: self.editor_groups.active_group_id,
        });
        self.open_quick_input(QuickInputMode::EditorPicker, String::new());
    }

    pub(crate) fn editor_picker_items(&self, query: &str) -> Vec<QuickInputItem> {
        let Some(target) = self.explorer_panes.ux.editor_picker.as_ref() else {
            return vec![];
        };
        let needle = query.trim().to_lowercase();
        let name = target.path.to_string_lossy();
        let mut items = Vec::new();
        for (preview, label) in [
            (false, Some("Text Editor")),
            (true, preview_label(&target.path)),
        ] {
            if let Some(label) = label
                && label.to_lowercase().contains(&needle)
            {
                items.push(
                    QuickInputItem::new(
                        label,
                        name.as_ref(),
                        if preview { "" } else { "Default" },
                        QuickInputAction::ChooseEditor { preview },
                    )
                    .with_plain_hint(),
                );
            }
        }
        items
    }

    fn editor_target_live(&mut self, target: &EditorPicker) -> bool {
        if target.root.as_deref() == self.workspace_index.as_ref().map(WorkspaceIndex::root)
            && target.group == self.editor_groups.active_group_id
        {
            return true;
        }
        self.explorer_notice(
            NotificationSeverity::Warning,
            "The workspace or editor group changed. Select the file again.".into(),
        );
        false
    }

    pub(crate) fn accept_editor_picker(&mut self, target: EditorPicker, preview: bool) {
        if self.path_to_buffer.contains_key(&target.path) {
            self.finish_editor_picker(target, None, preview);
            return;
        }
        if !self.editor_target_live(&target) {
            return;
        }
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        self.explorer_job(move |root| {
            let path = root.join(&target.path);
            let bytes = super::read_workspace_file(root, &target.path)?;
            let buffer = TextBuffer::from_bytes_auto_detect(id, Some(path), &bytes);
            Ok(Outcome::EditorLoaded(target, Box::new(buffer), preview))
        });
    }

    pub(super) fn finish_editor_picker(
        &mut self,
        target: EditorPicker,
        buffer: Option<TextBuffer>,
        preview: bool,
    ) {
        if !self.editor_target_live(&target) || (preview && preview_label(&target.path).is_none()) {
            return;
        }
        let path = &target.path;
        let id = if let Some(buf) = buffer {
            self.cache_loaded_document(path, buf)
        } else if let Some(&id) = self.path_to_buffer.get(path) {
            id
        } else {
            return;
        };
        let dirty = self
            .buffers
            .get(&id)
            .is_some_and(|entry| entry.buffer.is_dirty());
        if preview
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        {
            if dirty || target.root.is_none() {
                self.explorer_notice(
                    NotificationSeverity::Info,
                    "Save the SVG in the workspace before previewing it.".into(),
                );
                return;
            }
            self.preview.svg_assets.remove(path);
        }
        if !self.show_loaded_document(path, id, false, true)
            || (preview && !self.open_preview_current(false))
        {
            return;
        }
        // Replace only the opposite representation. Keep an editable tab for unsaved changes.
        if let Some(group) = self.editor_groups.active_group_mut()
            && let Some(index) = group.tabs.iter().position(|tab| {
                tab.rel_path == *path
                    && if preview {
                        !dirty && matches!(tab.kind, TabKind::Text)
                    } else {
                        matches!(tab.kind, TabKind::SvgPreview | TabKind::MarkdownPreview)
                    }
            })
            && let Some(old) = group.close_tab(index)
        {
            self.tab_views.remove(&old.id);
        }
        self.sync_active_metadata();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choose(app: &mut WorkbenchApp, path: &str, index: usize) {
        app.open_editor_picker(path.into());
        let action = app.quick_input_items()[index].action.clone();
        app.apply_quick_input_action(action);
    }

    fn drain(app: &mut WorkbenchApp) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.multi_root.explorer_job.is_some() {
            assert!(std::time::Instant::now() < deadline);
            app.poll_explorer_job();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn cancel_does_not_switch_tabs_and_markdown_uses_dirty_buffer() {
        let mut app = WorkbenchApp::default();
        let md = app.open_memory_buffer("notes.md".into(), "# a", false);
        assert!(app.apply_edit_for_test(rscode_core::EditCommand::InsertText("dirty".into())));
        let other = app.open_memory_buffer("other.rs".into(), "", false);
        app.open_editor_picker("notes.md".into());
        assert_eq!(app.quick_input_items()[0].label, "Text Editor");
        app.quick_input_query = "preview".into();
        assert_eq!(app.quick_input_items()[0].label, "Markdown Preview");
        app.close_quick_input(true);
        assert_eq!(app.active_buffer_id(), Some(other));
        assert!(app.explorer_panes.ux.editor_picker.is_none());
        choose(&mut app, "notes.md", 1);
        assert_eq!(app.active_buffer_id(), Some(md));
        let group = app.editor_groups.active_group().unwrap();
        assert!(matches!(
            group.active_tab_ref().unwrap().kind,
            TabKind::MarkdownPreview
        ));
        assert!(
            group
                .tabs
                .iter()
                .any(|tab| tab.rel_path == Path::new("notes.md")
                    && matches!(tab.kind, TabKind::Text))
        );
        choose(&mut app, "notes.md", 0);
        assert_eq!(app.active_buffer_id(), Some(md));
        assert!(app.buffers[&md].buffer.is_dirty());
        assert!(app.buffers[&md].buffer.rope().to_string().contains("dirty"));
    }

    #[test]
    fn open_with_reads_on_worker_and_reopen_reuses_buffer() {
        let root = std::env::temp_dir().join(format!("rscode-openwith-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(
            root.join("icon.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        )
        .unwrap();
        std::fs::write(root.join("late.rs"), "disk").unwrap();
        let mut app = WorkbenchApp {
            workspace_index: Some(WorkspaceIndex::from_relative_paths(
                root.clone(),
                vec!["icon.svg".into(), "late.rs".into()],
            )),
            ..Default::default()
        };
        choose(&mut app, "icon.svg", 1);
        assert!(app.multi_root.explorer_job.is_some());
        drain(&mut app);
        let group = app.editor_groups.active_group().unwrap();
        assert!(matches!(
            group.active_tab_ref().unwrap().kind,
            TabKind::SvgPreview
        ));
        assert_eq!(
            group
                .tabs
                .iter()
                .filter(|t| t.rel_path == Path::new("icon.svg"))
                .count(),
            1
        );
        let svg = app.active_buffer_id().unwrap();
        choose(&mut app, "icon.svg", 0);
        assert_eq!(app.active_buffer_id(), Some(svg));
        assert!(matches!(
            app.editor_groups
                .active_group()
                .unwrap()
                .active_tab_ref()
                .unwrap()
                .kind,
            TabKind::Text
        ));
        choose(&mut app, "late.rs", 0);
        let live = app.open_memory_buffer("late.rs".into(), "typed", false);
        drain(&mut app);
        assert_eq!(app.active_buffer_id(), Some(live));
        assert_eq!(app.buffers[&live].buffer.rope(), "typed");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refuses_workspace_escape_and_stale_selection() {
        let mut app = WorkbenchApp::default();
        app.open_editor_picker("../other.rs".into());
        assert!(!app.quick_input_open);
        app.open_editor_picker("file.rs".into());
        assert_eq!(app.quick_input_items().len(), 1);
        let choice = app.quick_input_items()[0].action.clone();
        app.workspace_index = Some(WorkspaceIndex::from_relative_paths(
            "changed".into(),
            vec![],
        ));
        app.apply_quick_input_action(choice);
        assert!(app.multi_root.explorer_job.is_none());
        assert!(!app.path_to_buffer.contains_key(Path::new("file.rs")));
    }
}
