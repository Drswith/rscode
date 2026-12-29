//! Headless terminal interactions adapted from rokartur/rscode edb1012d.
use cpui::Rect;
use cpui_test::{Harness, Setup};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};

pub type Desktop = Harness<WorkbenchApp>;

pub fn terminal(settings: &str) -> Desktop {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.apply_settings_jsonc(Some(settings), None).unwrap();
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts), app);
    h.settle();
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert_eq!(h.app.terminals().len(), 1);
    assert!(h.app.terminal_focused);
    assert!(h.app.active_terminal().unwrap().child_pid().is_none());
    h
}

pub fn pane(h: &Desktop) -> Rect {
    h.app.terminal_pane_snapshot(0).unwrap().last_rect
}

pub fn history(smooth: bool) -> Desktop {
    use std::fmt::Write;
    let mut h = terminal(&format!(
        r#"{{"workbench.panel.defaultLocation":"right","terminal.integrated.smoothScrolling":{smooth}}}"#
    ));
    h.app.panel_location = rscode_workbench::PanelLocation::Right;
    h.settle();
    let mut output = String::new();
    for i in 0..200 {
        write!(output, "Line {i}\r\n").unwrap()
    }
    let term = h.app.active_terminal_mut().unwrap();
    term.clear();
    term.feed_output(output.as_bytes());
    term.scroll_display(i32::MAX);
    h.settle();
    assert!(h.app.active_terminal().unwrap().scrollback_len() > 100);
    assert_eq!(viewport_y(&h), 0);
    h
}

// Upstream xterm viewportY counts from the first scrollback line. RSCode's
// display_offset is measured from the bottom, including during animations.
pub fn viewport_y(h: &Desktop) -> usize {
    let term = h.app.active_terminal().unwrap();
    term.scrollback_len() - term.display_offset()
}

pub fn wheel(h: &mut Desktop, rows: f32) {
    let r = pane(h);
    let dy = rows * h.app.terminal_settings().line_height;
    h.scroll_at((r.x + r.w / 2., r.y + r.h / 2.), 0., dy);
}
