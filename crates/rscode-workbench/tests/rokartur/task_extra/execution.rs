use super::{Value, build, finish, isolated, json, tasks, workspace};
use std::path::Path;

fn presentation(root: &Path, options: Option<Value>, op: &str) -> String {
    let folder = root.join("project");
    let mut item = build("task", op, true);
    if let Some(options) = options {
        if options["reveal"] == "never" {
            item["isBackground"] = json!(true);
        }
        item["presentation"] = options;
    }
    tasks(&folder, &[item]);
    let mut h = workspace(root, &["project"]);
    assert!(h.app.run_default_build_task());
    finish(&mut h, &folder, op);
    let mut text = String::new();
    for session in h.app.terminals() {
        for row in 0..session.rows {
            for cell in session.visible_row(row) {
                text.push(cell.ch);
            }
            text.truncate(text.trim_end().len());
        }
    }
    text
}
const REUSE: &str = "Terminal will be reused by tasks, press any key to close it.";
#[test]
#[ignore = "explicit difference suite"]
fn task_default_exit_shows_reuse_prompt() {
    isolated(|root| {
        let text = presentation(root, None, "ok");
        assert!(
            text.contains(REUSE),
            "[RK-7111] completed default task terminal lacks the reuse prompt"
        );
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn task_new_panel_exit_shows_close_prompt() {
    isolated(|root| {
        let text = presentation(root, Some(json!({"panel":"new"})), "ok");
        assert!(
            text.contains("Press any key to close the terminal."),
            "[RK-7112] completed new-panel task terminal lacks the close prompt"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn task_background_exit_with_explicit_keep_open_shows_reuse() {
    isolated(|root| {
        let text = presentation(root, Some(json!({"reveal":"never","close":false})), "ok");
        assert!(
            text.contains(REUSE),
            "[RK-7113] background task with reveal=never and close=false lacks the reuse prompt"
        );
    });
}
