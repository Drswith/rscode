//! Exercise the GlobalActivity gear through real pointer input.
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{QuickInputMode, ShellMode, WorkbenchApp};

fn open(h: &mut Harness<WorkbenchApp>) {
    h.settle();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w * 0.5, bar.y + bar.h - 24.));
    h.settle();
    assert!(h.find(Role::Label, "Profiles").is_some());
}

fn desktop() -> Harness<WorkbenchApp> {
    let mut h = Harness::with(
        Setup::new().size(1280, 800).motion(false),
        WorkbenchApp::new(Vec::new()),
    );
    open(&mut h);
    h
}

#[test]
fn density_choices_apply_both_ways() {
    let mut h = desktop();
    h.click(Role::Label, "Layout Density");
    h.settle();
    h.click(Role::Label, "Compact");
    assert_eq!(h.app.shell_metrics().mode, ShellMode::ModernCompact);
    open(&mut h);
    h.click(Role::Label, "Layout Density");
    h.settle();
    h.click(Role::Label, "Default");
    assert_eq!(h.app.shell_metrics().mode, ShellMode::ModernDefault);
}

#[test]
fn snippet_import_does_not_select_other_settings() {
    let mut h = desktop();
    h.click(Role::Label, "Snippets");
    h.settle();
    h.click(Role::Label, "Import Snippets...");
    assert_eq!(h.app.quick_input_mode, QuickInputMode::SettingsImport);
    let selection = h.app.settings_import.selection;
    assert!(selection.snippets);
    assert!(
        !selection.keybindings
            && !selection.settings
            && !selection.extensions
            && !selection.recents_and_layout
    );
}

#[test]
fn tasks_without_a_workspace_opens_task_commands() {
    let mut h = desktop();
    h.click(Role::Label, "Tasks");
    assert_eq!(h.app.quick_input_mode, QuickInputMode::Commands);
    assert_eq!(h.app.quick_input_query, ">task");
    assert!(!h.app.quick_input_items().is_empty());
}

#[test]
fn tasks_targets_an_indexed_workspace_configuration() {
    let mut h = desktop();
    h.app.workspace_index = Some(rscode_workspace::WorkspaceIndex::from_relative_paths(
        "workspace".into(),
        vec![".vscode/tasks.json".into(), "other.json".into()],
    ));
    h.click(Role::Label, "Tasks");
    assert_eq!(h.app.quick_input_mode, QuickInputMode::Files);
    assert_eq!(h.app.quick_input_query, ".vscode/tasks.json");
    let items = h.app.quick_input_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "tasks.json");
}
