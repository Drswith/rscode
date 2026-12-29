//! Shared Output view behavior with RSCode's native Tasks channel.
use super::{
    Desktop, Project, run,
    support::{center, icon, label, shortcut},
    tabs,
};
use cpui_test::Role;
use rscode_workbench::{PanelTab, refactor::TaskOutputEntry};
use rscode_workspace::TaskStream;

const TOGGLE: &str = "workbench.action.output.toggleOutput";
const LOG: [&str; 5] = [
    "2025-01-01 10:00:00.000 [info] started",
    "2025-01-01 10:00:00.001 [debug] loading",
    "  detail",
    "2025-01-01 10:00:00.002 [error] failed",
    "2025-01-01 10:00:00.003 [info] more",
];

fn append(h: &mut Desktop, rows: &[&str]) {
    let s = h.app.tasks_ui_mut_for_test();
    s.output_lines
        .extend(rows.iter().map(|line| TaskOutputEntry {
            stream: TaskStream::Stdout,
            text: (*line).into(),
        }));
    s.revision += 1;
    h.settle();
}
fn show(p: &Project, rows: &[&str]) -> Desktop {
    let mut h = p.window();
    append(&mut h, rows);
    assert!(!h.app.panel_visible);
    run(&mut h, TOGGLE);
    assert!(h.app.panel_visible && h.app.panel_tab == PanelTab::Output);
    h
}
fn visible(h: &Desktop, rows: &[&str]) -> Vec<usize> {
    let area = h.app.last_layout.panel_rect.unwrap();
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| rows.iter().position(|s| Some(*s) == e.name()))
        .collect()
}
fn press(h: &mut Desktop, id: &str) {
    let pos = center(label(h, h.app.last_layout.panel_rect.unwrap(), &icon(id)));
    h.click_at(pos);
    h.settle();
}

#[test]
fn output_reveals_and_hides_text() {
    let p = Project::new("a");
    let mut h = show(&p, &["started"]);
    assert_eq!(visible(&h, &["started"]), [0]);
    run(&mut h, TOGGLE);
    assert!(h.app.last_layout.panel_rect.is_none());
}

#[test]
fn output_title_buttons_and_append() {
    let p = Project::new("a");
    let mut h = show(&p, &["one"]);
    let all = ["one", "two", "new"];
    append(&mut h, &["two"]);
    assert_eq!(visible(&h, &all), [0, 1]);
    press(&mut h, "clear-all");
    assert!(visible(&h, &all).is_empty());
    append(&mut h, &["new"]);
    assert_eq!(visible(&h, &all), [2]);
    assert!(!h.app.tasks_ui().scroll_locked);
    press(&mut h, "unlock");
    assert!(h.app.tasks_ui().scroll_locked);
    press(&mut h, "lock");
    assert!(!h.app.tasks_ui().scroll_locked);
}

