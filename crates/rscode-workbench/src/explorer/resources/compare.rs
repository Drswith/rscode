//! Compare the selected resources, retaining unsaved content without touching either file.
use super::{Outcome, Path, PathBuf, WorkbenchApp};
use crate::{BufferId, DiffSource, DiffTabState, Rope, TextBuffer};

impl WorkbenchApp {
    pub(crate) fn pick_file_to_compare(&mut self) {
        let Some(tab) = self.editor_groups.active_group().and_then(|g| g.active_tab_ref()) else {
            return;
        };
        let Some(index) = &self.workspace_index else { return };
        let source = (index.root().to_owned(), tab.rel_path.clone());
        self.open_quick_input(crate::QuickInputMode::Files, String::new());
        self.explorer_panes.ux.compare_picker = Some(source);
        // GlobalCompareResourcesAction requests ItemActivation.SECOND, skipping the current file.
        self.quick_input_selected = usize::from(self.quick_input_items().len() > 1);
    }

    pub(crate) fn accept_compare_pick(&mut self, action: &crate::QuickInputAction) -> bool {
        use crate::QuickInputAction::{OpenFile, OpenFileSide, OpenLocation, OpenLocationSide};
        let Some((root, source)) = self.explorer_panes.ux.compare_picker.take() else {
            return false;
        };
        let (OpenFile(path) | OpenFileSide(path) | OpenLocation { path, .. }
            | OpenLocationSide { path, .. }) = action else {
            return false;
        };
        self.close_quick_input(false);
        if self.workspace_index.as_ref().is_some_and(|i| i.root() == root) {
            self.compare_pair(source, path.clone(), false);
        }
        true
    }

    pub(crate) fn comparison_path(&self) -> Option<&Path> {
        let source = self.explorer_panes.ux.comparison_source.as_deref()?;
        source
            .strip_prefix(self.workspace_index.as_ref()?.root())
            .ok()
    }

    pub(crate) fn compare_resource(&mut self, path: PathBuf, complete: bool) {
        let Some(index) = self.workspace_index.as_ref() else {
            return;
        };
        if !complete {
            self.explorer_panes.ux.comparison_source = Some(index.root().join(path));
            return;
        }
        let Some(first) = self.comparison_path().map(Path::to_owned) else {
            return;
        };
        self.compare_pair(first, path, false);
    }

    pub(in crate::explorer) fn compare_with_saved(&mut self, path: PathBuf) {
        self.compare_pair(path.clone(), path, true);
    }

    fn compare_pair(&mut self, first: PathBuf, path: PathBuf, saved: bool) {
        let snapshot = |p: &Path| {
            let id = self.path_to_buffer.get(p)?;
            Some(self.buffers.get(id)?.buffer.rope().clone())
        };
        let left = if saved { None } else { snapshot(&first) };
        let right = snapshot(&path);
        self.explorer_job(move |root| {
            let left_rope = content(root, &first, left)?;
            let right_rope = content(root, &path, right)?;
            Ok(Outcome::Compared(Box::new(DiffTabState::new(
                0,
                path.clone(),
                DiffSource::Comparison,
                if saved {
                    format!("{} (Saved)", first.display())
                } else {
                    first.display().to_string()
                },
                path.display().to_string(),
                left_rope,
                Some(right_rope),
                None,
            ))))
        });
    }
}

fn content(root: &Path, relative: &Path, snapshot: Option<Rope>) -> Result<Rope, String> {
    if !relative
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err("Choose two files from the same workspace.".into());
    }
    if let Some(rope) = snapshot {
        return Ok(rope);
    }
    let bytes = super::read_workspace_file(root, relative)?;
    Ok(
        TextBuffer::from_bytes_auto_detect(BufferId(0), None, &bytes)
            .rope()
            .clone(),
    )
}

