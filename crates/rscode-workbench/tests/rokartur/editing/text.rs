use super::{
    configure, contents, run,
    support::{Desktop, Fixture, desktop, fixture, shortcut, wait_for},
};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use std::{fs, path::Path};

pub(super) fn document(name: &str, text: &str, settings: &str) -> (Fixture, Desktop) {
    let dir = fixture();
    fs::write(dir.0.join(name), text).unwrap();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![dir.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    configure(&mut h, settings);
    assert!(h.app.open_file(Path::new(name), false));
    h.settle();
    (dir, h)
}

#[test]
#[ignore = "explicit difference suite"]
fn an_edit_in_a_read_only_editor_shows_why_and_escape_closes_it() {
    let (_dir, mut h) = document(
        "ro.txt",
        "abc\ndef",
        r#"{"files.readonlyInclude":{"ro.txt":true}}"#,
    );
    h.type_text("x");
    h.settle();
    let got = contents(&h);
    assert!(
        got == "abc\ndef",
        "[RK-5304] Editing a configured read-only file should leave its text unchanged, got {got:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_session_commands_set_toggle_and_reset_the_override() {
    let (_dir, mut h) = document("a.txt", "a", "{}");
    for (cmd, blocked) in [
        (
            "workbench.action.files.setActiveEditorReadonlyInSession",
            true,
        ),
        (
            "workbench.action.files.toggleActiveEditorReadonlyInSession",
            false,
        ),
        (
            "workbench.action.files.toggleActiveEditorReadonlyInSession",
            true,
        ),
        (
            "workbench.action.files.setActiveEditorWriteableInSession",
            false,
        ),
        (
            "workbench.action.files.resetActiveEditorReadonlyInSession",
            false,
        ),
    ] {
        run(&mut h, cmd);
        let before = contents(&h);
        h.type_text("z");
        h.settle();
        let changed = before != contents(&h);
        assert!(
            changed != blocked,
            "[RK-5309] After {cmd} expected read-only={blocked}, text changed={changed}"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn a_shown_model_loses_its_ls_and_ps_and_an_undo_brings_them_back() {
    let original = "a\u{2028}b\nc\u{2029}";
    let (_dir, mut h) = document(
        "a.txt",
        original,
        r#"{"editor.unusualLineTerminators":"auto"}"#,
    );
    let cleaned = contents(&h);
    assert!(
        cleaned == "ab\nc",
        "[RK-5333] Opening a document with automatic removal should strip LS and PS, got {cleaned:?}"
    );
    shortcut(&mut h, "cmd-z");
    assert_eq!(contents(&h), original);
}

#[test]
#[ignore = "explicit difference suite"]
fn the_question_follows_the_dialog_style() {
    let (_dir, h) = document("a.txt", "a\u{2028}b", r#"{"window.dialogStyle":"custom"}"#);
    assert!(
        h.find(Role::Label, "Detected unusual line terminators")
            .is_some(),
        "[RK-5334] Opening a document with LS should show the custom unusual terminators dialog, its message is missing"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_large_file_turns_off_folding_and_highlights_and_prompts_once() {
    let (dir, mut h) = document("small.txt", "a\n  b\n", "{}");
    let prompts = |h: &Desktop| {
        h.app
            .notifications
            .items
            .iter()
            .filter(|n| n.message.starts_with("large.txt: tokenization"))
            .count()
    };
    assert_eq!(prompts(&h), 0);
    fs::write(dir.0.join("large.txt"), "a\n  b\n".repeat(150_001)).unwrap();
    assert!(h.app.open_file(Path::new("large.txt"), false));
    h.settle();
    let count = prompts(&h);
    assert!(
        count == 1,
        "[RK-5262] Opening a 300002-line document should show one tokenization warning, got {count}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn typed_words_focus_the_next_row_with_that_prefix() {
    use rscode_workbench::explorer::filter::find_type_nav_match;
    let list = ["alpha", "beta", "Bravo", "charlie"];
    for (prefix, expected) in [
        ("b", Some(1)),
        ("br", Some(2)),
        ("be", Some(1)),
        ("a", Some(0)),
        ("z", None),
    ] {
        assert_eq!(find_type_nav_match(list, prefix), expected);
    }
    let mut nav = rscode_workbench::explorer::filter::TypeNavState::new();
    let now = std::time::Instant::now();
    let first = find_type_nav_match(list, nav.push_char_at('b', now));
    assert_eq!(first, Some(1));
    let second = find_type_nav_match(
        list,
        nav.push_char_at('b', now + std::time::Duration::from_millis(40)),
    );
    assert!(
        second == Some(2),
        "[RK-5331] Repeating b after matching beta should advance focus to Bravo at index 2, got {second:?}"
    );
}
