//! Debug Console, task and terminal ports from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[allow(dead_code)]
#[path = "rokartur/terminal_fixture.rs"]
mod terminal_fixture;
use cpui::{Key, Rect, Shortcut};
use cpui_test::Role;
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_rect,
};
use rscode_workbench::{DebugOutputKind as Output, DebugSessionStatus, PanelTab};
use rscode_workspace::CommandId;
use support::{Desktop, center, icon, label, sample};
fn panel(h: &Desktop) -> Rect {
    h.app.last_layout.panel_rect.unwrap()
}
fn console(lines: &[(Output, &str)]) -> Desktop {
    let mut h = sample();
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    h.app
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.app.panel_visible = true;
    h.app.panel_tab = PanelTab::DebugConsole;
    let debug = h.app.debug_state_mut();
    debug.status = DebugSessionStatus::Running;
    for &(kind, line) in lines {
        debug.push_output(kind, line.into());
    }
    h.settle();
    h
}
fn find(h: &Desktop, name: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && panel(h).contains(e.center().0, e.center().1))
        .map(|e| e.rect())
}
fn focus(h: &mut Desktop) {
    let p = center(label(h, panel(h), ">"));
    h.click_at((p.0 + 45., p.1));
    h.settle();
    assert!(h.app.debug_state().console_input_focused);
}
fn menu() -> Vec<String> {
    active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item {
                label, disabled, ..
            } => {
                if disabled {
                    format!("({label})")
                } else {
                    label
                }
            }
            VscMenuEntry::Submenu { label, .. } => format!("{label} >"),
            VscMenuEntry::Separator => "---".into(),
        })
        .collect()
}
fn configure(h: &mut Desktop, settings: &str) {
    h.app.apply_settings_jsonc(Some(settings), None).unwrap();
    h.settle();
}
fn click(h: &mut Desktop, name: &str) {
    let rect = label(h, panel(h), name);
    h.click_at(center(rect));
    h.settle();
}
fn copy(h: &mut Desktop) -> Option<String> {
    let chord = if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    };
    h.shortcut(Shortcut::parse(chord).unwrap()).clipboard
}
#[test]
#[ignore = "explicit difference suite"]
fn output_draws_its_sgr_styles_with_the_themes_ansi_colors() {
    let h = console(&[(Output::Stdout, "ok \x1b[1;31mfailed\x1b[0m done")]);
    assert!(
        find(&h, "ok failed done").is_some(),
        "[RK-1200] Debug Console does not strip the bold red SGR codes from the rendered output"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_filter_keeps_include_matches_drops_exclude_matches_and_always_shows_evaluations() {
    let names = ["server started", "request failed", "!literal bang", "1+1"];
    let mut h = console(&[
        (Output::Stdout, names[0]),
        (Output::Stdout, names[1]),
        (Output::Stdout, names[2]),
        (Output::EvalPrompt, names[3]),
    ]);
    let mut shown = |query: &str| {
        h.app.debug_state_mut().console_ui.filter_text = query.to_owned();
        h.settle();
        names.map(|n| find(&h, n).is_some())
    };
    assert_eq!(shown(""), [true; 4]);
    let filters = ["server", "STARTED, failed", "!failed", "\\!literal"].map(&mut shown);
    assert!(
        filters
            == [
                [true, false, false, true],
                [true, true, false, true],
                [true, false, true, true],
                [false, false, true, true]
            ],
        "[RK-1201] Debug Console inclusion, exclusion and escaped filters should preserve evaluations, got {filters:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_find_widget_filters_the_console_and_says_when_nothing_matches() {
    let mut h = console(&[
        (Output::Stdout, "server started"),
        (Output::Stdout, "request failed"),
        (Output::EvalPrompt, "failures"),
    ]);
    focus(&mut h);
    h.app.execute_command(CommandId("repl.action.find"));
    h.settle();
    h.type_text("fail");
    h.settle();
    assert!(
        h.app.debug_state().console_input.is_empty(),
        "[RK-1202] repl.action.find leaves keyboard input in the expression field"
    );
    for text in ["server started", "request failed", "failures"] {
        assert!(find(&h, text).is_some());
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn a_drag_selects_the_consoles_text_and_copy_copies_it() {
    let mut h = console(&[
        (Output::Stdout, "first line"),
        (Output::EvalPrompt, "1 + 1"),
        (Output::EvalResult, "2"),
    ]);
    let first = find(&h, "first line").unwrap();
    let last = find(&h, "2").unwrap();
    h.drag_at(
        (first.x + 1., first.y + 8.),
        (last.right() - 1., last.bottom() - 4.),
    );
    h.settle();
    assert!(!h.app.debug_state().console_input_focused);
    let copied = copy(&mut h);
    assert!(
        copied.as_deref() == Some("first line\n1 + 1\n2"),
        "[RK-1203] dragging from output through an evaluation did not copy the three console lines"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_context_menu_copies_the_row_or_every_shown_row() {
    let first = "\x1b[31mred\x1b[0m  \n";
    let mut h = console(&[
        (Output::Stdout, first),
        (Output::Stdout, "again"),
        (Output::Stdout, "again"),
    ]);
    let row = find(&h, first).unwrap();
    h.secondary_click_at((row.x + 20., center(row).1));
    h.settle();
    let labels = menu();
    assert!(
        labels
            == [
                "Copy",
                "Copy All",
                "(Paste)",
                "---",
                "Collapse All",
                "Clear Console",
                "Debug Console: Focus Find"
            ],
        "[RK-1204] right click on the first Debug Console output row produced {labels:?}"
    );
    let copy = label(&h, active_menu_rect().unwrap(), "Copy");
    let result = h.click_at(center(copy));
    assert_eq!(result.clipboard.as_deref(), Some("red  \n"));
}
#[test]
fn a_wrapped_output_pushes_the_next_row_down() {
    let long = "Another exception was thrown: Assertion failed: file:///Volumes/Dados/Dev/flutter_bin/flutter/packages/flutter/lib/src/widgets/framework.dart:5940:12\n";
    let mut h = console(&[]);
    for _ in 0..20 {
        for text in [long, "next\n"] {
            h.app
                .debug_state_mut()
                .push_output(Output::Stdout, text.into());
        }
    }
    h.settle();
    let first = find(&h, long).unwrap();
    let next = find(&h, "next\n").unwrap();
    assert!(first.h >= 34.);
    assert!(next.y >= first.bottom());
}
#[test]
fn the_inputs_keys_leave_the_open_file_alone() {
    use rscode_core::{Selection, SelectionSet};
    let mut h = console(&[]);
    let selection = SelectionSet::single(Selection::range(2, 4));
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(selection.clone());
    focus(&mut h);
    h.type_text("one two");
    let mut step = |key: Key, shift: bool, want: &str| {
        h.hold_shift(shift);
        h.key(key);
        h.hold_shift(false);
        h.settle();
        let buffer = &h.app.active_buffer_entry().unwrap().buffer;
        assert_eq!(buffer.text(), "file text");
        assert_eq!(buffer.selections(), &selection);
        assert_eq!(h.app.debug_state().console_input, want);
    };
    step(Key::Backspace, false, "one tw");
    step(Key::Left, false, "one tw");
    step(Key::Left, true, "one tw");
    step(Key::Delete, false, "one w");
    step(Key::Home, false, "one w");
    step(Key::End, true, "one w");
}
#[test]
#[ignore = "explicit difference suite"]
fn tasks_json_errors_go_to_the_tasks_output_channel() {
    let ws = support::fixture();
    std::fs::create_dir(ws.0.join(".vscode")).unwrap();
    std::fs::write(
        ws.0.join(".vscode/tasks.json"),
        r#"{"version":"2.0.0","tasks":[{"type":"missing","label":"a"}]}"#,
    )
    .unwrap();
    let mut h = sample();
    h.app.tasks_ui_mut_for_test().refresh_tasks(&ws.0);
    let state = h.app.tasks_ui();
    assert_eq!(state.selected_channel(), "Tasks");
    assert!(
        state.output_lines.iter().any(|e| e
            .text
            .starts_with("Error: there is no registered task type 'missing'.")),
        "[RK-1206] an unknown task type was omitted without a Tasks output diagnostic"
    );
}
#[cfg(unix)]
#[path = "rokartur/panel_input.rs"]
mod input;
#[path = "rokartur/panel_terminal.rs"]
mod term;

fn profile(path: &std::path::Path) -> Desktop {
    support::desktop(rscode_workbench::WorkbenchApp::with_options(
        Vec::new(),
        rscode_workspace::Platform::MacOs,
        None,
        Some(path.to_owned()),
        false,
    ))
}
#[test]
#[ignore = "explicit difference suite"]
fn panel_terminals_revive_in_their_groups_after_a_restart() {
    let dir = support::fixture();
    let path = dir.0.join("session.jsonc");
    let mut h = profile(&path);
    for (id, text) in [
        (CommandId::TOGGLE_TERMINAL, "single-1"),
        (CommandId::TERMINAL_NEW, "split-l1"),
        (CommandId::TERMINAL_SPLIT, "split-r1"),
    ] {
        h.app.execute_command(id);
        h.settle();
        let t = h.app.active_terminal_mut().unwrap();
        t.clear();
        t.feed_output(text.as_bytes());
    }
    let sizes = |h: &Desktop| {
        h.app
            .terminal_split_groups()
            .iter()
            .map(|g| g.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(sizes(&h), [1, 2]);
    h.app.save_session_now().unwrap();
    drop(h);
    let restored = profile(&path);
    assert_eq!(restored.app.panel_tab, PanelTab::Terminal);
    let groups = sizes(&restored);
    assert!(
        groups == [1, 2],
        "[RK-1219] single and split terminal groups did not revive, restored group sizes {groups:?}"
    );
    let lines = restored
        .app
        .terminals()
        .iter()
        .map(|s| s.selection_text((0, 0), (0, 20)))
        .collect::<Vec<_>>();
    assert_eq!(lines, ["single-1", "split-l1", "split-r1"]);
}
fn roots() -> (support::Fixture, Desktop) {
    let ws = support::fixture();
    for name in ["a", "b", "c"] {
        std::fs::create_dir(ws.0.join(name)).unwrap();
    }
    let path = ws.0.join("test.code-workspace");
    std::fs::write(&path,r#"{"folders":[{"path":"a"},{"path":"b"},{"path":"c"}],"tasks":{"version":"2.0.0","tasks":[{"label":"workspace-task","type":"shell","command":"echo ws"}]}}"#).unwrap();
    std::fs::create_dir(ws.0.join("a/.vscode")).unwrap();
    std::fs::write(ws.0.join("a/.vscode/tasks.json"),r#"{"version":"2.0.0","tasks":[{"label":"folder-a-task","type":"shell","command":"echo a"}]}"#).unwrap();
    let mut h = sample();
    h.app.open_workspace_file(&path).unwrap();
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 3);
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn multi_root_workspace_tasks_are_not_duplicated_per_folder() {
    let (_ws, mut h) = roots();
    h.app.open_task_picker();
    h.settle();
    let mut labels = h
        .app
        .tasks_ui()
        .tasks
        .iter()
        .map(|t| t.label.as_str())
        .collect::<Vec<_>>();
    labels.sort_unstable();
    assert!(
        labels == ["folder-a-task", "workspace-task"],
        "[RK-1220] the multi-root Task Picker should list the folder and workspace tasks once each, found {labels:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_new_terminal_in_a_multi_folder_workspace_starts_in_the_picked_folder() {
    let (_ws, mut h) = roots();
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    assert!(
        h.app.quick_input_open,
        "[RK-1221] New Terminal does not ask for the working directory in a multi-folder workspace"
    );
}
