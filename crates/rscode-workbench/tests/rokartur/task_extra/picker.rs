use super::{Desktop, Value, finish, isolated, json, task, tasks, workspace};
use cpui::Key;
use cpui_test::Role;
use rscode_workspace::CommandId;
use std::path::Path;

fn visible(h: &Desktop, text: &str) -> bool {
    [Role::TextInput, Role::Label]
        .into_iter()
        .any(|role| h.find(role, text).is_some())
}

fn select(h: &mut Desktop) {
    h.app.execute_command(CommandId::RUN_TASK);
    let revision = h.app.tasks_ui().revision;
    super::wait_for(h, |a| a.tasks_ui().revision != revision);
    assert!(h.app.quick_input_open);
    h.type_text("gulp: hello");
    h.settle();
    let items = h.app.quick_input_items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "gulp: hello");
    h.key(Key::Enter);
    h.settle();
}
fn gulp() -> Value {
    let mut t = task("gulp: hello", "ok");
    t["type"] = json!("gulp");
    t
}
fn run_without_prompt(root: &Path, item: Value) {
    let folder = root.join("folder");
    tasks(&folder, &[task("unrelated", "other"), item]);
    let mut h = workspace(root, &["folder"]);
    select(&mut h);
    assert!(!h.app.quick_input_open);
    finish(&mut h, &folder, "ok");
    assert_eq!(
        h.app.tasks_ui().active_label.as_deref(),
        Some("gulp: hello")
    );
    assert!(!h.app.quick_input_open);
}
#[test]
fn task_explicit_empty_matcher_runs_selected_label() {
    isolated(|root| run_without_prompt(root, gulp()));
}
#[test]
fn task_existing_matcher_does_not_prompt_again() {
    isolated(|root| {
        let mut t = gulp();
        t["problemMatcher"] = json!(["$go"]);
        run_without_prompt(root, t);
    });
}
#[test]
fn task_test_group_does_not_prompt_for_matcher() {
    isolated(|root| {
        let mut t = gulp();
        t.as_object_mut().unwrap().remove("problemMatcher");
        t["group"] = json!("test");
        run_without_prompt(root, t);
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn task_missing_matcher_offers_gulp_specific_choices() {
    isolated(|root| {
        let folder = root.join("folder");
        let mut t = gulp();
        t.as_object_mut().unwrap().remove("problemMatcher");
        tasks(&folder, &[t]);
        let mut h = workspace(root, &["folder"]);
        select(&mut h);
        if !h.app.quick_input_open {
            finish(&mut h, &folder, "ok");
            panic!("[RK-7131] selected gulp task ran without a problem matcher prompt");
        }
        let labels: Vec<_> = h
            .app
            .quick_input_items()
            .into_iter()
            .map(|i| i.label)
            .collect();
        assert_eq!(labels[2], "Never scan the task output for gulp tasks");
        assert_eq!(labels[4], "ESLint compact problems");
        assert!(!labels.iter().any(|l| l == "Less problems"));
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn task_external_console_prompts_for_workspace_without_launching() {
    isolated(|root| {
        let mut h = workspace(root, &["one", "two"]);
        // Only check the pre-launch folder chooser. Never accept a selection.
        let missing = root.join("intentionally-absent");
        assert!(!missing.exists());
        let settings = json!({
            "terminal.external.osxExec":missing,
            "terminal.external.linuxExec":missing,
            "terminal.external.windowsExec":missing
        });
        h.app
            .apply_settings_jsonc(Some(&settings.to_string()), None)
            .unwrap();
        let previous = h.app.terminals().len();
        assert!(!h.app.quick_input_open);
        h.app
            .execute_command(CommandId("workbench.action.terminal.openNativeConsole"));
        h.settle();
        assert!(
            h.app.quick_input_open,
            "[RK-7133] Open Native Console did not ask for a workspace folder in a two-root workspace"
        );
        assert!(visible(&h, "Select workspace folder"));
        let items = h.app.quick_input_items();
        let actual: Vec<_> = items
            .iter()
            .map(|i| (i.label.as_str(), i.detail.as_str()))
            .collect();
        assert_eq!(actual, [("one", "one"), ("two", "two")]);
        h.key(Key::Down);
        h.key(Key::Escape);
        h.settle();
        assert!(!h.app.quick_input_open);
        assert_eq!(h.app.terminals().len(), previous);
    });
}
