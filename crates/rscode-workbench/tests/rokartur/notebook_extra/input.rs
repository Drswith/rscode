use super::{
    BOOK, Desktop, Fixture, book, buffer, code, configure, content, index, jump, md, open, run,
    support::{caret, center, selection},
};
use cpui::{Key, Pinch, Rect};
use rscode_workspace::CommandId;
use serde_json::Value;

// Keep the actual source strings on their own lines and measure character
// advance from the editor's IME cursor before targeting those lines.
fn source_lines(first: &str, rest: &[&str]) -> (Fixture, Desktop) {
    let rows = rest
        .iter()
        .map(|s| serde_json::to_string(s).unwrap())
        .collect::<Vec<_>>()
        .join(",\n");
    let s = format!(
        "{{\"cells\":[\n{},\n{{\"cell_type\":\"code\",\"source\":[\n{rows}\n],\"execution_count\":null,\"metadata\":{{}},\"outputs\":[]}}\n],\"metadata\":{{}},\"nbformat\":4,\"nbformat_minor\":4}}",
        code(first)
    );
    open(BOOK, &s)
}
fn grid(h: &mut Desktop) -> (Rect, f32, f32) {
    let first = caret(h);
    h.key(Key::Right);
    h.settle();
    let width = caret(h).x - first.x;
    let height = h.app.active_editor_settings().render.line_height;
    assert!(width > 0. && height > 0.);
    (first, width, height)
}
fn target(h: &mut Desktop, text: &str) -> (f32, f32) {
    let (origin, width, height) = grid(h);
    let p = buffer(h).char_to_point(index(h, text));
    let point = (
        origin.x + width * (p.col_utf8 as f32 + 0.15),
        origin.y + (p.line as f32 + 0.5) * height,
    );
    assert!(
        h.app
            .active_tab_view()
            .unwrap()
            .last_rect
            .contains(point.0, point.1)
    );
    point
}

