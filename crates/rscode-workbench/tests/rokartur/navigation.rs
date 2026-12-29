//! Delayed provider, references and navigation checks from edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
use super::support::{Desktop, Fixture, caret, center, icon, selection, wait_for};
use super::{language, log, requests, run, side_reference, sync_lsp, text, workspace};
use cpui::Key;
use cpui_test::Role;
use rscode_workspace::CommandId;
use serde_json::json;
use std::time::Duration;

const SOURCE: &str = "foo\nbar foo\n";
const DEFINITION: &str = "textDocument/definition";

// The peer withholds the answer until the releaseDefinition barrier. Both
// responses are consumed by the real supervisor in wire order, without sleeps.
fn pending(column: u32) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.rs", SOURCE);
    language(&tmp, &mut h, "definition-delay");
    h.app.goto_line_in_active_tab(2, Some(column + 1));
    run(&mut h, CommandId::REVEAL_DEFINITION);
    sync_lsp(&mut h, "pendingDefinition");
    assert_eq!(requests(&tmp, DEFINITION), 1);
    let request = log(&tmp)
        .into_iter()
        .find(|m| m["method"] == DEFINITION)
        .unwrap();
    assert_eq!(
        request["params"]["position"],
        json!({"line":1,"character":column})
    );
    assert_eq!(selection(&h).1, 4 + column as usize);
    (tmp, h)
}

#[test]
fn unblocked_definition_navigates_after_reply() {
    let (_tmp, mut h) = pending(5);
    sync_lsp(&mut h, "releaseDefinition");
    assert_eq!(selection(&h), (0, 0));
    assert_eq!(text(&h), SOURCE);
}

#[test]
#[ignore = "explicit difference suite"]
fn cancelled_definition_ignores_late_reply() {
    let (_tmp, mut h) = pending(5);
    run(&mut h, CommandId("editor.cancelOperation"));
    assert_eq!(selection(&h), (9, 9));
    sync_lsp(&mut h, "releaseDefinition");
    let at = selection(&h);
    assert!(
        at == (9, 9),
        "[RK-7800] Late definition after editor.cancelOperation moved the cursor from (9, 9) to {at:?}"
    );
}

fn upper_editor(h: &Desktop) -> Vec<u32> {
    let r = h.app.last_layout.editor_rect;
    let canvas = h.app.active_tab_view().unwrap().last_rect;
    let screen = h.snapshot();
    let mut strip = Vec::new();
    for y in r.y as usize..(canvas.y as usize + 5) {
        let offset = y * screen.width as usize;
        strip.extend_from_slice(&screen.pixels[offset + r.x as usize..offset + r.right() as usize]);
    }
    assert!(!strip.is_empty());
    strip
}

#[test]
#[ignore = "explicit difference suite"]
fn definition_progress_after_delay() {
    let (_tmp, mut h) = pending(0);
    let before = upper_editor(&h);
    h.advance(Duration::from_millis(250));
    let delayed = upper_editor(&h);
    sync_lsp(&mut h, "releaseDefinition");
    assert_eq!(selection(&h), (0, 0));
    assert!(
        before != delayed,
        "[RK-7801] No pixel changed in the editor header or top edge while a definition stayed outstanding for 250 ms"
    );
    assert_eq!(upper_editor(&h), before);
}

