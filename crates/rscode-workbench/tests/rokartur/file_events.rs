//! File drops, external writes, file placeholders and workspace scopes at edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
use super::{
    Desktop, Key, Path, PathBuf, Project, fs, names, run,
    support::{center, label, shortcut},
    tab, type_text,
};
use cpui_test::Role;
use rscode_workbench::QuickInputMode;
use serde_json::json;

fn deliver(h: &mut Desktop, at: (f32, f32), file: PathBuf) {
    h.ctx.input.file_hover = true;
    h.move_to(at);
    h.ctx.input.file_hover = false;
    h.ctx.input.dropped = vec![file];
    h.frame();
    h.settle();
}

fn on_folder(h: &mut Desktop, source: PathBuf) {
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let row = label(h, area, "sub");
    deliver(h, center(row), source);
}

#[test]
#[ignore = "explicit difference suite"]
fn finder_drop_copies_and_opens() {
    let p = Project::new("a");
    fs::create_dir(p.path("folder/sub")).unwrap();
    let file = p.path("dropped.txt");
    fs::write(&file, "dropped").unwrap();
    let mut h = p.window();
    on_folder(&mut h, file.clone());
    let src = fs::read_to_string(file).ok();
    let dest = fs::read_to_string(p.path("folder/sub/dropped.txt")).ok();
    let active = tab(&h)
        .map(|t| t.rel_path.ends_with("sub/dropped.txt"))
        .unwrap_or(false);
    assert!(
        dest.as_deref() == Some("dropped") && dest == src && active,
        "[RK-6300] Finder drop into sub: original={src:?}, copy={dest:?}, active={active}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn finder_add_folder_in_open_workspace() {
    let p = Project::new("a");
    let file = p.path("project.code-workspace");
    fs::create_dir(p.path("a")).unwrap();
    fs::create_dir(p.path("dropped")).unwrap();
    fs::write(&file, r#"{"folders":[{"path":"a"}]}"#).unwrap();
    let mut h = p.window();
    h.app.open_workspace_file(&file).unwrap();
    h.settle();
    assert_eq!(names(&h), ["a"]);
    let area = h.app.last_layout.side_bar_rect.unwrap();
    deliver(&mut h, (area.x + 100., area.y + 250.), p.path("dropped"));
    let roots = names(&h);
    assert!(
        roots == ["a", "dropped"],
        "[RK-6302] roots after drop on Explorer blank space: {roots:?}"
    );
    assert!(h.app.notifications.items.is_empty());
}

#[test]
#[ignore = "explicit difference suite"]
fn folder_drop_in_text_replaces_root() {
    let p = Project::new("a");
    fs::create_dir(p.path("project")).unwrap();
    let mut h = p.opened();
    let target = center(h.app.last_layout.editor_rect);
    deliver(&mut h, target, p.path("project"));
    let roots = names(&h);
    assert!(
        roots == ["project"],
        "[RK-6303] workbench after folder dropped on text: {roots:?}"
    );
}

fn label_visible(h: &Desktop, fragment: &str) -> bool {
    h.all(Role::Label)
        .iter()
        .any(|label| label.name().is_some_and(|name| name.contains(fragment)))
}

#[test]
#[ignore = "explicit difference suite"]
fn binary_editor_uses_open_anyway() {
    let p = Project::new("a");
    fs::write(p.path("folder/a.bin"), [0x89, 0, 1, 2, 0, 0, b'\n', b'x']).unwrap();
    let mut h = p.window();
    let opened = h.app.open_file(Path::new("a.bin"), true);
    h.settle();
    let lines = h.app.active_buffer_entry().map(|e| e.buffer.line_count());
    let action = label_visible(&h, "Open Anyway");
    assert!(
        opened && action && lines == Some(1),
        "[RK-6305] binary 8-byte file: opened={opened}, lines={lines:?}, Open Anyway={action}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn missing_editor_offers_create_file() {
    let p = Project::new("a");
    let mut h = p.window();
    let opened = h.app.open_file(Path::new("missing.txt"), true);
    h.settle();
    let action = label_visible(&h, "Create File");
    assert!(
        opened && action,
        "[RK-6306] missing file: opened={opened}, Create File={action}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn over_limit_editor_asks_first() {
    let p = Project::new("a");
    fs::write(p.path("folder/large.txt"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
    let mut h = p.window();
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.editorLargeFileConfirmation":1}"#), None)
        .unwrap();
    let opened = h.app.open_file(Path::new("large.txt"), true);
    h.settle();
    let action = label_visible(&h, "Open Anyway");
    assert!(
        opened && action,
        "[RK-6307] file 1 byte over confirmation limit: opened={opened}, Open Anyway={action}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn move_deleted_file_preserves_picked_language() {
    let p = Project::new("a");
    fs::write(p.path("folder/other.txt"), "other").unwrap();
    let mut h = p.window();
    assert!(h.app.open_file(Path::new("other.txt"), false));
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    h.app
        .open_quick_input(QuickInputMode::LanguagePicker, "Rust".into());
    h.settle();
    assert_eq!(h.app.quick_input_items()[0].label, "Rust");
    h.key(Key::Enter);
    h.settle();
    let lang = |h: &Desktop| h.app.active_buffer_entry().unwrap().language.vscode_id();
    assert_eq!(lang(&h), "rust");
    let id = h.app.active_buffer_id();
    fs::remove_file(p.file()).unwrap();
    h.app.reconcile_external_disk_path(Path::new("a.txt"));
    run(&mut h, "workbench.action.moveEditorToRightGroup");
    let actual = (
        h.app.editor_groups.leaf_count(),
        h.app.active_buffer_id() == id,
        lang(&h),
        label_visible(&h, "deleted"),
    );
    assert!(
        actual == (2, true, "rust", true),
        "[RK-6310] moved model (groups, identity, language, deleted marker): {actual:?}"
    );
}

fn default_lang(h: &mut Desktop, setting: &str, expected: &str, code: &str) {
    let settings = json!({"files.defaultLanguage":setting}).to_string();
    h.app.apply_settings_jsonc(Some(&settings), None).unwrap();
    let previous = h.app.active_buffer_id();
    run(h, "workbench.action.files.newUntitledFile");
    let created = h
        .app
        .active_buffer_id()
        .is_some_and(|id| Some(id) != previous);
    let language = h
        .app
        .active_buffer_entry()
        .map(|entry| entry.language.vscode_id());
    assert!(
        created && language == Some(expected),
        "[{code}] files.defaultLanguage={setting}, new model={created}, language={language:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn configured_default_language_of_new_file() {
    let p = Project::new("one");
    default_lang(&mut p.window(), "javascript", "javascript", "RK-6311");
}
#[test]
#[ignore = "explicit difference suite"]
fn inherited_default_language_of_new_file() {
    let p = Project::new("one");
    fs::write(p.path("folder/one.ts"), "let x=1").unwrap();
    let mut h = p.window();
    assert!(h.app.open_file(Path::new("one.ts"), false));
    assert_eq!(
        h.app.active_buffer_entry().unwrap().language.vscode_id(),
        "typescript"
    );
    default_lang(&mut h, "${activeEditorLanguage}", "typescript", "RK-6312");
}

#[test]
#[ignore = "explicit difference suite"]
fn untitled_value_renames_tab() {
    let p = Project::new("a");
    let mut h = p.window();
    run(&mut h, "workbench.action.files.newUntitledFile");
    for (text, name) in [
        ("foo", "foo"),
        ("bar", "bar"),
        ("", "Untitled-1"),
        ("        ", "Untitled-1"),
        ("([]}", "Untitled-1"),
        ("([]}hello   ", "([]}hello"),
        (
            "12345678901234567890123456789012345678901234567890",
            "1234567890123456789012345678901234567890",
        ),
        (
            "123456789012345678901234567890123456789🌞",
            "123456789012345678901234567890123456789",
        ),
        ("hello\u{202e}world", "helloworld"),
    ] {
        shortcut(&mut h, "ctrl-a");
        if text.is_empty() {
            h.key(Key::Backspace);
            h.settle();
        } else {
            type_text(&mut h, text);
        }
        let title = tab(&h).map(|tab| tab.title.as_str());
        assert!(
            title == Some(name),
            "[RK-6313] title after setting first line to {text:?}: {title:?}"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn recent_keyboard_cycles_files() {
    let p = Project::new("one");
    let mut h = p.window();
    for file in ["one.txt", "two.txt", "three.txt"] {
        fs::write(p.path(&format!("folder/{file}")), file).unwrap();
        assert!(h.app.open_file(Path::new(file), false));
    }
    let invoke = |h: &mut Desktop, key| {
        shortcut(h, key);
        h.app.quick_input_open.then_some(h.app.quick_input_selected)
    };
    let first = invoke(&mut h, "ctrl-r");
    let second = invoke(&mut h, "ctrl-r");
    let back = invoke(&mut h, "ctrl-shift-r");
    assert!(
        first.is_some() && second.is_some() && first != second && back == first,
        "[RK-6315] Ctrl+R Ctrl+R Ctrl+Shift+R recent selection: {first:?}, {second:?}, {back:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn remove_folder_uses_focused_root() {
    let p = Project::new("one");
    let mut h = p.window();
    fs::create_dir(p.path("other")).unwrap();
    h.app.add_root_folder(p.path("other"), None);
    h.settle();
    assert_eq!(names(&h), ["folder", "other"]);
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let displayed = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name().is_some_and(|n| n.eq_ignore_ascii_case("folder"))
                && area.contains(e.center().0, e.center().1)
        })
        .expect("root row")
        .center();
    h.click_at(displayed);
    h.settle();
    run(&mut h, "workbench.action.removeRootFolder");
    let roots = names(&h);
    assert!(
        roots == ["other"],
        "[RK-6316] after removing focused folder: {roots:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn remove_folder_does_not_consume_editor() {
    let p = Project::new("one");
    let mut h = p.window();
    fs::create_dir_all(p.path("other/sub")).unwrap();
    fs::write(p.path("other/sub/marker.json"), "{}").unwrap();
    let id = h.app.add_root_folder(p.path("other"), None);
    assert!(
        h.app
            .open_file_in_root(id, Path::new("sub/marker.json"), false)
    );
    h.settle();
    assert_eq!(names(&h), ["folder", "other"]);
    assert!(tab(&h).unwrap().rel_path.ends_with("sub/marker.json"));
    run(&mut h, "workbench.action.removeRootFolder");
    let roots = names(&h);
    assert!(
        roots == ["folder", "other"],
        "[RK-6317] Remove Root from file editor changed roots: {roots:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn task_configuration_with_user_tasks_alone() {
    let p = Project::new("one");
    fs::write(
        p.path("user/User/tasks.json"),
        r#"{"version":"2.0.0","tasks":[{"label":"u","type":"shell","command":"echo u"}]}"#,
    )
    .unwrap();
    let mut h = p.window();
    run(&mut h, "workbench.action.tasks.configureTaskRunner");
    let options = if h.app.quick_input_open {
        h.app
            .quick_input_items()
            .into_iter()
            .map(|t| t.label)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    assert!(
        options == ["u", "Create tasks.json file from template"],
        "[RK-6321] configure tasks with only user task u: {options:?}"
    );
}

#[test]
fn external_folder_drop_with_new_window_enabled() {
    let p = Project::new("a");
    fs::create_dir(p.path("project")).unwrap();
    let mut h = p.opened();
    h.app
        .apply_settings_jsonc(Some(r#"{"window.openFoldersInNewWindow":"on"}"#), None)
        .unwrap();
    let target = center(h.app.last_layout.editor_rect);
    deliver(&mut h, target, p.path("project"));
    assert_eq!(names(&h), ["folder"]);
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
    assert_eq!(tab(&h).unwrap().rel_path, Path::new("a.txt"));
}

#[test]
#[ignore = "explicit difference suite"]
fn reveal_centers_under_six_sticky_ancestors() {
    let p = Project::new("a");
    let deep = Path::new("sub/d1/d2/d3/d4/d5");
    let dir = p.path("folder").join(deep);
    fs::create_dir_all(&dir).unwrap();
    for folder in dir.ancestors().skip(1).take(5) {
        fs::write(folder.join("x.txt"), "").unwrap();
    }
    for i in 0..150 {
        fs::write(dir.join(format!("f{i:03}.txt")), "").unwrap();
    }
    let mut h = p.window();
    h.resize(1024., 400.);
    let mut expanded: Vec<PathBuf> = deep
        .ancestors()
        .filter(|f| !f.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    expanded.reverse();
    h.app
        .workspace_index
        .as_mut()
        .unwrap()
        .set_expanded_paths(expanded);
    assert!(h.app.open_file(&deep.join("f000.txt"), true));
    h.settle();
    h.app.explorer_panes.ux.scroll_y = 105. * 22.;
    h.settle();
    let rows = &h.app.explorer_panes;
    let idx = rows
        .visible_ordinal(rscode_workbench::ExplorerPaneId::Folders, true, true)
        .unwrap();
    let area = rows.stack.body_rects[idx];
    let pos = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some("f100.txt") && area.contains(e.center().0, e.center().1))
            .map(|e| (e.center().1 - area.y).round() as i32)
    };
    let before = pos(&h);
    assert!(h.app.open_file(&deep.join("f100.txt"), true));
    h.settle();
    let after = pos(&h);
    let expected = ((area.h + 6. * 22.) / 2.).round() as i32;
    assert!(
        after == Some(expected),
        "[RK-6322] f100 center below sticky ancestors: before={before:?}, after={after:?}, expected={expected}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn failed_inline_create_offers_retry() {
    let p = Project::new("a");
    let mut h = p.window();
    run(&mut h, "explorer.newFile");
    let base = &h.app.explorer_inline.as_ref().unwrap().base_dir;
    let dest = p.path("folder").join(base).join("c.txt");
    // Force the exclusive create to fail after the input has opened.
    fs::write(&dest, "occupied").unwrap();
    type_text(&mut h, "c.txt");
    h.key(Key::Enter);
    h.settle();
    assert_eq!(fs::read_to_string(dest).unwrap(), "occupied");
    assert!(
        h.app
            .last_settings_error
            .as_ref()
            .is_some_and(|e| e.contains("c.txt"))
            || !h.app.notifications.items.is_empty()
    );
    let retry = h
        .app
        .notifications
        .items
        .iter()
        .any(|n| n.actions.iter().any(|a| a.label == "Retry"));
    assert!(
        retry,
        "[RK-6324] failed create at an occupied path offers no Retry action"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn new_file_opens_beside_active_document() {
    let p = Project::new("a");
    fs::create_dir(p.path("folder/sub")).unwrap();
    let mut h = p.opened();
    run(&mut h, "workbench.action.files.newFile");
    let input = h.app.explorer_inline.is_some() || h.app.quick_input_open;
    if input {
        type_text(&mut h, "sub/new.md");
        h.key(Key::Enter);
        h.settle();
    }
    let content = fs::read_to_string(p.path("folder/sub/new.md")).ok();
    let pinned = tab(&h).is_some_and(|t| !t.is_preview && t.rel_path.ends_with("sub/new.md"));
    assert!(
        pinned && content.as_deref() == Some(""),
        "[RK-6325] New File: picker={input}, created={}, pinned={pinned}",
        content.is_some()
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn recent_item_icon_resolves_the_file() {
    let p = Project::new("a");
    fs::create_dir(p.path("folder/app")).unwrap();
    fs::write(p.path("folder/app/main.rs"), "fn main() {}").unwrap();
    let mut h = p.window();
    assert!(h.app.open_file(Path::new("app/main.rs"), false));
    h.settle();
    run(&mut h, "workbench.action.openRecent");
    let icon = h.app.quick_input_open
        && h.app.quick_input_items().iter().any(|i| {
            i.file_icon
                .as_ref()
                .is_some_and(|(f, _)| f.ends_with("app/main.rs"))
        });
    assert!(
        icon,
        "[RK-6326] Open Recent has no file icon for app/main.rs"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn recent_item_label_has_name_and_parent() {
    let p = Project::new("a");
    fs::create_dir_all(p.path("folder/home/u")).unwrap();
    fs::write(p.path("folder/home/u/project"), "text").unwrap();
    let mut h = p.window();
    assert!(h.app.open_file(Path::new("home/u/project"), false));
    h.settle();
    run(&mut h, "workbench.action.openRecent");
    let found = h.app.quick_input_open
        && h.app
            .quick_input_items()
            .iter()
            .any(|i| i.label == "project" && Path::new(&i.detail).ends_with("home/u"));
    assert!(
        found,
        "[RK-6327] recent picker did not split home/u/project into name and parent"
    );
}
