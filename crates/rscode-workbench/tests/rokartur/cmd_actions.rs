use super::{
    CommandId, Desktop, Fixture, Key, Path, Value, await_request, edit, json, key, provider, run,
    shortcut, text, wait_for,
};
use rscode_lsp::path_to_uri;
fn uri(path: &Path) -> String {
    path_to_uri(path).unwrap().as_str().to_string()
}
fn action(path: &Path, title: &str, insert: &str) -> Value {
    json!({"title":title,"kind":"quickfix","edit":{"changes":{(uri(path)):[edit(0,0,0,insert)]}}})
}
fn menu(second: &str) -> (Fixture, Desktop) {
    let (ws, mut h) = provider(
        "let x\n",
        json!({}),
        false,
        |p| json!({"textDocument/codeAction":[action(p,"Add a","a"),action(p,second,"b")]}),
    );
    run(&mut h, CommandId::QUICK_FIX);
    wait_for(&mut h, |a| a.code_action_menu().open);
    assert_eq!(h.app.code_action_menu().entries.len(), 2);
    (ws, h)
}
#[test]
fn cmd_period_then_down_enter_applies_second_fix() {
    let (ws, mut h) = provider(
        "let x\n",
        json!({}),
        false,
        |p| json!({"textDocument/codeAction":[action(p,"Add a","a"),action(p,"Add b","b")]}),
    );
    shortcut(&mut h, "cmd-.");
    assert!(
        h.app.code_action_menu().pending_req_id.is_some() || h.app.code_action_menu().open,
        "[RK-1807] Cmd+period did not invoke Quick Fix"
    );
    let req = await_request(&ws, &mut h);
    assert_eq!(req["method"], "textDocument/codeAction");
    wait_for(&mut h, |app| app.code_action_menu().open);
    let labels: Vec<_> = h
        .app
        .code_action_menu()
        .entries
        .iter()
        .map(|e| e.title.as_str())
        .collect();
    assert_eq!(labels, ["Add a", "Add b"]);
    key(&mut h, Key::Down);
    key(&mut h, Key::Enter);
    assert!(!h.app.code_action_menu().open);
    assert_eq!(text(&h).lines().next(), Some("blet x"));
}
#[test]
#[ignore = "explicit difference suite"]
fn command_dispatch_applies_next_code_action() {
    let (_ws, mut h) = menu("Add b");
    run(&mut h, CommandId("selectNextCodeAction"));
    run(&mut h, CommandId("acceptSelectedCodeAction"));
    let actual = (text(&h), h.app.code_action_menu().open);
    assert!(
        actual == ("blet x\n".into(), false),
        "[RK-1808] after acceptSelectedCodeAction {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn quick_fix_menu_type_navigation() {
    let (_ws, mut h) = menu("Remove b");
    h.type_text("r");
    h.settle();
    let menu = h.app.code_action_menu();
    let selected = menu.entries.get(menu.selected).map(|e| e.title.as_str());
    assert!(
        menu.open && selected == Some("Remove b"),
        "[RK-1809] typing r left selection {selected:?}, open={}",
        menu.open
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn quick_fix_menu_owns_typed_text() {
    let (_ws, mut h) = menu("Remove b");
    h.type_text("r");
    h.settle();
    let actual = text(&h);
    assert!(
        actual == "let x\n",
        "[RK-1810] typing in actions changed text to {actual:?}"
    );
}
#[test]
fn escape_restores_editor_focus_from_actions() {
    let (_ws, mut h) = menu("Remove b");
    key(&mut h, Key::Escape);
    assert!(!h.app.code_action_menu().open);
    h.type_text("x");
    h.settle();
    assert_eq!(text(&h), "xlet x\n");
}
#[test]
#[ignore = "explicit difference suite"]
fn quick_fix_menu_closes_on_blur() {
    let (_ws, mut h) = menu("Remove b");
    h.ctx.set_window_focused(false);
    h.frame();
    h.settle();
    assert!(!h.app.window_focused());
    assert!(
        !h.app.code_action_menu().open,
        "[RK-1811] quick fix menu survived blur"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn refactor_preview_defers_the_edit_until_apply() {
    let (_ws, mut h) = menu("Add b");
    run(&mut h, CommandId("previewSelectedCodeAction"));
    assert_eq!(text(&h), "let x\n");
    run(&mut h, CommandId("refactorPreview.apply"));
    let actual = text(&h);
    assert!(
        actual == "alet x\n",
        "[RK-1812] refactor apply left {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn accepting_code_action_creates_a_file_and_edits_the_buffer() {
    let (ws, mut h) = provider("let x\n", json!({}), false, |p| {
        let changes = json!([{"textDocument":{"uri":uri(p),"version":null},"edits":[edit(0,0,0,"a")]},
            {"kind":"create","uri":uri(&p.with_file_name("created.txt"))}]);
        json!({"textDocument/codeAction":[{"title":"Add a and create a file","kind":"quickfix","edit":{"documentChanges":changes}},action(p,"Add b","b")]})
    });
    run(&mut h, CommandId::QUICK_FIX);
    wait_for(&mut h, |app| app.code_action_menu().open);
    key(&mut h, Key::Enter);
    let actual = (ws.0.join("created.txt").exists(), text(&h));
    assert!(
        actual == (true, "alet x\n".into()),
        "[RK-1813] create and insert result {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn code_action_sorting_prioritizes_diagnostics() {
    let diag = json!({"range":edit(0,0,1,"")["range"],"message":"fix"});
    let (_ws, mut h) = provider("let x\n", json!({}), false, |_| {
        json!({"textDocument/codeAction":[
        {"title":"ai","isAI":true,"diagnostics":[diag]},
        {"title":"plain"},{"title":"preferred","isPreferred":true},
        {"title":"fix","kind":"quickfix","diagnostics":[diag]},
        {"title":"off","disabled":{"reason":"no"}}]})
    });
    run(&mut h, CommandId::QUICK_FIX);
    wait_for(&mut h, |app| app.code_action_menu().open);
    let actual: Vec<_> = h
        .app
        .code_action_menu()
        .entries
        .iter()
        .map(|e| e.title.as_str())
        .collect();
    assert!(
        actual == ["fix", "preferred", "plain", "off", "ai"],
        "[RK-1814] quick fix order {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn explicit_save_organizes_imports() {
    let (ws, mut h) = provider(
        "let x\n",
        json!({"editor.codeActionsOnSave":{"source.organizeImports":"explicit"}}),
        false,
        |p| {
            let mut organize = action(p, "Organize Imports", "import a;");
            organize["kind"] = "source.organizeImports".into();
            json!({"textDocument/codeAction":[organize]})
        },
    );
    h.type_text("y");
    h.settle();
    assert_eq!(text(&h), "ylet x\n");
    run(&mut h, CommandId::SAVE);
    run(&mut h, CommandId::SHOW_HOVER);
    wait_for(&mut h, |app| app.hover_card().open);
    let actual = (
        text(&h),
        h.app.active_buffer_entry().unwrap().buffer.is_dirty(),
    );
    assert!(
        actual == ("import a;ylet x\n".into(), false),
        "[RK-1815] text and dirty state after organize-on-save {actual:?}"
    );
    let req = await_request(&ws, &mut h);
    assert_eq!(
        req["params"]["context"]["only"],
        json!(["source.organizeImports"])
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn accepting_quick_fix_does_not_insert_a_newline() {
    let (_ws, mut h) = menu("Add b");
    key(&mut h, Key::Down);
    key(&mut h, Key::Enter);
    let actual = text(&h);
    assert!(
        actual == "blet x\n",
        "[RK-1816] Enter also edited the document {actual:?}"
    );
}
