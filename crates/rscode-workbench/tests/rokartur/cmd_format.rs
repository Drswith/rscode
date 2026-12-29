use super::{
    CommandId, Key, await_request, edit, fs, json, key, provider, release, run, text, wait_for,
};

#[test]
fn format_document_is_one_undo_step() {
    let (ws, mut h) = provider(
        "const x=1",
        json!({}),
        false,
        |_| json!({"textDocument/formatting":[edit(0,0,9,"const x = 1;")]}),
    );
    run(&mut h, CommandId::FORMAT_DOCUMENT);
    let req = await_request(&ws, &mut h);
    assert_eq!(req["method"], "textDocument/formatting");
    wait_for(&mut h, |app| {
        app.active_buffer_entry().unwrap().buffer.text() == "const x = 1;"
    });
    assert_eq!(text(&h), "const x = 1;");
    run(&mut h, CommandId::UNDO);
    assert_eq!(text(&h), "const x=1");
}
#[test]
fn late_format_response_leaves_reopened_document_unchanged() {
    let (ws, mut h) = provider(
        "a=1",
        json!({}),
        true,
        |_| json!({"textDocument/formatting":[edit(0,0,3,"a = 1")]}),
    );
    run(&mut h, CommandId::FORMAT_DOCUMENT);
    await_request(&ws, &mut h);
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    assert!(h.app.active_buffer_id().is_none());
    fs::write(ws.0.join("a.rs"), "b=2").unwrap();
    assert!(h.app.open_file(super::Path::new("a.rs"), false));
    h.settle();
    let reopened = text(&h);
    release(&ws);
    run(&mut h, CommandId::SHOW_HOVER);
    wait_for(&mut h, |app| app.hover_card().open);
    let after = text(&h);
    assert!(
        reopened == "b=2" && after == "b=2",
        "[RK-1805] reopened document before and after old response {reopened:?}, {after:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn semicolon_formats_an_unchanged_model() {
    let (ws, mut h) = provider(
        "const x=1\nnext",
        json!({"editor.formatOnType":true}),
        false,
        |_| {
            json!({
                "textDocument/onTypeFormatting":[edit(0,7,7," "),edit(0,8,8," ")]
            })
        },
    );
    key(&mut h, Key::End);
    h.type_text(";");
    h.settle();
    run(&mut h, CommandId::SHOW_HOVER);
    wait_for(&mut h, |a| a.hover_card().open);
    let calls = fs::read_to_string(ws.0.join("requests")).map_or(0, |s| s.lines().count());
    let actual = text(&h);
    assert!(
        calls == 1 && actual == "const x = 1;\nnext",
        "[RK-1847] semicolon requests={calls}, document={actual:?}"
    );
}
