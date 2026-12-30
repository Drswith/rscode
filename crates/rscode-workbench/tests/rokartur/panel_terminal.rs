//! Terminal panel interactions. Upstream attribution in rokartur_panel.rs.
use super::terminal_fixture::{history, pane, terminal, viewport_y, wheel};
use super::{
    CommandId, Desktop, Key, VscMenuEntry, active_menu_entries, active_menu_rect, center, click,
    configure, copy, find, icon, label, menu, panel, sample,
};
use rscode_workbench::terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
use std::time::Duration;

pub(super) fn select(h: &mut Desktop, from: usize, to: usize) {
    let r = pane(h);
    let dx = (r.w - 2. * TERMINAL_PAD_X) / f32::from(h.app.active_terminal().unwrap().cols);
    let cell = |i: usize| {
        (
            r.x + TERMINAL_PAD_X + (i as f32 + 0.25) * dx,
            r.y + TERMINAL_PAD_Y + 2.,
        )
    };
    h.drag_at(cell(from), cell(to));
    h.settle();
}
fn seed(text: &[u8]) -> Desktop {
    let mut h = terminal("{}");
    let t = h.app.active_terminal_mut().unwrap();
    t.clear();
    t.feed_output(text);
    h.settle();
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn shift_drag_selects_instead_of_reporting_to_the_terminal() {
    let mut h = seed(b"abcdef\r\n123456\x1b[?1002h\x1b[?1006h");
    h.hold_shift(true);
    select(&mut h, 2, 4);
    h.hold_shift(false);
    let selected = copy(&mut h);
    assert!(
        selected.as_deref() == Some("cd"),
        "[RK-1216] Shift-drag from column 2 to column 4 should copy cd, got {selected:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn copy_and_clear_selection_copies_the_text_and_clears() {
    let mut h = seed(b"some output");
    select(&mut h, 0, 20);
    assert!(h.app.terminal_pane_snapshot(0).unwrap().selection.is_some());
    h.app
        .execute_command(CommandId("workbench.action.terminal.copyAndClearSelection"));
    let output = h.frame();
    assert!(
        h.app.terminal_pane_snapshot(0).unwrap().selection.is_none(),
        "[RK-1205] copyAndClearSelection leaves the selected terminal cells highlighted"
    );
    assert_eq!(
        output.clipboard.as_deref().map(str::trim_end),
        Some("some output")
    );
}
fn two() -> Desktop {
    let mut h = terminal("{}");
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    assert_eq!(h.app.terminals().len(), 2);
    h
}
#[test]
fn the_initial_hint_stays_when_the_terminal_loses_focus() {
    let mut h = two();
    let before = find(&h, "Don't show").unwrap();
    h.app
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at((530., 240.));
    h.settle();
    assert!(!h.app.terminal_focused);
    let after = find(&h, "Don't show").unwrap();
    assert_eq!(before.y, after.y);
    assert_eq!(after.y, label(&h, panel(&h), "Split Terminal · ").y);
}
#[test]
#[ignore = "explicit difference suite"]
fn paste_selection_with_an_empty_selection_clipboard_still_focuses_the_terminal() {
    let mut h = terminal("{}");
    h.app
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at((530., 240.));
    h.settle();
    assert!(!h.app.terminal_focused);
    h.app
        .execute_command(CommandId("workbench.action.terminal.pasteSelection"));
    h.settle();
    assert!(
        h.app.terminal_focused,
        "[RK-1208] pasteSelection with no primary clipboard text does not focus the panel terminal"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_terminal_tab_changes_its_color_and_icon() {
    let mut h = two();
    let tab = label(&h, panel(&h), "shell");
    h.secondary_click_at(center(tab));
    h.settle();
    let rows = menu();
    assert!(
        rows.iter().any(|s| s.contains("Change Color"))
            && rows.iter().any(|s| s.contains("Change Icon")),
        "{rows:?}"
    );
    h.key(Key::Escape);
    h.settle();
    h.app
        .execute_command(CommandId("workbench.action.terminal.changeColor"));
    h.settle();
    assert!(
        h.app.quick_input_open,
        "[RK-1209] Change Color on a terminal tab does not open a color picker"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_new_terminal_opens_in_the_editor_area_when_that_is_its_default_location() {
    let mut h = sample();
    configure(
        &mut h,
        r#"{"terminal.integrated.defaultLocation":"editor"}"#,
    );
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    assert!(
        h.app.terminal_split_groups().is_empty(),
        "[RK-1210] terminal.integrated.defaultLocation=editor still creates a panel group"
    );
}
#[test]
fn panel_title_split_targets_the_visible_terminal() {
    let mut h = terminal("{}");
    let id = h.app.active_terminal().unwrap().id;
    click(&mut h, &icon("split-horizontal"));
    assert_eq!(h.app.last_terminal_pane_count(), 2);
    let new = h.app.active_terminal().unwrap().id;
    assert_ne!(new, id);
    assert_eq!(h.app.terminal_split_pairs(), [(id, new)]);
    assert_eq!(h.app.terminal_split_groups().len(), 1);
}
#[test]
fn panel_title_kill_removes_the_visible_terminal() {
    let mut h = terminal("{}");
    let id = h.app.active_terminal().unwrap().id;
    click(&mut h, &icon("trash"));
    assert!(!h.app.terminals().iter().any(|t| t.id == id));
}
#[test]
#[ignore = "explicit difference suite"]
fn synchronized_output_holds_repaints_and_releases_on_end_or_timeout() {
    let mut h = seed(b"frame1");
    let row = |h: &Desktop| {
        h.app
            .active_terminal()
            .unwrap()
            .visible_row(0)
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    assert_eq!(row(&h), "frame1");
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"\x1b[?2026h\x1b[2J\x1b[Hpartial");
    h.frame();
    let mid = row(&h);
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b" more!\x1b[?2026l");
    h.frame();
    assert_eq!(row(&h), "partial more!");
    assert!(
        mid == "frame1",
        "[RK-1211] synchronized output mode 2026 exposes a partial frame before the release sequence"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn disabling_smooth_scrolling_keeps_the_current_wheel_animation() {
    let mut h = history(true);
    wheel(&mut h, 3.);
    h.advance(Duration::from_millis(40));
    let middle = viewport_y(&h);
    configure(
        &mut h,
        r#"{"workbench.panel.defaultLocation":"right","terminal.integrated.smoothScrolling":false}"#,
    );
    h.advance(Duration::from_millis(88));
    let target = viewport_y(&h);
    assert!(
        middle > 0 && middle < target,
        "[RK-1212] switching off smooth scrolling at 40ms shows no pending movement by 128ms"
    );
}
fn slider(h: &Desktop) -> (f32, f32) {
    let r = pane(h);
    let t = h.app.active_terminal().unwrap();
    let ratio = f32::from(t.rows) / (f32::from(t.rows) + t.scrollback_len() as f32);
    (r.right() - 5., r.y + (r.h * ratio).max(20.) / 2.)
}
#[test]
#[ignore = "explicit difference suite"]
fn pressing_the_terminal_slider_before_the_first_frame_stops_smooth_scrolling() {
    let mut h = history(true);
    let p = slider(&h);
    wheel(&mut h, 3.);
    h.drag_at(p, (p.0, p.1 - 20.));
    h.advance(Duration::from_millis(128));
    assert!(
        viewport_y(&h) == 0,
        "[RK-1213] grabbing the top of the scrollbar immediately after a wheel notch leaves the viewport below the first line"
    );
}
fn drag_bar(h: &mut Desktop, x: f32, dy: f32) -> usize {
    let y = slider(h).1;
    h.move_to((x, y));
    h.press_at((x, y));
    assert_eq!(viewport_y(h), 0);
    h.move_to((x, y + dy));
    h.release_at((x, y + dy));
    let after = viewport_y(h);
    h.click_at((x, pane(h).bottom() - 1.));
    h.settle();
    after
}
#[test]
#[ignore = "explicit difference suite"]
fn the_terminal_scrollbar_drags_and_takes_track_presses() {
    let mut h = history(false);
    let x = slider(&h).0;
    let after = drag_bar(&mut h, x, 40.);
    assert!(
        after > 0,
        "[RK-1214] dragging 40px down the terminal right-side scrollbar area does not advance the first row"
    );
    assert_eq!(h.app.active_terminal().unwrap().display_offset(), 0);
    assert!(h.app.terminal_pane_snapshot(0).unwrap().selection.is_none());
}
#[test]
#[ignore = "explicit difference suite"]
fn the_window_edge_drags_and_presses_the_terminal_scrollbar() {
    let mut h = history(false);
    let x = h.snapshot().width as f32 - 1.;
    let after = drag_bar(&mut h, x, 5.);
    assert!(
        after > 0 && viewport_y(&h) > after,
        "[RK-1215] the right window edge does not forward a terminal scrollbar drag and track press"
    );
}
fn profiles() -> Desktop {
    let exe = std::env::current_exe().unwrap();
    let key = if cfg!(windows) {
        "terminal.integrated.profiles.windows"
    } else if cfg!(target_os = "macos") {
        "terminal.integrated.profiles.osx"
    } else {
        "terminal.integrated.profiles.linux"
    };
    // Executable path is only used by discovery. No profile can spawn a child in headless mode.
    let settings = serde_json::json!({(key):{"bash":null,"zsh":null,"fish":null,"tmux":null,"pwsh":null,"powershell":null,"cmd":null,"Named":{"path":exe},"Python":{"path":exe},"zsh\t":{"path":exe}}});
    let mut h = terminal(&settings.to_string());
    let start = std::time::Instant::now();
    loop {
        click(&mut h, &icon("chevron-down"));
        if menu().iter().any(|s| s == "Named") {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "profiles unavailable {:?}",
            menu()
        );
        h.key(Key::Escape);
        h.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    h
}
#[test]
fn the_new_terminal_dropdown_lists_each_profile_to_create_and_split() {
    let h = profiles();
    let bounds = active_menu_rect().unwrap();
    let title = label(&h, bounds, "Split Terminal with Profile");
    // menu.ts: row insets, label and shortcut padding, then 1.8em either side of the arrow.
    let chrome = 10. + 8. * 13. + 3.6 * 16.;
    assert!((bounds.w - title.w - chrome).abs() < 2., "{bounds:?} {title:?}");
    let entries = menu();
    assert_eq!(
        entries[..4],
        [
            "New Terminal",
            "(New Terminal Window)",
            "Split Terminal",
            "---"
        ]
    );
    let end = entries
        .iter()
        .position(|s| s == "Split Terminal with Profile >")
        .unwrap();
    let create = &entries[4..end];
    let split = active_menu_entries()
        .into_iter()
        .find_map(|e| match e {
            VscMenuEntry::Submenu {
                label, children, ..
            } if label == "Split Terminal with Profile" => Some(children),
            _ => None,
        })
        .unwrap();
    let split = split
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item {
                label,
                disabled: false,
                ..
            } => label,
            _ => panic!("unexpected menu item"),
        })
        .collect::<Vec<_>>();
    assert_eq!(create, split);
    assert_eq!(create.len(), 3);
    for name in ["Named", "zsh", "Python"] {
        assert!(create.iter().any(|s| s == name));
    }
}
#[test]
fn the_new_terminal_chevron_runs_the_chosen_profile() {
    let mut h = profiles();
    let r = active_menu_rect().unwrap();
    h.click_at(center(label(&h, r, "Named")));
    h.settle();
    assert!(active_menu_rect().is_none() && !h.app.quick_input_open);
    let session = h.app.active_terminal().unwrap();
    assert_eq!(session.process_title(), "Named");
    assert!(session.child_pid().is_none());
}
#[test]
#[ignore = "explicit difference suite"]
fn a_default_middle_click_tells_the_host_the_terminal_is_active() {
    let mut h = terminal("{}");
    h.app
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at((530., 240.));
    h.settle();
    assert!(!h.app.terminal_focused);
    h.middle_click_at(center(pane(&h)));
    h.settle();
    assert!(
        h.app.terminal_focused,
        "[RK-1225] default middle click does not focus the terminal after editing a file"
    );
}
