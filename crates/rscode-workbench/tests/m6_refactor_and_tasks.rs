//! Milestone M6 V1.3 integration & benchmark tests (`DRS-302`):
//! - `M6-AC1`: 12-file `F2` Rename Preview + selective checkbox + atomic batch rollback (0 byte drift!)
//! - `M6-AC2`: `Cmd/Ctrl+.` CodeAction Quick Fix menu + `CODE_ACTION_OPEN` + `< 25 ms` apply latency
//! - `M6-AC3`: 50,000-symbol `#` / `Cmd+T` search `< 40 ms` + pure-CPU Inlay Hints `< 2.5 ms/frame`
//! - `M6-AC4`: `tasks.json` + Cargo/npm/Make auto-detect + Problem Matcher -> `PROBLEMS` panel jump
//! - macOS `INSTALL_PATH_COMMAND` symlink helper (injectable target path)

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpui::{Context, Offscreen, Theme};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, Diagnostic, DiagnosticSeverity, InlayHint,
    InlayHintKind, InlayHintLabel, Position, Range, TextEdit, WorkspaceEdit,
};
use rscode_lsp::{LspRequestId, path_to_uri};
use rscode_workbench::{
    PanelTab, QuickInputMode, WorkbenchApp, WorkspaceSymbolEntry, WorkspaceSymbolIndex,
};
use rscode_workspace::{
    CommandId, Platform, ProblemMatcherKind, TaskDefinition, TaskGroup, TaskSource, WhenContext,
};

#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

fn tmp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m6-wb-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn new_test_app(ws: PathBuf) -> (WorkbenchApp, Context, Offscreen) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::with_platform(vec![ws], Platform::MacOs);
    app.set_font_kinds(kinds);
    (app, ctx, renderer)
}

