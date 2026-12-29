//! Headless panel interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::Key;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::{env, fs, path::Path, process::Command, time::Duration};
use support::{Desktop, center, desktop, fixture, icon, label, shortcut, wait_for};

#[cfg(unix)]
// Only synthetic UTF-8 and key events reach this PTY. No shell parses them.
fn echo() -> (support::Fixture, Desktop) {
    let root = fixture();
    let mut h = support::sample();
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    let t = h.app.active_terminal_mut().unwrap();
    assert!(t.child_pid().is_none());
    *t = rscode_terminal::TerminalSession::spawn_with_options(
        &root.0,
        rscode_terminal::TerminalSpawnOptions {
            id: t.id,
            title: None,
            shell: Some("/bin/cat".into()),
            args: vec![],
            cols: t.cols,
            rows: t.rows,
            palette: Default::default(),
            scrollback_limit: 100,
            wake: Box::new(|| {}),
        },
    )
    .unwrap();
    h.frame();
    h.settle();
    assert!(h.app.terminal_focused);
    (root, h)
}

#[cfg(unix)]
fn row(app: &WorkbenchApp, line: i32) -> String {
    let term = app.active_terminal().unwrap();
    term.selection_text((line, 0), (line, term.cols - 1))
        .trim_end()
        .to_owned()
}

#[cfg(unix)]
#[test]
fn terminal_hangul_commit_then_enter_and_escape() {
    let (_root, mut h) = echo();
    h.compose("한");
    h.type_text("한");
    h.key(Key::Enter);
    wait_for(&mut h, |a| {
        a.active_terminal().unwrap().cursor_state().row >= 2
    });
    assert_eq!(row(&h.app, 0), "한");
    assert_eq!(row(&h.app, 1), "한");
    h.compose("한");
    h.type_text("한");
    h.key(Key::Escape);
    // This extra character makes arrival of the preceding Escape observable.
    h.type_text("x");
    wait_for(&mut h, |a| row(a, 2).ends_with('x'));
    assert_eq!(row(&h.app, 2), "한^[x");
}
// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_PANEL11_CASE").as_deref() == Ok(name) {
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
        .env("RSCODE_PANEL11_CASE", name)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("XDG_CONFIG_HOME", root)
        .env("GIT_CONFIG_GLOBAL", root.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_TEMPLATE_DIR", &hooks)
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
        .env("GIT_CONFIG_KEY_2", "commit.gpgSign")
        .env("GIT_CONFIG_VALUE_2", "false")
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

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn repo(dir: &Path, files: &[&str]) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--template=", "-b", "main"]);
    git(dir, &["config", "user.name", "Fixture"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    for name in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "a\n").unwrap();
    }
    git(dir, &["add", "--", "."]);
    git(dir, &["commit", "--allow-empty", "-m", "initial"]);
}

