use super::{
    configure, contents,
    support::{Desktop, Fixture, editor, fixture, shortcut},
};
use cpui::Key;
use rscode_core::{Selection, SelectionSet};
use rscode_vsix::{ExtensionId, InstalledVsixPackage};
use std::fs;

fn insert(h: &mut Desktop, body: &str) {
    assert!(h.app.expand_snippet_at_active_cursor(body));
    h.settle();
}
fn type_value(h: &mut Desktop, value: &str) {
    h.type_text(value);
    h.settle();
}
fn selected(h: &Desktop) -> String {
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    let s = b.selections().primary();
    b.rope().slice(s.start()..s.end()).to_string()
}
fn select(h: &mut Desktop, from: usize, to: usize) {
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(SelectionSet::single(Selection::range(from, to)));
    h.settle();
}
fn suggestions(h: &mut Desktop, key: &str, body: &str) -> Fixture {
    let dir = fixture();
    let snippets = serde_json::json!({"Fixture":{"prefix":key,"body":body}});
    fs::create_dir(dir.0.join("extension")).unwrap();
    fs::write(dir.0.join("extension/plaintext.json"), snippets.to_string()).unwrap();
    let contributes=serde_json::from_value(serde_json::json!({"languages":[{"id":"plaintext","extensions":[".txt"]}],"snippets":[{"language":"plaintext","path":"./plaintext.json"}]})).unwrap();
    h.app.mount_and_hot_reload_package(InstalledVsixPackage {
        id: ExtensionId::new("test", "snippets"),
        version: "1.0.0".into(),
        display_name: "Test Snippets".into(),
        install_dir: dir.0.clone(),
        has_ignored_js_entrypoint: false,
        contributes,
    });
    assert!(
        h.app
            .extensions
            .hot_reload
            .find_snippet_by_prefix(
                std::path::Path::new("a.txt"),
                rscode_syntax::LanguageId::PlainText,
                key
            )
            .is_some()
    );
    configure(h, r#"{"editor.tabCompletion":"onlySnippets"}"#);
    dir
}
const REPEATED: &str = "${1:name} and ${1:name}, ${2:end}";

#[test]
#[ignore = "explicit difference suite"]
fn a_repeated_placeholder_takes_the_typed_text_and_one_undo_takes_it_back() {
    let mut h = editor("see ");
    select(&mut h, 4, 4);
    insert(&mut h, REPEATED);
    assert_eq!(contents(&h), "see name and name, end");
    assert_eq!(selected(&h), "name");
    type_value(&mut h, "ab");
    assert_eq!(contents(&h), "see ab and ab, end");
    h.key(Key::Backspace);
    h.settle();
    assert_eq!(contents(&h), "see a and a, end");
    h.key(Key::Tab);
    h.settle();
    let got = selected(&h);
    assert!(
        got == "end",
        "[RK-5252] Tab after editing both mirrored name stops should select end, got {got:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_snippet_inside_a_placeholder_joins_the_session() {
    let mut h = editor("");
    insert(&mut h, "f(${1:x}) ${2:y} $0");
    insert(&mut h, "[${1:m}, ${2:n}]");
    assert_eq!(contents(&h), "f([m, n]) y ");
    assert_eq!(selected(&h), "m");
    for next in ["n", "", "y"] {
        h.key(Key::Tab);
        h.settle();
        let got = selected(&h);
        assert!(
            got == next,
            "[RK-5253] A nested snippet should step to {next:?}, got {got:?}"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn leaving_a_placeholder_applies_its_transform() {
    let mut h = editor("");
    insert(&mut h, "${1/(.*)/${1:/upcase}/}-${2:b}-$0");
    type_value(&mut h, "fix");
    let got = contents(&h);
    assert!(
        got == "fix-b-",
        "[RK-5254] Typing fix in the pending upcase transform should produce fix-b-, got {got:?}"
    );
    h.key(Key::Tab);
    h.settle();
    assert_eq!(contents(&h), "FIX-b-");
    assert_eq!(selected(&h), "b");
}

#[test]
#[ignore = "explicit difference suite"]
fn undoing_an_edit_of_a_repeated_placeholder_keeps_the_snippet_session() {
    let mut h = editor("");
    insert(&mut h, REPEATED);
    type_value(&mut h, "a");
    type_value(&mut h, "b");
    assert_eq!(contents(&h), "ab and ab, end");
    shortcut(&mut h, "cmd-z");
    let after = contents(&h);
    assert!(
        after == "a and a, end",
        "[RK-5255] Undo of the second repeated-placeholder character should keep both a values, got {after:?}"
    );
    shortcut(&mut h, "cmd-z");
    assert_eq!(contents(&h), "name and name, end");
    type_value(&mut h, "xy");
    assert_eq!(contents(&h), "xy and xy, end");
    h.key(Key::Tab);
    h.settle();
    assert!(
        selected(&h) == "end",
        "[RK-5255] After undo and replacement of both mirrored placeholders Tab should select end, got {:?}",
        selected(&h)
    );
}

#[test]
fn undoing_the_insert_moving_out_or_a_new_value_ends_the_session() {
    let mut h = editor("one ");
    select(&mut h, 4, 4);
    insert(&mut h, "${1:a}\n${2:b}$0");
    assert_eq!(selected(&h), "a");
    shortcut(&mut h, "cmd-z");
    assert_eq!(contents(&h), "one ");
}

#[test]
fn snippets_insert_by_name_or_body_and_surround_the_selection() {
    let mut h = editor("word");
    let _dir = suggestions(&mut h, "b", "<b>$TM_SELECTED_TEXT</b>");
    select(&mut h, 0, 4);
    insert(&mut h, "b");
    assert_eq!(contents(&h), "<b>word</b>");
    insert(&mut h, " and ${1:more}");
    assert_eq!(contents(&h), "<b>word</b> and more");
}

#[test]
#[ignore = "explicit difference suite"]
fn tab_completes_the_snippet_whose_prefix_is_selected() {
    let mut h = editor("word");
    let _dir = suggestions(&mut h, "word", "[$0]");
    select(&mut h, 0, 4);
    assert_eq!(selected(&h), "word");
    h.key(Key::Tab);
    h.settle();
    let got = contents(&h);
    assert!(
        got == "[]",
        "[RK-5324] Tab over a selected snippet prefix should replace word with [], got {got:?}"
    );
}
