//! Terminal interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#![cfg(unix)]
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{App, Frame, Key, Rect, Shortcut, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_terminal::TerminalSession;
use rscode_workbench::{
    WorkbenchApp,
    terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y, format_terminal_tab_title},
};
use rscode_workspace::{CommandId, Platform};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use support::{Fixture, center, desktop, fixture, label};

fn isolated(tmp: &Fixture, paths: Vec<PathBuf>, settings: serde_json::Value) -> WorkbenchApp {
    fs::write(tmp.0.join("settings.json"), settings.to_string()).unwrap();
    let mut core = WorkbenchApp::with_options(
        paths,
        Platform::WindowsLinux,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    core.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    core.apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    core
}

// Preserve the session ID, dimensions and active pane when swapping in the
// isolated echo process. Workbench live spawning stays disabled on this path.
fn attach(t: &mut TerminalSession, cwd: &std::path::Path) {
    assert!(t.child_pid().is_none());
    *t = TerminalSession::spawn_with_options(
        cwd,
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
    assert!(t.child_pid().is_some());
}

fn text(app: &WorkbenchApp, row: i32) -> String {
    let t = app.active_terminal().unwrap();
    t.selection_text((row, 0), (row, t.cols - 1))
        .trim_end()
        .to_owned()
}

#[test]
#[ignore = "explicit difference suite"]
fn term_extra_outside_cwd_keeps_first_root_title() {
    let tmp = fixture();
    for d in ["outside", "a", "b"] {
        fs::create_dir(tmp.0.join(d)).unwrap();
    }
    let mut app = isolated(
        &tmp,
        vec![],
        serde_json::json!({"terminal.integrated.tabs.title":"${workspaceFolderName}"}),
    );
    app.execute_command(CommandId::TOGGLE_TERMINAL);
    let t = app.active_terminal_mut().unwrap();
    attach(t, &tmp.0.join("outside"));
    let pid = t.child_pid().unwrap();
    let mut h = desktop(app);
    let title = |h: &support::Desktop| {
        let app = &h.app;
        let s = app.terminal_settings();
        assert_eq!(s.tabs_title, "${workspaceFolderName}");
        let name = format_terminal_tab_title(
            &s.tabs_title,
            app.active_terminal().unwrap(),
            &s.tabs_separator,
        );
        let panel = h.app.last_layout.panel_rect.unwrap();
        label(h, panel, &name);
        name
    };
    assert_ne!(title(&h), "a");
    let a = h.app.add_root_folder(tmp.0.join("a"), None);
    let b = h.app.add_root_folder(tmp.0.join("b"), None);
    h.settle();
    assert_eq!(h.app.multi_root().roots()[0].id, a);
    let initial = title(&h);
    h.app.move_root_folder(b, 0).unwrap();
    h.settle();
    assert_eq!(h.app.multi_root().roots()[0].id, b);
    assert_eq!(h.app.active_terminal().unwrap().child_pid(), Some(pid));
    let after = title(&h);
    assert!(
        initial == "a" && after == "a",
        "[RK-5801] terminal outside both folders should retain a after reordering, got {initial} then {after}"
    );
}

// Supply the ordinary clipboard inside the current offscreen frame. There
// is no native clipboard or desktop driver. A drag separately establishes
// the real terminal selection; cpui exposes no system PRIMARY clipboard.
struct Local {
    core: WorkbenchApp,
    ordinary: &'static str,
}

impl App for Local {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.copy_text(self.ordinary);
        self.core.ui(ui);
    }
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.core.paint(tag, frame, rect);
    }
}
type Echo = Harness<Local>;

fn echo(tmp: &Fixture, ordinary: &'static str) -> Echo {
    let mut core = isolated(tmp, vec![], serde_json::json!({}));
    let mut fonts = cpui_test::fonts();
    core.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(
        Setup::new().size(1024, 768).motion(false).fonts(fonts),
        Local { core, ordinary },
    );
    h.settle();
    h.app.core.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert!(h.app.core.terminal_focused);
    let t = h.app.core.active_terminal_mut().unwrap();
    attach(t, &tmp.0);
    h.settle();
    h
}

fn wait(h: &mut Echo, done: impl Fn(&Echo) -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done(h) {
        assert!(Instant::now() < until, "missing PTY response");
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
    }
}

fn pane(h: &Echo) -> Rect {
    h.app.core.terminal_pane_snapshot(0).unwrap().last_rect
}

fn select(h: &mut Echo, bytes: &[u8], end: (i32, u16), expected: &str) {
    h.app.core.active_terminal_mut().unwrap().feed_output(bytes);
    h.settle();
    let r = pane(h);
    let snap = h.app.core.terminal_pane_snapshot(0).unwrap();
    let dx = (r.w - 2. * TERMINAL_PAD_X) / f32::from(h.app.core.active_terminal().unwrap().cols);
    let point = |(row, col): (i32, u16)| {
        (
            r.x + TERMINAL_PAD_X + (f32::from(col) + 0.25) * dx,
            r.y + TERMINAL_PAD_Y + (row as f32 + 0.25) * snap.line_height,
        )
    };
    h.drag_at(point((0, 0)), point(end));
    h.settle();
    let (start, stop) = h
        .app
        .core
        .terminal_pane_snapshot(0)
        .unwrap()
        .selection
        .unwrap();
    let t = h.app.core.active_terminal().unwrap();
    assert_eq!(t.selection_text(start, stop), expected);
    assert_eq!(h.output().clipboard.as_deref(), Some("copied"));
    assert_eq!(t.cursor_state().col, 0);
}

