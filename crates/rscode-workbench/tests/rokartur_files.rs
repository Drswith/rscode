//! Observable file, working-copy and workspace contracts from the pinned tests.
//! A fixture owns its workspace, settings, local history and persisted session.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::Key;
use rscode_workbench::{DiffSource, EditorTab, SplitAxis, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{
    fs,
    path::{Path, PathBuf},
};
use support::{Desktop, Fixture, desktop, fixture, wait_for};

struct Project(Fixture);

impl Project {
    fn new(contents: &str) -> Self {
        let project = Self(fixture());
        fs::create_dir_all(project.path("folder")).unwrap();
        fs::create_dir_all(project.path("user/User")).unwrap();
        fs::write(project.file(), contents).unwrap();
        project
    }
    fn path(&self, path: &str) -> PathBuf {
        self.0.0.join(path)
    }
    fn file(&self) -> PathBuf {
        self.path("folder/a.txt")
    }
    fn disk(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }
    fn settings(&self, json: &str) {
        fs::write(self.path("user/User/settings.json"), json).unwrap();
    }
    fn app(&self, paths: Vec<PathBuf>) -> WorkbenchApp {
        let mut app = WorkbenchApp::with_options(
            paths,
            Platform::WindowsLinux,
            Some(self.path("user/User/settings.json")),
            Some(self.path("user/session.jsonc")),
            false,
        );
        app.timeline_state
            .local_history_mut()
            .set_history_root(self.path("user/History"));
        app
    }
    fn window(&self) -> Desktop {
        let mut h = desktop(self.app(vec![self.path("folder")]));
        wait_for(&mut h, |a| {
            a.workspace_index
                .as_ref()
                .is_some_and(|i| i.file_count() > 0)
        });
        h
    }
    fn opened(&self) -> Desktop {
        let mut h = self.window();
        assert!(h.app.open_file(Path::new("a.txt"), true));
        h.settle();
        assert_eq!(state(&h), (self.disk(), false));
        h
    }
    fn dirty(&self) -> Desktop {
        let mut h = self.opened();
        type_text(&mut h, "x");
        assert_eq!(state(&h), (format!("x{}", self.disk()), true));
        h
    }
}
fn state(h: &Desktop) -> (String, bool) {
    let buffer = &h.app.active_buffer_entry().unwrap().buffer;
    (buffer.rope().to_string(), buffer.is_dirty())
}
fn type_text(h: &mut Desktop, text: &str) {
    h.type_text(text);
    h.settle();
}
fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    h.settle();
}
fn tabs(h: &Desktop) -> &[EditorTab] {
    &h.app.editor_groups.active_group().unwrap().tabs
}
fn tab(h: &Desktop) -> Option<&EditorTab> {
    h.app.editor_groups.active_group()?.active_tab_ref()
}
#[test]
fn files_associated_memory_document_saves_in_place() {
    let p = Project::new("a");
    let target = p.path("folder/new.txt");
    let mut h = p.window();
    assert!(!target.exists());
    h.app.open_memory_buffer(target.clone(), "", false);
    h.settle();
    type_text(&mut h, "abc");
    run(&mut h, "workbench.action.files.save");
    assert_eq!(fs::read_to_string(&target).unwrap(), "abc");
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.path(),
        Some(target.as_path())
    );
    assert_eq!(support::selection(&h), (3, 3));
    assert_eq!(state(&h), ("abc".into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn files_revert_reloads_without_writing_and_is_undoable() {
    let p = Project::new("one\ntwo");
    let mut h = p.dirty();
    let before = fs::metadata(p.file()).unwrap().modified().unwrap();
    run(&mut h, "workbench.action.files.revert");
    let got = state(&h);
    assert!(
        got == ("one\ntwo".into(), false),
        "[RK-805] revert did not reload clean disk contents, got {got:?}"
    );
    assert_eq!(fs::metadata(p.file()).unwrap().modified().unwrap(), before);
    run(&mut h, "undo");
    assert_eq!(state(&h), ("xone\ntwo".into(), true));
}

#[test]
fn files_workspace_only_auto_save_skips_external_file_on_focus_change() {
    let p = Project::new("one");
    let outside = p.path("outside.txt");
    fs::write(&outside, "original").unwrap();
    p.settings(r#"{"files.autoSave":"onFocusChange","files.autoSaveWorkspaceFilesOnly":true}"#);
    let mut h = p.dirty();
    assert!(h.app.open_file(&outside, false));
    assert_eq!(p.disk(), "xone");
    type_text(&mut h, "x");
    let id = h.app.active_buffer_id().unwrap();
    assert_eq!(state(&h), ("xoriginal".into(), true));
    assert!(h.app.open_file(Path::new("a.txt"), false));
    assert_eq!(fs::read_to_string(outside).unwrap(), "original");
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("xoriginal".into(), true)));
}

#[test]
fn files_save_detects_external_edit_before_watcher_reconciliation() {
    let p = Project::new("one");
    let mut h = p.dirty();
    let id = h.app.active_buffer_id().unwrap();
    fs::write(p.file(), "changed elsewhere").unwrap();
    h.app.execute_command(CommandId::SAVE);
    assert_eq!(p.disk(), "changed elsewhere");
    assert_eq!(state(&h), ("xone".into(), true));
    assert!(h.app.buffer_external_conflict(id));
}

#[test]
fn files_explicit_conflict_overwrite_saves_local_contents() {
    let p = Project::new("one");
    let mut h = p.dirty();
    fs::write(p.file(), "changed elsewhere").unwrap();
    h.app
        .reconcile_external_disk_path(Path::new("a.txt"))
        .unwrap();
    let id = h.app.active_buffer_id().unwrap();
    assert!(h.app.buffer_external_conflict(id));
    assert_eq!(p.disk(), "changed elsewhere");
    assert!(h.app.resolve_external_conflict_overwrite(id));
    assert_eq!(p.disk(), "xone");
    assert!(!h.app.buffer_external_conflict(id));
    assert_eq!(state(&h), ("xone".into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn files_conflict_diff_original_is_the_disk_version() {
    let p = Project::new("one");
    let mut h = p.dirty();
    fs::write(p.file(), "changed elsewhere").unwrap();
    h.app
        .reconcile_external_disk_path(Path::new("a.txt"))
        .unwrap();
    let id = h.app.active_buffer_id().unwrap();
    assert!(h.app.buffer_external_conflict(id));
    h.app.open_external_conflict_diff(id).unwrap();
    h.settle();
    let diff = h.app.active_diff_tab().unwrap();
    assert_eq!(diff.source, DiffSource::ExternalConflict);
    let original = diff.left_rope.to_string();
    assert!(
        original == "changed elsewhere",
        "[RK-807] conflict diff original expected changed elsewhere, got {original:?}"
    );
    assert_eq!(
        tab(&h).unwrap().title,
        "a.txt (in file) ↔ a.txt (in RSCode) - Resolve save conflict"
    );
}

#[test]
fn files_clean_changes_reload_and_dirty_edits_survive() {
    let p = Project::new("one");
    let mut h = p.opened();
    fs::write(p.file(), "two\nlines").unwrap();
    h.app
        .reconcile_external_disk_path(Path::new("a.txt"))
        .unwrap();
    assert_eq!(state(&h), ("two\nlines".into(), false));
    h.key(Key::Home);
    type_text(&mut h, "x");
    fs::write(p.file(), "three").unwrap();
    h.app
        .reconcile_external_disk_path(Path::new("a.txt"))
        .unwrap();
    assert_eq!(state(&h), ("xtwo\nlines".into(), true));
}

#[test]
#[ignore = "explicit difference suite"]
fn files_save_readonly_offers_three_actions() {
    let p = Project::new("one");
    let original = fs::metadata(p.file()).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(p.file(), readonly).unwrap();
    let mut h = p.dirty();
    run(&mut h, "workbench.action.files.save");
    fs::set_permissions(p.file(), original).unwrap();
    let expected = "Failed to save 'a.txt': File is read-only. Select 'Overwrite' to attempt to make it writeable.";
    let notice = h
        .app
        .notifications
        .items
        .iter()
        .find(|n| n.message == expected);
    assert!(
        notice.is_some(),
        "[RK-810] read-only Save did not offer the expected Overwrite warning"
    );
    let buttons: Vec<_> = notice
        .unwrap()
        .actions
        .iter()
        .filter(|a| a.is_primary)
        .map(|a| a.label.as_str())
        .collect();
    assert_eq!(buttons, ["Overwrite", "Save As...", "Revert"]);
}

#[test]
#[ignore = "explicit difference suite"]
fn files_new_untitled_first_line_names() {
    let p = Project::new("one");
    let mut h = p.window();
    let titles = |h: &Desktop| tabs(h).iter().map(|t| t.title.clone()).collect::<Vec<_>>();
    run(&mut h, "workbench.action.files.newUntitledFile");
    run(&mut h, "workbench.action.files.newUntitledFile");
    assert!(
        titles(&h) == ["Untitled-1", "Untitled-2"],
        "[RK-811] two New Untitled File commands did not create Untitled-1 and Untitled-2"
    );
    type_text(&mut h, "  hello   world");
    assert_eq!(titles(&h), ["Untitled-1", "hello world"]);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"workbench.editor.untitled.labelFormat":"name"}"#),
            None,
        )
        .unwrap();
    h.settle();
    assert_eq!(titles(&h), ["Untitled-1", "Untitled-2"]);
}

#[test]
#[ignore = "explicit difference suite"]
fn files_untitled_new_edit_revert_disposes_models() {
    let p = Project::new("a");
    let mut h = p.window();
    for _ in 0..2 {
        run(&mut h, "workbench.action.files.newUntitledFile");
    }
    assert!(
        ["Untitled-1", "Untitled-2"]
            .iter()
            .all(|name| tabs(&h).iter().any(|t| t.title == *name)),
        "[RK-812] both new untitled editors must exist before the dirty and revert sequence"
    );
    assert!(!state(&h).1);
    type_text(&mut h, "hello");
    assert!(state(&h).1);
    assert_eq!(tabs(&h).iter().filter(|t| t.is_dirty).count(), 1);
    for name in ["Untitled-2", "Untitled-1"] {
        run(&mut h, "workbench.action.files.revert");
        assert!(!tabs(&h).iter().any(|t| t.rel_path == Path::new(name)));
        assert!(!tabs(&h).iter().any(|t| t.is_dirty));
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn files_associations_apply_to_unpicked_language() {
    let p = Project::new("a");
    fs::write(p.path("folder/a.foo"), "a").unwrap();
    let mut h = p.window();
    assert!(h.app.open_file(Path::new("a.foo"), false));
    h.settle();
    h.app
        .apply_settings_jsonc(Some(r#"{"files.associations":{"*.foo":"markdown"}}"#), None)
        .unwrap();
    h.settle();
    let lang = h.app.active_buffer_entry().unwrap().language;
    assert!(
        lang == rscode_syntax::LanguageId::Markdown,
        "[RK-814] files.associations expected Markdown for open a.foo, got {lang:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn files_associations_apply_in_inactive_group() {
    let p = Project::new("a");
    fs::write(p.path("folder/a.foo"), "a").unwrap();
    let mut h = p.window();
    let first = h.app.editor_groups.active_group_id;
    let other = h.app.editor_groups.split_active(SplitAxis::Horizontal);
    assert!(h.app.open_file(Path::new("a.foo"), false));
    assert!(h.app.editor_groups.focus_group(first));
    h.settle();
    h.app
        .apply_settings_jsonc(Some(r#"{"files.associations":{"*.foo":"markdown"}}"#), None)
        .unwrap();
    h.settle();
    assert!(h.app.editor_groups.focus_group(other));
    h.settle();
    assert_eq!(tab(&h).unwrap().rel_path, Path::new("a.foo"));
    let lang = h.app.active_buffer_entry().unwrap().language;
    assert!(
        lang == rscode_syntax::LanguageId::Markdown,
        "[RK-815] inactive a.foo expected Markdown after association change, got {lang:?}"
    );
}

fn names(h: &Desktop) -> Vec<&str> {
    h.app
        .multi_root()
        .roots()
        .iter()
        .map(|r| r.display_name.as_str())
        .collect()
}
#[test]
fn files_open_folder_reuses_current_workbench() {
    let p = Project::new("a");
    p.settings(r#"{"window.openFoldersInNewWindow":"on"}"#);
    let mut h = p.window();
    fs::create_dir(p.path("project")).unwrap();
    h.app
        .open_cli_targets(&[p.path("project").into_os_string()], None);
    h.settle();
    assert_eq!(h.app.workspace_paths, [p.path("project")]);
    assert_eq!(names(&h), ["project"]);
    assert_eq!(
        h.app.workspace_index.as_ref().unwrap().root(),
        p.path("project")
    );
}

#[test]
fn files_open_folder_with_requested_editor() {
    let p = Project::new("a");
    let mut h = p.window();
    fs::create_dir(p.path("project")).unwrap();
    let file = p.path("project/a.txt");
    fs::write(&file, "project contents").unwrap();
    h.app.open_cli_targets(
        &[
            p.path("project").into_os_string(),
            file.clone().into_os_string(),
        ],
        None,
    );
    h.settle();
    assert_eq!(h.app.workspace_paths, [p.path("project")]);
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.path(),
        Some(file.as_path())
    );
    assert_eq!(state(&h), ("project contents".into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn files_open_folder_with_workspace_document_as_file() {
    let p = Project::new("a");
    let mut h = p.window();
    let folder = p.path("project");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("w.code-workspace");
    fs::write(&file, r#"{"folders":[{"path":"."}]}"#).unwrap();
    h.app.open_cli_targets(
        &[
            folder.clone().into_os_string(),
            file.clone().into_os_string(),
        ],
        None,
    );
    h.settle();
    assert!(
        h.app
            .active_buffer_entry()
            .is_some_and(|b| b.buffer.path() == Some(file.as_path())),
        "[RK-819] folder and workspace document did not open w.code-workspace as a file"
    );
    assert_eq!(h.app.workspace_paths, [folder]);
}

#[test]
fn files_external_workspace_json_is_a_plain_document() {
    let p = Project::new("a");
    let file = p.path("notes/Workspaces/1234/workspace.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{}").unwrap();
    let h = desktop(p.app(vec![file.clone()]));
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.path(),
        Some(file.as_path())
    );
    assert_eq!(state(&h), ("{}".into(), false));
    assert!(h.app.multi_root().roots().is_empty());
}

#[test]
fn files_group_close_cancellation_and_failed_save_retain_draft() {
    use cpui_test::Role;
    let p = Project::new("a");
    p.settings(r#"{"window.dialogStyle":"custom"}"#);
    let mut h = p.opened();
    let group = h.app.editor_groups.split_active(SplitAxis::Horizontal);
    // Model the chosen destination using an associated in-memory document.
    // As in the source, a directory is not a valid save destination.
    let target = p.path("folder/saved.txt");
    fs::create_dir(&target).unwrap();
    h.app.open_memory_buffer(target.clone(), "", false);
    h.settle();
    type_text(&mut h, "draft");
    for action in ["Cancel", "Save All & Close"] {
        h.app.request_close_editor_group(group);
        h.settle();
        assert_eq!(
            h.app.pending_close_group.as_ref().unwrap().dirty_paths,
            std::slice::from_ref(&target)
        );
        h.click(Role::Label, action);
        h.settle();
        assert_eq!(h.app.editor_groups.leaf_count(), 2);
        assert_eq!(state(&h), ("draft".into(), true));
        assert!(target.is_dir());
    }
    fs::remove_dir(&target).unwrap();
    h.app.request_close_editor_group(group);
    h.settle();
    h.click(Role::Label, "Save All & Close");
    h.settle();
    assert_eq!(fs::read_to_string(target).unwrap(), "draft");
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
    assert_eq!(tab(&h).unwrap().rel_path, Path::new("a.txt"));
}

#[test]
#[ignore = "explicit difference suite"]
fn files_revert_and_close_keeps_other_dirty_editor() {
    let p = Project::new("a");
    let mut h = p.window();
    for (name, content) in [("Untitled-1", "keep"), ("Untitled-2", "discard")] {
        h.app.open_memory_buffer(p.path(name), "", false);
        h.settle();
        type_text(&mut h, content);
    }
    assert_eq!(tabs(&h).iter().filter(|t| t.is_dirty).count(), 2);
    run(&mut h, "workbench.action.revertAndCloseActiveEditor");
    assert!(
        !tabs(&h).iter().any(|t| t.title == "Untitled-2"),
        "[RK-822] Revert and Close did not discard the active second editor"
    );
    assert_eq!(state(&h), ("keep".into(), true));
    assert!(h.app.pending_close_group.is_none());
    run(&mut h, "workbench.action.revertAndCloseActiveEditor");
    assert!(!tabs(&h).iter().any(|t| t.is_dirty));
    assert!(!p.path("Untitled-1").exists() && !p.path("Untitled-2").exists());
}

#[path = "rokartur/cli.rs"]
mod cli;
#[path = "rokartur/file_events.rs"]
mod file_events;
#[path = "rokartur/history.rs"]
mod history;
#[path = "rokartur/lifecycle.rs"]
mod lifecycle;
#[path = "rokartur/output.rs"]
mod output;
