use super::*;

const TASKS: &str = r#"{"version":"2.0.0","tasks":[{"label":"lint","type":"shell","command":"echo lint"},{"label":"test","type":"shell","command":"echo test"}]}"#;

#[test]
#[ignore = "explicit difference suite"]
fn quick_task_template_picker_for_empty_profile() {
    let tmp = project(&[]);
    fs::create_dir_all(tmp.0.join("User")).unwrap();
    fs::write(
        tmp.0.join("User/settings.json"),
        r#"{"editor.insertSpaces":true,"editor.tabSize":4}"#,
    )
    .unwrap();
    let mut h = desktop(app(&tmp));
    run(&mut h, "workbench.action.tasks.openUserTasks");
    assert!(
        h.app.quick_input_open && visible(&h, "Select a Task Template"),
        "[RK-1420] missing Select a Task Template for empty user tasks"
    );
}

fn task_picker(tmp: &Fixture) -> Desktop {
    let mut h = desktop(app(tmp));
    h.app.open_task_picker();
    let revision = h.app.tasks_ui().revision;
    wait_for(&mut h, |a| a.tasks_ui().revision != revision);
    assert_eq!(h.app.quick_input_mode, QuickInputMode::TaskPicker);
    h
}

#[test]
fn quick_user_and_folder_tasks_listed_together() {
    let tmp = project(&[(
        ".vscode/tasks.json",
        r#"{"version":"2.0.0","tasks":[{"label":"lint","type":"shell","command":"echo lint"}]}"#,
    )]);
    fs::create_dir_all(tmp.0.join("User")).unwrap();
    fs::write(tmp.0.join("User/tasks.json"),r#"{"version":"2.0.0","tasks":[{"label":"hello","type":"shell","command":"echo ${workspaceFolder}","problemMatcher":[]}]}"#).unwrap();
    let h = task_picker(&tmp);
    let rows = labels(&h);
    assert!(
        rows == ["lint", "hello"],
        "[RK-1421] expected folder lint and profile hello, got {rows:?}"
    );
    assert_eq!(h.app.quick_input_items()[1].detail, "User");
}

#[test]
fn quick_configured_tasks_listed_in_order() {
    let tmp = project(&[(".vscode/tasks.json", TASKS)]);
    let h = task_picker(&tmp);
    assert_eq!(labels(&h), ["lint", "test"]);
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_task_picker_pin_and_gear_buttons() {
    let tmp = project(&[(".vscode/tasks.json", TASKS)]);
    let h = task_picker(&tmp);
    assert_eq!(labels(&h), ["lint", "test"]);
    assert!(
        visible(&h, &icon("pin")) && visible(&h, &icon("gear")),
        "[RK-1422] task picker rows do not expose pin and gear glyphs"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_debug_picker_launch_filter() {
    let tmp = project(&[(
        ".vscode/launch.json",
        r#"{"configurations":[
        {"name":"Launch app.js","type":"node","request":"launch"},
        {"name":"Launch lazy.js","type":"node","request":"launch"},
        {"name":"Grouped","type":"node","request":"launch","presentation":{"group":"a"}},
        {"name":"Hidden","type":"node","request":"launch","presentation":{"hidden":true}}
    ]}"#,
    )]);
    let mut h = desktop(app(&tmp));
    run(&mut h, "workbench.action.debug.selectandstart");
    assert!(
        h.app.quick_input_open,
        "[RK-1423] Debug Select and Start did not show the launch picker"
    );
    input(&mut h, "lazy");
    assert!(
        labels(&h).iter().any(|r| r == "Launch lazy.js"),
        "[RK-1423] missing Launch lazy.js after filtering by lazy"
    );
}
