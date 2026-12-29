use super::{Desktop, configure, editor, focus_group, select, selection, shortcut, split, text};
use cpui::Key;
use std::time::Duration;
const CONTENTS: &str = "the cat\nand the dog";
fn find(h: &mut Desktop) {
    shortcut(h, "cmd-f");
    assert!(h.app.find_widget.open);
}
fn delayed_find() -> Desktop {
    let mut h = editor(CONTENTS);
    configure(
        &mut h,
        r#"{"editor.find.findOnType":false,"editor.find.cursorMoveOnType":false}"#,
    );
    select(&mut h, 8, 8);
    find(&mut h);
    h
}
fn type_query(h: &mut Desktop, query: &str) {
    h.shortcut(cpui::Shortcut::command('a'));
    h.settle();
    h.type_text(query);
    h.settle();
}
#[test]
fn find_off_seeds_from_the_word_under_the_caret() {
    let h = delayed_find();
    assert_eq!(h.app.find_widget.query, "and");
    assert_eq!(h.app.find_widget.matches().len(), 1);
    assert_eq!(selection(&h), (8, 8));
}
#[test]
#[ignore = "explicit difference suite"]
fn find_off_waits_to_search_until_enter() {
    let mut h = delayed_find();
    type_query(&mut h, "dog");
    let actual = (h.app.find_widget.matches(), selection(&h));
    assert!(
        actual.0.len() == 1 && actual.0[0] == (8..11) && actual.1 == (8, 8),
        "[RK-508] expected old match 8..11 and caret 8, got {actual:?}"
    );
}
#[test]
fn find_off_enter_commits_the_next_match() {
    let mut h = delayed_find();
    type_query(&mut h, "dog");
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.find_widget.query, "dog");
    assert_eq!(h.app.find_widget.matches().len(), 1);
    assert_eq!(selection(&h).1, 19);
}
#[test]
#[ignore = "explicit difference suite"]
fn find_typing_keeps_cursor_when_configured() {
    let mut h = editor(CONTENTS);
    configure(&mut h, r#"{"editor.find.cursorMoveOnType":false}"#);
    find(&mut h);
    h.type_text("dog");
    h.settle();
    let actual = (h.app.find_widget.matches().len(), selection(&h).1);
    assert!(
        actual == (1, 0),
        "[RK-509] expected one match and unchanged caret, got {actual:?}"
    );
}
#[test]
fn find_match_counts_show_default_labels() {
    let mut h = editor(CONTENTS);
    find(&mut h);
    type_query(&mut h, "missing");
    assert_eq!(h.app.find_widget.status_label(), "No results");
    type_query(&mut h, "the");
    assert_eq!(h.app.find_widget.status_label(), "1 of 2");
}
fn right_find() -> Desktop {
    let mut h = editor(CONTENTS);
    split(&mut h);
    find(&mut h);
    type_query(&mut h, "dog");
    h.advance(Duration::from_millis(500));
    h.settle();
    assert_eq!(h.app.find_widget.query, "dog");
    assert_eq!(h.app.find_widget.matches().len(), 1);
    focus_group(&mut h, 0);
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn left_editor_does_not_inherit_right_find_widget() {
    let h = right_find();
    assert!(
        !h.app.find_widget.open,
        "[RK-510] right find widget stayed open in left editor"
    );
}
#[test]
fn right_find_widget_retains_the_query() {
    let mut h = right_find();
    focus_group(&mut h, 1);
    assert!(h.app.find_widget.open);
    assert_eq!(h.app.find_widget.query, "dog");
    assert_eq!(h.app.find_widget.matches().len(), 1);
}
#[test]
fn split_find_cursor_tracks_deleted_tail() {
    let mut h = editor(CONTENTS);
    select(&mut h, 19, 19);
    split(&mut h);
    focus_group(&mut h, 0);
    select(&mut h, 11, 19);
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .apply_edit(rscode_core::EditCommand::Backspace);
    h.settle();
    focus_group(&mut h, 1);
    assert_eq!(text(&h), "the cat\nand");
    assert_eq!(selection(&h), (11, 11));
}
#[test]
#[ignore = "explicit difference suite"]
fn multiline_find_input_accepts_ctrl_enter() {
    let mut h = editor("ab\ncd\nab\ncd\n");
    find(&mut h);
    h.type_text("ab");
    shortcut(&mut h, "ctrl-enter");
    h.type_text("cd");
    h.settle();
    let actual = (
        h.app.find_widget.query.as_str(),
        h.app.find_widget.matches().len(),
    );
    assert!(
        actual == ("ab\ncd", 2),
        "[RK-511] expected multiline query and two matches, got {actual:?}"
    );
}
