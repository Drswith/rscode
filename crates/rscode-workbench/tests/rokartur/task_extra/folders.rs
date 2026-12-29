use super::{
    Desktop, build, isolated, json,
    support::{center, label},
    tasks, wait_for, workspace,
};
use cpui_test::Role;
use rscode_workspace::CommandId;
use std::path::Path;

fn active(root: &Path, folder: &str, neighbor: &str) -> Desktop {
    let mut entry = build("build", "hold", true);
    entry["runOptions"] = json!({"instanceLimit":0});
    tasks(&root.join(folder), &[entry]);
    let mut h = workspace(root, &[folder, neighbor]);
    h.app.execute_command(CommandId::RUN_BUILD_TASK);
    wait_for(&mut h, |app| {
        app.tasks_ui()
            .output_lines
            .iter()
            .any(|l| l.text == "TASK=hold")
    });
    assert!(h.app.tasks_ui().running);
    assert_eq!(h.app.tasks_ui().active_label.as_deref(), Some("build"));
    h
}
fn stop(h: &mut Desktop) {
    h.app.tasks_ui_mut_for_test().cancel_active();
    wait_for(h, |a| a.tasks_ui().exit_summary.is_some());
    assert!(!h.app.tasks_ui().running);
    assert_ne!(
        h.app.tasks_ui().exit_summary.as_deref(),
        Some("Succeeded (exit 0)")
    );
}
fn remove(h: &mut Desktop, name: &str) {
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let row = label(h, side, name);
    h.secondary_click_at(center(row));
    h.settle();
    let choice = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("Remove Folder from Workspace"))
        .unwrap()
        .center();
    h.click_at(choice);
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn task_running_folder_requires_confirmation() {
    isolated(|root| {
        let mut h = active(root, "a", "b");
        remove(&mut h, "a");
        let kept = h.app.multi_root().roots().len() == 2;
        let shown = h
            .all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("Remove the folder 'a'?"));
        stop(&mut h);
        assert!(
            kept && shown,
            "[RK-7123] Explorer removed folder a without asking to stop its running build"
        );
    });
}
