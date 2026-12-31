//! Problems, Run and Debug, terminal links and accessibility assertions from
//! rokartur/rscode edb1012d. Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity as S, Location, Position, Range,
    Uri,
};
use rscode_workbench::{DebugSessionStatus, PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::fs;
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, shortcut, wait_for};

fn window(tmp: &Fixture) -> Desktop {
    let mut app = WorkbenchApp::with_options(
        vec![tmp.0.join("ws")],
        Platform::MacOs,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h
}
fn workspace() -> (Fixture, Desktop) {
    let tmp = fixture();
    fs::create_dir(tmp.0.join("ws")).unwrap();
    fs::write(tmp.0.join("ws/a.ts"), "one\ntwo\nthree\n").unwrap();
    let mut h = window(&tmp);
    assert!(h.app.open_file(std::path::Path::new("a.ts"), true));
    h.settle();
    (tmp, h)
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn panel(h: &Desktop) -> Rect {
    h.app.last_layout.panel_rect.unwrap()
}
fn marker(severity: S, line: u32, msg: &str) -> Diagnostic {
    Diagnostic {
        range: Range::new(Position::new(line - 1, 0), Position::new(line - 1, 1)),
        severity: Some(severity),
        message: msg.into(),
        ..Default::default()
    }
}
fn bad(line: u32) -> Diagnostic {
    marker(S::ERROR, line, &format!("bad {line}"))
}
fn publish(tmp: &Fixture, h: &mut Desktop, items: Vec<Diagnostic>) {
    let root = tmp.0.join("ws");
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(root.join("a.ts"), Some(&root), items);
    h.settle();
}
fn problems() -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace();
    publish(&tmp, &mut h, vec![bad(1), bad(2), bad(3)]);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Problems);
    (tmp, h)
}
fn point(h: &Desktop, name: &str) -> (f32, f32) {
    center(label(h, panel(h), name))
}
fn shown(h: &Desktop, name: &str) -> bool {
    h.all(Role::Label)
        .iter()
        .any(|e| e.name() == Some(name) && panel(h).contains(e.center().0, e.center().1))
}
fn copy_item(h: &mut Desktop, name: &str) -> Option<String> {
    let p = h.find(Role::Label, name)?.center();
    let press = h.press_at(p);
    let release = h.release_at(p);
    press.clipboard.or(release.clipboard)
}
fn with_related(messages: &[&str]) -> Diagnostic {
    let mut d = bad(1);
    d.related_information = Some(
        messages
            .iter()
            .map(|msg| DiagnosticRelatedInformation {
                message: (*msg).into(),
                location: Location::new(
                    "file:///w/other.ts".parse::<Uri>().unwrap(),
                    Range::new(Position::new(3, 1), Position::new(3, 4)),
                ),
            })
            .collect(),
    );
    d
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_copy_filtered_related() {
    let (tmp, mut h) = problems();
    publish(
        &tmp,
        &mut h,
        vec![with_related(&["first location", "declared here"])],
    );
    h.app.diagnostics_mut_for_test().set_filter_text("declared");
    h.settle();
    assert!(
        shown(&h, "declared here"),
        "[RK-4004] Problems did not draw the matching second related-information row for copying"
    );
    h.secondary_click_at(point(&h, "declared here"));
    h.settle();
    h.app
        .execute_command(CommandId("problems.action.copyRelatedInformationMessage"));
    assert_eq!(h.frame().clipboard.as_deref(), Some("declared here"));
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_badge_excludes_hints() {
    let (tmp, mut h) = problems();
    let mut count = |items: &[S]| {
        publish(
            &tmp,
            &mut h,
            items.iter().map(|&s| marker(s, 1, "m")).collect(),
        );
        let r = panel(&h);
        h.all(Role::Label)
            .iter()
            .find_map(|e| {
                let (x, y) = e.center();
                (r.contains(x, y) && y < r.y + 34.)
                    .then(|| e.name()?.parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0)
    };
    let numbers = [
        count(&[S::ERROR, S::HINT]),
        count(&[S::ERROR, S::WARNING, S::INFORMATION, S::HINT]),
        count(&[S::HINT]),
    ];
    assert!(
        numbers == [1, 3, 0],
        "[RK-4005] Problems header should count errors, warnings and information but omit hints, got {numbers:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_shift_down_copies_two() {
    let (_tmp, mut h) = problems();
    h.hold_shift(true);
    h.key(Key::Down);
    h.hold_shift(false);
    h.settle();
    h.app
        .execute_command(CommandId("problems.action.copyMessage"));
    let got = h.frame().clipboard;
    assert!(
        got.as_deref() == Some("bad 1\nbad 2"),
        "[RK-4006] Shift+Down in Problems should copy the first two messages, got {got:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_open_to_side() {
    let (_tmp, mut h) = problems();
    h.hold_shift(true);
    h.key(Key::Down);
    h.hold_shift(false);
    h.settle();
    h.hold_command(true);
    for name in ["bad 1", "bad 3"] {
        h.click_at(point(&h, name));
        h.settle();
    }
    h.hold_command(false);
    run(&mut h, CommandId("problems.action.openToSide"));
    assert!(
        h.app.editor_groups.leaf_count() == 2,
        "[RK-4007] problems.action.openToSide did not create a second group after selecting markers"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_keyboard_navigation() {
    let (tmp, mut h) = problems();
    publish(&tmp, &mut h, vec![bad(1), bad(2)]);
    h.key(Key::Down);
    h.click_at(point(&h, "bad 2"));
    h.settle();
    assert!(
        !h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS),
        "[RK-4008] a single click on the second marker should retain Problems focus"
    );
    h.key(Key::Up);
    h.key(Key::Up);
    h.key(Key::Enter);
    h.settle();
    assert!(
        h.app.diagnostics().is_file_collapsed("a.ts"),
        "[RK-4008] Up Up Enter did not collapse the Problems resource"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_double_click_marker_opens_second_line() {
    let (_tmp, mut h) = problems();
    for _ in 0..2 {
        h.click_at(point(&h, "bad 2"));
        h.settle();
    }
    assert!(
        h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS),
        "[RK-4012] double clicking a marker did not focus the editor"
    );
    let entry = h.app.active_buffer_entry().unwrap();
    assert_eq!(entry.buffer.selections().primary().head, 4);
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_marker_menu() {
    let (_tmp, mut h) = problems();
    h.secondary_click_at(point(&h, "bad 2"));
    h.settle();
    let titles = rscode_workbench::vsc_ui::floating_menu::active_menu_entries()
        .into_iter()
        .map(|item| match item {
            rscode_workbench::vsc_ui::floating_menu::VscMenuEntry::Item { label, .. } => label,
            _ => "---".into(),
        })
        .collect::<Vec<_>>();
    assert!(
        titles == ["Copy", "Copy Message"],
        "[RK-4013] expected Copy and Copy Message on a marker, got {titles:?}"
    );
}
#[test]
fn panel_links_copy_marker_message() {
    let (_tmp, mut h) = problems();
    h.secondary_click_at(point(&h, "bad 2"));
    h.settle();
    assert_eq!(copy_item(&mut h, "Copy Message").as_deref(), Some("bad 2"));
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_resource_context_menu() {
    let (_tmp, mut h) = problems();
    h.secondary_click_at(point(&h, "a.ts"));
    h.settle();
    assert!(
        h.find(Role::Label, "Copy").is_some() && h.find(Role::Label, "Copy Message").is_none(),
        "[RK-4009] right-clicking the Problems resource should offer Copy alone"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_copy_after_update() {
    let (tmp, mut h) = problems();
    publish(&tmp, &mut h, vec![related_bad(2)]);
    h.secondary_click_at(point(&h, "bad 2"));
    h.settle();
    assert!(h.find(Role::Label, "Copy Message").is_some());
    publish(&tmp, &mut h, vec![related_bad(1), related_bad(2)]);
    let got = copy_item(&mut h, "Copy Message");
    assert!(
        got.as_deref() == Some("bad 2"),
        "[RK-4010] Problems menu should keep the second marker after a diagnostic insertion, got {got:?}"
    );
}
#[test]
fn panel_links_reopen_problems_from_console() {
    let (_tmp, mut h) = workspace();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    run(&mut h, CommandId::VIEW_PROBLEMS);
    // The Problems toolbar leaves Debug Console in Additional Views at 1024px.
    let mut header = panel(&h);
    header.h = 32.;
    h.click_at(center(label(&h, header, &icon("ellipsis"))));
    h.settle();
    let menu = rscode_workbench::vsc_ui::floating_menu::active_menu_rect().unwrap();
    h.click_at(center(label(&h, menu, "Debug Console")));
    h.settle();
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::DebugConsole);
    shortcut(&mut h, "cmd-j");
    assert!(!h.app.panel_visible);
    shortcut(&mut h, "cmd-shift-m");
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Problems);
    shortcut(&mut h, "cmd-alt-b");
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Problems);
}
#[test]
fn panel_links_virtual_rows() {
    let (tmp, mut h) = problems();
    publish(&tmp, &mut h, (1..=600).map(bad).collect());
    assert!(shown(&h, "bad 1") && !shown(&h, "bad 600"));
    h.scroll_at(center(panel(&h)), 0., 1e6);
    h.settle();
    assert!(shown(&h, "bad 600") && !shown(&h, "bad 1"));
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_resource_name_geometry() {
    let (_tmp, mut h) = problems();
    let name = label(&h, panel(&h), "a.ts");
    let r = panel(&h);
    let before = h.snapshot().pixels.clone();
    h.move_to(center(name));
    h.settle();
    let y = center(name).1;
    let start = (r.x as usize..name.x as usize)
        .find(|&x| pixel(&h, x as f32, y) != before[y as usize * h.snapshot().width as usize + x])
        .expect("visible Problems row hover");
    let dx = name.x - start as f32;
    assert!(
        dx == 30.,
        "[RK-4011] Problems name expected 30 px after the row origin, got {dx}"
    );
}

fn debug() -> (Fixture, Desktop) {
    use rscode_dap::{DapScope, DapStackFrame, DapVariable};
    let (tmp, mut h) = workspace();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    let state = h.app.debug_state_mut();
    state.status = DebugSessionStatus::Stopped;
    state.stopped_thread_id = Some(1);
    state.watch_open = true;
    state.variables_open = true;
    state.callstack_open = true;
    state.scopes = vec![DapScope {
        name: "Local".into(),
        variables_ref: 4,
        expensive: false,
    }];
    state.variables_by_ref.insert(
        4,
        vec![DapVariable {
            name: "x".into(),
            value: "1".into(),
            var_type: None,
            variables_ref: 0,
        }],
    );
    state.expanded_vars.insert(4);
    for (id, name) in [(1, "main"), (2, "<anonymous>")] {
        state.call_stack.push(DapStackFrame {
            id,
            name: name.into(),
            source: Some(tmp.0.join("ws/app.js")),
            line: 5,
            col: 2,
        });
        state.call_stack_labels.push("app.js:5".into());
    }
    run(&mut h, CommandId::VIEW_DEBUG);
    (tmp, h)
}
fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn pixel(h: &Desktop, x: f32, y: f32) -> u32 {
    let s = h.snapshot();
    s.pixels[y as usize * s.width as usize + x as usize]
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_call_stack_right_click() {
    let (_tmp, mut h) = debug();
    let row = label(&h, side(&h), "<anonymous>");
    h.secondary_click_at(center(row));
    h.settle();
    assert!(
        rscode_workbench::vsc_ui::floating_menu::active_menu_rect().is_some(),
        "[RK-4014] right-clicking the second call stack frame did not open a frame menu to restore tree focus"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_call_stack_initial_selection() {
    let (_tmp, h) = debug();
    let r = side(&h);
    let first = center(label(&h, r, "main")).1;
    let next = center(label(&h, r, "<anonymous>")).1;
    let x = r.x + r.w * 0.6;
    assert_eq!(h.app.debug_state().active_frame_id(), Some(1));
    assert!(
        pixel(&h, x, first) == pixel(&h, x, next),
        "[RK-4015] first Debug reveal already paints the focused call stack frame as selected"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_scope_guide() {
    let (_tmp, h) = debug();
    let r = side(&h);
    let local = center(label(&h, r, "Local")).1;
    let y = center(label(&h, r, "x")).1;
    assert!(y > local);
    // Require a continuous 1-pixel vertical stroke, independent of outer list insets.
    let guide = (12..=24).any(|offset| {
        let x = r.x + offset as f32;
        (-8..=8).all(|dy| {
            let y = y + dy as f32;
            pixel(&h, x, y) != pixel(&h, x - 1., y) && pixel(&h, x, y) != pixel(&h, x + 1., y)
        })
    });
    assert!(
        guide,
        "[RK-4016] no continuous indent guide at 16 px under the expanded Local scope"
    );
}
#[test]
fn panel_links_monospace_watch_expressions() {
    let (_tmp, mut h) = debug();
    for name in ["iiiiiiii", "MMMMMMMM"] {
        h.app.debug_add_watch(name.into());
    }
    for w in &mut h.app.debug_state_mut().watches {
        w.display_line = format!("{} =not available", w.expression);
    }
    h.settle();
    // Workbench labels fill the row. Compare the ink of the common suffix
    // against the row background, not the width of the layout container.
    let end = |name: &str| {
        let r = label(&h, side(&h), name);
        let y = center(r).1;
        let bg = pixel(&h, r.right() - 2., y);
        let last = (r.x as usize..r.right() as usize)
            .rev()
            .find(|&x| (-6..=6).any(|dy| pixel(&h, x as f32, y + dy as f32) != bg))
            .unwrap();
        assert!(last as f32 > r.x + 80. && (last as f32) < r.right() - 4.);
        last as i32 - r.x as i32
    };
    assert_eq!(
        end("iiiiiiii =not available"),
        end("MMMMMMMM =not available")
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_debug_polish_start_shortcut() {
    let (_tmp, mut h) = workspace();
    let module = "vs/workbench/contrib/debug/browser/welcomeView";
    let catalog = rscode_workspace::nls::NlsCatalog::from_contents(
        "pl",
        [(module, [("runAndDebugAction", "Uruchom i debuguj")])],
    );
    h.app.set_nls_catalog(catalog.into());
    assert!(h.app.nls().contains(module, "runAndDebugAction"));
    run(&mut h, CommandId::VIEW_DEBUG);
    assert!(
        h.find(Role::Label, "Uruchom i debuguj (F5)").is_some(),
        "[RK-4017] Debug welcome did not show the localized Uruchom i debuguj (F5) action"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_editor_accessibility_help() {
    let (_tmp, mut h) = workspace();
    h.click_at((530., 240.));
    h.settle();
    assert!(
        h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
    );
    shortcut(&mut h, "alt-f1");
    assert!(
        h.find(Role::Label, "You are in a code editor.").is_some(),
        "[RK-4018] Alt+F1 did not expose the editor accessibility help text"
    );
    h.key(Key::Escape);
    h.settle();
    assert!(
        h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_accessibility_help_polish() {
    let (_tmp, mut h) = workspace();
    let module = "vs/editor/common/standaloneStrings";
    let catalog = rscode_workspace::nls::NlsCatalog::from_contents(
        "pl",
        [(
            module,
            [
                ("auto_off", "Czytnik wyłączony."),
                ("editableEditor", "Edytor kodu."),
            ],
        )],
    );
    h.app.set_nls_catalog(catalog.into());
    assert!(h.app.nls().contains(module, "editableEditor"));
    h.click_at((530., 240.));
    h.settle();
    run(&mut h, CommandId("editor.action.accessibilityHelp"));
    assert!(
        h.find(Role::Label, "Edytor kodu.").is_some(),
        "[RK-4019] the Polish editor help provider did not expose Edytor kodu."
    );
}

fn terminal(text: &str) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace();
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    assert!(h.app.terminal_focused);
    let t = h.app.active_terminal_mut().unwrap();
    assert!(t.child_pid().is_none());
    t.clear();
    t.feed_output(b"\x1b[?25l");
    t.feed_output(text.as_bytes());
    h.settle();
    (tmp, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_terminal_accessible_buffer() {
    let cmd = |name: &str| {
        format!("\x1b]633;A\x07$ \x1b]633;B\x07{name}\r\n\x1b]633;C\x07out\r\n\x1b]633;D;0\x07")
    };
    let (_tmp, mut h) = terminal(&format!("{}{}\x1b]633;A\x07$ ", cmd("a"), cmd("b")));
    let t = h.app.active_terminal().unwrap();
    let lines = ["$ a", "out", "$ b", "out", "$"];
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(
            t.selection_text((i as i32, 0), (i as i32, 20)).trim_end(),
            *line
        );
    }
    run(&mut h, CommandId("editor.action.accessibleView"));
    let labels = h
        .all(Role::Label)
        .iter()
        .filter_map(|e| e.name().map(String::from))
        .collect::<Vec<_>>();
    assert!(
        labels.windows(5).any(|slice| slice == lines),
        "[RK-4020] Accessible View did not expose the five lines of the OSC 633 terminal buffer"
    );
}

#[test]
fn panel_links_severity_switches() {
    let (tmp, mut h) = problems();
    publish(
        &tmp,
        &mut h,
        vec![
            marker(S::ERROR, 1, "missing semicolon"),
            marker(S::WARNING, 1, "unused variable"),
            marker(S::INFORMATION, 1, "hint"),
        ],
    );
    for name in ["Show Warnings", "Show Infos"] {
        h.click_at(point(&h, &icon("filter")));
        h.settle();
        h.click(Role::Label, name);
        h.settle();
    }
    assert!(shown(&h, "missing semicolon"));
    assert!(!shown(&h, "unused variable") && !shown(&h, "hint"));
}

// Exercise the link activation modifier over real canvas cells. Web URLs
// are only hovered. Clicks are limited to files inside the temporary workspace.
fn terminal_cell(h: &Desktop, col: u16, row: u16) -> Rect {
    use rscode_workbench::terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
    let snap = h.app.terminal_pane_snapshot(0).unwrap();
    let r = snap.last_rect;
    let cols = h.app.active_terminal().unwrap().cols;
    let w = ((r.w - 2. * TERMINAL_PAD_X) / f32::from(cols)).floor();
    Rect::new(
        r.x + TERMINAL_PAD_X + w * f32::from(col),
        r.y + TERMINAL_PAD_Y + snap.line_height * f32::from(row),
        w,
        snap.line_height,
    )
}
fn hover_range(h: &mut Desktop, col: u16, row: u16) -> Vec<(u16, u16)> {
    h.hold_command(false);
    h.leave();
    h.settle();
    let before = h.snapshot().pixels.clone();
    h.hold_command(true);
    h.move_to(center(terminal_cell(h, col, row)));
    h.settle();
    let mut changed = Vec::new();
    let s = h.snapshot();
    let t = h.app.active_terminal().unwrap();
    for y in 0..2 {
        for x in 0..t.cols {
            let r = terminal_cell(h, x, y);
            if (r.y as usize..r.bottom() as usize).any(|py| {
                let off = py * s.width as usize;
                let range = off + r.x as usize..off + r.right() as usize;
                before[range.clone()] != s.pixels[range]
            }) {
                changed.push((x, y));
            }
        }
    }
    h.hold_command(false);
    h.leave();
    h.settle();
    changed
}

fn file_terminal(path: &str, text: &str) -> (Fixture, Desktop) {
    let tmp = fixture();
    let file = tmp.0.join("ws").join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, "0123456789\n".repeat(13)).unwrap();
    let mut h = window(&tmp);
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    let t = h.app.active_terminal_mut().unwrap();
    assert!(t.child_pid().is_none());
    t.clear();
    t.feed_output(b"\x1b[?25l");
    t.feed_output(text.as_bytes());
    h.settle();
    (tmp, h)
}
fn click_path(h: &mut Desktop, x: u16) {
    let p = center(terminal_cell(h, x, 0));
    h.hold_command(true);
    h.move_to(p);
    h.settle();
    h.click_at(p);
    h.hold_command(false);
    h.settle();
}
fn active_path(h: &Desktop) -> Option<&std::path::Path> {
    h.app
        .editor_groups
        .active_group()?
        .active_tab_ref()
        .map(|tab| tab.rel_path.as_path())
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_path_suffix() {
    let (_tmp, mut h) = file_terminal(
        "src/main.rs",
        "see https://example.com/a and src/main.rs:12:5 or missing.rs:3",
    );
    let name = std::path::Path::new("src/main.rs");
    assert_ne!(active_path(&h), Some(name));
    let t = h.app.active_terminal().unwrap();
    assert_eq!(t.visible_row(0)[32].ch, 'c');
    click_path(&mut h, 32);
    assert!(
        active_path(&h) == Some(name),
        "[RK-4021] clicking terminal cell (33, 1) with the link modifier did not open src/main.rs"
    );
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary()
            .head,
        11 * 11 + 4
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_path_second_wide_cell() {
    let (_tmp, mut h) = file_terminal("文文文文/文", "目录 ./文文文文/文 end");
    let row = h.app.active_terminal().unwrap().visible_row(0);
    assert_eq!(row[16].ch, '文');
    assert!(
        row[17]
            .flags
            .contains(rscode_terminal::TermCellFlags::WIDE_SPACER)
    );
    click_path(&mut h, 17);
    assert!(
        active_path(&h) == Some(std::path::Path::new("文文文文/文")),
        "[RK-4022] clicking terminal cell (18, 1) did not open the file ending in a wide character"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_wrapped_url_hover() {
    let (_tmp, mut h) = terminal("");
    let t = h.app.active_terminal_mut().unwrap();
    let cols = t.cols;
    // Align the URL to the same soft-wrap boundary as the 20-column example.
    let start = cols - 20;
    t.feed_output(
        format!(
            "{}go https://example.com/abc/def ok",
            " ".repeat(start as usize)
        )
        .as_bytes(),
    );
    assert_eq!(t.visible_row(0)[usize::from(start + 3)].ch, 'h');
    assert_eq!(t.visible_row(1)[9].ch, 'f');
    h.settle();
    let a = hover_range(&mut h, start + 3, 0);
    let b = hover_range(&mut h, 2, 1);
    let expected = (start + 3..cols)
        .map(|x| (x, 0))
        .chain((0..10).map(|x| (x, 1)))
        .collect::<Vec<_>>();
    assert!(
        a == expected && b == expected,
        "[RK-4023] hovering either half of a wrapped terminal URL should underline the complete link across both rows"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_cjk_punctuation_url_hover() {
    let url = "http://go.microsoft.com/fwlink/?LinkId=761051";
    let mut ok = true;
    for (text, first, last) in [
        (format!("請參閱 {url}。"), 8, 52),
        (format!("（請參閱 {url}）"), 10, 54),
    ] {
        let (_tmp, mut h) = terminal(&text);
        let row = h.app.active_terminal().unwrap().visible_row(0);
        assert_eq!(row[usize::from(first - 1u16)].ch, 'h');
        assert_eq!(row[usize::from(last - 1u16)].ch, '1');
        ok &= hover_range(&mut h, first - 1, 0)
            == (first - 1..last).map(|x| (x, 0)).collect::<Vec<_>>();
    }
    assert!(
        ok,
        "[RK-4024] modifier hover missed exact URL ranges 8..52 and 10..54 next to CJK punctuation"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_ascii_and_wide_wrapped_url_hover() {
    let mut ok = true;
    for (text, first, last) in [
        ("AA http://t.com/f/", 4, 7),
        ("A文 http://t.com/f/", 5, 8),
        ("Ae\u{0301} http://t.com/f/", 4, 7),
        ("AA http://t.com/文/", 4, 8),
        ("A文 http://t.com/文/", 5, 9),
        ("A🙂 http://t.com/文/", 5, 9),
    ] {
        let (_tmp, mut h) = terminal("");
        let t = h.app.active_terminal_mut().unwrap();
        let cols = t.cols;
        let start = cols - 11;
        t.feed_output(format!("{}{text}", " ".repeat(start as usize)).as_bytes());
        assert_eq!(t.visible_row(0)[usize::from(start + first - 1)].ch, 'h');
        assert_eq!(t.visible_row(1)[usize::from(last - 1u16)].ch, '/');
        h.settle();
        let expected = (start + first - 1..cols)
            .map(|x| (x, 0))
            .chain((0..last).map(|x| (x, 1)))
            .collect::<Vec<_>>();
        ok &= hover_range(&mut h, start + first - 1, 0) == expected;
    }
    assert!(
        ok,
        "[RK-4025] expected underline ranges for ASCII, combining and wide-character URLs crossing a terminal wrap"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_deselected_marker_focus_outline() {
    let (tmp, mut h) = problems();
    publish(&tmp, &mut h, vec![bad(1), bad(2)]);
    let r = panel(&h);
    let start = center(label(&h, r, "a.ts")).1;
    let first = point(&h, "bad 1");
    let before = h.snapshot().pixels.clone();
    h.hold_shift(true);
    h.key(Key::Down);
    h.hold_shift(false);
    h.settle();
    h.hold_command(true);
    h.click_at(first);
    h.hold_command(false);
    h.leave();
    h.settle();
    let y = start + 22.;
    let outline = (0..=10).any(|offset| {
        let x = r.x + offset as f32;
        (-8..=8).all(|dy| {
            let cy = y + dy as f32;
            let old = before[cy as usize * h.snapshot().width as usize + x as usize];
            pixel(&h, x, cy) != old && pixel(&h, x, cy) != pixel(&h, x + 1., cy)
        })
    });
    assert!(
        outline,
        "[RK-4026] no focus outline 22 px below the resource after modifier-click deselects the first marker"
    );
}

fn related_bad(n: u32) -> Diagnostic {
    Diagnostic {
        related_information: with_related(&[&format!("declared {n}")]).related_information,
        ..bad(n)
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_copy_after_update_json() {
    let (tmp, mut h) = problems();
    publish(&tmp, &mut h, vec![related_bad(2)]);
    h.secondary_click_at(point(&h, "bad 2"));
    h.settle();
    assert!(h.find(Role::Label, "Copy").is_some());
    publish(&tmp, &mut h, vec![related_bad(1), related_bad(2)]);
    let got = copy_item(&mut h, "Copy").expect("Copy output");
    assert!(
        got.contains("\"message\": \"bad 2\"")
            && !got.contains("bad 1\"")
            && !got.contains("declared 1"),
        "[RK-4027] Problems Copy did not include the original marker message as JSON after diagnostic insertion"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_copy_after_update_related() {
    let (tmp, mut h) = problems();
    publish(&tmp, &mut h, vec![related_bad(2)]);
    assert!(
        shown(&h, "declared 2"),
        "[RK-4028] Problems did not render the related row for bad 2 before diagnostic insertion"
    );
    h.secondary_click_at(point(&h, "declared 2"));
    h.settle();
    publish(&tmp, &mut h, vec![related_bad(1), related_bad(2)]);
    assert_eq!(
        copy_item(&mut h, "Copy Message").as_deref(),
        Some("declared 2")
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_table_context_menu() {
    let (_tmp, mut h) = problems();
    h.click_at(point(&h, &icon("list-flat")));
    h.settle();
    assert!(shown(&h, &icon("list-tree")));
    h.secondary_click_at(point(&h, "bad 1"));
    h.settle();
    let titles = rscode_workbench::vsc_ui::floating_menu::active_menu_entries()
        .into_iter()
        .filter_map(|item| match item {
            rscode_workbench::vsc_ui::floating_menu::VscMenuEntry::Item { label, .. } => {
                Some(label)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        titles == ["Copy Message"],
        "[RK-4029] Problems table row menu should offer Copy Message only, got {titles:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_links_inline_anchors() {
    let (_tmp, mut h) = file_terminal(
        "src/main.rs",
        "see https://example.com/a and src/main.rs:12:5 or missing.rs:3",
    );
    assert_eq!(h.app.active_terminal().unwrap().visible_row(0)[6].ch, 't');
    let web = hover_range(&mut h, 6, 0);
    let local = hover_range(&mut h, 32, 0);
    let missing = hover_range(&mut h, 52, 0);
    let plain = hover_range(&mut h, 0, 0);
    assert!(
        web == (4..25).map(|x| (x, 0)).collect::<Vec<_>>()
            && local == (30..46).map(|x| (x, 0)).collect::<Vec<_>>()
            && missing.is_empty()
            && plain.is_empty(),
        "[RK-4030] modifier hover should underline only the URL and the existing path including its line and column"
    );
}
