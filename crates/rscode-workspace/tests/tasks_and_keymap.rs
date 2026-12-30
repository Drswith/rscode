//! M6 unit tests for `.vscode/tasks.json`, auto-detection, problem matchers, and keymap additions.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rscode_workspace::{
    ChordOutcome, CommandId, CommandRegistry, KeyStroke, KeychordMachine, Platform,
    ProblemMatcherKind, ProblemMatcherState, TaskDiagnosticSeverity, TaskEvent, TaskGroup,
    TaskRunner, TaskSource, WhenContext, WhenExpr, default_build_task, detect_workspace_tasks,
    match_problem_line, parse_tasks_jsonc, strip_windows_verbatim_prefix,
};

fn tmp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m6-tasks-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn verifies_m6_commands_when_context_and_keybindings() {
    let reg = CommandRegistry::with_vscode_defaults();
    for raw in [
        "editor.action.quickFix",
        "workbench.action.showAllSymbols",
        "workbench.action.tasks.build",
        "workbench.action.tasks.runTask",
        "editor.action.toggleInlayHints",
        "workbench.action.installCommandLine",
    ] {
        assert!(reg.resolve_id(raw).is_some(), "missing M6 command: {raw}");
    }

    let expr = WhenExpr::parse("editorTextFocus && !codeActionMenuVisible").unwrap();
    assert!(expr.matches(WhenContext::EDITOR_FOCUS));
    assert!(!expr.matches(WhenContext::EDITOR_FOCUS | WhenContext::CODE_ACTION_OPEN));
    assert_eq!(
        WhenContext::CODE_ACTION_OPEN.flag_by_name("codeActionMenuVisible"),
        Some(true)
    );

    for (platform, primary) in [
        (Platform::MacOs, "cmd"),
        (Platform::WindowsLinux, "ctrl"),
    ] {
        let mut km = KeychordMachine::vscode_defaults(platform);
        let qf = KeyStroke::parse_for_platform(&format!("{primary}+."), platform).unwrap();
        assert_eq!(
            km.dispatch(qf, WhenContext::EDITOR_FOCUS),
            ChordOutcome::Matched(CommandId::QUICK_FIX)
        );
        assert_eq!(
            km.dispatch(qf, WhenContext::TERMINAL_FOCUS),
            ChordOutcome::Unmatched
        );

        let sym = KeyStroke::parse_for_platform(&format!("{primary}+t"), platform).unwrap();
        assert_eq!(
            km.dispatch(sym, WhenContext::empty()),
            ChordOutcome::Matched(CommandId::GOTO_WORKSPACE_SYMBOL)
        );

        let build = KeyStroke::parse_for_platform(&format!("{primary}+shift+b"), platform).unwrap();
        assert_eq!(
            km.dispatch(build, WhenContext::empty()),
            ChordOutcome::Matched(CommandId::RUN_BUILD_TASK)
        );
    }
}