#[test]
#[ignore = "explicit difference suite"]
fn definition_in_jar_requests_content() {
    let (tmp, mut h) = workspace("a.rs", SOURCE);
    language(&tmp, &mut h, "definition-jar");
    run(&mut h, CommandId::REVEAL_DEFINITION);
    sync_lsp(&mut h, "afterJar");
    assert_eq!(requests(&tmp, DEFINITION), 1);
    let tab = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert!(
        tab.rel_path.ends_with("Console.kt"),
        "[RK-7802] A definition at jar:/libs/stdlib-sources.jar!/kotlin/io/Console.kt did not open Console.kt"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn empty_definition_renders_editor_message() {
    let (tmp, mut h) = workspace("a.rs", SOURCE);
    language(&tmp, &mut h, "definition-empty");
    run(&mut h, CommandId::REVEAL_DEFINITION);
    sync_lsp(&mut h, "afterEmpty");
    assert_eq!(requests(&tmp, DEFINITION), 1);
    assert_eq!(selection(&h), (0, 0));
    let area = h.app.active_tab_view().unwrap().last_rect;
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|l| area.contains(l.center().0, l.center().1)
                && l.name()
                    .is_some_and(|n| n.to_lowercase().contains("no definition"))),
        "[RK-7803] Empty definition result for foo did not display a No definition message in the editor"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn reference_preview_keyboard_owns_selected_location() {
    let (_tmp, mut h) = side_reference();
    assert_eq!(selection(&h), (0, 0));
    run(&mut h, CommandId("togglePeekWidgetFocus"));
    h.type_text("x");
    h.settle();
    let actual = text(&h);
    assert!(
        actual == "foo\nbar foo\nxfoo\n",
        "[RK-7804] Typing x in the second reference preview should edit line 3, got {actual:?}"
    );
    assert!(h.app.references_popup().open);
    run(&mut h, CommandId("togglePeekWidgetFocus"));
    run(&mut h, CommandId("closeReferenceSearch"));
    assert!(!h.app.references_popup().open);
}

#[test]
#[ignore = "explicit difference suite"]
fn close_reference_from_second_group() {
    let (_tmp, mut h) = side_reference();
    let group = h.app.editor_groups.active_group_id;
    run(&mut h, CommandId::SPLIT_EDITOR);
    assert_ne!(group, h.app.editor_groups.active_group_id);
    assert!(h.app.references_popup().open);
    run(&mut h, CommandId("closeReferenceSearch"));
    assert!(h.app.editor_groups.focus_group(group));
    h.settle();
    assert!(
        !h.app.references_popup().open,
        "[RK-7805] closeReferenceSearch in the second editor group left the first group's References popup open"
    );
}

fn options(h: &Desktop) -> bool {
    let area = h.app.last_layout.editor_rect;
    ["case-sensitive", "whole-word"].into_iter().all(|name| {
        let glyph = icon(name);
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some(glyph.as_str()) && area.contains(e.center().0, e.center().1))
    })
}

#[test]
fn visible_find_options_positive_control() {
    let (_tmp, mut h) = workspace("a.txt", "the cat\nthe dog\nthe end");
    assert!(!options(&h));
    run(&mut h, CommandId("actions.find"));
    assert!(options(&h));
}

#[test]
#[ignore = "explicit difference suite"]
fn hidden_find_options_for_next_match() {
    let (_tmp, mut h) = workspace("a.txt", "the cat\nthe dog\nthe end");
    assert!(!options(&h));
    run(
        &mut h,
        CommandId("editor.action.addSelectionToNextFindMatch"),
    );
    assert_eq!(selection(&h), (0, 3));
    assert!(
        options(&h),
        "[RK-7806] Selecting the word the via Add Selection to Next Find Match did not reveal case and whole-word options"
    );
    run(
        &mut h,
        CommandId("editor.action.addSelectionToNextFindMatch"),
    );
    assert!(options(&h));
    h.advance(Duration::from_millis(2100));
    assert!(!options(&h));
}

#[test]
#[ignore = "explicit difference suite"]
fn hidden_find_options_for_case_toggle() {
    let (_tmp, mut h) = workspace("a.txt", "the cat\nthe dog\nthe end");
    assert!(!options(&h));
    run(&mut h, CommandId("toggleFindCaseSensitive"));
    assert!(
        options(&h),
        "[RK-7807] toggleFindCaseSensitive with Find closed did not show the temporary options"
    );
    h.advance(Duration::from_millis(2100));
    assert!(!options(&h));
}

#[test]
#[ignore = "explicit difference suite"]
fn command_click_respects_swapped_multicursor_binding() {
    let (tmp, mut h) = workspace("a.rs", SOURCE);
    h.app
        .apply_settings_jsonc(Some(r#"{"editor.multiCursorModifier":"ctrlCmd"}"#), None)
        .unwrap();
    language(&tmp, &mut h, "definition");
    h.app.goto_line_in_active_tab(2, Some(6));
    h.settle();
    let word = center(caret(&h));
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    h.hold_command(true);
    h.click_at(word);
    h.hold_command(false);
    sync_lsp(&mut h, "swapped");
    let count = requests(&tmp, DEFINITION);
    assert!(
        count == 0,
        "[RK-7808] With multiCursorModifier=ctrlCmd a primary click still sent {count} definition request(s)"
    );
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .as_slice()
            .len(),
        2
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn breadcrumbs_keyboard_reveals_parent() {
    let (_tmp, mut h) = workspace("a.ts", "class A {\n  run() {}\n}\n");
    wait_for(&mut h, |a| {
        !a.active_buffer_entry().unwrap().syntax.symbols.is_empty()
    });
    h.app.goto_line_in_active_tab(2, Some(3));
    h.settle();
    assert_eq!(selection(&h), (12, 12));
    run(&mut h, CommandId("breadcrumbs.focus"));
    for key in [Key::Left, Key::Left, Key::Left, Key::Right, Key::Space] {
        h.key(key);
        h.settle();
    }
    let at = selection(&h);
    assert!(
        at == (6, 6),
        "[RK-7809] Breadcrumb focus, Left x3, Right and Space should reveal class A at (6, 6), got {at:?}"
    );
}