#[test]
fn m6_ac1_twelve_file_rename_preview_selective_checkbox_and_zero_drift_rollback() {
    let ws = tmp_dir("rename12");
    let mut original_bytes_map: HashMap<PathBuf, Vec<u8>> = HashMap::new();
    #[allow(clippy::mutable_key_type)]
    let mut changes = HashMap::new();

    // Create 12 files: first 2 open in editor, next 5 CRLF closed, next 5 UTF-8 BOM closed.
    for i in 0..12 {
        let name = format!("mod_{i:02}.rs");
        let path = ws.join(&name);
        let bytes = if i < 2 {
            b"pub fn old_sym() { let _ = old_sym(); }\n".to_vec()
        } else if i < 7 {
            b"pub fn old_sym() {\r\n    let x = 1;\r\n}\r\n".to_vec()
        } else {
            let mut b = vec![0xEF, 0xBB, 0xBF];
            b.extend_from_slice(b"pub fn old_sym() {}\n");
            b
        };
        fs::write(&path, &bytes).unwrap();
        original_bytes_map.insert(path.clone(), bytes);

        let uri = path_to_uri(&path).unwrap();
        changes.insert(
            uri,
            vec![TextEdit {
                range: Range::new(Position::new(0, 7), Position::new(0, 14)),
                new_text: "new_sym".into(),
            }],
        );
    }

    let (mut app, mut ctx, mut renderer) = new_test_app(ws.clone());
    assert!(app.open_file(Path::new("mod_00.rs"), false));
    assert!(app.open_file(Path::new("mod_01.rs"), false));

    let edit = WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    };
    app.open_rename_preview_for_edit("new_sym".into(), &edit);

    assert!(app.rename_preview().open);
    assert_eq!(app.rename_preview().files.len(), 12);
    assert_eq!(app.rename_preview().checked_count(), 12);

    // Uncheck mod_05.rs so only 11 files are modified.
    let unchecked_idx = app
        .rename_preview()
        .files
        .iter()
        .position(|f| f.display_path == "mod_05.rs")
        .unwrap();
    app.rename_preview_mut_for_test().toggle_file(unchecked_idx);
    assert_eq!(app.rename_preview().checked_count(), 11);

    // Render the dual-pane Rename Preview modal cleanly via pure-CPU Offscreen.
    let _ = ctx.frame(&mut renderer, &mut app);

    // Apply checked batch.
    assert!(app.apply_rename_preview_batch());
    assert!(!app.rename_preview().open);

    // Open buffer mod_00.rs updated, closed mod_02.rs updated preserving CRLF, mod_07.rs preserving BOM.
    let b0 = app.buffer_id_for_rel_path(Path::new("mod_00.rs")).unwrap();
    assert!(app.buffer_text_and_dirty(b0).unwrap().0.contains("new_sym"));
    let disk_02 = fs::read(ws.join("mod_02.rs")).unwrap();
    assert!(String::from_utf8_lossy(&disk_02).contains("new_sym"));
    assert!(String::from_utf8_lossy(&disk_02).contains("\r\n"));
    let disk_07 = fs::read(ws.join("mod_07.rs")).unwrap();
    assert!(disk_07.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(String::from_utf8_lossy(&disk_07[3..]).contains("new_sym"));
    // Unchecked mod_05.rs remains byte-identical to original.
    assert_eq!(
        fs::read(ws.join("mod_05.rs")).unwrap(),
        original_bytes_map[&ws.join("mod_05.rs")]
    );

    // Single-step atomic rollback via CommandId::UNDO restores ALL 11 modified files with 0 byte drift!
    app.execute_command(CommandId::UNDO);
    let (t0, d0) = app.buffer_text_and_dirty(b0).unwrap();
    assert!(t0.contains("old_sym"));
    assert!(!d0);
    let b1 = app.buffer_id_for_rel_path(Path::new("mod_01.rs")).unwrap();
    let (t1, d1) = app.buffer_text_and_dirty(b1).unwrap();
    assert!(t1.contains("old_sym"));
    assert!(!d1);
    for i in 2..12 {
        let p = ws.join(format!("mod_{i:02}.rs"));
        assert_eq!(
            fs::read(&p).unwrap(),
            original_bytes_map[&p],
            "byte drift detected after atomic rollback on {}",
            p.display()
        );
    }

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn m6_ac2_code_action_quick_fix_menu_and_latency() {
    let ws = tmp_dir("codeaction");
    let src = ws.join("main.rs");
    fs::write(&src, "fn main() { let _: Display; }\n").unwrap();
    let (mut app, mut ctx, mut renderer) = new_test_app(ws.clone());
    assert!(app.open_file(Path::new("main.rs"), false));
    let buf_id = app.buffer_id_for_rel_path(Path::new("main.rs")).unwrap();

    // Seed diagnostic on line 0 so gutter lightbulb renders cleanly.
    app.diagnostics_mut_for_test().set_diagnostics(
        src.clone(),
        Some(&ws),
        vec![Diagnostic {
            range: Range::new(Position::new(0, 19), Position::new(0, 26)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "cannot find type `Display`".into(),
            ..Default::default()
        }],
    );

    let uri = path_to_uri(&src).unwrap();
    #[allow(clippy::mutable_key_type)]
    let mut changes = HashMap::new();
    changes.insert(
        uri,
        vec![TextEdit {
            range: Range::new(Position::new(0, 0), Position::new(0, 0)),
            new_text: "use std::fmt::Display;\n".into(),
        }],
    );
    let action = CodeActionOrCommand::CodeAction(CodeAction {
        title: "Import std::fmt::Display".into(),
        kind: Some(CodeActionKind::QUICKFIX),
        is_preferred: Some(true),
        edit: Some(WorkspaceEdit {
            changes: Some(changes),
            ..Default::default()
        }),
        ..Default::default()
    });

    let start = Instant::now();
    // Simulate quick fix response arriving into the real menu state and verify `CODE_ACTION_OPEN`.
    app.code_action_menu_mut_for_test()
        .begin_request(LspRequestId(42), buf_id, (180.0, 120.0), 20.0);
    app.code_action_menu_mut_for_test()
        .set_actions(LspRequestId(42), vec![action]);
    assert!(app.code_action_menu().open);
    assert_eq!(app.code_action_menu().entries[0].title, "Import std::fmt::Display");
    assert!(app.when_context().contains(WhenContext::CODE_ACTION_OPEN));

    // Render floating Quick Fix menu + gutter lightbulb cleanly via pure-CPU Offscreen.
    let _ = ctx.frame(&mut renderer, &mut app);

    // Apply preferred quick fix via production path and verify latency + buffer edit.
    assert!(app.apply_code_action(0));
    assert!(!app.when_context().contains(WhenContext::CODE_ACTION_OPEN));
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    eprintln!("BENCHMARK m6_code_action_apply_ms={elapsed_ms:.2}");
    assert!(
        app.buffer_text_and_dirty(buf_id)
            .unwrap()
            .0
            .starts_with("use std::fmt::Display;\n")
    );
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            elapsed_ms < 25.0,
            "code action warm apply took {elapsed_ms:.2}ms (strict SLA < 25.0ms)"
        );
    }

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn m6_ac3_fifty_thousand_symbols_search_and_inlay_hints_render_fast() {
    let ws = tmp_dir("sym50k");
    fs::write(ws.join("lib.rs"), "pub fn compute() { let value = 42; }\n").unwrap();
    let (mut app, mut ctx, mut renderer) = new_test_app(ws.clone());
    assert!(app.open_file(Path::new("lib.rs"), false));
    let buf_id = app.buffer_id_for_rel_path(Path::new("lib.rs")).unwrap();

    // Build 50,000 synthetic workspace symbols.
    let mut entries = Vec::with_capacity(50_000);
    for i in 0..50_000 {
        let name = if i == 37_500 {
            "QuantumFluxWidgetController".to_owned()
        } else {
            format!("symbol_entry_{i:05}_handler")
        };
        entries.push(WorkspaceSymbolEntry::new(
            name,
            "core::engine".into(),
            PathBuf::from("lib.rs"),
            "lib.rs".into(),
            (i % 200) as u32,
            0,
        ));
    }
    let idx = WorkspaceSymbolIndex::from_entries(entries);
    app.set_workspace_symbols(idx);

    let t0 = Instant::now();
    let hits = app.workspace_symbols().search("qfwctrl", 25);
    let search_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("BENCHMARK m6_50k_symbols_search_ms={search_ms:.2}");
    assert_eq!(hits.first().map(|h| h.name.as_str()), Some("QuantumFluxWidgetController"));
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            search_ms < 40.0,
            "50k symbol search took {search_ms:.2}ms (strict SLA < 40.0ms)"
        );
    }

    // Quick Input `#` mode routes to WorkspaceSymbols.
    app.open_quick_input(QuickInputMode::WorkspaceSymbols, "#qfw".into());
    let qi_items = app.quick_input_items();
    assert!(!qi_items.is_empty());
    assert_eq!(qi_items[0].label, "QuantumFluxWidgetController");
    app.close_quick_input(true);

    // Inlay hints rendering benchmark & toggle.
    app.inlay_hints_mut_for_test().set_hints(
        buf_id,
        vec![InlayHint {
            position: Position::new(0, 28),
            label: InlayHintLabel::String(": i32".into()),
            kind: Some(InlayHintKind::TYPE),
            text_edits: None,
            tooltip: None,
            padding_left: Some(false),
            padding_right: Some(false),
            data: None,
        }],
    );
    assert_eq!(app.inlay_hints().hints_for_buffer(buf_id).len(), 1);
    let _ = ctx.frame(&mut renderer, &mut app);
    let t_render = Instant::now();
    for _ in 0..8 {
        let _ = ctx.frame(&mut renderer, &mut app);
    }
    let avg_frame_ms = t_render.elapsed().as_secs_f64() * 1000.0 / 8.0;
    eprintln!("BENCHMARK m6_inlay_hint_frame_ms={avg_frame_ms:.2}");
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            avg_frame_ms < 2.5,
            "inlay hint frame render avg took {avg_frame_ms:.2}ms (strict SLA < 2.5ms)"
        );
    }

    // Toggle inlay hints off/on via CommandId::TOGGLE_INLAY_HINTS.
    app.execute_command(CommandId::TOGGLE_INLAY_HINTS);
    assert!(!app.inlay_hints().enabled);
    assert!(app.inlay_hints().hints_for_buffer(buf_id).is_empty());
    app.execute_command(CommandId::TOGGLE_INLAY_HINTS);
    assert!(app.inlay_hints().enabled);
    assert_eq!(app.inlay_hints().hints_for_buffer(buf_id).len(), 1);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn m6_task_picker_runs_only_the_selected_task_and_invalidates_old_rows() {
    let tmp = support::fixture();
    let ws = tmp.0.join("folder");
    let profile = tmp.0.join("User/tasks.json");
    let workspace = ws.join(".vscode/tasks.json");
    fs::create_dir_all(ws.join(".vscode")).unwrap();
    fs::create_dir(tmp.0.join("User")).unwrap();
    fs::write(&workspace, r#"{"tasks":[{"label":"lint","command":"echo folder"}]}"#).unwrap();
    fs::write(&profile, r#"{"tasks":[{"label":"lint","command":"echo profile"}]}"#).unwrap();
    let mut h = support::desktop(WorkbenchApp::with_settings_path(vec![ws], tmp.0.join("User/settings.json")));
    let open = |h: &mut support::Desktop| {
        h.app.execute_command(CommandId::RUN_TASK);
        assert!(h.app.quick_input_items().is_empty());
        let revision = h.app.tasks_ui().revision;
        support::wait_for(h, |a| a.tasks_ui().revision != revision);
        h.app.quick_input_items()
    };
    // Publish a completed scan between frames, with Enter already queued for the first paint.
    h.app.open_task_picker();
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.tasks_ui().tasks.is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
        h.app.poll_background_updates();
    }
    h.key(cpui::Key::Enter);
    assert!(h.app.quick_input_open && h.app.tasks_ui().active_label.is_none());
    let items = h.app.quick_input_items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].label, items[1].label);
    assert_eq!(items[1].detail, "User");
    h.key(cpui::Key::Down);
    assert!(h.app.tasks_ui().active_label.is_none());
    h.key(cpui::Key::Enter);
    support::wait_for(&mut h, |a| a.tasks_ui().exit_summary.is_some());
    assert!(h.app.tasks_ui().output_lines.iter().any(|line| line.text == "profile"));

    fs::write(profile, "{").unwrap();
    let refreshed = open(&mut h);
    assert_eq!(refreshed.len(), 1);
    assert_ne!(refreshed[0].action, items[0].action);
    fs::remove_file(workspace).unwrap();
    assert!(open(&mut h).is_empty());
}

