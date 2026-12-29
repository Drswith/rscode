//! Window shutdown, delayed close answers and model lifetime. No native windows are created.
use super::{Desktop, Path, Project, fs, run, state, tabs};
use cpui_test::Role;

fn inactive(p: &Project, h: &mut Desktop) {
    fs::write(p.path("folder/b.txt"), "b").unwrap();
    assert!(h.app.open_file(Path::new("b.txt"), true));
    run(h, "workbench.action.moveEditorToRightGroup");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    assert_eq!(tabs(h).len(), 1);
    assert_eq!(state(h), ("b".into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn shutdown_save_all_reaches_inactive_file() {
    let p = Project::new("a");
    let mut h = p.dirty();
    let id = h.app.active_buffer_id().unwrap();
    inactive(&p, &mut h);
    run(&mut h, "workbench.action.files.saveAll");
    let model = h.app.buffer_text_and_dirty(id);
    let disk = p.disk();
    assert!(
        model == Some(("xa".into(), false)) && disk == "xa",
        "[RK-3724] Save All in another group, disk={disk:?}, model={model:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn shutdown_revert_all_reaches_inactive_file() {
    let p = Project::new("a");
    let mut h = p.dirty();
    let id = h.app.active_buffer_id().unwrap();
    inactive(&p, &mut h);
    run(&mut h, "_workbench.revertAllDirty");
    let model = h.app.buffer_text_and_dirty(id);
    let disk = p.disk();
    assert!(
        model == Some(("a".into(), false)) && disk == "a",
        "[RK-3725] Revert All in another group, disk={disk:?}, model={model:?}"
    );
}

fn pending(p: &Project) -> Desktop {
    p.settings(r#"{"window.dialogStyle":"custom"}"#);
    fs::write(p.path("folder/b.txt"), "b").unwrap();
    let mut h = p.dirty();
    h.app
        .request_close_editor_group(h.app.editor_groups.active_group_id);
    h.settle();
    assert_eq!(
        h.app.pending_close_group.as_ref().unwrap().dirty_titles,
        ["a.txt"]
    );
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn shutdown_late_answer_keeps_replacement() {
    let p = Project::new("a");
    let mut h = pending(&p);
    h.app
        .editor_groups
        .active_group_mut()
        .unwrap()
        .close_tab(0)
        .unwrap();
    assert!(h.app.open_file(Path::new("b.txt"), true));
    h.settle();
    assert_eq!(tabs(&h).len(), 1);
    h.click(Role::Label, "Don't Save");
    h.settle();
    let editors = tabs(&h).iter().map(|t| &t.title[..]).collect::<Vec<_>>();
    assert!(
        editors == ["b.txt"],
        "[RK-3727] replacement editors after stale discard {editors:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn shutdown_late_answer_saves_moved_file() {
    let p = Project::new("a");
    let mut h = pending(&p);
    assert!(h.app.open_file(Path::new("b.txt"), true));
    let group = h.app.editor_groups.active_group_mut().unwrap();
    assert_eq!(group.tabs.len(), 2);
    group.tabs.swap(0, 1);
    group.active_tab = 0;
    h.settle();
    h.click(Role::Label, "Save All & Close");
    h.settle();
    let disk = p.disk();
    let editors = tabs(&h).iter().map(|t| &t.title[..]).collect::<Vec<_>>();
    assert!(
        disk == "xa" && editors == ["b.txt"],
        "[RK-3728] after reordering and Save, a.txt={disk:?}, editors={editors:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn shutdown_waiting_for_dirty_tab_confirmation() {
    let p = Project::new("a");
    p.settings(r#"{"window.dialogStyle":"custom"}"#);
    let mut h = p.dirty();
    let id = h.app.active_buffer_id().unwrap();
    run(&mut h, "workbench.action.closeActiveEditor");
    let confirmed = h.app.pending_close_group.is_some();
    let tabs_left = tabs(&h).len();
    let model = h.app.buffer_text_and_dirty(id);
    let disk = p.disk();
    assert!(
        confirmed && tabs_left == 1 && model == Some(("xa".into(), true)) && disk == "a",
        "[RK-3732] close dirty tab, prompt={confirmed}, tabs={tabs_left}, model={model:?}, disk={disk:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn shutdown_close_key_preserves_unsaved_text() {
    let p = Project::new("a");
    p.settings(r#"{"window.dialogStyle":"custom"}"#);
    let mut h = p.dirty();
    let id = h.app.active_buffer_id().unwrap();
    // Project uses the Windows/Linux workbench keymap even on macOS.
    super::support::shortcut(&mut h, "ctrl-w");
    let model = h.app.buffer_text_and_dirty(id);
    let saved = p.disk();
    let prompt = h.app.pending_close_group.is_some();
    let remaining = tabs(&h).len();
    assert!(
        prompt && remaining == 1 && model == Some(("xa".into(), true)) && saved == "a",
        "[RK-3734] Ctrl+W dirty tab, prompt={prompt}, tabs={remaining}, model={model:?}, disk={saved:?}"
    );
}
