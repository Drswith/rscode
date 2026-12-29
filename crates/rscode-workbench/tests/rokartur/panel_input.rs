//! Real PTY input. A fixed echo-only program receives synthetic Unicode input.
//! No shell, profile or command parsing. Upstream attribution in rokartur_panel.rs.
use super::{CommandId, Key, center};
use cpui::{App, Frame, Rect, Shortcut, Ui};
use cpui_test::{Harness, Setup};
use rscode_terminal::{TermCellFlags, TerminalSession};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use std::time::{Duration, Instant};

// A frame-local clipboard has priority over the native clipboard in Ui::clipboard_text.
// Context::frame only returns this value in FrameOutput. There is no desktop AppView.
struct EchoWorkbench {
    core: WorkbenchApp,
    clip: &'static str,
}
impl std::ops::Deref for EchoWorkbench {
    type Target = WorkbenchApp;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}
impl std::ops::DerefMut for EchoWorkbench {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
}
impl App for EchoWorkbench {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.copy_text(self.clip);
        self.core.ui(ui);
    }
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.core.paint(tag, frame, rect);
    }
}
type Desktop = Harness<EchoWorkbench>;
fn pane(h: &Desktop) -> Rect {
    h.app.terminal_pane_snapshot(0).unwrap().last_rect
}
fn wait_for(h: &mut Desktop, ready: impl Fn(&WorkbenchApp) -> bool) {
    let start = Instant::now();
    while !ready(&h.app) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "missing terminal echo"
        );
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
    }
}
fn echo() -> Desktop {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(
        Setup::new().size(1024, 768).fonts(fonts).motion(false),
        EchoWorkbench {
            core: app,
            clip: "",
        },
    );
    h.app.apply_settings_jsonc(Some(r#"{"terminal.integrated.shell.osx":"/bin/cat","terminal.integrated.shell.linux":"/bin/cat"}"#),None).unwrap();
    assert_eq!(
        h.app.terminal_settings().shell_override.as_deref(),
        Some("/bin/cat")
    );
    h.app.enable_live_pty();
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert!(h.app.terminal_focused);
    let term = h.app.active_terminal().unwrap();
    assert!(term.child_pid().is_some());
    assert_eq!(term.process_title(), "cat");
    h
}
fn row(term: &TerminalSession, n: u16) -> String {
    term.visible_row(n)
        .iter()
        .filter(|c| !c.flags.contains(TermCellFlags::WIDE_SPACER))
        .map(|c| c.ch)
        .collect::<String>()
        .trim_end()
        .to_owned()
}
fn delivered(h: &mut Desktop, slot: usize, expected: &str) {
    h.key(Key::Enter);
    // Canonical PTYs echo the line first, then cat writes the same line back.
    wait_for(h, |app| app.terminals()[slot].cursor_state().row >= 2);
    let t = &h.app.terminals()[slot];
    assert_eq!(row(t, 1), expected);
}
#[test]
fn hangul_and_telex_send_only_the_final_text_once() {
    let mut h = echo();
    for (marks, text) in [
        (&["ㅎ", "하", "한", "한ㄱ"][..], "한"),
        (&["ㄱ", "그", "글"][..], "글"),
        (&["a", "â", "ấ"][..], "ấ"),
    ] {
        for mark in marks {
            h.compose(mark);
        }
        h.type_text(text);
    }
    delivered(&mut h, 0, "한글ấ");
}
#[test]
fn marked_text_is_shown_and_not_written_until_commit() {
    let mut h = echo();
    h.compose("tiế");
    h.type_text("tiếng");
    delivered(&mut h, 0, "tiếng");
}
#[test]
fn linux_terminal_ime_commits_only_to_its_focused_pane() {
    let mut h = echo();
    h.app.execute_command(CommandId::TERMINAL_SPLIT);
    h.settle();
    assert_eq!(h.app.last_terminal_pane_count(), 2);
    assert!(
        h.app
            .terminals()
            .iter()
            .all(|t| t.child_pid().is_some() && t.process_title() == "cat")
    );
    h.type_text("Привет, Ёж!");
    delivered(&mut h, 1, "Привет, Ёж!");
    assert_eq!(row(&h.app.terminals()[0], 0), "");
    h.click_at(center(pane(&h)));
    h.settle();
    h.type_text("№1");
    delivered(&mut h, 0, "№1");
    assert_eq!(row(&h.app.terminals()[1], 2), "");
}
#[test]
fn a_rejected_commit_still_ends_the_composition() {
    let mut h = echo();
    h.compose("Việt");
    h.type_text("");
    h.type_text("new");
    delivered(&mut h, 0, "new");
}
#[test]
fn a_key_without_a_key_code_reaches_the_pty() {
    let mut h = echo();
    h.type_text("á");
    delivered(&mut h, 0, "á");
}
fn paste(h: &mut Desktop, text: &'static str) {
    h.app.clip = text;
    h.shortcut(Shortcut::command('v'));
    h.settle();
}
#[test]
#[ignore = "explicit difference suite"]
fn a_paste_tells_the_host_the_selection_is_cleared() {
    use rscode_workbench::terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
    let mut h = echo();
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"some output");
    h.settle();
    let r = pane(&h);
    let p = (r.x + TERMINAL_PAD_X + 1., r.y + TERMINAL_PAD_Y + 1.);
    h.drag_at(p, (p.0 + 40., p.1));
    h.settle();
    assert!(h.app.terminal_pane_snapshot(0).unwrap().selection.is_some());
    paste(&mut h, "abc");
    assert!(
        h.app.terminal_pane_snapshot(0).unwrap().selection.is_none(),
        "[RK-1207] pasting copied text does not clear the active terminal selection"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_multi_line_prompt_answers() {
    let mut h = echo();
    paste(&mut h, "a\nb");
    assert!(
        h.find(super::Role::Label, "Preview:\na\nb").is_some(),
        "[RK-1222] pasting the two-line fixture does not show a multiline preview"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn paste_and_right_click_paste_check_the_text() {
    let mut h = echo();
    h.app.clip = "echo hi\n";
    h.app.apply_settings_jsonc(Some(r#"{"terminal.integrated.rightClickBehavior":"paste","terminal.integrated.shell.osx":"/bin/cat","terminal.integrated.shell.linux":"/bin/cat"}"#),None).unwrap();
    h.settle();
    h.secondary_click_at(center(pane(&h)));
    h.settle();
    assert!(
        super::active_menu_rect().is_none(),
        "[RK-1223] rightClickBehavior=paste opens a context menu instead of pasting the fixture line"
    );
    delivered(&mut h, 0, "echo hi");
}
#[test]
#[ignore = "explicit difference suite"]
fn middle_click_pastes_with_middle_click_behavior_paste() {
    let mut h = echo();
    h.app.clip = "echo hi";
    h.app.apply_settings_jsonc(Some(r#"{"terminal.integrated.middleClickBehavior":"paste","terminal.integrated.shell.osx":"/bin/cat","terminal.integrated.shell.linux":"/bin/cat"}"#),None).unwrap();
    h.settle();
    h.middle_click_at(center(pane(&h)));
    h.settle();
    h.key(Key::Enter);
    wait_for(&mut h, |app| app.terminals()[0].cursor_state().row >= 2);
    assert!(
        row(&h.app.terminals()[0], 1) == "echo hi",
        "[RK-1224] middleClickBehavior=paste did not deliver the fixture line to the echo PTY"
    );
}
#[test]
fn a_bracketed_paste_does_not_ask() {
    let mut h = echo();
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"\x1b[?2004h");
    assert!(h.app.active_terminal().unwrap().bracketed_paste());
    paste(&mut h, "a\nb");
    h.key(Key::Enter);
    wait_for(&mut h, |app| app.terminals()[0].cursor_state().row >= 4);
    let lines = (0..4)
        .map(|n| row(&h.app.terminals()[0], n))
        .collect::<Vec<_>>();
    assert!(lines.iter().any(|l| l.contains("200~a")));
    assert!(lines.iter().any(|l| l.contains("b^[[201~")));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_commit_refused_by_the_focus_gate_ends_the_composition() {
    let mut h = echo();
    h.compose("한");
    h.secondary_click_at(center(pane(&h)));
    h.settle();
    assert!(super::active_menu_rect().is_some());
    h.type_text("한");
    h.key(Key::Escape);
    h.settle();
    h.click_at(center(pane(&h)));
    h.type_text("next");
    h.settle();
    h.key(Key::Enter);
    wait_for(&mut h, |app| app.terminals()[0].cursor_state().row >= 2);
    assert!(
        row(&h.app.terminals()[0], 1) == "next",
        "[RK-1229] an IME commit reaches the PTY while the terminal context menu owns focus"
    );
}
