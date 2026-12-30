//! Exercise the GlobalActivity gear through real pointer input.
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::vsc_ui::floating_menu::{
    SUBMENU_HOVER_DELAY, active_menu_rect, active_submenu_rect,
};
use rscode_workbench::{QuickInputMode, ShellMode, WorkbenchApp};
use rscode_workspace::import::ImportSelection;

#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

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
fn themes_flyout_closes_while_crossing_tasks_settings_and_profiles() {
    let mut h = desktop();
    // GlobalActivity has ten rows and two separator groups in Modern UI.
    assert_eq!(active_menu_rect().unwrap().h, 272.);
    for (label, open) in [
        ("Themes", true),
        ("Tasks", true),
        ("Settings", true),
        ("Profiles", false),
    ] {
        h.move_to(h.find(Role::Label, label).unwrap().center());
        h.advance(std::time::Duration::from_millis(310));
        h.frame();
        assert_eq!(active_submenu_rect().is_some(), open, "{label}");
    }
    assert!(active_menu_rect().is_some());
}

#[test]
fn single_profile_opens_actions_only_on_click_and_can_start_import() {
    let mut h = desktop();
    h.move_to(h.find(Role::Label, "Profiles").unwrap().center());
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    assert!(active_submenu_rect().is_none());
    assert!(!h.app.quick_input_open);
    h.click(Role::Label, "Profiles");
    h.settle();
    assert!(active_menu_rect().is_none());
    assert_eq!(h.app.quick_input_mode, QuickInputMode::Profiles);
    assert!(h.find(Role::Label, "Default (Current Profile)").is_some());
    h.click(Role::Label, "Import from VS Code, Cursor or VSCodium…");
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::SettingsImport);
    assert_eq!(h.app.settings_import.selection, ImportSelection::all());
}

#[test]
fn profile_picker_reopens_after_escape_and_opens_user_settings() {
    let dir = support::fixture();
    let settings = dir.0.join("settings.json");
    std::fs::write(&settings, "{}").unwrap();
    let mut h = support::desktop(WorkbenchApp::with_settings_path(
        Vec::new(),
        settings.clone(),
    ));
    open(&mut h);
    h.click(Role::Label, "Profiles");
    h.settle();
    h.key(cpui::Key::Escape);
    assert!(!h.app.quick_input_open);
    open(&mut h);
    h.click(Role::Label, "Profiles");
    h.settle();
    h.type_text("json");
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::Profiles);
    assert_eq!(h.app.quick_input_items().len(), 1);
    h.key(cpui::Key::Enter);
    assert!(!h.app.quick_input_open);
    support::wait_for(&mut h, |app| {
        app.active_buffer_entry()
            .is_some_and(|entry| entry.buffer.path() == Some(&settings))
    });
}

#[test]
fn disabled_row_keeps_the_existing_flyout_during_the_focus_out_delay() {
    let mut h = desktop();
    let x = active_menu_rect().unwrap().x + 140.;
    for label in ["Layout Density", "Backup and Sync Settings...", "Snippets"] {
        let (_, y) = h.find(Role::Label, label).unwrap().center();
        h.move_to((x, y));
        h.advance(std::time::Duration::from_millis(310));
        h.frame();
        assert!(active_submenu_rect().is_some(), "{label}");
    }
    h.advance(std::time::Duration::from_millis(130));
    h.frame();
    assert!(active_submenu_rect().is_none());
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
    h.move_to(h.find(Role::Label, "Snippets").unwrap().center());
    h.advance(SUBMENU_HOVER_DELAY);
    h.frame();
    assert!(active_submenu_rect().is_none());
    assert!(!h.app.quick_input_open);
    h.click(Role::Label, "Snippets");
    h.settle();
    assert!(active_menu_rect().is_none());
    assert_eq!(h.app.quick_input_mode, QuickInputMode::Snippets);
    assert!(h.find(Role::Label, "Find Snippet Extensions...").is_some());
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
fn snippets_filter_stays_in_the_picker_until_cancelled() {
    let mut h = desktop();
    h.click(Role::Label, "Snippets");
    h.settle();
    h.type_text("extensions");
    h.settle();
    let items = h.app.quick_input_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "Find Snippet Extensions...");
    h.key(cpui::Key::Escape);
    assert!(!h.app.quick_input_open);
    assert!(active_menu_rect().is_none());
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