fn open_scm(root: &Path) -> Desktop {
    let dir = root.join("Changes");
    repo(&dir, &["a.txt"]);
    fs::write(dir.join("a.txt"), "file text").unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![dir],
        Platform::MacOs,
        Some(root.join("settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(root.join("History"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    h.app.execute_command(CommandId::VIEW_SCM);
    wait_for(&mut h, |a| {
        a.scm_view().snapshot().is_some() && a.scm_view().commit_input_rect.is_some()
    });
    h.frame();
    h.settle();
    h
}

// Read the actual input field presented to assistive technology.
fn scm_control(h: &Desktop) -> cpui::accesskit::Node {
    let area = h.app.scm_view().commit_input_rect.unwrap();
    [Role::TextInput, Role::MultilineTextInput]
        .into_iter()
        .flat_map(|r| h.all(r))
        .find(|e| area.contains(e.center().0, e.center().1))
        .unwrap()
        .node
}

fn msg(h: &Desktop) -> String {
    scm_control(h).value().unwrap_or("").to_owned()
}

fn scm_input(h: &mut Desktop, text: &str) {
    h.click_at(center(h.app.scm_view().commit_input_rect.unwrap()));
    h.settle();
    assert!(h.app.scm_view().commit_input_focused);
    h.type_text(text);
    h.settle();
    assert_eq!(msg(h), text);
}

fn active_text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}

// RSCode exposes raw body expansion at the active cursor. The tests call
// this public entry point with the SCM field focused and observe both fields.
// No command argument emulation or extension RPC is used.
#[test]
#[ignore = "explicit difference suite"]
fn scm_snippet_wraps_the_selected_message_without_editing_the_file() {
    isolated(|root| {
        let mut h = open_scm(root);
        scm_input(&mut h, "fix");
        shortcut(&mut h, "cmd-a");
        assert!(h.app.scm_view().commit_input_focused);
        assert_eq!(active_text(&h), "file text");
        assert!(
            h.app
                .expand_snippet_at_active_cursor("feat($TM_SELECTED_TEXT): ${1:subject}")
        );
        h.frame();
        h.settle();
        assert!(
            msg(&h) == "feat(fix): subject" && active_text(&h) == "file text",
            "[RK-9102] Expanding the selected SCM text should show feat(fix): subject in the message and leave the open file unchanged"
        );
        h.type_text("wrap");
        h.settle();
        assert_eq!(msg(&h), "feat(fix): wrap");
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_multiline_snippet_uses_the_commit_line_and_indentation() {
    isolated(|root| {
        let mut h = open_scm(root);
        // Match the upstream set_value precondition. Pasting into an empty
        // single-line control would normalize away the newline before this case.
        h.app.scm_view_mut().commit_message = "a\n  x".into();
        h.frame();
        h.settle();
        let r = h.app.scm_view().commit_input_rect.unwrap();
        h.click_at((r.right() - 15., r.bottom() - 10.));
        h.key(Key::End);
        h.settle();
        assert!(h.app.scm_view().commit_input_focused);
        assert_eq!(msg(&h), "a\n  x");
        assert!(h.app.scm_view().commit_input_rect.unwrap().h > 26.);
        assert!(h.app.expand_snippet_at_active_cursor(
            "$TM_LINE_INDEX$TM_LINE_NUMBER:$TM_CURRENT_WORD:$TM_CURRENT_LINE\n\t${1:item}"
        ));
        h.frame();
        h.settle();
        assert!(
            msg(&h) == "a\n  x12:x:  x\n    item",
            "[RK-9103] A multiline SCM snippet should use the second line, current word x and four spaces before item"
        );
        h.type_text("wrap");
        h.settle();
        assert_eq!(msg(&h), "a\n  x12:x:  x\n    wrap");
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_snippet_tab_navigates_type_scope_subject() {
    isolated(|root| {
        let mut h = open_scm(root);
        scm_input(&mut h, "");
        assert!(
            h.app
                .expand_snippet_at_active_cursor("${1:type}(${2:scope}): ${3:subject}$0")
        );
        h.frame();
        h.settle();
        h.type_text("feat");
        h.key(Key::Tab);
        h.type_text("scm");
        h.settle();
        let first = msg(&h);
        h.shortcut(cpui::Shortcut::parse("shift-tab").unwrap());
        h.key(Key::Tab);
        h.key(Key::Tab);
        h.type_text("wrap");
        h.key(Key::Tab);
        h.settle();
        assert!(
            first == "feat(scm): subject" && msg(&h) == "feat(scm): wrap",
            "[RK-9104] Typing through SCM snippet tab stops should change the commit message to feat(scm): wrap"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_commit_hint_updates_when_rebound() {
    isolated(|root| {
        let mut h = open_scm(root);
        // git.commit is the native command bound to the SCM submit action.
        let initial = scm_control(&h);
        assert!(!initial.placeholder().unwrap().is_empty());
        h.app
            .apply_user_keybindings_jsonc(Some(r#"[{"key":"f8","command":"git.commit"}]"#.into()));
        assert_eq!(
            h.app
                .keymap
                .display_binding_for(CommandId::GIT_COMMIT)
                .as_deref(),
            Some("F8")
        );
        h.frame();
        h.settle();
        let actual = scm_control(&h);
        assert!(
            actual.placeholder().unwrap().contains("F8"),
            "[RK-9105] The commit placeholder should display the configured F8 shortcut"
        );
    });
}

#[cfg(unix)]
#[test]
#[ignore = "explicit difference suite"]
fn terminal_panel_focus_resumes_after_text_editing() {
    let (_root, mut h) = echo();
    let id = h.app.active_terminal().unwrap().id;
    h.type_text("initial");
    h.key(Key::Enter);
    wait_for(&mut h, |a| {
        a.active_terminal().unwrap().cursor_state().row >= 2
    });
    assert_eq!(row(&h.app, 1), "initial");
    h.app
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at(center(h.app.last_layout.editor_rect));
    h.type_text("v");
    h.settle();
    let before = active_text(&h);
    assert!(before.contains('v'));
    h.app
        .execute_command(CommandId("workbench.action.terminal.focus"));
    h.frame();
    h.settle();
    h.type_text("x");
    h.key(Key::Enter);
    h.settle();
    if active_text(&h) == before && h.app.active_terminal().is_some_and(|t| t.id == id) {
        wait_for(&mut h, |a| {
            a.active_terminal().unwrap().cursor_state().row >= 4
        });
    }
    let shell_received_x =
        h.app.active_terminal().is_some_and(|t| t.id == id) && row(&h.app, 3) == "x";
    assert!(
        active_text(&h) == before && h.app.last_layout.panel_rect.is_some() && shell_received_x,
        "[RK-9106] After editing text, Focus Terminal should return typing to the same visible panel session"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_narrow_right_panel_preserves_120px_for_content() {
    let mut h = support::sample();
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.app.panel_location = rscode_workbench::PanelLocation::Right;
    // The rightmost grid slot includes the sash and outer margin. The test
    // measures the terminal's 360px content area, then drags it to 200px.
    h.app.panel_width = 360. + 4. + 4.;
    h.frame();
    h.settle();
    let drag = |h: &mut Desktop, delta: f32| {
        let s = h.app.last_layout.panel_sash.unwrap();
        let from = (s.x + s.gap / 2., s.y + s.length / 2.);
        let end = (from.0 + delta, from.1);
        h.move_to(from);
        h.press_at(from);
        h.move_to(end);
        h.release_at(end);
        h.settle();
    };
    let size = |h: &Desktop, w: f32| {
        assert_eq!(h.app.terminals().len(), 2);
        let pane = h.app.terminal_pane_snapshot(0).unwrap().last_rect;
        let area = h.app.last_layout.panel_rect.unwrap();
        assert_eq!(area.w, w);
        (pane.w, area.right() - 1. - pane.right())
    };
    let (wide, strip) = size(&h, 360.);
    drag(&mut h, 160.);
    let (narrow, collapsed) = size(&h, 200.);
    drag(&mut h, -160.);
    let (_, restored) = size(&h, 360.);
    assert!(wide > 120. && strip > 80.);
    assert!(
        narrow == 120. && collapsed < strip && restored == strip,
        "[RK-9107] Narrowing the right panel should clamp the tab list to retain 120 pixels of terminal content and widening should restore the list"
    );
}

// Pick the installed profile from the actual dropdown, with the editor
// preference set. This does not test newWithProfile command arguments.
fn named_profile() -> Desktop {
    use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;
    let mut h = support::sample();
    let key = if cfg!(windows) {
        "terminal.integrated.profiles.windows"
    } else if cfg!(target_os = "macos") {
        "terminal.integrated.profiles.osx"
    } else {
        "terminal.integrated.profiles.linux"
    };
    let shell = if cfg!(windows) {
        std::path::PathBuf::from(env::var_os("WINDIR").unwrap())
            .join("System32")
            .join("cmd.exe")
    } else {
        "/bin/cat".into()
    };
    let config = serde_json::json!({(key):{"Named":{"path":shell,"color":"terminal.ansiRed"}},"terminal.integrated.defaultLocation":"editor"});
    h.app
        .apply_settings_jsonc(Some(&config.to_string()), None)
        .unwrap();
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let chevron = label(
            &h,
            h.app.last_layout.panel_rect.unwrap(),
            &icon("chevron-down"),
        );
        h.click_at(center(chevron));
        h.settle();
        if let Some(area) = active_menu_rect()
            && h.find(Role::Label, "Named").is_some()
        {
            h.click_at(center(label(&h, area, "Named")));
            h.settle();
            break;
        }
        h.key(Key::Escape);
        h.settle();
        assert!(
            std::time::Instant::now() < until,
            "missing Named in terminal menu"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    h.move_to((520., 150.));
    h.settle();
    assert!(active_menu_rect().is_none());
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_named_profile_at_editor_location() {
    let h = named_profile();
    assert!(h.find(Role::Label, "Named").is_some());
    let editor = h.app.last_layout.editor_rect;
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("Named") && editor.contains(e.center().0, e.center().1)),
        "[RK-9108] Choosing Named with the editor location should open a Named terminal in the editor area"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_named_profile_uses_ansi_red_for_its_icon() {
    let h = named_profile();
    let title = h.get(Role::Label, "Named").rect();
    let terminal = icon("terminal");
    let r = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            let pos = e.rect();
            e.name() == Some(terminal.as_str())
                && pos.y == title.y
                && pos.right() <= title.x
                && pos.right() + 6. > title.x
        })
        .unwrap()
        .rect();
    let frame = h.snapshot();
    let red = h.app.colors.terminal_ansi[1];
    let mut pixels = Vec::new();
    for y in r.y as usize..r.bottom() as usize {
        for x in r.x as usize..r.right() as usize {
            let [_, r, g, b] = frame.pixels[y * frame.width as usize + x].to_be_bytes();
            pixels.push((r, g, b));
        }
    }
    assert!(
        pixels.iter().any(|p| *p != pixels[0]),
        "terminal glyph has no ink"
    );
    assert!(
        pixels.contains(&(red.r, red.g, red.b)),
        "[RK-9109] The Named terminal tab icon should use the configured terminal.ansiRed color"
    );
}
