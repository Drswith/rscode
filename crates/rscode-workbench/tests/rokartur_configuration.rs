//! Workbench configuration and dispatch contracts from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.

#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::{fs, path::Path};
use support::{desktop, workspace};

fn empty() -> WorkbenchApp {
    WorkbenchApp::with_platform(Vec::new(), Platform::MacOs)
}

#[test]
#[ignore = "explicit difference suite"]
fn no_folder_gitignore_warns() {
    let mut h = desktop(empty());
    h.app.execute_command(CommandId("gitignore.addgitignore"));
    h.settle();
    let warnings: Vec<_> = h
        .app
        .notifications
        .items
        .iter()
        .map(|i| i.message.as_str())
        .collect();
    assert!(
        !h.app.quick_input_open && warnings == ["No workspace/directory open"],
        "[RK-5407] gitignore with no folder: {warnings:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn project_gitignore_offers_rust_template() {
    let (tmp, mut h) = workspace();
    let file = tmp.0.join(".gitignore");
    fs::write(&file, "mine\n").unwrap();
    h.app.execute_command(CommandId("gitignore.addgitignore"));
    h.settle();
    let has_rust =
        h.app.quick_input_open && h.app.quick_input_items().iter().any(|v| v.label == "Rust");
    assert!(
        has_rust,
        "[RK-5408] no Rust template in Add Gitignore picker"
    );
    h.key(cpui::Key::Escape);
    h.settle();
    assert_eq!(fs::read_to_string(file).unwrap(), "mine\n");
}

#[test]
#[ignore = "explicit difference suite"]
fn built_in_new_file_creates_untitled() {
    let (_tmp, mut h) = workspace();
    h.app
        .execute_command(CommandId("welcome.showNewFileEntries"));
    h.settle();
    let path = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| &t.rel_path);
    assert!(
        path.is_some_and(|p| p.to_string_lossy().contains("Untitled")) && !h.app.quick_input_open,
        "[RK-5409] expected untitled editor, got {path:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn display_language_picker_current_english() {
    let mut app = empty();
    app.open_configure_locale_picker();
    let items = app.quick_input_items();
    let first = &items[0];
    assert_eq!(first.group, Some("Installed"));
    assert!(
        first.detail == "(en) (Current)",
        "[RK-5410] active language: {:?}, {:?}",
        first.label,
        first.detail
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn simple_file_dialog_shows_hidden_and_subdirectories() {
    let (tmp, mut h) = workspace();
    fs::write(tmp.0.join(".hidden"), "").unwrap();
    h.app
        .apply_settings_jsonc(Some(r#"{"files.simpleDialog.enable":true}"#), None)
        .unwrap();
    h.app
        .execute_command(CommandId("workbench.action.files.openFile"));
    h.settle();
    let names: Vec<_> = if h.app.quick_input_open {
        h.app
            .quick_input_items()
            .into_iter()
            .map(|v| v.label)
            .collect()
    } else {
        vec![]
    };
    assert!(
        names == ["..", "sub", ".hidden", "a.txt"],
        "[RK-5412] simple file dialog: {names:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn dirty_file_prompt_names_the_target() {
    let (_tmp, mut h) = workspace();
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    h.type_text("x");
    h.settle();
    let id = h.app.active_buffer_id().unwrap();
    assert!(h.app.buffer_text_and_dirty(id).unwrap().1);
    h.app
        .execute_command(CommandId("workbench.action.closeActiveEditor"));
    h.settle();
    let message = "Do you want to save the changes you made to a.txt?";
    let named = h
        .all(cpui_test::Role::Label)
        .into_iter()
        .any(|v| v.name() == Some(message));
    assert!(
        named,
        "[RK-5413] no save confirmation naming a.txt, pending={}",
        h.app.pending_close_group.is_some()
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn palette_lists_import_and_default_profile() {
    use rscode_workbench::QuickInputAction;
    let (_tmp, mut h) = workspace();
    support::shortcut(&mut h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    let commands: Vec<_> = h
        .app
        .quick_input_items()
        .into_iter()
        .filter_map(|i| match i.action {
            QuickInputAction::RunCommand(cmd) => Some(cmd.0),
            _ => None,
        })
        .collect();
    assert!(!commands.is_empty());
    let has_import = commands.contains(&"workbench.action.importSettings");
    let has_default = commands.contains(&"workbench.action.openProfile.Default");
    assert!(
        has_import && has_default,
        "[RK-5414] startup palette importSettings={has_import}, openProfile.Default={has_default}"
    );
}