fn enter(h: &mut Echo, first: u16) {
    assert!(h.app.core.terminal_focused);
    h.key(Key::Enter);
    wait(h, |h| {
        h.app.core.active_terminal().unwrap().cursor_state().row >= first + 2
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn term_extra_shift_insert_delivers_drag_selection() {
    let tmp = fixture();
    let mut h = echo(&tmp, "copied");
    select(&mut h, b"selected\r\n", (0, 7), "selected");
    h.shortcut(Shortcut::new(Key::Insert).shift());
    enter(&mut h, 1);
    assert!(
        text(&h.app.core, 2) == "selected",
        "[RK-5802] Shift+Insert did not deliver selected to the PTY with copied on the ordinary clipboard"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_extra_middle_click_delivers_multiline_selection() {
    let tmp = fixture();
    let mut h = echo(&tmp, "copied");
    select(&mut h, b"a\r\nb\r\n", (2, 0), "a\nb\n");
    let pos = center(pane(&h));
    h.middle_click_at(pos);
    h.settle();
    // A final marker and Enter let us positively observe an empty delivery.
    // Both input echo and cat's output should contain two complete lines.
    h.type_text("end");
    enter(&mut h, 2);
    wait(&mut h, |h| {
        (2..=7)
            .filter(|r| text(&h.app.core, *r).ends_with("end"))
            .count()
            >= 2
    });
    let mut lines = (2..=7).map(|r| text(&h.app.core, r)).collect::<Vec<_>>();
    lines.sort();
    assert!(
        lines == ["a", "a", "b", "b", "end", "end"],
        "[RK-5803] default middle click did not send both complete selected lines to the PTY"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_extra_paste_selection_recovers_focus() {
    let tmp = fixture();
    let mut h = echo(&tmp, "copied");
    select(&mut h, b"selected\r\n", (0, 7), "selected");
    h.app
        .core
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at((530., 240.));
    h.settle();
    assert!(!h.app.core.terminal_focused);
    assert!(
        h.app
            .core
            .terminal_pane_snapshot(0)
            .unwrap()
            .selection
            .is_some()
    );
    h.app
        .core
        .execute_command(CommandId("workbench.action.terminal.pasteSelection"));
    h.settle();
    assert!(
        h.app.core.terminal_focused,
        "[RK-5804] pasteSelection after dragging selected and focusing a text editor did not refocus the terminal"
    );
    enter(&mut h, 1);
    assert_eq!(text(&h.app.core, 2), "selected");
}

#[test]
#[ignore = "explicit difference suite"]
fn term_extra_paste_waits_before_following_input() {
    let tmp = fixture();
    let mut h = echo(&tmp, "a\nb");
    assert!(!h.app.core.active_terminal().unwrap().bracketed_paste());
    h.shortcut(Shortcut::command('v'));
    h.type_text("x");
    h.settle();
    let prompt = "Are you sure you want to paste 2 lines of text into the terminal?";
    wait(&mut h, |h| {
        h.find(Role::Label, prompt).is_some()
            || (text(&h.app.core, 0) == "a" && (1..=3).any(|r| text(&h.app.core, r).contains('x')))
    });
    let t = h.app.core.active_terminal().unwrap();
    assert!(
        h.find(Role::Label, prompt).is_some()
            && t.cursor_state().row == 0
            && t.cursor_state().col == 0,
        "[RK-5805] the PTY received multiline paste and the following x before a confirmation prompt"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_extra_osc633_git_failure_offers_fix() {
    let tmp = fixture();
    let mut h = echo(&tmp, "");
    // The command and error are inert terminal output bytes. No git invocation.
    let suggestion = "git push --set-upstream origin feat";
    let output = format!(
        "\x1b]633;A\x07$ \x1b]633;B\x07git push\r\n\x1b]633;E;git push\x07\x1b]633;C\x07fatal: The current branch feat has no upstream branch.\r\n\r\n    {suggestion}\r\n\r\n\x1b]633;D;128\x07\x1b]633;A\x07$ \x1b]633;B\x07"
    );
    h.app
        .core
        .active_terminal_mut()
        .unwrap()
        .feed_output(output.as_bytes());
    h.settle();
    assert_eq!(text(&h.app.core, 0), "$ git push");
    assert_eq!(text(&h.app.core, 3).trim(), suggestion);
    assert_eq!(text(&h.app.core, 5), "$");
    h.app
        .core
        .execute_command(CommandId("workbench.action.terminal.showQuickFixes"));
    h.settle();
    let action = format!("Run: {suggestion}");
    assert!(
        h.find(Role::Label, "Quick Fix").is_some() && h.find(Role::Label, &action).is_some(),
        "[RK-5806] a failed OSC 633 git push did not offer Run: git push --set-upstream origin feat"
    );
    h.app
        .core
        .execute_command(CommandId("acceptSelectedCodeAction"));
    h.advance(Duration::from_millis(200));
    wait(&mut h, |h| {
        h.app.core.active_terminal().unwrap().cursor_state().row >= 7
    });
    assert_eq!(text(&h.app.core, 6), suggestion);
    assert!(h.find(Role::Label, &action).is_none());
}
