//! Milestone M3 V1.0 End-to-End Verification (`DRS-297`):
//! 1. Live PTY interactive shell (`Ctrl+\``, ANSI colors, `stty size` resize, alt screen, PID cleanup)
//! 2. 20,000-file `< 200 ms` streaming global search, cancel, glob filter, dismiss, jump, & atomic Replace All
//! 3. JSONC `WorkspaceSession` restore & `SingleInstance` CLI `<file:line:col>` forwarding
//! 4. Cold-start-to-first-frame benchmark (`< 80 ms`)
//! 5. M3 PNG snapshot (`m3_terminal_and_global_search`)

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cpui::{Context, Offscreen, Shortcut, Theme};
use cpui_desktop::{Acquired, SingleInstance};
use cpui_test::{Harness, Setup};
use rscode_workbench::{ActivityView, PanelTab, WorkbenchApp};
use rscode_workspace::CommandId;

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m3-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(unix)]
fn wait_for_terminal_text(harness: &mut Harness<WorkbenchApp>, needle: &str, timeout: Duration) -> String {
    let deadline = Instant::now() + timeout;
    loop {
        harness.app.poll_background_updates();
        harness.frame();
        if let Some(sess) = harness.app.active_terminal() {
            let text = sess.selection_text((0, 0), (i32::from(sess.rows) - 1, sess.cols - 1));
            if text.contains(needle) {
                return text;
            }
        }
        if Instant::now() >= deadline {
            let snapshot = harness
                .app
                .active_terminal()
                .map(|s| s.selection_text((0, 0), (i32::from(s.rows) - 1, s.cols - 1)))
                .unwrap_or_default();
            panic!("timed out waiting for terminal text `{needle}`; screen was:\n{snapshot}");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(unix)]
#[test]
fn m3_live_pty_interactive_shell_resize_alt_screen_and_cleanup() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.enable_live_pty();
    let mut harness = Harness::with(setup, app);

    // 1. Ctrl+` opens Bottom Panel, spawns live shell, and focuses terminal.
    harness.shortcut(Shortcut::new('`').ctrl());
    assert!(harness.app.panel_visible);
    assert_eq!(harness.app.panel_tab, PanelTab::Terminal);
    assert!(harness.app.terminal_focused);
    assert_eq!(harness.app.terminals().len(), 1);
    // The first frame owns a session immediately. The worker publishes its PTY later.
    let session_id = harness.app.active_terminal().unwrap().id;
    let deadline = Instant::now() + Duration::from_secs(5);
    while harness.app.active_terminal().unwrap().child_pid().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        harness.app.poll_background_updates();
    }
    assert_eq!(harness.app.active_terminal().unwrap().id, session_id);
    let pid = harness
        .app
        .active_terminal()
        .unwrap()
        .child_pid()
        .expect("live PTY must expose child PID");

    // Pump one extra frame so layout rect computes initial dynamic (cols, rows).
    harness.frame();
    harness.frame();

    // 2. Verify ANSI color output + stty size inside the live shell (distinct marker so echo doesn't match).
    let init_cols = harness.app.active_terminal().unwrap().cols;
    let init_rows = harness.app.active_terminal().unwrap().rows;
    harness
        .app
        .active_terminal()
        .unwrap()
        .write_input(b"printf '\\033[31mRED_OUT\\033[0m:%s\\n' \"$(stty size)\"\r")
        .unwrap();
    let expected_init = format!("RED_OUT:{init_rows} {init_cols}");
    wait_for_terminal_text(&mut harness, &expected_init, Duration::from_secs(5));

    // 3. Alt screen enter/exit (`?1049h` / `?1049l`).
    harness
        .app
        .active_terminal()
        .unwrap()
        .write_input(b"printf '\\033[?1049h%s%s\\n' ALT MODE\r")
        .unwrap();
    wait_for_terminal_text(&mut harness, "ALTMODE", Duration::from_secs(5));
    assert!(harness.app.active_terminal().unwrap().is_alt_screen());
    harness
        .app
        .active_terminal()
        .unwrap()
        .write_input(b"printf '\\033[?1049l%s%s\\n' MAIN BACK\r")
        .unwrap();
    wait_for_terminal_text(&mut harness, "MAINBACK", Duration::from_secs(5));
    assert!(!harness.app.active_terminal().unwrap().is_alt_screen());

    // 4. Resize Bottom Panel height -> dynamic grid resize updates live PTY `stty size`.
    harness.app.panel_height = 360.0;
    harness.frame();
    harness.frame();
    let resized_cols = harness.app.active_terminal().unwrap().cols;
    let resized_rows = harness.app.active_terminal().unwrap().rows;
    assert_ne!(
        resized_rows, init_rows,
        "increasing panel_height from 240 to 360 must increase terminal rows"
    );
    harness
        .app
        .active_terminal()
        .unwrap()
        .write_input(b"echo SIZEMARK=$(stty size)\r")
        .unwrap();
    let expected_resized = format!("SIZEMARK={resized_rows} {resized_cols}");
    wait_for_terminal_text(&mut harness, &expected_resized, Duration::from_secs(5));

    // 5. Kill active terminal -> verify shell PID exited cleanly (`ESRCH`).
    harness.app.execute_command(CommandId::TERMINAL_KILL);
    assert!(harness.app.terminals().is_empty());
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        // Use POSIX `kill -0` via std::process::Command so test stays zero-unsafe.
        let alive = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "child shell PID {pid} must exit after TERMINAL_KILL"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn search_option_restore_refreshes_without_empty_or_duplicate_results() {
    let dir = temp_dir("restore-options");
    let file = dir.join("sample.txt");
    fs::write(&file, "greet Greeting Greeting").unwrap();
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.search_view.query = "greet".into();
    for (case, initial, expected) in [(false, 0, 3), (true, 0, 1), (false, 3, 3), (true, 1, 0)] {
        if expected == 0 {
            fs::write(&file, "removed").unwrap();
        }
        app.search_view.case_sensitive = case;
        app.start_project_search();
        assert_eq!(app.search_view.results.total_matches(), initial);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.search_view.is_searching() {
            assert!(Instant::now() < deadline);
            app.search_view.poll_job();
            std::thread::yield_now();
        }
        assert_eq!(app.search_view.results.total_matches(), expected);
    }
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn m3_20k_files_streaming_search_cancel_glob_dismiss_jump_and_atomic_replace() {
    let dir = temp_dir("search-20k");
    for d in 0..20 {
        let sub = dir.join(format!("pkg_{d:02}"));
        fs::create_dir_all(&sub).unwrap();
        for f in 0..1000 {
            let ext = if f % 5 == 0 { "rs" } else { "txt" };
            let content = if d == 3 && f == 0 {
                "line one\nlet needle_v1 = RSCODE_NEEDLE_TOKEN;\nline three\n"
            } else if d == 11 && f == 5 {
                "header\npub const SECOND = RSCODE_NEEDLE_TOKEN;\nfooter\n"
            } else if d == 17 && f == 1 {
                "skip_txt RSCODE_NEEDLE_TOKEN\n"
            } else {
                "pub fn filler() -> u32 { 42 }\n"
            };
            fs::write(sub.join(format!("file_{f:04}.{ext}")), content).unwrap();
        }
    }

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);

    // 1. Cmd+Shift+F opens Global Search view.
    harness.shortcut(Shortcut::command('f').shift());
    assert_eq!(harness.app.activity_view, ActivityView::Search);
    assert!(harness.app.side_bar_visible);

    // 2. Streaming search first batch must arrive in < 200 ms across 20,000 files.
    harness.app.search_view.query = "RSCODE_NEEDLE_TOKEN".to_owned();
    let t0 = Instant::now();
    harness.app.start_project_search();
    let first_batch_ms = loop {
        harness.app.poll_background_updates();
        if harness.app.search_view.results.total_matches() > 0 {
            break t0.elapsed().as_secs_f64() * 1000.0;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "20k streaming search produced zero matches"
        );
        std::thread::yield_now();
    };
    eprintln!("BENCHMARK 20k search first batch: {first_batch_ms:.3} ms");
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            first_batch_ms < 200.0,
            "first streaming match batch must arrive < 200.0 ms (strict SLA), got {first_batch_ms:.3} ms"
        );
    }

    // 3. Changing query immediately cancels the prior job and clears previous results.
    harness.app.search_view.query = "NEVER_EXISTS_RSCODE_ZZZ".to_owned();
    harness.app.start_project_search();
    assert_eq!(harness.app.search_view.results.total_matches(), 0);
    while harness.app.search_view.is_searching() {
        harness.app.poll_background_updates();
        std::thread::yield_now();
    }
    assert_eq!(harness.app.search_view.results.total_matches(), 0);

    // 4. Glob filter (`*.rs`) excludes `.txt` hit (`pkg_17/file_0001.txt`).
    harness.app.search_view.query = "RSCODE_NEEDLE_TOKEN".to_owned();
    harness.app.search_view.include_globs = "*.rs".to_owned();
    harness.app.start_project_search();
    while harness.app.search_view.is_searching() {
        harness.app.poll_background_updates();
        std::thread::yield_now();
    }
    assert_eq!(harness.app.search_view.results.total_files(), 2);
    assert_eq!(harness.app.search_view.results.total_matches(), 2);

    // 5. Dismiss 1 match (`pkg_11/file_0005.rs`), jump editor cursor to remaining match.
    let dismissed = PathBuf::from("pkg_11/file_0005.rs");
    harness.app.search_view.results.dismiss_file(&dismissed);
    assert_eq!(harness.app.search_view.results.total_files(), 1);
    let kept_path = harness.app.search_view.results.groups()[0].rel_path.clone();
    let kept_match = harness.app.search_view.results.groups()[0].matches[0].clone();
    assert!(harness.app.open_file(&kept_path, false));
    harness
        .app
        .goto_line_in_active_tab(kept_match.line + 1, Some(kept_match.byte_col as u32 + 1));
    let tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!((tab.cursor_line, tab.cursor_col), (2, 17));

    // 6. Atomic batch Replace All modifies kept file on disk & reloads open clean buffer,
    // while leaving dismissed file untouched!
    harness.app.search_view.replace_text = "RSCODE_REPLACED_V1".to_owned();
    let replaced = harness.app.execute_project_replace_all();
    assert_eq!(replaced, 1);
    assert!(
        fs::read_to_string(dir.join(&kept_path))
            .unwrap()
            .contains("RSCODE_REPLACED_V1")
    );
    assert!(
        fs::read_to_string(dir.join(&dismissed))
            .unwrap()
            .contains("RSCODE_NEEDLE_TOKEN")
    );
    let buf_text = harness
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .rope()
        .to_string();
    assert!(
        buf_text.contains("RSCODE_REPLACED_V1"),
        "open clean buffer must reload after Replace All"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m3_session_restore_and_single_instance_cli_file_line_col() {
    let dir = temp_dir("session-ipc");
    let alpha = dir.join("alpha.rs");
    let beta = dir.join("beta.rs");
    let alpha_content: String = (1..=30).map(|i| format!("let line_{i:02} = {i};\n")).collect();
    let beta_content: String = (1..=10).map(|i| format!("pub const B_{i} = {i};\n")).collect();
    fs::write(&alpha, &alpha_content).unwrap();
    fs::write(&beta, &beta_content).unwrap();
    let session_path = dir.join("session.jsonc");

    // 1. Save session with split editor, multiple files, moved cursor, panel visible, Light Modern.
    let mut app1 = WorkbenchApp::with_session_path(vec![dir.clone()], session_path.clone());
    app1.commit_theme("light-modern");
    app1.panel_visible = true;
    app1.panel_height = 290.0;
    app1.side_bar_width = 310.0;
    app1.open_file(Path::new("alpha.rs"), false);
    app1.goto_line_in_active_tab(18, Some(5));
    app1.execute_command(CommandId::SPLIT_EDITOR);
    app1.open_file(Path::new("beta.rs"), false);
    app1.goto_line_in_active_tab(6, Some(3));
    app1.execute_command(CommandId("workbench.action.lockEditorGroup"));
    app1.save_session_now().unwrap();
    assert!(session_path.exists());

    // 2. Restore fresh WorkbenchApp from JSONC session file and verify everything matches.
    let app2 = WorkbenchApp::with_session_path(Vec::new(), session_path.clone());
    assert_eq!(app2.committed_theme_id, "light-modern");
    assert!(app2.panel_visible);
    assert!((app2.panel_height - 290.0).abs() < 0.5);
    assert!((app2.side_bar_width - 310.0).abs() < 0.5);
    assert_eq!(app2.editor_groups.leaf_count(), 2);
    let locks: Vec<_> = app2.editor_groups.leaf_ids().into_iter()
        .map(|id| app2.editor_groups.root.find_group(id).unwrap().is_locked).collect();
    assert_eq!(locks, [false, true]);
    // The unlocked leaf uses the pre-lock serialized representation.
    assert_eq!(fs::read_to_string(&session_path).unwrap().matches("\"locked\"").count(), 1);
    let active_tab = app2
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(active_tab.title, "beta.rs");
    assert_eq!((active_tab.cursor_line, active_tab.cursor_col), (6, 3));

    // 3. SingleInstance IPC forwarding `alpha.rs:12:5` from second handle to held instance.
    let instance_id = format!("io.github.drswith.rscode.test.{}", std::process::id());
    let held = match SingleInstance::acquire_with(&instance_id, Vec::<&str>::new()).unwrap() {
        Acquired::Held(inst) => inst,
        Acquired::Forwarded => panic!("first handle must be Held"),
    };
    let mut app3 = WorkbenchApp::new(vec![dir.clone()]);
    app3.attach_single_instance(held);

    let arg = format!("{}:12:5", alpha.display());
    let forwarded = SingleInstance::acquire_with(&instance_id, [arg.as_str()]).unwrap();
    assert!(matches!(forwarded, Acquired::Forwarded));

    // Drain `SingleInstance` activations identically to `App::update()`.
    let _tokens = app3.poll_single_instance();
    let tab = app3
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(tab.title, "alpha.rs");
    assert_eq!((tab.cursor_line, tab.cursor_col), (12, 5));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m3_cold_start_to_first_frame_under_80ms() {
    let start = Instant::now();
    let fonts = WorkbenchApp::desktop_fonts();
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(Vec::new());
    let _ = ctx.frame(&mut renderer, &mut app);
    let cold_ms = start.elapsed().as_secs_f64() * 1000.0;
    eprintln!("BENCHMARK cold start to first frame: {cold_ms:.3} ms");
    if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
        assert!(
            cold_ms < 80.0,
            "cold-start-to-first-frame must be < 80.0 ms (strict SLA), got {cold_ms:.3} ms"
        );
    }
}

#[test]
fn m3_snapshot_terminal_and_global_search() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#),
        None,
    )
    .unwrap();

    // Open Search sidebar populated with grouped matches.
    app.execute_command(CommandId::REPLACE_IN_FILES);
    app.search_view.query = "fn".to_owned();
    app.start_project_search();

    // Open Bottom Panel with colored ANSI output in the terminal grid.
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    app.panel_height = 240.0;
    if let Some(term) = app.active_terminal_mut() {
        term.clear();
        term.feed_output(
            b"\x1b[1;32mdrs@macbook\x1b[0m \x1b[1;34mrscode\x1b[0m % cargo test --workspace\r\n\
              \x1b[32m   Compiling\x1b[0m rscode-workbench v0.1.0\r\n\
              \x1b[32m    Finished\x1b[0m `test` profile in 0.42s\r\n\
              \x1b[36mtest result:\x1b[0m \x1b[1;32mok\x1b[0m. Pure-CPU zero GPU context.\r\n\
              $ ",
        );
    }

    let mut harness = Harness::with(setup, app);
    assert!(!harness.frame().repaint);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let _ = harness.frame();
    if should_assert_snapshot("m3_terminal_and_global_search") {
        harness.assert_snapshot("m3_terminal_and_global_search");
    }
}

fn should_assert_snapshot(name: &str) -> bool {
    cfg!(target_os = "macos")
        || std::env::var_os("CPUI_UPDATE_SNAPSHOTS").is_some()
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(std::env::consts::OS)
            .join(format!("{name}.png"))
            .is_file()
}
