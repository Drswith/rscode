use super::{
    CODE, Desktop, arguments, barrier, isolated, prepare, stopped,
    support::{center, icon, label},
    wait_for,
};
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{DebugSessionStatus, PanelTab};
use rscode_workspace::CommandId;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

fn panel(h: &Desktop) -> Rect {
    assert_eq!(h.app.panel_tab, PanelTab::DebugConsole);
    h.app.last_layout.panel_rect.unwrap()
}
fn focus(h: &mut Desktop) {
    let p = center(label(h, panel(h), ">"));
    h.click_at((p.0 + 45., p.1));
    h.settle();
    assert!(h.app.debug_state().console_input_focused);
}
fn input(h: &Desktop) -> &str {
    &h.app.debug_state().console_input
}
fn output(h: &Desktop) -> Vec<&str> {
    h.app
        .debug_state()
        .console_output
        .iter()
        .map(|s| s.text.as_str())
        .collect()
}
fn run(h: &mut Desktop, expr: &str, result: &str) {
    focus(h);
    h.type_text(expr);
    assert_eq!(input(h), expr);
    h.key(Key::Enter);
    wait_for(h, |a| {
        a.debug_state()
            .console_output
            .last()
            .is_some_and(|line| line.text == result)
    });
    assert!(input(h).is_empty());
    label(h, panel(h), result);
}
fn ended(root: &Path) -> Desktop {
    let mut h = prepare(root, CODE, &json!({"output":"from a","end":true}));
    h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
    wait_for(&mut h, |a| {
        a.debug_state().status == DebugSessionStatus::Exited
    });
    assert_eq!(output(&h), ["from a"]);
    label(&h, panel(&h), "from a");
    h
}
#[test]
fn debug_more_ended_adapter_keeps_output_until_clear() {
    isolated(|root| {
        let mut h = ended(root);
        let clear = label(&h, panel(&h), &icon("clear-all"));
        h.click_at(center(clear));
        h.settle();
        assert!(output(&h).is_empty());
        assert!(h.find(Role::Label, "from a").is_none());
        assert_eq!(h.app.debug_state().status, DebugSessionStatus::Exited);
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn debug_more_new_launch_replaces_the_ended_output() {
    isolated(|root| {
        let mut h = ended(root);
        // A unique second line proves that the new output event arrived.
        *h.app.debug_state_mut().launch_configs[0]
            .adapter_args
            .last_mut()
            .unwrap() = json!({"output":"new from a","end":true}).to_string();
        h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
        wait_for(&mut h, |a| {
            a.debug_state().status == DebugSessionStatus::Exited
                && a.debug_state()
                    .console_output
                    .last()
                    .is_some_and(|v| v.text == "new from a")
        });
        let launches = arguments(root, "launch");
        assert_eq!(launches[0], launches[1]);
        assert!(
            output(&h) == ["new from a"],
            "[RK-8200] relaunching the same debug configuration did not replace the ended session output"
        );
    });
}

const BEFORE: &str = "before the restart";
fn restart(root: &Path) -> Desktop {
    let mut h = stopped(
        root,
        &json!({"capabilities":{"supportsRestartRequest":true},"output":BEFORE}),
    );
    barrier(&mut h);
    assert_eq!(output(&h), [BEFORE]);
    label(&h, panel(&h), BEFORE);
    assert_eq!(arguments(root, "launch")[0]["name"], "A");
    h.app
        .execute_command(CommandId("workbench.action.debug.restart"));
    h.settle();
    barrier(&mut h);
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_user_restart_clears_console() {
    isolated(|root| {
        let h = restart(root);
        assert!(
            output(&h).is_empty() && h.find(Role::Label, BEFORE).is_none(),
            "[RK-8202] user Restart kept the pre-restart debug output"
        );
    });
}

fn repl(root: &Path, targets: Option<&Value>) -> Desktop {
    let mut config = json!({"running":true});
    if let Some(items) = targets {
        config["capabilities"] = json!({"supportsCompletionsRequest":true});
        config["targets"] = items.clone();
    }
    let mut h = prepare(root, CODE, &config);
    h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
    wait_for(&mut h, |a| {
        a.debug_state().status == DebugSessionStatus::Running
    });
    run(&mut h, "print(0)", "seen print(0)");
    assert_eq!(arguments(root, "evaluate")[0]["expression"], "print(0)");
    focus(&mut h);
    h
}
fn type_prefix(h: &mut Desktop, prefix: &str) {
    for c in prefix.chars() {
        h.type_text(&c.to_string());
    }
    h.advance(Duration::from_millis(400));
    h.settle();
    assert_eq!(input(h), prefix);
    assert!(h.app.debug_state().console_input_focused);
    barrier(h);
}
fn labels(h: &Desktop, candidates: &[&str]) -> Vec<String> {
    let mut visible = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|e| {
            let name = e.name()?;
            candidates
                .contains(&name)
                .then_some((e.rect().y, name.to_string()))
        })
        .collect::<Vec<_>>();
    visible.sort_by(|a, b| a.0.total_cmp(&b.0));
    visible.into_iter().map(|(_, name)| name).collect()
}
const OPTIONS: &[&str] = &["process", "print", "print(0)", "zzz"];
fn completion(root: &Path) -> Desktop {
    let request = json!({"pr":[
        {"label":"process","type":"variable","length":2},
        {"label":"print","type":"function","detail":"f()","length":2},
        {"label":"zzz","length":2}
    ]});
    let mut h = repl(root, Some(&request));
    type_prefix(&mut h, "pr");
    h
}
#[test]
fn debug_more_repl_without_completions_sends_no_request() {
    isolated(|root| {
        let mut h = repl(root, None);
        type_prefix(&mut h, "pr");
        assert!(arguments(root, "completions").is_empty());
        assert!(labels(&h, OPTIONS).is_empty());
        assert!(!h.app.completion_popup().open);
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn debug_more_repl_completions_filter_and_insert() {
    isolated(|root| {
        let mut h = completion(root);
        let visible = labels(&h, OPTIONS);
        for _ in 0..2 {
            h.app.execute_command(CommandId("selectNextSuggestion"));
            h.settle();
        }
        h.app.execute_command(CommandId("acceptSelectedSuggestion"));
        h.settle();
        assert!(
            visible == ["print", "print(0)", "process"]
                && input(&h) == "process"
                && labels(&h, OPTIONS).is_empty(),
            "[RK-8206] the REPL did not list print, print(0), process and accept the third item"
        );
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn debug_more_repl_dot_replacement_and_selection() {
    isolated(|root| {
        let request = json!({
            "obj.ba":[{"label":"[\"bar!\"]","start":3,"length":1},{"label":"baz","text":"baz()","selectionStart":4}],
            "obj[\"bar!\"].b":[{"label":"baz","text":"baz()","length":1,"selectionStart":4}]
        });
        let mut h = repl(root, Some(&request));
        type_prefix(&mut h, "obj.ba");
        let visible = labels(&h, &["[\"bar!\"]", "baz"]);
        h.app.execute_command(CommandId("acceptSelectedSuggestion"));
        h.settle();
        assert!(
            visible == ["[\"bar!\"]", "baz"] && input(&h) == "obj[\"bar!\"]",
            "[RK-8207] REPL completion start and length did not replace the dot suffix of obj.ba"
        );
        h.type_text(".b");
        h.advance(Duration::from_millis(400));
        barrier(&mut h);
        h.app.execute_command(CommandId("acceptSelectedSuggestion"));
        h.settle();
        assert_eq!(input(&h), "obj[\"bar!\"].baz()");
        h.type_text("x");
        assert_eq!(input(&h), "obj[\"bar!\"].baz(x)");
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_snippet_respects_console_focus() {
    isolated(|root| {
        let mut h = repl(root, None);
        type_prefix(&mut h, "x = ");
        h.app
            .expand_snippet_at_active_cursor("print(${1:value}, $TM_LINE_NUMBER)");
        h.settle();
        let value = input(&h).to_string();
        h.type_text("new");
        assert!(
            value == "x = print(value, 1)" && input(&h) == "x = print(new, 1)",
            "[RK-8208] inserting the value snippet at the focused REPL cursor did not select its first placeholder"
        );
        assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), CODE);
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_snippet_tab_in_repl() {
    isolated(|root| {
        let mut h = repl(root, None);
        h.app
            .expand_snippet_at_active_cursor("print(${1:a}, ${2:b}) $TM_FILENAME");
        h.settle();
        h.type_text("x");
        h.key(Key::Tab);
        h.type_text("y");
        h.settle();
        assert!(
            input(&h) == "print(x, y) replinput",
            "[RK-8209] x, Tab, y did not fill two snippet placeholders in the REPL with filename replinput"
        );
        assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), CODE);
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_repl_selection_start_between_parentheses() {
    isolated(|root| {
        let request = json!({"obj[\"bar!\"].b":[{"label":"baz","text":"baz()","length":1,"selectionStart":4}]});
        let mut h = repl(root, Some(&request));
        // Exercise the second edit even if replacing the first dot fails.
        type_prefix(&mut h, "obj[\"bar!\"].b");
        h.app.execute_command(CommandId("acceptSelectedSuggestion"));
        h.settle();
        h.type_text("x");
        assert!(
            input(&h) == "obj[\"bar!\"].baz(x)",
            "[RK-8216] accepting the baz completion did not place the cursor inside its parentheses"
        );
    });
}
