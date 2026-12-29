use super::{
    configure, pixels,
    support::{caret, editor, selection, shortcut},
};
use rscode_core::{BufferId, EditCommand, TextBuffer};
use serde_json::json;

#[test]
#[ignore = "explicit difference suite"]
fn a_press_on_a_cut_line_the_model_lost_renders_nothing_whole() {
    let mut h = editor("aaaaaaaaaa\nbb\n");
    h.app.set_editor_cursor_blinking(false);
    configure(
        &mut h,
        json!({"editor.stopRenderingLineAfter":4,"editor.lineHeight":20}),
    );
    let origin = caret(&h);
    h.key(cpui::Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    assert!(cell > 0.);
    h.key(cpui::Key::Left);
    h.settle();
    // Compare cells 7..10 before/after the live-line press, beyond either caret.
    let tail = |h: &super::Desktop| {
        pixels(
            h,
            (origin.x + 6. * cell).ceil() as usize,
            origin.y as usize,
            (3. * cell) as usize,
            20,
        )
    };
    let before = tail(&h);
    h.click_at((origin.x + 5. * cell, origin.y + 10.));
    h.settle();
    assert!(selection(&h).1 >= 4);
    assert!(
        before != tail(&h),
        "[RK-5600] Clicking beyond a four-character rendering limit should reveal the live line tail, the glyph pixels stayed unchanged"
    );
}

fn changes(a: &str, b: &str) -> Vec<u32> {
    let mut buffer = TextBuffer::from_str(BufferId(1), a);
    buffer.set_selections(rscode_core::SelectionSet::single(
        rscode_core::Selection::range(0, a.chars().count()),
    ));
    buffer.apply_edit(EditCommand::InsertText(b.into()));
    buffer
        .compute_gutter_diff()
        .into_iter()
        .map(|(i, _)| i + 1)
        .collect()
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_diff_peek_shows_next_changes_and_closes() {
    let head = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight";
    let index = "one\nTWO\nthree\nfour\nfive\nsix\nseven\neight";
    let current = "one\nTWO\nthree\nfour\nfive\nsix\nseven\nEIGHT";
    assert_eq!(changes(index, current), [8]);
    let mut h = editor(head);
    shortcut(&mut h, "cmd-a");
    h.type_text(current);
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    let marks: Vec<_> = h
        .app
        .active_buffer_entry()
        .unwrap()
        .gutter_diff
        .iter()
        .map(|m| m.0 + 1)
        .collect();
    assert_eq!(marks, [2, 8]);
    assert_eq!(selection(&h), (0, 0));
    h.app
        .execute_command(rscode_workspace::CommandId("editor.action.dirtydiff.next"));
    h.settle();
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    let line = b.rope().char_to_line(selection(&h).1) + 1;
    assert!(
        line == 2,
        "[RK-5674] With painted changes at 2 and 8, Next Quick Diff from line 1 should move the cursor to line 2, got line {line}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_quick_diff_peek_reads_the_scrollbar_sizes() {
    // Extend both axes to force visible scrollbars for measurement.
    let text = format!(
        "one\ntwo\nthree\n{}",
        "w".repeat(200) + "\n" + &"line\n".repeat(90)
    );
    let mut h = editor(&text);
    shortcut(&mut h, "cmd-a");
    h.type_text(&text.replace("two", "TWO"));
    h.settle();
    configure(
        &mut h,
        json!({"editor.scrollbar.verticalScrollbarSize":30,"editor.scrollbar.horizontalScrollbarSize":20,"editor.minimap.enabled":false,"editor.wordWrap":"off","workbench.experimental.modernUI":false}),
    );

    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().gutter_diff[0].0, 1);
    h.app
        .execute_command(rscode_workspace::CommandId("editor.action.dirtydiff.next"));
    h.settle();
    let r = h.app.active_tab_view().unwrap().last_rect;
    h.move_to((r.right() - 2., r.y + 30.));
    h.settle();
    let mut strip = pixels(&h, r.right() as usize - 48, r.y as usize + 30, 48, 1);
    strip.reverse();
    let width = strip.iter().take_while(|&&p| p == strip[0]).count();
    assert!(width > 0 && width < 48);
    let mut bottom = pixels(&h, r.x as usize + 150, r.bottom() as usize - 36, 1, 36);
    bottom.reverse();
    let height = bottom.iter().take_while(|&&p| p == bottom[0]).count();
    assert!(height > 0 && height < 36);
    assert!(
        (width, height) == (30, 20),
        "[RK-5675] The outer quick-diff editor should honor 30px vertical and 20px horizontal scrollbars, measured {width}px and {height}px"
    );
}
