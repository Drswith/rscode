//! Workspace and file interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Rect, Shortcut};
use cpui_test::Role;
use rscode_workbench::{WorkbenchApp, vsc_ui::floating_menu::active_menu_rect};
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{Desktop, Fixture, center, desktop, fixture, label, shortcut, wait_for};
fn frame(h: &mut Desktop) {
    h.frame();
    h.settle();
}
fn click(h: &mut Desktop, r: Rect) {
    h.click_at(center(r));
    h.settle();
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    frame(h);
}
fn names(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn explorer(h: &Desktop) -> Vec<String> {
    names(h, side(h))
}
fn make() -> Fixture {
    let f = fixture();
    for name in ["User", "a", "b", "c", "api", "project", "other"] {
        fs::create_dir_all(f.0.join(name)).unwrap();
        fs::write(f.0.join(name).join(format!("{name}.txt")), "one").unwrap();
    }
    f
}
fn window(f: &Fixture, root: &str) -> Desktop {
    let mut a = WorkbenchApp::with_options(
        vec![f.0.join(root)],
        Platform::MacOs,
        Some(f.0.join("User/settings.json")),
        Some(f.0.join("session.jsonc")),
        false,
    );
    a.timeline_state
        .local_history_mut()
        .set_history_root(f.0.join("History"));
    a.set_extensions_dir(f.0.join("extensions"));
    let mut h = desktop(a);
    h.resize(1380, 900);
    frame(&mut h);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h
}
fn workspace(h: &mut Desktop, f: &Fixture, folders: Value) {
    let path = f.0.join("w.code-workspace");
    fs::write(&path, json!({"folders":folders}).to_string()).unwrap();
    h.app.open_workspace_file(&path).unwrap();
    frame(h);
}

fn visible(h: &Desktop, area: Rect, name: &str) -> bool {
    h.all(Role::Label)
        .into_iter()
        .any(|e| e.name() == Some(name) && area.contains(e.center().0, e.center().1))
}
fn rows(h: &Desktop, expected: &[&str]) {
    let list: Vec<_> = explorer(h)
        .into_iter()
        .filter(|s| {
            s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && !matches!(
                    s.as_str(),
                    "Explorer" | "Outline" | "Timeline" | "Open Editors"
                )
        })
        .collect();
    assert_eq!(list, expected);
}
fn indexed(h: &mut Desktop) {
    wait_for(h, |a| {
        a.multi_root()
            .roots()
            .iter()
            .all(|r| r.index.as_ref().is_some_and(|idx| idx.file_count() > 0))
    });
    frame(h);
}
fn remove(h: &mut Desktop, name: &str) {
    h.secondary_click_at(center(label(h, side(h), name)));
    h.settle();
    let popup = active_menu_rect().unwrap();
    let action = label(h, popup, "Remove Folder from Workspace");
    click(h, action);
    assert!(active_menu_rect().is_none());
    frame(h);
}
#[test]
fn folder_add_and_save_retitle_the_same_explorer() {
    let f = make();
    let mut h = window(&f, "a");
    rows(&h, &["a", "a.txt"]);
    h.app.add_root_folder(f.0.join("b"), None);
    assert!(h.frame().open_windows.is_empty());
    indexed(&mut h);
    rows(&h, &["UNTITLED WORKSPACE", "a", "a.txt", "b", "b.txt"]);
    h.app
        .save_workspace_as(&f.0.join("saved.code-workspace"))
        .unwrap();
    assert!(h.frame().open_windows.is_empty());
    h.settle();
    rows(&h, &["SAVED (WORKSPACE)", "a", "a.txt", "b", "b.txt"]);
}
#[test]
fn a_root_added_with_trailing_separators_displays_its_leaf_name() {
    let f = make();
    let mut h = window(&f, "a");
    h.app.add_root_folder(f.0.join("b//"), None);
    indexed(&mut h);
    rows(&h, &["UNTITLED WORKSPACE", "a", "a.txt", "b", "b.txt"]);
    let b = label(&h, side(&h), "b.txt");
    click(&mut h, b);
    label(&h, h.app.last_layout.editor_rect, "b.txt");
}
#[test]
fn workspace_folder_add_remove_and_reopen_update_the_visible_tree() {
    let f = make();
    let mut h = window(&f, "a");
    workspace(&mut h, &f, json!([{"path":"a"}]));
    h.app.add_root_folder(f.0.join("b/"), Some("B".into()));
    h.app.add_root_folder(f.0.join("a"), None);
    indexed(&mut h);
    rows(&h, &["W (WORKSPACE)", "a", "a.txt", "B", "b.txt"]);
    remove(&mut h, "B");
    rows(&h, &["W (WORKSPACE)", "a.txt"]);
    // Explicitly reopen the edited workspace file. This does not exercise automatic watching.
    workspace(&mut h, &f, json!([{"path":"a"},{"path":"c"}]));
    indexed(&mut h);
    rows(&h, &["W (WORKSPACE)", "a", "a.txt", "c", "c.txt"]);
}
#[test]
#[ignore = "explicit difference suite"]
fn remove_root_opens_a_picker_before_changing_the_tree() {
    let f = make();
    let mut h = window(&f, "a");
    workspace(&mut h, &f, json!([{"path":"a"},{"path":"c"}]));
    indexed(&mut h);
    rows(&h, &["W (WORKSPACE)", "a", "a.txt", "c", "c.txt"]);
    run(&mut h, CommandId::REMOVE_ROOT_FOLDER);
    let picker = h.app.quick_input_rect();
    assert!(
        picker.is_some_and(|body| visible(&h, body, "Select workspace folder")
            && visible(&h, body, "a")
            && visible(&h, body, "c"))
            && visible(&h, side(&h), "c.txt"),
        "[RK-9700] Remove Folder must offer a and c in Select workspace folder before dropping a root"
    );
}
#[test]
fn removing_a_named_folder_uses_the_alias_in_the_tree() {
    let f = make();
    let mut h = window(&f, "other");
    workspace(
        &mut h,
        &f,
        json!([{"path":"other"},{"path":"api/","name":"Backend"}]),
    );
    indexed(&mut h);
    rows(
        &h,
        &["W (WORKSPACE)", "other", "other.txt", "Backend", "api.txt"],
    );
    remove(&mut h, "Backend");
    rows(&h, &["W (WORKSPACE)", "other.txt"]);
}
#[test]
fn removing_the_first_named_folder_keeps_only_the_other_roots_files() {
    let f = make();
    let mut h = window(&f, "api");
    workspace(
        &mut h,
        &f,
        json!([{"path":"api/","name":"Backend"},{"path":"other"}]),
    );
    indexed(&mut h);
    rows(
        &h,
        &["W (WORKSPACE)", "Backend", "api.txt", "other", "other.txt"],
    );
    remove(&mut h, "Backend");
    let list = explorer(&h);
    assert!(
        list.iter().any(|s| s == "other.txt")
            && !list.iter().any(|s| s == "api.txt" || s == "Backend"),
        "[RK-9701] after removing Backend the Explorer should show other.txt without the removed api.txt"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_root_identity_obeys_platform_path_case() {
    let f = make();
    for (folder, file) in [("Folder", "upper.txt"), ("folder", "lower.txt")] {
        let root = f.0.join(folder);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(file), "sample").unwrap();
    }
    let mut h = window(&f, "Folder");
    workspace(&mut h, &f, json!([{"path":"Folder"},{"path":"folder"}]));
    indexed(&mut h);
    let before = explorer(&h);
    let linux = cfg!(target_os = "linux");
    let roots = before
        .iter()
        .filter(|s| s.eq_ignore_ascii_case("folder"))
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(roots.first(), Some(&"Folder"));
    if roots.len() == 2 {
        remove(&mut h, "Folder");
    } else {
        run(&mut h, CommandId::REMOVE_ROOT_FOLDER);
    }
    let after = explorer(&h);
    let expected: &[&str] = if linux {
        &["Folder", "folder"]
    } else {
        &["Folder"]
    };
    assert!(
        roots == expected
            && !after.iter().any(|s| s == "upper.txt" || s == "Folder")
            && after.iter().any(|s| s == "lower.txt") == linux,
        "[RK-9702] Folder and folder should be distinct only on Linux and removing Folder must hide its contents"
    );
}
#[test]
fn replacing_an_open_folder_leaves_only_the_new_tree() {
    let f = make();
    let mut h = window(&f, "a");
    rows(&h, &["a", "a.txt"]);
    h.app
        .open_cli_targets(&[f.0.join("b").into_os_string()], None);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    frame(&mut h);
    rows(&h, &["b", "b.txt"]);
    let b = label(&h, side(&h), "b.txt");
    click(&mut h, b);
    label(&h, h.app.last_layout.editor_rect, "b.txt");
}
#[test]
fn untitled_language_picker_changes_and_reselects_plain_text() {
    let f = make();
    let mut h = window(&f, "a");
    h.app.open_memory_buffer("Untitled-1".into(), "", false);
    frame(&mut h);
    let body = h.app.last_layout.editor_rect;
    label(&h, body, "Untitled-1");
    let status = h.app.last_layout.status_bar_rect.unwrap();
    for (old, new, id) in [
        ("Plain Text", "TypeScript", "typescript"),
        ("TypeScript", "Plain Text", "plaintext"),
    ] {
        let entry = label(&h, status, old);
        click(&mut h, entry);
        label(&h, body, id);
        let item = label(&h, body, new);
        click(&mut h, item);
        label(&h, status, new);
        assert!(!visible(&h, body, id));
    }
}

fn copy(h: &mut Desktop) -> Option<String> {
    shortcut(h, "cmd-a");
    let clip = h.shortcut(Shortcut::parse("cmd-c").unwrap()).clipboard;
    h.settle();
    clip
}
fn edit(h: &mut Desktop, path: &Path) {
    let start = json!({"line":0,"character":0});
    let uri = rscode_lsp::path_to_uri(path).unwrap();
    let insert = json!({"range":{"start":start,"end":start},"newText":"local-"});
    let edit = serde_json::from_value(json!({"changes":{(uri.as_str()):[insert]}})).unwrap();
    h.app
        .open_rename_preview_for_edit("local-one".into(), &edit);
    assert!(h.app.apply_rename_preview_batch());
    frame(h);
}
#[test]
fn inactive_tab_tracks_external_changes_among_fifty_open_files() {
    let f = make();
    for tab in 0..50 {
        fs::write(f.0.join(format!("a/tab-{tab}.txt")), "one").unwrap();
    }
    let mut h = window(&f, "a");
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() >= 51)
    });
    for tab in 0..50 {
        assert!(h.app.open_file(Path::new(&format!("tab-{tab}.txt")), false));
    }
    frame(&mut h);
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 50);
    let path = Path::new("tab-7.txt");
    let id = h.app.buffer_id_for_rel_path(path).unwrap();
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("one".into(), false)));
    fs::write(f.0.join("a").join(path), "two").unwrap();
    h.app.reconcile_external_disk_path(path);
    assert_eq!(h.app.buffer_text_and_dirty(id), Some(("two".into(), false)));
    shortcut(&mut h, "cmd-p");
    h.type_text("tab-7.txt");
    frame(&mut h);
    label(&h, h.app.quick_input_rect().unwrap(), "tab-7.txt");
    h.key(cpui::Key::Enter);
    frame(&mut h);
    assert!(h.app.quick_input_rect().is_none());
    let canvas = h.app.active_tab_view().unwrap().last_rect;
    click(&mut h, canvas);
    assert_eq!(h.app.active_buffer_id(), Some(id));
    assert_eq!(copy(&mut h).as_deref(), Some("two"));
}
fn user_edit() -> (Fixture, Desktop) {
    let f = make();
    let rel = Path::new("User/snippets.json");
    let path = f.0.join(rel);
    fs::write(&path, "one").unwrap();
    let mut h = window(&f, ".");
    assert!(h.app.open_file(rel, false));
    frame(&mut h);
    label(&h, h.app.last_layout.editor_rect, "snippets.json");
    edit(&mut h, &path);
    assert_eq!(copy(&mut h).as_deref(), Some("local-one"));
    fs::write(path, "changed elsewhere").unwrap();
    h.app.reconcile_external_disk_path(rel);
    frame(&mut h);
    (f, h)
}
fn diff_edit() -> (Fixture, Desktop) {
    let f = make();
    let root = f.0.join("a");
    let target = root.join("working.txt");
    fs::write(&target, "base").unwrap();
    for args in [
        &["init", "--template=", "--quiet"][..],
        &["add", "--", "working.txt"],
    ] {
        let mut git = std::process::Command::new("git");
        git.env_clear();
        for key in [
            "PATH",
            "SystemRoot",
            "LD_LIBRARY_PATH",
            "DYLD_FALLBACK_LIBRARY_PATH",
        ] {
            if let Some(v) = std::env::var_os(key) {
                git.env(key, v);
            }
        }
        let result = git
            .current_dir(&root)
            .env("HOME", &f.0)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", f.0.join("no-config"))
            .args([
                "-c",
                "core.hooksPath=.git/no-hooks",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
    }
    fs::write(&target, "one").unwrap();
    let mut h = window(&f, "a");
    let rel = Path::new("working.txt");
    h.app.open_diff_tab(rel, false, false).unwrap();
    frame(&mut h);
    let body = h.app.last_layout.editor_rect;
    label(&h, body, "working.txt (Working Tree)");
    label(&h, body, "Index ↔ Working Tree");
    assert_eq!(
        h.app.active_diff_tab().unwrap().left_rope.to_string(),
        "base"
    );
    (f, h)
}

fn actions(h: &Desktop) -> bool {
    let body = h.app.last_layout.editor_rect;
    (visible(h, body, "File changed on disk.")
        && visible(h, body, "Compare Diff")
        && visible(h, body, "Overwrite (Save)"))
        || (visible(h, body, "Compare") && visible(h, body, "Overwrite"))
}
fn dirty(h: &Desktop) -> bool {
    visible(
        h,
        h.app.last_layout.editor_rect,
        &support::icon("circle-filled"),
    )
}
#[test]
fn external_user_file_conflict_offers_compare_and_explicit_overwrite() {
    let (f, mut h) = user_edit();
    let path = f.0.join("User/snippets.json");
    assert!(actions(&h) && dirty(&h));
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed elsewhere");
    let overwrite = label(&h, h.app.last_layout.editor_rect, "Overwrite (Save)");
    click(&mut h, overwrite);
    assert!(!actions(&h) && !dirty(&h));
    assert_eq!(fs::read_to_string(path).unwrap(), "local-one");
}
#[test]
#[ignore = "explicit difference suite"]
fn saving_a_changed_user_file_must_keep_the_conflict_actions() {
    let (f, mut h) = user_edit();
    assert!(actions(&h) && dirty(&h));
    run(&mut h, CommandId::SAVE);
    let disk = fs::read_to_string(f.0.join("User/snippets.json")).unwrap();
    assert!(
        actions(&h) && dirty(&h) && disk == "changed elsewhere",
        "[RK-9703] Save must keep the external snippets.json contents and offer Compare and Overwrite"
    );
}
fn diff_with_conflict() -> (Fixture, Desktop) {
    let (f, mut h) = diff_edit();
    let file = f.0.join("a/working.txt");
    // The working-tree side is backed by an ordinary open buffer. Apply the
    // same local insertion through WorkspaceEdit to reach Save independently
    // of the existing difference for typing in the right pane.
    edit(&mut h, &file);
    let id = h
        .app
        .buffer_id_for_rel_path(Path::new("working.txt"))
        .unwrap();
    assert_eq!(
        h.app.buffer_text_and_dirty(id),
        Some(("local-one".into(), true))
    );
    assert!(dirty(&h));
    fs::write(&file, "changed elsewhere").unwrap();
    h.app.reconcile_external_disk_path(Path::new("working.txt"));
    frame(&mut h);
    assert!(h.app.buffer_external_conflict(id));
    assert!(dirty(&h));
    (f, h)
}
#[test]
fn explicitly_overwriting_a_diff_clears_its_dirty_marker() {
    let (f, mut h) = diff_with_conflict();
    let id = h
        .app
        .buffer_id_for_rel_path(Path::new("working.txt"))
        .unwrap();
    assert!(h.app.resolve_external_conflict_overwrite(id));
    frame(&mut h);
    label(
        &h,
        h.app.last_layout.editor_rect,
        "working.txt (Working Tree)",
    );
    assert!(!dirty(&h));
    assert_eq!(
        fs::read_to_string(f.0.join("a/working.txt")).unwrap(),
        "local-one"
    );
    assert_eq!(
        h.app.active_diff_tab().unwrap().left_rope.to_string(),
        "base"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn saving_a_modified_diff_must_keep_the_conflict_actions() {
    let (f, mut h) = diff_with_conflict();
    let file = f.0.join("a/working.txt");
    run(&mut h, CommandId::SAVE);
    let disk = fs::read_to_string(file).unwrap();
    label(
        &h,
        h.app.last_layout.editor_rect,
        "working.txt (Working Tree)",
    );
    assert!(
        actions(&h) && dirty(&h) && disk == "changed elsewhere",
        "[RK-9704] Save in the working-tree diff must retain the dirty tab, preserve the external file and offer Compare and Overwrite"
    );
}

fn copied_path(h: &mut Desktop, name: &str) -> std::path::PathBuf {
    let tab = label(h, h.app.last_layout.editor_rect, name);
    h.secondary_click_at(center(tab));
    h.settle();
    let item = label(h, active_menu_rect().unwrap(), "Copy Path");
    let path = h.click_at(center(item)).clipboard.unwrap();
    h.settle();
    std::path::PathBuf::from(path)
}
#[test]
fn saving_the_workspace_defaults_to_the_parent_of_its_roots() {
    let f = make();
    let home = f.0.join("Workspaces/12345");
    fs::create_dir_all(&home).unwrap();
    let untitled = home.join("workspace.json");
    let folders = json!({"folders":[{"path":f.0.join("a")},{"path":f.0.join("b")}]});
    fs::write(&untitled, folders.to_string()).unwrap();
    let mut h = window(&f, "a");
    h.app.open_workspace_file(&untitled).unwrap();
    indexed(&mut h);
    for name in ["a.txt", "b.txt"] {
        label(&h, side(&h), name);
    }
    run(&mut h, CommandId::SAVE_WORKSPACE_AS);
    label(
        &h,
        h.app.last_layout.status_bar_rect.unwrap(),
        "Saved workspace: workspace.code-workspace",
    );
    run(&mut h, CommandId::OPEN_WORKSPACE_CONFIG_FILE);
    let path = copied_path(&mut h, "workspace.code-workspace");
    assert_eq!(path.parent(), Some(f.0.as_path()));
    assert_ne!(path.parent(), Some(home.as_path()));
}
#[test]
#[ignore = "explicit difference suite"]
fn trailing_separator_variants_open_the_same_project_path() {
    let f = make();
    for arg in ["project", "project/", "project/."] {
        let mut h = window(&f, "a");
        rows(&h, &["a", "a.txt"]);
        h.app
            .open_cli_targets(&[f.0.join(arg).into_os_string()], None);
        wait_for(&mut h, |app| {
            app.workspace_index
                .as_ref()
                .is_some_and(|i| i.file_count() > 0)
        });
        frame(&mut h);
        rows(&h, &["project", "project.txt"]);
        let entry = label(&h, side(&h), "project.txt");
        click(&mut h, entry);
        let path = copied_path(&mut h, "project.txt");
        let actual = path.to_string_lossy().replace('\\', "/");
        let expected =
            f.0.join("project/project.txt")
                .to_string_lossy()
                .replace('\\', "/");
        assert!(
            actual == expected,
            "[RK-9708] opening project, project/ and project/. should expose the same normalized folder in Copy Path"
        );
    }
}
fn close_with_destination(f: &Fixture, hard_link: bool, unsaved: bool) -> Desktop {
    fs::write(
        f.0.join("User/settings.json"),
        r#"{"window.dialogStyle":"custom","workbench.editor.closeEmptyGroups":false}"#,
    )
    .unwrap();
    let name = if hard_link {
        "original.txt"
    } else {
        "existing.txt"
    };
    let original = f.0.join("a").join(name);
    fs::write(&original, "old").unwrap();
    let chosen = if hard_link {
        let alias = f.0.join("a/alias.txt");
        fs::hard_link(&original, &alias).unwrap();
        alias
    } else {
        original.clone()
    };
    let mut h = window(f, "a");
    assert!(h.app.open_file(Path::new(name), false));
    frame(&mut h);
    if unsaved {
        shortcut(&mut h, "cmd-a");
        h.type_text("unsaved target");
        frame(&mut h);
        assert!(dirty(&h));
    }
    assert_eq!(
        copy(&mut h).as_deref(),
        Some(if unsaved { "unsaved target" } else { "old" })
    );
    let group = h
        .app
        .editor_groups
        .split_active(rscode_workbench::SplitAxis::Horizontal);
    // Supply the chosen destination through an associated, unsaved buffer.
    let draft = h.app.open_memory_buffer(chosen.clone(), "", false);
    frame(&mut h);
    h.type_text("draft");
    frame(&mut h);
    assert_eq!(copy(&mut h).as_deref(), Some("draft"));
    assert_eq!(
        h.app.buffer_text_and_dirty(draft),
        Some(("draft".into(), true))
    );
    assert_eq!(fs::read_to_string(&original).unwrap(), "old");
    h.app.request_close_editor_group(group);
    frame(&mut h);
    assert_eq!(
        h.app.pending_close_group.as_ref().unwrap().dirty_paths,
        [chosen]
    );
    h.click(Role::Label, "Save All & Close");
    frame(&mut h);
    h
}
fn draft_remains(h: &mut Desktop, f: &Fixture, name: &str) -> bool {
    let editor = h.app.last_layout.editor_rect;
    visible(h, editor, name)
        && dirty(h)
        && copy(h).as_deref() == Some("draft")
        && fs::read_to_string(f.0.join("a").join(name)).unwrap() == "old"
}
#[test]
#[ignore = "explicit difference suite"]
fn closing_a_draft_onto_a_dirty_hard_link_preserves_the_draft() {
    let f = make();
    let mut h = close_with_destination(&f, true, true);
    assert!(
        visible(&h, h.app.last_layout.editor_rect, "alias.txt")
            && draft_remains(&mut h, &f, "original.txt"),
        "[RK-9705] saving and closing a draft onto a dirty hard-link alias should keep the draft visible and unsaved"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn closing_a_draft_onto_a_clean_open_file_preserves_the_draft() {
    let f = make();
    let mut h = close_with_destination(&f, false, false);
    assert!(
        draft_remains(&mut h, &f, "existing.txt"),
        "[RK-9706] a clean destination open in another group must not consume the closing draft"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn closing_a_draft_onto_a_dirty_open_file_preserves_the_draft() {
    let f = make();
    let mut h = close_with_destination(&f, false, true);
    assert!(
        draft_remains(&mut h, &f, "existing.txt"),
        "[RK-9707] a dirty destination open in another group must not consume the closing draft or overwrite the saved file"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn saving_an_associated_draft_must_ask_before_overwriting_a_read_only_file() {
    let f = make();
    fs::write(
        f.0.join("User/settings.json"),
        r#"{"window.dialogStyle":"custom"}"#,
    )
    .unwrap();
    let target = f.0.join("a/file.txt");
    let mut h = window(&f, "a");
    h.app.open_memory_buffer(target.clone(), "", false);
    frame(&mut h);
    h.type_text("draft");
    frame(&mut h);
    assert!(dirty(&h));
    label(&h, h.app.last_layout.editor_rect, "file.txt");
    fs::write(&target, "old").unwrap();
    let original = fs::metadata(&target).unwrap().permissions();
    let mut protected = original.clone();
    protected.set_readonly(true);
    fs::set_permissions(&target, protected).unwrap();
    run(&mut h, CommandId::SAVE);
    fs::set_permissions(&target, original).unwrap();
    let prompt = "'file.txt' is marked as read-only. Do you want to save anyway?";
    assert!(
        h.find(Role::Label, prompt).is_some() && fs::read_to_string(&target).unwrap() == "old",
        "[RK-9709] saving an associated draft over a read-only file should first ask for confirmation in the custom dialog"
    );
}
