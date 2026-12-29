use super::support::{editor, selection};
use super::{
    CommandId, Desktop, Fixture, Key, Platform, WorkbenchApp, desktop, edit, fixture, fs, json,
    key, provider, run, shortcut, text, wait_for,
};
use std::time::Duration;

fn shown(h: &Desktop) -> Vec<String> {
    let popup = h.app.completion_popup();
    if !popup.open {
        return vec![];
    }
    popup
        .filtered_indices
        .iter()
        .map(|&idx| popup.items[idx].item.label.clone())
        .collect()
}
fn tick(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
    h.settle();
}
fn typed(h: &mut Desktop, s: &str) {
    h.type_text(s);
    tick(h, 20);
}
fn end(h: &mut Desktop) {
    h.shortcut(cpui::Shortcut::command(Key::End));
    h.settle();
    assert_eq!(selection(h).1, text(h).chars().count());
}
fn words() -> Desktop {
    let mut h = editor("foo fob bar\n");
    end(&mut h);
    typed(&mut h, "f");
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn document_words_appear_after_typing_f() {
    let mut h = words();
    let actual = shown(&h);
    assert!(
        actual == ["fob", "foo"],
        "[RK-1817] automatic word suggestions {actual:?}"
    );
    typed(&mut h, "oo");
    assert_eq!(shown(&h), ["foo"]);
    run(&mut h, CommandId("hideSuggestWidget"));
    assert!(shown(&h).is_empty());
}
#[test]
#[ignore = "explicit difference suite"]
fn word_provider_accepts_the_next_suggestion_by_command() {
    let mut h = words();
    run(&mut h, CommandId("selectNextSuggestion"));
    run(&mut h, CommandId("acceptSelectedSuggestion"));
    let actual = text(&h);
    assert!(
        actual == "foo fob bar\nfoo",
        "[RK-1818] accepted document word {actual:?}"
    );
    assert!(shown(&h).is_empty());
}
#[test]
#[ignore = "explicit difference suite"]
fn trigger_suggest_lists_all_words() {
    let mut h = editor("foo bar\n");
    end(&mut h);
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    let actual = shown(&h);
    assert!(
        actual == ["bar", "foo"],
        "[RK-1819] manual document word suggestions {actual:?}"
    );
    run(&mut h, CommandId("cursorUp"));
    assert!(shown(&h).is_empty());
}
#[test]
#[ignore = "explicit difference suite"]
fn manual_suggestions_include_words_from_another_group() {
    let mut h = editor("fable\n");
    run(&mut h, CommandId::SPLIT_EDITOR);
    assert!(h.app.menu_when_env().multiple_editor_groups);
    h.app.open_memory_buffer("other.txt".into(), "", false);
    h.settle();
    typed(&mut h, "f");
    assert_eq!(text(&h), "f");
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    tick(&mut h, 20);
    let actual = shown(&h);
    assert!(
        actual == ["fable"],
        "[RK-1820] cross-group suggestions {actual:?}"
    );
}
fn suggest_words(recent: bool) -> (Fixture, Desktop) {
    let settings = if recent {
        json!({"editor.suggestSelection":"recentlyUsed"})
    } else {
        json!({})
    };
    let (ws, mut h) = provider(
        "foo fob bar\n",
        settings,
        false,
        |_| json!({"textDocument/completion":[{"label":"fob"},{"label":"foo"}]}),
    );
    end(&mut h);
    typed(&mut h, "f");
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    assert!(
        h.app.completion_popup().pending_req_id.is_some() || h.app.completion_popup().open,
        "no request for {:?}",
        text(&h)
    );
    wait_for(&mut h, |app| app.completion_popup().open);
    assert_eq!(shown(&h), ["fob", "foo"]);
    (ws, h)
}
#[test]
fn completion_filters_the_typed_suffix_and_closes_on_escape() {
    let (_ws, mut h) = suggest_words(false);
    typed(&mut h, "oo");
    let actual = shown(&h);
    assert!(
        actual == ["foo"],
        "[RK-1821] filtered completion choices {actual:?}"
    );
    key(&mut h, Key::Escape);
    assert!(shown(&h).is_empty());
}
#[test]
fn tab_accepts_the_second_completion_in_place() {
    let (_ws, mut h) = suggest_words(false);
    key(&mut h, Key::Down);
    key(&mut h, Key::Tab);
    let actual = text(&h);
    assert!(
        actual == "foo fob bar\nfoo",
        "[RK-1822] Tab acceptance text {actual:?}"
    );
    assert!(shown(&h).is_empty());
}
#[test]
fn enter_accepts_the_second_completion_in_place() {
    let (_ws, mut h) = suggest_words(false);
    key(&mut h, Key::Down);
    key(&mut h, Key::Enter);
    let actual = text(&h);
    assert!(
        actual == "foo fob bar\nfoo",
        "[RK-1823] Enter acceptance text {actual:?}"
    );
    assert!(shown(&h).is_empty());
}
#[test]
#[ignore = "explicit difference suite"]
fn recently_used_completion_gets_focus() {
    let (_ws, mut h) = suggest_words(true);
    assert_eq!(h.app.completion_popup().selected, 0);
    key(&mut h, Key::Down);
    let idx = h.app.completion_popup().selected_item_index().unwrap();
    assert!(h.app.accept_completion_item(idx));
    h.settle();
    assert_eq!(text(&h), "foo fob bar\nfoo");
    typed(&mut h, " f");
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    assert!(
        h.app.completion_popup().pending_req_id.is_some() || h.app.completion_popup().open,
        "no request for {:?}",
        text(&h)
    );
    wait_for(&mut h, |a| a.completion_popup().open);
    assert_eq!(shown(&h), ["fob", "foo"]);
    let focus = h.app.completion_popup().selected;
    assert!(
        focus == 1,
        "[RK-1824] focused item after accepting foo was {focus}"
    );
}
fn snippet() -> Desktop {
    let mut h = editor("");
    assert!(
        h.app
            .expand_snippet_at_active_cursor("f(${1:x}, ${2:y})$0;")
    );
    h.settle();
    h
}
#[test]
fn typing_in_a_snippet_replaces_the_first_placeholder() {
    let mut h = snippet();
    assert_eq!(text(&h), "f(x, y);");
    assert_eq!(selection(&h), (2, 3));
    typed(&mut h, "ab");
    assert_eq!(text(&h), "f(ab, y);");
}
#[test]
#[ignore = "explicit difference suite"]
fn tab_cycles_snippet_placeholders() {
    let mut h = snippet();
    typed(&mut h, "ab");
    key(&mut h, Key::Tab);
    typed(&mut h, "c");
    let actual = text(&h);
    assert!(
        actual == "f(ab, c);",
        "[RK-1825] text after editing two placeholders {actual:?}"
    );
    shortcut(&mut h, "shift-tab");
    assert_eq!(selection(&h), (2, 4));
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    assert_eq!(selection(&h), (8, 8));
}
#[test]
#[ignore = "explicit difference suite"]
fn snippet_choices_open_the_completion_list() {
    let mut h = editor("");
    assert!(h.app.expand_snippet_at_active_cursor("${1|one,two|} $2"));
    h.settle();
    let actual = shown(&h);
    assert!(
        actual == ["one", "two"],
        "[RK-1826] snippet choice list {actual:?}"
    );
    key(&mut h, Key::Down);
    key(&mut h, Key::Tab);
    assert_eq!(text(&h), "two ");
    key(&mut h, Key::Escape);
}
#[test]
#[ignore = "explicit difference suite"]
fn plaintext_user_snippets_join_word_completion() {
    let ws = fixture();
    let user = ws.0.join("User");
    let folder = user.join("snippets");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("plaintext.json"),
        r#"{"Greet":{"prefix":"hello","body":"hello ${1:name}","description":"Say hello"}}"#,
    )
    .unwrap();
    let mut h = desktop(WorkbenchApp::with_platform_and_settings(
        vec![],
        Platform::MacOs,
        Some(user.join("settings.json")),
    ));
    h.app.open_memory_buffer("a.txt".into(), "", false);
    h.settle();
    typed(&mut h, "he");
    let actual = shown(&h);
    assert!(
        actual == ["hello"],
        "[RK-1827] plaintext snippet suggestions {actual:?}"
    );
    key(&mut h, Key::Tab);
    assert_eq!(text(&h), "hello name");
    assert_eq!(selection(&h), (6, 10));
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_space_reaches_the_language_provider() {
    let (_ws, mut h) = provider(
        "foo bar\n",
        json!({}),
        false,
        |_| json!({"textDocument/completion":[{"label":"bar"},{"label":"foo"}]}),
    );
    end(&mut h);
    shortcut(&mut h, "ctrl-space");
    assert!(
        h.app.completion_popup().pending_req_id.is_some() || h.app.completion_popup().open,
        "[RK-1830] Ctrl+Space did not request suggestions"
    );
    wait_for(&mut h, |app| app.completion_popup().open);
    assert_eq!(shown(&h), ["bar", "foo"]);
}
fn hello() -> (Fixture, Desktop) {
    let (ws, mut h) = provider("hello\nhallo", json!({}), false, |_| {
        json!({"textDocument/completion":[
        {"label":"let","filterText":"hallo","textEdit":edit(1,5,5,"hello"),"data":[1,0]}]})
    });
    end(&mut h);
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    wait_for(&mut h, |app| app.completion_popup().open);
    assert_eq!(shown(&h), ["let"]);
    assert!(h.app.accept_completion_item(0));
    h.settle();
    (ws, h)
}
#[test]
fn unresolved_completion_keeps_the_explicit_range() {
    let (_ws, h) = hello();
    assert_eq!(text(&h), "hello\nhallohello");
}
#[test]
fn typing_at_the_end_of_an_unresolved_completion() {
    let (_ws, mut h) = hello();
    let initial = selection(&h).1;
    typed(&mut h, "TYPING");
    let actual = text(&h);
    assert!(
        initial == 16 && actual == "hello\nhallohelloTYPING",
        "[RK-1831] completion caret {initial}, after typing {actual:?}"
    );
}
#[test]
fn typing_before_the_accepted_completion() {
    let (_ws, mut h) = hello();
    h.shortcut(cpui::Shortcut::command(Key::Home));
    h.settle();
    typed(&mut h, "TYPING");
    assert_eq!(text(&h), "TYPINGhello\nhallohello");
    assert_eq!(selection(&h), (6, 6));
}

#[test]
#[ignore = "explicit difference suite"]
fn resolve_completion_adds_the_late_edit() {
    let (ws, mut h) = provider("hello\nhallo", json!({}), false, |_| {
        let initial =
            json!({"label":"let","filterText":"hallo","textEdit":edit(1,5,5,"hello"),"data":[1,0]});
        let mut resolved = initial.clone();
        resolved["additionalTextEdits"] = json!([edit(0, 0, 0, "I came late")]);
        json!({"textDocument/completion":[initial],"completionItem/resolve":resolved})
    });
    end(&mut h);
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    wait_for(&mut h, |app| app.completion_popup().open);
    assert_eq!(shown(&h), ["let"]);
    key(&mut h, Key::Enter);
    run(&mut h, CommandId::SHOW_HOVER);
    wait_for(&mut h, |app| app.hover_card().open);
    let requested = fs::read_to_string(ws.0.join("requests"))
        .unwrap()
        .contains("completionItem/resolve");
    let actual = text(&h);
    assert!(
        requested && actual == "I came latehello\nhallohello",
        "[RK-1848] resolve invoked={requested}, accepted text {actual:?}"
    );
    run(&mut h, CommandId::UNDO);
    assert_eq!(text(&h), "hello\nhallo");
}

fn mention_sequence(reopen: bool, steps: &[&str], manual: bool) -> Vec<String> {
    let (_ws, mut h) = provider(
        "",
        json!({"editor.quickSuggestions":false,"editor.suggest.reopenOnDelete":reopen}),
        false,
        |_| json!({"textDocument/completion":{"isIncomplete":true,"items":[{"label":"abc"},{"label":"index"}]}}),
    );
    let mut observed = Vec::new();
    for step in steps {
        match *step {
            "Left" => key(&mut h, Key::Left),
            "Right" => key(&mut h, Key::Right),
            "Escape" => key(&mut h, Key::Escape),
            "Backspace" => key(&mut h, Key::Backspace),
            "TurnOffReopenOnDelete" => {
                h.app.apply_settings_jsonc(Some(r#"{"editor.quickSuggestions":false,"editor.suggest.reopenOnDelete":false}"#),None).unwrap();
                h.settle();
            }
            s => {
                typed(&mut h, s);
                if s == "@" && manual {
                    run(&mut h, CommandId::TRIGGER_SUGGEST);
                }
            }
        }
        tick(&mut h, 100);
        wait_for(&mut h, |app| {
            app.completion_popup().pending_req_id.is_none()
        });
        let labels = shown(&h);
        let state = if labels.is_empty() {
            "closed".into()
        } else {
            labels.join(", ")
        };
        observed.push(format!("{}: {state}", text(&h)));
    }
    observed
}
#[test]
#[ignore = "explicit difference suite"]
fn typing_the_provider_trigger_shows_mentions() {
    let actual = mention_sequence(true, &["@"], false);
    assert!(
        actual == ["@: abc, index"],
        "[RK-1849] advertised trigger character produced {actual:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn mentions_reopen_on() {
    let actual = mention_sequence(true, &["@", "i", "q", "Backspace", "Backspace"], true);
    assert!(
        actual
            == [
                "@: abc, index",
                "@i: index",
                "@iq: closed",
                "@i: index",
                "@: abc, index"
            ],
        "[RK-1850] mention sequence {actual:?}"
    );
}
#[test]
fn mentions_reopen_off() {
    let actual = mention_sequence(false, &["@", "i", "q", "Backspace", "Backspace"], true);
    assert!(
        actual
            == [
                "@: abc, index",
                "@i: index",
                "@iq: closed",
                "@i: closed",
                "@: closed"
            ],
        "[RK-1851] mention sequence {actual:?}"
    );
}
#[test]
fn mentions_escape() {
    let actual = mention_sequence(true, &["@", "i", "Escape", "Backspace"], true);
    assert!(
        actual == ["@: abc, index", "@i: index", "@i: closed", "@: closed"],
        "[RK-1852] mention sequence {actual:?}"
    );
}
#[test]
fn mentions_cursor_keys() {
    let actual = mention_sequence(true, &["@", "i", "q", "Left", "Right", "Backspace"], true);
    assert!(
        actual
            == [
                "@: abc, index",
                "@i: index",
                "@iq: closed",
                "@iq: closed",
                "@iq: closed",
                "@i: closed"
            ],
        "[RK-1853] mention sequence {actual:?}"
    );
}
#[test]
fn mentions_past_word() {
    let actual = mention_sequence(true, &["@", "q", " ", "a", "b", "Backspace"], true);
    assert!(
        actual
            == [
                "@: abc, index",
                "@q: closed",
                "@q : closed",
                "@q a: closed",
                "@q ab: closed",
                "@q a: closed"
            ],
        "[RK-1854] mention sequence {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn mentions_move_left() {
    let actual = mention_sequence(true, &["@", "i", "Left"], true);
    assert!(
        actual == ["@: abc, index", "@i: index", "@i: closed"],
        "[RK-1855] mention sequence {actual:?}"
    );
}
#[test]
fn mentions_disable_after_typo() {
    let actual = mention_sequence(
        true,
        &["@", "i", "q", "TurnOffReopenOnDelete", "Backspace"],
        true,
    );
    assert!(
        actual
            == [
                "@: abc, index",
                "@i: index",
                "@iq: closed",
                "@iq: closed",
                "@i: closed"
            ],
        "[RK-1856] mention sequence {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn mentions_two_typos() {
    let actual = mention_sequence(true, &["@", "i", "q", "x", "Backspace", "Backspace"], true);
    assert!(
        actual
            == [
                "@: abc, index",
                "@i: index",
                "@iq: closed",
                "@iqx: closed",
                "@iq: closed",
                "@i: index"
            ],
        "[RK-1857] mention sequence {actual:?}"
    );
}
