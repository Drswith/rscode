//! Task execution and pre-launch checks for rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[path = "rokartur/task_extra/execution.rs"]
mod execution;
#[path = "rokartur/task_extra/folders.rs"]
mod folders;
#[path = "rokartur/task_extra/picker.rs"]
mod picker;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::{env, fs, path::Path, process::Command};
use support::fixture;
use support::{Desktop, desktop, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_TASK_CASE").as_deref() == Ok(name) {
        if let Some(op) =
            env::args().find_map(|arg| arg.strip_prefix("rscode-task:").map(str::to_owned))
        {
            run_fixture(&op);
            return;
        }
        let project = fixture();
        run(&project.0);
        return;
    }
    let home = fixture();
    let root = &home.0;
    let hooks = root.join("hooks");
    fs::create_dir(&hooks).unwrap();
    fs::write(root.join("config"), "").unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.env_clear();
    for key in [
        "PATH",
        "TMPDIR",
        "TMP",
        "TEMP",
        "SYSTEMROOT",
        "WINDIR",
        "LD_LIBRARY_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "PATHEXT",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    let o = cmd
        .current_dir(root)
        .env("RSCODE_TASK_CASE", name)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("XDG_CONFIG_HOME", root)
        .env("GIT_CONFIG_GLOBAL", root.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_TEMPLATE_DIR", &hooks)
        .env("GIT_CONFIG_COUNT", "2")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
        .args([
            "--exact",
            name,
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
            "--color",
            "never",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        out.contains("running 1 test"),
        "missing child {name}: {out} {err}"
    );
    if !o.status.success()
        && err.matches("panicked at").count() == 1
        && out.contains("1 failed")
        && let Some(line) = err
            .lines()
            .skip_while(|s| !s.contains("panicked at"))
            .nth(1)
        && line.starts_with("[RK-")
    {
        panic!("{line}")
    }
    assert!(
        o.status.success() && out.contains("1 passed") && !err.contains("panicked at"),
        "{name}: {out} {err}"
    );
}

fn app(root: &Path, folder: Option<&str>) -> WorkbenchApp {
    fs::create_dir_all(root.join("user/User")).unwrap();
    let mut a = WorkbenchApp::with_options(
        folder.into_iter().map(|s| root.join(s)).collect(),
        Platform::MacOs,
        Some(root.join("user/User/settings.json")),
        Some(root.join("user/session.jsonc")),
        false,
    );
    a.set_local_history_root_for_test(root.join("user/History"));
    a.set_extensions_dir(root.join("extensions"));
    a
}

// The task process is this very test binary with a nonmatching libtest skip
// filter carrying one of these fixed operations. It never evaluates a shell
// command, starts a language tool, or modifies the workspace.
fn run_fixture(op: &str) {
    use std::io::Write;
    println!("\nCWD={}", env::current_dir().unwrap().display());
    println!("TASK={op}");
    std::io::stdout().flush().unwrap();
    match op {
        "ok" | "build" | "prepare" | "only-a" | "lint" | "other" => {}
        "gulp" => println!("src/a.ts(1,2): 1 broken"),
        "tsc" => println!("src/a.ts(1,2): error TS2322: broken"),
        "open" => println!("a.txt(1,2): error TS2322: broken"),
        "fail" => std::process::exit(3),
        "hold" => std::thread::sleep(std::time::Duration::from_secs(5)),
        _ => panic!("unknown fixture task {op}"),
    }
}

fn task(label: &str, op: &str) -> Value {
    let name = env::var("RSCODE_TASK_CASE").unwrap();
    json!({
        "label":label, "type":"process",
        "command":env::current_exe().unwrap(),
        "args":["--exact",name,"--include-ignored","--test-threads=1","--nocapture","--skip",format!("rscode-task:{op}")],
        "problemMatcher":[]
    })
}
fn build(label: &str, op: &str, default: bool) -> Value {
    let mut item = task(label, op);
    item["group"] = json!({"kind":"build","isDefault":default});
    item
}
fn tasks(folder: &Path, entries: &[Value]) {
    let dir = folder.join(".vscode");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("tasks.json"),
        json!({"version":"2.0.0","tasks":entries}).to_string(),
    )
    .unwrap();
}
fn workspace(root: &Path, order: &[&str]) -> Desktop {
    let mut app = app(root, None);
    let folders: Vec<_> = order
        .iter()
        .map(|p| {
            fs::create_dir_all(root.join(p)).unwrap();
            json!({"path":p})
        })
        .collect();
    let file = root.join("w.code-workspace");
    fs::write(&file, json!({"folders":folders}).to_string()).unwrap();
    app.open_workspace_file(&file).unwrap();
    let h = desktop(app);
    assert_eq!(h.app.multi_root().roots().len(), order.len());
    h
}
fn output(h: &Desktop, line: &str) -> bool {
    h.app
        .tasks_ui()
        .output_lines
        .iter()
        .any(|item| item.text == line)
}
fn finish(h: &mut Desktop, folder: &Path, op: &str) {
    wait_for(h, |a| a.tasks_ui().exit_summary.is_some());
    assert_eq!(
        h.app.tasks_ui().exit_summary.as_deref(),
        Some(if op == "fail" {
            "Exited with code 3"
        } else {
            "Succeeded (exit 0)"
        })
    );
    assert!(!h.app.tasks_ui().running);
    assert!(output(h, &format!("TASK={op}")));
    let cwd = h
        .app
        .tasks_ui()
        .output_lines
        .iter()
        .find_map(|line| line.text.strip_prefix("CWD="))
        .unwrap();
    assert_eq!(
        fs::canonicalize(cwd).unwrap(),
        fs::canonicalize(folder).unwrap()
    );
}