#[test]
fn parses_tasks_jsonc_and_detects_cargo_npm_make() {
    let ws = tmp_dir("detect");
    fs::create_dir_all(ws.join(".vscode")).unwrap();
    fs::write(
        ws.join(".vscode/tasks.json"),
        r#"{
            // Custom default build task
            "version": "2.0.0",
            "tasks": [
                {
                    "label": "Custom Build",
                    "type": "shell",
                    "command": "echo",
                    "args": ["ok"],
                    "group": { "kind": "build", "isDefault": true },
                    "problemMatcher": ["$rustc"],
                }
            ]
        }"#,
    )
    .unwrap();
    fs::write(ws.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    fs::write(
        ws.join("package.json"),
        r#"{"scripts":{"build":"tsc","test":"vitest","lint":"eslint ."}}"#,
    )
    .unwrap();
    fs::write(
        ws.join("Makefile"),
        ".PHONY: all test\nCC := gcc\n%.o: %.c\n\tcc -c $<\nall: main.o\n\tcc main.o\ntest:\n\t./a.out\n",
    )
    .unwrap();

    let tasks = detect_workspace_tasks(&ws);
    assert!(tasks.iter().any(|t| t.label == "Custom Build" && t.source == TaskSource::TasksJson));
    assert!(tasks.iter().any(|t| t.label == "cargo: check" && t.source == TaskSource::Cargo));
    assert!(tasks.iter().any(|t| t.label == "cargo: build" && t.source == TaskSource::Cargo));
    assert!(tasks.iter().any(|t| t.label == "cargo: test" && t.source == TaskSource::Cargo));
    assert!(tasks.iter().any(|t| t.label == "npm: build" && t.source == TaskSource::Npm));
    assert!(tasks.iter().any(|t| t.label == "npm: test" && t.source == TaskSource::Npm));
    assert!(tasks.iter().any(|t| t.label == "npm: lint" && t.source == TaskSource::Npm));
    assert!(tasks.iter().any(|t| t.label == "make: all" && t.source == TaskSource::Make));
    assert!(tasks.iter().any(|t| t.label == "make: test" && t.source == TaskSource::Make));
    assert!(!tasks.iter().any(|t| t.label.contains(".PHONY") || t.label.contains("%.o")));

    let default_task = default_build_task(&tasks).expect("default build task");
    assert_eq!(default_task.label, "Custom Build");

    // Also test direct parse_tasks_jsonc string group form.
    let parsed = parse_tasks_jsonc(
        r#"{"tasks":[{"label":"T","command":"make","group":"build","problemMatcher":"$gcc"}]}"#,
    )
    .unwrap();
    assert_eq!(parsed[0].group, TaskGroup::Build { is_default: false });
    assert_eq!(parsed[0].problem_matcher, ProblemMatcherKind::Gcc);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn matches_rustc_tsc_and_gcc_diagnostics() {
    // Rust multiline diagnostic
    let mut rustc = ProblemMatcherState::new(ProblemMatcherKind::Rustc);
    assert!(rustc.feed_line("error[E0308]: mismatched types").is_none());
    let d1 = rustc
        .feed_line("  --> src/main.rs:12:5")
        .expect("rustc multiline diag");
    assert_eq!(d1.rel_path, PathBuf::from("src/main.rs"));
    assert_eq!(d1.line, 12);
    assert_eq!(d1.col, 5);
    assert_eq!(d1.severity, TaskDiagnosticSeverity::Error);
    assert!(d1.message.contains("E0308"));

    // Rust short format
    let d2 = match_problem_line(
        ProblemMatcherKind::Rustc,
        "src/lib.rs:4:9: warning: unused variable `x`",
    )
    .expect("rustc short diag");
    assert_eq!(d2.severity, TaskDiagnosticSeverity::Warning);
    assert_eq!(d2.line, 4);
    assert_eq!(d2.col, 9);

    // TypeScript both formats
    let d3 = match_problem_line(
        ProblemMatcherKind::Tsc,
        "src/app.ts(10,5): error TS2322: Type 'string' is not assignable to type 'number'.",
    )
    .expect("tsc paren diag");
    assert_eq!(d3.rel_path, PathBuf::from("src/app.ts"));
    assert_eq!(d3.line, 10);
    assert_eq!(d3.col, 5);
    assert_eq!(d3.severity, TaskDiagnosticSeverity::Error);

    let d4 = match_problem_line(
        ProblemMatcherKind::Tsc,
        "src/util.ts:22:3 - error TS2304: Cannot find name 'foo'.",
    )
    .expect("tsc dash diag");
    assert_eq!(d4.rel_path, PathBuf::from("src/util.ts"));
    assert_eq!(d4.line, 22);
    assert_eq!(d4.col, 3);

    // GCC / Clang
    let d5 = match_problem_line(
        ProblemMatcherKind::Gcc,
        "src/foo.c:42:13: error: expected ';' before 'return'",
    )
    .expect("gcc error");
    assert_eq!(d5.rel_path, PathBuf::from("src/foo.c"));
    assert_eq!(d5.line, 42);
    assert_eq!(d5.col, 13);
    assert_eq!(d5.severity, TaskDiagnosticSeverity::Error);

    // Windows verbatim prefix stripping
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\C:\repo\src")),
        PathBuf::from(r"C:\repo\src")
    );
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\srv\share\proj")),
        PathBuf::from(r"\\srv\share\proj")
    );
}

#[test]
fn task_runner_streams_output_and_emits_diagnostics() {
    let ws = tmp_dir("runner");
    let wake_count = Arc::new(AtomicUsize::new(0));
    let wake_clone = Arc::clone(&wake_count);
    let task = rscode_workspace::TaskDefinition {
        label: "Mock Build".to_owned(),
        task_type: "shell".to_owned(),
        command: if cfg!(windows) {
            "cmd".to_owned()
        } else {
            "sh".to_owned()
        },
        args: if cfg!(windows) {
            vec![
                "/C".to_owned(),
                "echo src/main.rs:7:3: error[E0425]: cannot find value `bar`".to_owned(),
            ]
        } else {
            vec![
                "-c".to_owned(),
                "printf 'src/main.rs:7:3: error[E0425]: cannot find value `bar`\\n'".to_owned(),
            ]
        },
        cwd: None,
        group: TaskGroup::Build { is_default: true },
        problem_matcher: ProblemMatcherKind::Rustc,
        source: TaskSource::TasksJson,
        presentation: Default::default(),
    };

    let handle = TaskRunner::spawn(
        &task,
        &ws,
        Box::new(move || {
            wake_clone.fetch_add(1, Ordering::Relaxed);
        }),
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut events = Vec::new();
    while Instant::now() < deadline {
        events.extend(handle.drain_events());
        if events.iter().any(|e| matches!(e, TaskEvent::Finished { .. })) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(wake_count.load(Ordering::Relaxed) >= 2);
    assert!(events.iter().any(|e| matches!(e, TaskEvent::Started { .. })));
    assert!(events.iter().any(|e| matches!(
        e,
        TaskEvent::Diagnostic(d) if d.rel_path == Path::new("src/main.rs") && d.line == 7 && d.col == 3
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        TaskEvent::Finished { success: true, .. }
    )));

    let _ = fs::remove_dir_all(&ws);
}
