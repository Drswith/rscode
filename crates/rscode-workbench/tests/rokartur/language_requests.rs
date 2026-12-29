//! Provider requests adapted from edb1012d. Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//! Exercise the native LSP boundary with the provider inputs of the GPUI tests.
use super::support::{Desktop, Fixture, selection};
use super::{language, requests, run, sync_lsp, workspace};
use cpui::Key;
use rscode_workspace::CommandId;
use serde_json::{Value, json};
use std::time::Duration;

fn provider(src: &str, advertise: Value, responses: Value) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.rs", src);
    language(
        &tmp,
        &mut h,
        &json!({"advertise":advertise,"responses":responses}).to_string(),
    );
    (tmp, h)
}

fn barrier(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.settle();
    sync_lsp(h, "afterTrigger");
}

fn range(line: u32, col: u32, end: u32) -> Value {
    json!({"start":{"line":line,"character":col},"end":{"line":line,"character":end}})
}

#[test]
#[ignore = "explicit difference suite"]
fn expand_selection_uses_provider_after_subword() {
    let (tmp, mut h) = provider(
        "foo(barBaz)\n",
        json!({"selectionRangeProvider":true}),
        json!({"textDocument/selectionRange":[{"range":range(0,0,11)}]}),
    );
    for _ in 0..5 {
        h.key(Key::Right);
    }
    assert_eq!(selection(&h), (5, 5));
    let mut selected = Vec::new();
    for tag in ["subword", "word", "providerRange"] {
        run(&mut h, CommandId("editor.action.smartSelect.expand"));
        sync_lsp(&mut h, tag);
        selected.push(selection(&h));
    }
    let calls = requests(&tmp, "textDocument/selectionRange");
    assert!(
        calls == 1 && selected == [(4, 7), (4, 10), (0, 11)],
        "[RK-7812] Expand from foo(b|arBaz) should reuse one provider list for bar, barBaz and foo(barBaz), got {calls} requests and {selected:?}"
    );
}

fn lenses(rows: Value) -> (Fixture, Desktop) {
    let (tmp, mut h) = provider(
        "function a() {}\n  function b() {}\nc\n",
        json!({"codeLensProvider":{"resolveProvider":true}}),
        json!({"textDocument/codeLens":rows}),
    );
    barrier(&mut h, 250);
    (tmp, h)
}

fn lens(line: u32, col: u32, title: &str) -> Value {
    json!({"range":range(line,col,col+1),"command":{"command":"lens.run","title":title,"arguments":[line+1]}})
}

#[test]
#[ignore = "explicit difference suite"]
fn current_line_lenses_offer_two_actions() {
    let (_tmp, mut h) = lenses(json!([
        lens(0, 0, "run"),
        lens(0, 4, "debug"),
        lens(1, 0, "other")
    ]));
    run(&mut h, CommandId("codelens.showLensesInCurrentLine"));
    let visible = h.app.quick_input_open;
    let labels = h
        .app
        .quick_input_items()
        .into_iter()
        .filter(|_| visible)
        .map(|e| e.label)
        .collect::<Vec<_>>();
    assert!(
        visible && labels == ["run", "debug"],
        "[RK-7814] CodeLens picker should show run and debug for line 1, visible={visible}, item count={}",
        labels.len()
    );
}