#[test]
fn comparison_preserves_unsaved_input_and_rejects_paths_outside_the_workspace() {
    let snapshot = Some(Rope::from_str("unsaved"));
    assert_eq!(
        content(Path::new("."), Path::new("a.rs"), snapshot.clone()).unwrap(),
        "unsaved"
    );
    assert!(content(Path::new("."), Path::new("../a.rs"), snapshot).is_err());
}

#[test]
fn compare_picker_preserves_the_source_and_does_not_capture_the_next_quick_open() {
    use crate::{CommandId, QuickInputAction, QuickInputMode};
    let root = std::env::temp_dir().join(format!("rscode-pick-compare-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a.txt"), "original").unwrap();
    std::fs::write(root.join("b.txt"), "second").unwrap();
    let mut app = WorkbenchApp::new(vec![root.clone()]);
    let command = CommandId("workbench.files.action.compareFileWith");
    assert!(!app.command_enabled(command));
    assert!(app.open_file(Path::new("a.txt"), false));
    assert!(app.apply_editor_command(crate::EditCommand::InsertText("edited ".into())));
    app.compare_resource("b.txt".into(), false);
    app.open_quick_input(QuickInputMode::Commands, ">compare active file with...".into());
    let pick = app.quick_input_items().remove(0);
    assert_eq!(pick.action, QuickInputAction::RunCommand(command));
    app.apply_quick_input_action(pick.action);
    assert!(app.quick_input_open);
    assert_eq!(app.quick_input_mode, QuickInputMode::Files);
    assert_eq!(app.quick_input_items().len(), 1);
    assert_eq!(app.quick_input_selected, 0);
    app.close_quick_input(true);
    app.execute_command(CommandId::QUICK_OPEN);
    app.apply_quick_input_action(QuickInputAction::OpenFile("b.txt".into()));
    assert!(app.multi_root.explorer_job.is_none());
    app.execute_command(command);
    assert_eq!(app.quick_input_selected, 1);
    app.apply_quick_input_action(QuickInputAction::OpenFile("a.txt".into()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.multi_root.explorer_job.is_some() && std::time::Instant::now() < deadline {
        app.poll_explorer_job();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let diff = app.active_diff_tab().unwrap();
    assert_eq!(diff.left_rope, "second");
    assert_eq!(diff.right_rope_override.as_ref().unwrap(), "edited original");
    assert_eq!(app.comparison_path(), Some(Path::new("b.txt")));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "original");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn file_comparison_uses_the_clicked_pair_and_publishes_one_readonly_tab() {
    let root = std::env::temp_dir().join(format!("rscode-compare-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a.rs"), "first\n").unwrap();
    std::fs::write(root.join("b.rs"), "second\n").unwrap();
    let mut app = WorkbenchApp::new(vec![root.clone()]);
    app.compare_resource("a.rs".into(), false);
    assert!(app.menu_when_env().explorer_selected_for_compare);
    app.compare_resource("b.rs".into(), true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.multi_root.explorer_job.is_some() && std::time::Instant::now() < deadline {
        app.poll_explorer_job();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let result = app.active_diff_tab().unwrap();
    assert_eq!(result.source, DiffSource::Comparison);
    assert_eq!(result.left_rope, "first\n");
    assert_eq!(result.right_rope_override.as_ref().unwrap(), "second\n");

    app.open_memory_buffer("b.rs".into(), "unsaved", false);
    app.compare_with_saved("b.rs".into());
    while app.multi_root.explorer_job.is_some() && std::time::Instant::now() < deadline {
        app.poll_explorer_job();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(std::fs::read_to_string(root.join("b.rs")).unwrap(), "second\n");
    std::fs::remove_dir_all(root).unwrap();
    let diff = app.active_diff_tab().unwrap();
    assert_eq!(diff.left_rope, "second\n");
    assert_eq!(diff.right_rope_override.as_ref().unwrap(), "unsaved");
    assert_eq!(app.comparison_path(), Some(Path::new("a.rs")));
}