#[test]
fn m6_task_presentation_preserves_user_panels_and_reveals_only_silent_failures() {
    let tmp = support::fixture();
    let mut h = support::desktop(WorkbenchApp::with_platform(vec![tmp.0.clone()], Platform::MacOs));
    let tasks = rscode_workspace::parse_tasks_jsonc(r#"{"tasks":[
        {"label":"quiet","command":"echo ok","presentation":{"reveal":"silent"}},
        {"label":"hidden","command":"exit 3","presentation":{"reveal":"never"}},
        {"label":"close","command":"echo closing","presentation":{"close":true}},
        {"label":"fail","command":"exit 3","presentation":{"reveal":"silent"}}
    ]}"#).unwrap();
    let finish = |h: &mut support::Desktop| support::wait_for(h, |app| app.tasks_ui().exit_summary.is_some());
    h.app.panel_visible = false;
    h.app.panel_tab = PanelTab::Problems;
    for task in &tasks[..2] {
        h.app.run_task_definition(task, &tmp.0);
        assert!(!h.app.panel_visible);
        finish(&mut h);
        assert!(!h.app.panel_visible);
    }
    h.app.run_task_definition(&tasks[2], &tmp.0);
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Output);
    finish(&mut h);
    assert!(!h.app.panel_visible && h.app.panel_tab == PanelTab::Problems);

    h.app.run_task_definition(&tasks[2], &tmp.0);
    h.app.panel_tab = PanelTab::Problems;
    finish(&mut h);
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Problems);

    h.app.panel_visible = false;
    h.app.run_task_definition(&tasks[3], &tmp.0);
    assert!(!h.app.panel_visible);
    finish(&mut h);
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Output);
    h.app.run_task_definition(&tasks[2], &tmp.0);
    finish(&mut h);
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Output);
}

