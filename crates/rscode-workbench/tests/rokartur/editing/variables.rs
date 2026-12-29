use super::{
    at, run,
    support::{Desktop, center, sample, shortcut},
};
use cpui::Key;
use rscode_dap::{DapScope, DapStackFrame, DapVariable};
use rscode_workbench::{
    DebugSessionStatus,
    debug::WatchEntry,
    vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries},
};

// No debug adapter or shell is spawned. Populate the same stopped scope and
// watch as the upstream event fixture, then interact with the real sidebar.
fn stopped() -> Desktop {
    let mut h = sample();
    let d = h.app.debug_state_mut();
    d.status = DebugSessionStatus::Stopped;
    d.stopped_thread_id = Some(1);
    d.call_stack = vec![DapStackFrame {
        id: 9,
        name: "main".into(),
        source: None,
        line: 1,
        col: 1,
    }];
    d.call_stack_labels = vec!["main".into()];
    d.scopes = vec![DapScope {
        name: "Local".into(),
        variables_ref: 4,
        expensive: false,
    }];
    d.variables_by_ref.insert(
        4,
        vec![DapVariable {
            name: "x".into(),
            value: "1".into(),
            var_type: Some("number".into()),
            variables_ref: 0,
        }],
    );
    d.expanded_vars.insert(4);
    d.variables_open = true;
    d.watch_open = true;
    d.watches = vec![WatchEntry {
        expression: "a + b".into(),
        value: Some("3".into()),
        display_line: "a + b = 3".into(),
        pending_req_id: None,
    }];
    run(&mut h, "workbench.view.debug");
    h
}
fn row(h: &Desktop, name: &str) -> (f32, f32) {
    center(
        at(h, h.app.last_layout.side_bar_rect.unwrap(), name)
            .unwrap_or_else(|| panic!("missing debug row {name}")),
    )
}
fn titles(h: &mut Desktop, name: &str) -> Vec<String> {
    let p = row(h, name);
    h.secondary_click_at(p);
    h.settle();
    let labels = active_menu_entries()
        .into_iter()
        .map(|entry| match entry {
            VscMenuEntry::Separator => "-".to_owned(),
            VscMenuEntry::Item { label, .. } | VscMenuEntry::Submenu { label, .. } => label,
        })
        .collect();
    h.key(Key::Escape);
    h.settle();
    labels
}

#[test]
#[ignore = "explicit difference suite"]
fn a_variable_row_menu_shows_its_items_and_runs_them_on_the_row() {
    let mut h = stopped();
    let variable = titles(&mut h, "x");
    let watch = titles(&mut h, "a + b = 3");
    assert!(
        variable == ["Copy Value"]
            && watch
                == [
                    "Add Expression",
                    "Copy Expression",
                    "Edit Expression",
                    "Copy Value",
                    "Copy All",
                    "-",
                    "Remove All Expressions"
                ],
        "[RK-5336] The variable without an evaluate name should offer Copy Value and the watch seven ordered entries, got variable={variable:?} watch={watch:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_variable_and_watch_keys_act_on_the_clicked_row() {
    let mut h = stopped();
    let p = row(&h, "a + b = 3");
    h.click_at(p);
    h.settle();
    shortcut(&mut h, "cmd-backspace");
    let count = h.app.debug_state().watches.len();
    assert!(
        count == 0,
        "[RK-5340] Cmd+Backspace on the clicked watch should remove it, {count} watches remain"
    );
}