#[test]
#[ignore = "explicit difference suite"]
fn output_title_commands() {
    let p = Project::new("a");
    let mut h = show(&p, &["one"]);
    assert_eq!(visible(&h, &["one"]), [0]);
    run(&mut h, "workbench.output.action.clearOutput");
    append(&mut h, &["two"]);
    run(&mut h, "workbench.output.action.toggleAutoScroll");
    let rows = visible(&h, &["one", "two"]);
    let locked = h.app.tasks_ui().scroll_locked;
    assert!(
        rows == [1] && locked,
        "[RK-3750] visible line indexes={rows:?}, locked={locked}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn output_open_in_editor_reuses_channel() {
    let p = Project::new("a");
    let mut h = show(&p, &["one"]);
    assert_eq!(visible(&h, &["one"]), [0]);
    let before = tabs(&h).len();
    run(&mut h, "workbench.action.openActiveLogOutputFile");
    append(&mut h, &["two"]);
    run(&mut h, "workbench.action.openActiveLogOutputFile");
    let after = tabs(&h).len();
    let text = h
        .app
        .active_buffer_entry()
        .map(|e| e.buffer.rope().to_string());
    assert!(
        after == before + 1 && text.as_deref() == Some("one\ntwo"),
        "[RK-3751] tabs before={before} after={after}, text={text:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn output_log_wrapping() {
    let p = Project::new("a");
    let line = "x ".repeat(400);
    let mut h = show(&p, &["one", &line]);
    let wraps = |h: &Desktop| {
        let area = h.app.last_layout.panel_rect.unwrap();
        label(h, area, &line).h > label(h, area, "one").h * 1.5
    };
    let default = wraps(&h);
    h.app
        .apply_settings_jsonc(Some(r#"{"[Log]":{"editor.wordWrap":"off"}}"#), None)
        .unwrap();
    h.settle();
    let off = wraps(&h);
    assert!(
        default && !off,
        "[RK-3752] multiline default={default}, Log override={off}"
    );
}
#[test]
fn output_filter_include_preserves_model() {
    let p = Project::new("a");
    let mut h = show(&p, &LOG[..4]);
    assert_eq!(visible(&h, &LOG), [0, 1, 2, 3]);
    h.app.tasks_ui_mut_for_test().filter_text = "STARTED".into();
    append(&mut h, &LOG[4..]);
    assert_eq!(visible(&h, &LOG), [0]);
    h.app.tasks_ui_mut_for_test().filter_text.clear();
    h.settle();
    assert_eq!(visible(&h, &LOG), [0, 1, 2, 3, 4]);
}

#[test]
#[ignore = "explicit difference suite"]
fn output_filter_debug_exclude_and_append() {
    let p = Project::new("a");
    let mut h = show(&p, &LOG[..4]);
    assert_eq!(visible(&h, &LOG), [0, 1, 2, 3]);
    run(
        &mut h,
        "workbench.actions.workbench.panel.output.toggle.debug",
    );
    let debug = visible(&h, &LOG);
    h.app.tasks_ui_mut_for_test().filter_text = "!fail".into();
    append(&mut h, &LOG[4..]);
    let exclude = visible(&h, &LOG);
    run(
        &mut h,
        "workbench.actions.workbench.panel.output.clearFilterText",
    );
    run(
        &mut h,
        "workbench.actions.workbench.panel.output.toggle.debug",
    );
    let cleared = visible(&h, &LOG);
    assert!(
        debug == [0, 3] && exclude == [0, 4] && cleared == [0, 1, 2, 3, 4],
        "[RK-3753] visible indexes debug off={debug:?}, exclude={exclude:?}, reset={cleared:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn output_troubleshooting_keydown() {
    let p = Project::new("a");
    let mut h = p.window();
    run(&mut h, "workbench.action.toggleKeybindingsLog");
    shortcut(&mut h, "ctrl-k");
    let shown = h.app.panel_visible && h.app.panel_tab == PanelTab::Output;
    let logged = h
        .app
        .tasks_ui()
        .output_lines
        .iter()
        .any(|l| l.text.contains("[KeybindingService]") && l.text.contains("keydown"));
    assert!(
        shown && logged,
        "[RK-3755] output shown={shown}, keydown logged={logged}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn output_file_link_hit_regions() {
    let p = Project::new("a");
    let dir = p.path("folder");
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.ts"), "\n\n12345678").unwrap();
    std::fs::write(dir.join("b.ts"), "\nline").unwrap();
    let a = format!("error at {}/src/a.ts:3:7", dir.display());
    let b = format!("see {}/b.ts(2)", dir.display());
    let mut h = show(&p, &[&a]);
    append(&mut h, &[&b]);
    let mut targets = Vec::new();
    for line in [&a, &b] {
        let r = label(&h, h.app.last_layout.panel_rect.unwrap(), line);
        for x in [8., 112.] {
            h.move_to((r.x + x, center(r).1));
            targets.push(h.frame().cursor == cpui::CursorIcon::Pointer);
        }
    }
    assert!(
        targets == [false, true, false, true],
        "[RK-3756] pointer in prefix and path for colon and parenthesis links={targets:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn output_click_above_bottom_locks_scroll() {
    let p = Project::new("a");
    let mut h = show(&p, &["one", "two"]);
    run(&mut h, "cursorBottom");
    assert!(!h.app.tasks_ui().scroll_locked);
    let line = label(&h, h.app.last_layout.panel_rect.unwrap(), "one");
    h.click_at((line.x + 2., center(line).1));
    h.settle();
    assert!(
        h.app.tasks_ui().scroll_locked,
        "[RK-3775] clicking the first output line left auto scrolling enabled"
    );
}