#[test]
#[ignore = "explicit difference suite"]
fn a_pinch_over_an_inactive_cell_zooms_without_moving_focus() {
    let (_ws, mut h) = source_lines("a = 1", &["b = 2"]);
    configure(&mut h, r#"{"editor.mouseWheelZoom":true}"#);
    let pos = target(&mut h, "b = 2");
    jump(&mut h, "a = 1");
    let before = h.app.active_editor_settings().render.font_size;
    let prior = selection(&h);
    h.move_to(pos);
    h.ctx.input.pinch = Some(Pinch {
        factor: 1.1,
        center: pos,
    });
    h.frame();
    h.settle();
    assert_eq!(selection(&h), prior);
    assert!(
        h.app.active_editor_settings().render.font_size > before,
        "[RK-7316] A 1.1x pinch over the second Python source should increase notebook font size without moving the first selection, the editor stayed at its original size"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_cell_list_takes_the_keyboard_and_enter_and_escape_move_into_and_out_of_a_cell() {
    let (_ws, mut h) = book(&[md("# Title"), code("a = 1")]);
    let text = buffer(&h).text();
    h.key(Key::Down);
    h.settle();
    let after_down = selection(&h);
    h.key(Key::Enter);
    h.settle();
    h.key(Key::Escape);
    h.settle();
    assert!(after_down.1 > 0);
    assert!(
        text == buffer(&h).text() && !buffer(&h).is_dirty(),
        "[RK-7319] Down, Enter and Escape should move between the notebook list and editor without editing the document, Enter inserted a newline"
    );
}

fn area(h: &Desktop) -> Rect {
    h.app.active_tab_view().unwrap().last_rect
}
fn scroll(h: &Desktop) -> f32 {
    h.app.active_tab_view().unwrap().scroll_y
}
fn wheel(h: &mut Desktop, dy: f32) {
    h.scroll_at(center(area(h)), 0., dy);
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn the_notebook_list_scrolls_beyond_its_last_cell_with_the_wheel() {
    let (_ws, mut h) = book(&[code("x")]);
    assert!(
        buffer(&h).line_count() as f32 * h.app.active_editor_settings().render.line_height
            < area(&h).h
    );
    wheel(&mut h, 50.);
    let y = scroll(&h);
    assert!(
        y == 50.,
        "[RK-7328] A 50px wheel movement should scroll beyond a one-cell document by 50px, observed {y}px"
    );
}
fn rows(count: usize) -> Vec<Value> {
    (0..count).map(|i| code(&format!("x = {i}"))).collect()
}

#[test]
fn the_window_edge_presses_the_notebook_list_scrollbar() {
    let (_ws, mut h) = book(&rows(40));
    assert!(
        buffer(&h).line_count() as f32 * h.app.active_editor_settings().render.line_height
            > area(&h).h
    );
    let pos = (
        h.app.last_layout.bounds.right() - 1.,
        area(&h).bottom() - 20.,
    );
    assert!(pos.0 >= area(&h).right());
    let before = selection(&h);
    assert_eq!(scroll(&h), 0.);
    h.move_to(pos);
    assert_eq!(scroll(&h), 0.);
    h.press_at(pos);
    h.release_at(pos);
    h.settle();
    assert_eq!(selection(&h), before);
    assert!(
        scroll(&h) > 0.,
        "[RK-7331] Clicking one pixel from the window edge below the thumb should scroll the 40-cell notebook, offset remained zero"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_cell_dragged_by_its_left_column_moves_or_copies_to_the_drop_place() {
    let (_ws, mut h) = book(&[code("a"), code("b"), code("c")]);
    // Use the visible left-column line labels of the three serialized entries.
    // The ordinary editor has no separate notebook drag handle.
    let boxes = h.app.collect_visible_canvas_ink_boxes();
    let row = |n: &str| center(boxes.iter().find(|(_, s)| s == n).unwrap().0);
    let first = row("2");
    let last = row("4");
    let end = (first.0, last.1 + 6.);
    h.move_to(first);
    h.press_at(first);
    h.move_to((first.0, first.1 + 10.));
    h.frame();
    h.move_to(end);
    h.frame();
    h.release_at(end);
    h.settle();
    let s = content(&h);
    assert!(
        s["cells"] == serde_json::json!([code("b"), code("c"), code("a")]),
        "[RK-7327] Dragging from the first entry's left column below the third should produce b, c, a. The file kept its original order"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_outline_header_collapses_and_expands_the_notebook_s_headers() {
    use rscode_workbench::ExplorerPaneId;
    let (_ws, mut h) = book(&[md("# Title\n## Part"), md("# Other")]);
    let header = h.app.explorer_panes.stack.header_rects[1];
    h.click_at((header.x + 40., center(header).1));
    h.settle();
    assert!(h.app.explorer_panes.is_expanded(ExplorerPaneId::Outline));
    h.app.outline_state.collapse_all();
    h.frame();
    h.settle();
    let folded = h.app.outline_state.collapsed.len();
    h.app.outline_state.expand_all();
    h.frame();
    h.settle();
    let depths = h
        .app
        .outline_state
        .cached_rows()
        .iter()
        .map(|row| row.depth)
        .collect::<Vec<_>>();
    assert!(
        folded == 1 && depths == [0, 1, 0],
        "[RK-7332] Notebook Outline should collapse Title and then expand to depths 0, 1, 0 for Title, Part and Other, those headings were not available"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn markdown_headers_fold_their_sections() {
    let (_ws, mut h) = book(&[md("# A"), code("x"), md("## B"), code("y")]);
    h.resize(1520., 800.);
    h.settle();
    let visible = |h: &Desktop, line: &str| {
        h.app
            .collect_visible_canvas_ink_boxes()
            .iter()
            .any(|(_, s)| s == line)
    };
    jump(&mut h, "y\"");
    run(&mut h, CommandId("notebook.fold"));
    assert!((2..=5).all(|i| visible(&h, &i.to_string())));
    jump(&mut h, "## B");
    run(&mut h, CommandId("notebook.fold"));
    assert!(
        visible(&h, "4") && !visible(&h, "5"),
        "[RK-7333] Folding the level-two Markdown header should hide its child y while retaining the header, both remain visible"
    );
}