#[test]
fn m6_ac4_task_runner_streams_output_and_populates_problems_panel() {
    let ws = tmp_dir("taskwb");
    fs::write(ws.join("main.rs"), "fn main() { let a = 1; }\n").unwrap();
    let (mut app, mut ctx, mut renderer) = new_test_app(ws.clone());

    let task = TaskDefinition {
        label: "Mock Check".into(),
        task_type: "shell".into(),
        command: if cfg!(windows) { "cmd".into() } else { "sh".into() },
        args: if cfg!(windows) {
            vec![
                "/C".into(),
                "echo main.rs:1:13: error[E0308]: mismatched types".into(),
            ]
        } else {
            vec![
                "-c".into(),
                "printf 'error[E0308]: mismatched types\\n  --> main.rs:1:13\\n'".into(),
            ]
        },
        cwd: None,
        group: TaskGroup::Build { is_default: true },
        problem_matcher: ProblemMatcherKind::Rustc,
        source: TaskSource::TasksJson,
        presentation: Default::default(),
    };

    app.run_task_definition(&task, &ws);
    assert!(app.panel_visible);
    assert_eq!(app.panel_tab, PanelTab::Output);

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if !app.tasks_ui().running {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(!app.tasks_ui().output_lines.is_empty());
    assert_eq!(app.diagnostics().counts().errors, 1);
    let row = &app.diagnostics().rows()[0];
    assert_eq!(row.line_1, 1);
    assert_eq!(row.col_1, 13);
    assert!(row.message.contains("E0308"));

    // Render both OUTPUT and PROBLEMS panels cleanly.
    let _ = ctx.frame(&mut renderer, &mut app);
    app.execute_command(CommandId::VIEW_PROBLEMS);
    let _ = ctx.frame(&mut renderer, &mut app);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn m6_macos_path_install_command_helper_creates_and_verifies_symlink() {
    let dir = tmp_dir("pathcmd");
    let fake_bin = dir.join("rscode-bin");
    let target_link = dir.join("bin").join("rscode");
    fs::write(&fake_bin, "#!/bin/sh\necho ok\n").unwrap();

    let (mut app, _, _) = new_test_app(dir.clone());
    let res1 = app.install_path_command_to(&fake_bin, &target_link);
    #[cfg(unix)]
    {
        assert!(res1.ok, "expected symlink install ok: {}", res1.message);
        assert_eq!(fs::read_link(&target_link).unwrap(), fake_bin);
        // Idempotent second call.
        let res2 = app.install_path_command_to(&fake_bin, &target_link);
        assert!(res2.ok);
        assert!(res2.message.contains("already installed"));
    }
    assert!(
        res1.press_and_hold_hint
            .contains("ApplePressAndHoldEnabled -bool false")
    );

    // Missing binary reports clear non-panicking error.
    let res_missing = app.install_path_command_to(&dir.join("nope"), &target_link);
    assert!(!res_missing.ok);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m6_rename_preview_rejects_traversal_and_symlink_outside_workspace() {
    let ws = tmp_dir("boundary_ws");
    let outside = tmp_dir("boundary_outside");
    let outside_file = outside.join("secret.rs");
    fs::write(&outside_file, "pub fn old_sym() {}\n").unwrap();
    let inside_file = ws.join("inside.rs");
    fs::write(&inside_file, "pub fn old_sym() {}\n").unwrap();

    #[cfg(unix)]
    let symlink_path = {
        let link = ws.join("escape.rs");
        std::os::unix::fs::symlink(&outside_file, &link).unwrap();
        link
    };

    let (mut app, _, _) = new_test_app(ws.clone());
    #[allow(clippy::mutable_key_type)]
    let mut changes = HashMap::new();
    let traversal = ws
        .join("..")
        .join(outside.file_name().unwrap())
        .join("secret.rs");
    if let Some(uri) = path_to_uri(&traversal) {
        changes.insert(
            uri,
            vec![TextEdit {
                range: Range::new(Position::new(0, 7), Position::new(0, 14)),
                new_text: "pwned".into(),
            }],
        );
    }
    #[cfg(unix)]
    if let Some(uri) = path_to_uri(&symlink_path) {
        changes.insert(
            uri,
            vec![TextEdit {
                range: Range::new(Position::new(0, 7), Position::new(0, 14)),
                new_text: "pwned_sym".into(),
            }],
        );
    }
    changes.insert(
        path_to_uri(&inside_file).unwrap(),
        vec![TextEdit {
            range: Range::new(Position::new(0, 7), Position::new(0, 14)),
            new_text: "new_sym".into(),
        }],
    );

    let edit = WorkspaceEdit {
        changes: Some(changes),
        ..Default::default()
    };
    app.open_rename_preview_for_edit("new_sym".into(), &edit);
    assert!(app.rename_preview().open);
    assert_eq!(app.rename_preview().files.len(), 1);
    assert_eq!(app.rename_preview().files[0].display_path, "inside.rs");
    assert!(app.apply_rename_preview_batch());
    assert_eq!(
        fs::read_to_string(&outside_file).unwrap(),
        "pub fn old_sym() {}\n"
    );
    assert_eq!(
        fs::read_to_string(&inside_file).unwrap(),
        "pub fn new_sym() {}\n"
    );

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn m6_task_clean_rebuild_clears_stale_diagnostics_from_problems() {
    let ws = tmp_dir("task_clear");
    fs::write(ws.join("main.rs"), "fn main() {}\n").unwrap();
    let (mut app, _, _) = new_test_app(ws.clone());

    let run_and_wait = |app: &mut WorkbenchApp, cmd_str: &str| {
        let task = TaskDefinition {
            label: "Rebuild".into(),
            task_type: "shell".into(),
            command: if cfg!(windows) { "cmd".into() } else { "sh".into() },
            args: if cfg!(windows) {
                vec!["/C".into(), cmd_str.into()]
            } else {
                vec!["-c".into(), cmd_str.into()]
            },
            cwd: None,
            group: TaskGroup::Build { is_default: true },
            problem_matcher: ProblemMatcherKind::Rustc,
            source: TaskSource::TasksJson,
            presentation: Default::default(),
        };
        app.run_task_definition(&task, &ws);
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            app.poll_background_updates();
            if !app.tasks_ui().running {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };

    // Build #1 emits an error in main.rs.
    let fail_cmd = if cfg!(windows) {
        "echo main.rs:1:1: error[E0308]: mismatched types"
    } else {
        "printf 'error[E0308]: mismatched types\\n  --> main.rs:1:1\\n'"
    };
    run_and_wait(&mut app, fail_cmd);
    assert_eq!(app.diagnostics().counts().errors, 1);

    // Build #2 succeeds with 0 diagnostics -> stale error MUST be cleared from PROBLEMS!
    let ok_cmd = if cfg!(windows) { "echo ok" } else { "printf 'ok\\n'" };
    run_and_wait(&mut app, ok_cmd);
    assert_eq!(app.diagnostics().counts().errors, 0);
    assert!(app.diagnostics().rows().is_empty());

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn m6_live_mock_lsp_wires_prepare_rename_inlay_hints_and_workspace_symbols() {
    let ws = tmp_dir("live_m6");
    let script = ws.join("mock_m6_wb.py");
    fs::write(
        &script,
        r#"
import json, sys
def read_msg():
    cl = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line: return None
        s = line.rstrip(b"\r\n")
        if not s: break
        if b":" in s:
            k, v = s.split(b":", 1)
            if k.strip().lower() == b"content-length": cl = int(v.strip())
    if cl is None: return None
    return json.loads(sys.stdin.buffer.read(cl).decode("utf-8"))
def write_msg(obj):
    data = json.dumps(obj, ensure_ascii=False).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii"))
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()
while True:
    m = read_msg()
    if m is None: break
    method, mid, params = m.get("method"), m.get("id"), m.get("params") or {}
    if method == "initialize":
        write_msg({"jsonrpc":"2.0","id":mid,"result":{"capabilities":{
            "textDocumentSync":2,"renameProvider":{"prepareProvider":True},
            "inlayHintProvider":True,"workspaceSymbolProvider":True}}})
    elif method == "textDocument/inlayHint":
        write_msg({"jsonrpc":"2.0","id":mid,"result":[
            {"position":{"line":0,"character":12},"label":": i32","kind":1}]})
    elif method == "textDocument/prepareRename":
        write_msg({"jsonrpc":"2.0","id":mid,"result":{
            "range":{"start":{"line":0,"character":3},"end":{"line":0,"character":6}},
            "placeholder":"prepared_foo"}})
    elif method == "workspace/symbol":
        q = params.get("query", "")
        write_msg({"jsonrpc":"2.0","id":mid,"result":[
            {"name":f"live_{q}","kind":12,"location":{
                "uri":params.get("uri","file:///ws/main.rs"),
                "range":{"start":{"line":0,"character":0},"end":{"line":0,"character":3}}}}]})
    elif method == "shutdown":
        write_msg({"jsonrpc":"2.0","id":mid,"result":None})
    elif method == "exit":
        break
"#,
    )
    .unwrap();
    let src = ws.join("main.rs");
    fs::write(&src, "fn foo() { let x = 1; }\n").unwrap();

    let (mut app, _, _) = new_test_app(ws.clone());
    let py = if cfg!(windows) { "python" } else { "python3" };
    let spec = rscode_lsp::LanguageServerSpec::new(
        rscode_syntax::LanguageId::Rust,
        py,
        vec![script.to_string_lossy().into_owned()],
    );
    let sup = rscode_lsp::LspSupervisor::with_specs(ws.clone(), vec![spec], Box::new(|| {}));
    app.attach_lsp_supervisor(sup);
    assert!(app.open_file(Path::new("main.rs"), false));
    let buf_id = app.buffer_id_for_rel_path(Path::new("main.rs")).unwrap();

    // Auto-fetched inlayHint populates InlayHintStore after opening file.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if !app.inlay_hints().hints_for_buffer(buf_id).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.inlay_hints().hints_for_buffer(buf_id).len(), 1);
    assert_eq!(app.inlay_hints().hints_for_buffer(buf_id)[0].label, ": i32");

    // F2 triggers prepareRename and fills placeholder while user has not edited input.
    app.goto_line_in_active_tab(1, Some(4));
    app.trigger_rename();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if app.rename_popup().input == "prepared_foo" {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.rename_popup().input, "prepared_foo");
    app.rename_popup_mut_for_test_close();

    // Live workspace/symbol query returns matching symbol and stale req_id is ignored.
    app.request_workspace_symbols_live("Needle");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if !app.workspace_symbols().search("live_Needle", 5).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        app.workspace_symbols().search("live_Needle", 5)[0].name,
        "live_Needle"
    );

    if let Some(s) = app.lsp_supervisor() {
        s.shutdown();
    }
    let _ = fs::remove_dir_all(&ws);
}

trait TestRenameCloseExt {
    fn rename_popup_mut_for_test_close(&mut self);
}
impl TestRenameCloseExt for WorkbenchApp {
    fn rename_popup_mut_for_test_close(&mut self) {
        self.set_rename_input_for_test("");
    }
}
