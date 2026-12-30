use super::{
    configure,
    support::{Desktop, caret, center, editor, selection, shortcut, two_lines},
};
use cpui::{Key, Rect};
use rscode_core::Selection;
use rscode_workbench::vsc_ui::floating_menu::{
    VscMenuEntry, active_menu_entries, active_menu_rect,
};
use rscode_workspace::CommandId;
use std::time::Duration;

fn area(h: &Desktop) -> Rect {
    h.app.active_tab_view().unwrap().last_rect
}
fn height(h: &Desktop) -> f32 {
    h.app.active_editor_settings().render.line_height
}
fn line_number(h: &Desktop, line: u32) -> (f32, f32) {
    let text = line.to_string();
    let rect = h
        .app
        .collect_visible_canvas_ink_boxes()
        .into_iter()
        .find(|(_, s)| s == &text)
        .expect("numbered row")
        .0;
    center(rect)
}

#[test]
fn the_line_number_menu_selects_the_line_and_shows_contributed_items() {
    let mut h = editor("hello world\nsecond line");
    let target = line_number(&h, 2);
    h.secondary_click_at(target);
    h.settle();
    let actual = selection(&h);
    assert!(
        actual == (12, 23),
        "Right-clicking line number 2 should select the entire second line, got {actual:?}"
    );
    choose_breakpoint(&mut h, "Add Breakpoint");
    let path = std::path::Path::new("a.txt");
    assert!(h.app.debug_state().breakpoints_for_path(path).unwrap().contains(&2));
    assert_eq!(selection(&h), (12, 23));
    h.app.goto_line_in_active_tab(1, Some(3));
    h.settle();
    let gutter = area(&h).x + 4.;
    h.secondary_click_at((gutter, target.1));
    h.settle();
    choose_breakpoint(&mut h, "Remove Breakpoint");
    assert!(h.app.debug_state().breakpoints_for_path(path).is_none());
    assert_eq!(selection(&h), (2, 2));
}

fn choose_breakpoint(h: &mut Desktop, name: &str) {
    let point = h.find(cpui_test::Role::Label, name).expect("line action").center();
    h.move_to(point);
    h.click_at(point);
    h.settle();
}

fn indented() -> Desktop {
    editor("one\n  two\n  three\n\nfour")
}

#[test]
fn a_press_in_the_empty_decorations_lane_places_the_caret_and_only_the_chevron_folds() {
    let mut h = indented();
    let origin = caret(&h);
    let line = height(&h);
    h.click_at((origin.x - 3., origin.y + 4.5 * line));
    h.settle();
    let actual = selection(&h);
    assert_eq!(actual, (19, 19));
    h.click_at((origin.x - 3., origin.y + 0.5 * line));
    h.settle();
    let first = selection(&h);
    assert_eq!(first, (0, 0));
    assert!(h.app.active_tab_view().unwrap().folded_lines.is_empty());
}
#[test]
fn gutter_presses_select_whole_lines_and_drags_extend_them() {
    let mut h = editor("one\ntwo\nthree\nfour");
    let [a, b, d] = [1, 2, 4].map(|line| line_number(&h, line));
    h.press_at(b);
    let first = selection(&h);
    h.move_to(d);
    h.frame();
    let last = selection(&h);
    h.move_to(a);
    h.frame();
    let upward = selection(&h);
    h.release_at(a);
    h.settle();
    assert!(
        first == (4, 8) && last == (4, 18) && upward == (8, 0),
        "Gutter press and drags down then up should select (4,8), (4,18), (8,0), got {first:?}, {last:?}, {upward:?}"
    );
}

#[test]
fn shift_gutter_drag_extends_from_the_existing_column() {
    let mut h = editor("one\ntwo\nthree\nfour");
    h.app.goto_line_in_active_tab(1, Some(3));
    h.settle();
    assert_eq!(selection(&h), (2, 2));
    let target = line_number(&h, 3);
    h.hold_shift(true);
    h.press_at(target);
    h.release_at(target);
    h.hold_shift(false);
    h.settle();
    let actual = selection(&h);
    assert!(
        actual == (2, 14),
        "Shift gutter selection should extend from the original column to the start of line 4, got {actual:?}"
    );
}

fn middle(h: &mut Desktop, point: (f32, f32), pressed: bool, held: bool) {
    let i = &mut h.ctx.input;
    i.pointer = Some(point);
    i.middle_pressed = pressed;
    i.middle_down = held;
    i.middle_released = !held;
    h.frame();
}
#[test]
#[ignore = "explicit difference suite"]
fn a_middle_button_drag_past_every_line_end_adds_a_cursor_at_each_end() {
    let text = "return response()->json([\n    'message' => 'Role deleted successfully',\n    'success' => true,\n]);";
    let mut h = editor(text);
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    h.key(Key::Left);
    h.settle();
    let x = origin.x + cell * (text.lines().map(str::len).max().unwrap() + 8) as f32;
    let start = (x, origin.y + 0.5 * height(&h));
    let end = (x, origin.y + 3.5 * height(&h));
    assert!(area(&h).contains(end.0, end.1));
    middle(&mut h, start, true, true);
    middle(&mut h, end, false, true);
    let cursors = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .as_slice()
        .to_vec();
    middle(&mut h, end, false, false);
    let mut index = 0;
    let expected: Vec<_> = text
        .lines()
        .map(|s| {
            index += s.len() + 1;
            Selection::caret(index - 1)
        })
        .collect();
    assert!(
        cursors == expected,
        "[RK-3805] Middle drag past four line ends should leave one caret at each end, observed {cursors:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_middle_click_right_of_a_tabs_midpoint_lands_after_the_tab() {
    let mut h = editor("\tab");
    configure(
        &mut h,
        r#"{"editor.tabSize":4,"editor.detectIndentation":false}"#,
    );
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let advance = caret(&h).x - origin.x;
    assert!(advance > 0.);
    h.key(Key::Left);
    h.settle();
    let point = (origin.x + advance * 2.2 / 4., origin.y + 0.5 * height(&h));
    middle(&mut h, point, true, true);
    let pos = selection(&h);
    middle(&mut h, point, false, false);
    assert!(
        pos == (1, 1),
        "[RK-3806] Middle press at column 2.2 of a four-column tab should land after the tab, got {pos:?}"
    );
}

fn many_lines() -> String {
    (1..=300).map(|n| format!("line {n}\n")).collect()
}
fn tall() -> Desktop {
    editor(
        &(0..300)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

#[test]
#[ignore = "explicit difference suite"]
fn a_selecting_drag_below_the_editor_scrolls_and_selects_to_the_bottom_line() {
    let mut h = tall();
    let r = area(&h);
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    let point = (origin.x + cell * 3., r.bottom() + 50.);
    h.press_at((origin.x + 0.1, origin.y + 0.5 * height(&h)));
    h.move_to(point);
    h.advance(Duration::from_millis(50));
    h.frame();
    let top = h.app.active_tab_view().unwrap().scroll_y;
    let pos = selection(&h);
    h.release_at(point);
    h.advance(Duration::from_millis(50));
    assert!(
        top > 0.,
        "[RK-3807] Holding the selection 50px below the viewport for 50ms should scroll down, the editor stayed at the top"
    );
    let bottom = ((top + r.h) / height(&h)).ceil() as usize - 1;
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    assert_eq!(pos.0, 0);
    assert_eq!(b.rope().char_to_line(pos.1), bottom);
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, top);
}
#[test]
#[ignore = "explicit difference suite"]
fn a_drag_into_the_vertical_scrollbar_without_the_minimap_scrolls_right() {
    let mut h = editor(&"x".repeat(2000));
    configure(&mut h, r#"{"editor.minimap.enabled":false}"#);
    assert!(!h.app.active_editor_settings().render.minimap_enabled);
    let r = area(&h);
    let end = (r.right() - 5., r.y + 5.);
    h.press_at((caret(&h).x + 100., end.1));
    h.move_to(end);
    h.advance(Duration::from_millis(50));
    h.frame();
    let dx = h.app.active_tab_view().unwrap().scroll_x;
    h.release_at(end);
    assert!(
        dx > 0.,
        "[RK-3808] Dragging to 5px from the editor edge without a minimap should scroll right, measured no horizontal movement"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_bottom_edge_hit_test_leaves_out_the_horizontal_scrollbar() {
    let mut h = tall();
    let r = area(&h);
    let line = height(&h);
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    let top = 10. * line + (5. - r.h).rem_euclid(line);
    h.app.active_tab_view_mut().unwrap().scroll_y = top;
    h.settle();
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, top);
    let bottom = ((top + r.h) / line).floor() as usize;
    let start = (origin.x + 1., r.y + 20.);
    let end = (origin.x + cell * 3., r.bottom() + 1.);
    h.press_at(start);
    h.move_to(end);
    h.frame();
    let pos = selection(&h).1;
    h.release_at(end);
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    let expected = b.rope().line_to_char(bottom) + format!("line {bottom}").len();
    assert!(
        pos == expected,
        "[RK-3809] A bottom row showing only 5px below the horizontal scrollbar should select to its end, got offset {pos} instead of {expected}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_scrollbar_menu_writes_the_minimap_settings() {
    let mut h = editor(&many_lines());
    let r = area(&h);
    h.secondary_click_at((r.right() - 5., r.y + 100.));
    h.settle();
    let items: Vec<_> = active_menu_entries()
        .into_iter()
        .filter_map(|item| match item {
            VscMenuEntry::Item { label, .. } => Some(label),
            _ => None,
        })
        .collect();
    let actual = items.iter().any(|s| s == "Minimap");
    assert!(
        actual,
        "[RK-3810] Right-clicking the scrollbar should expose the Minimap menu, that command is missing"
    );
    h.key(Key::Escape);
}

fn track(h: &Desktop) -> Vec<u32> {
    let r = area(h);
    let s = h.snapshot();
    let mut v = Vec::new();
    for y in r.y as usize..r.bottom() as usize {
        let end = y * s.width as usize + r.right() as usize;
        v.extend_from_slice(&s.pixels[end - 14..end]);
    }
    v
}
#[test]
fn the_scrollbars_stay_shown_over_the_minimap_and_the_track() {
    let mut h = editor(&many_lines());
    configure(&mut h, r#"{"editor.minimap.enabled":true}"#);
    let r = area(&h);
    let y = r.y + 100.;
    h.move_to((r.x - 20., y));
    h.advance(Duration::from_secs(1));
    h.settle();
    let hidden = track(&h);
    for x in [r.x + 100., r.right() - 45., r.right() - 5.] {
        h.move_to((x, y));
        h.settle();
        assert!(track(&h) != hidden);
    }
    h.advance(Duration::from_secs(1));
    assert!(track(&h) != hidden);
    h.move_to((r.x - 20., y));
    h.advance(Duration::from_secs(1));
    h.settle();
    assert!(track(&h) == hidden);
}
fn edge(h: &mut Desktop, offset: f32, y: f32) {
    let pt = (h.app.last_layout.bounds.right() - offset, y);
    h.move_to(pt);
    h.frame();
    h.press_at(pt);
    h.settle();
    h.release_at(pt);
    h.settle();
}
#[test]
fn the_window_edge_beside_the_editor_reveals_and_presses_its_vertical_scrollbar() {
    let mut h = editor(&many_lines());
    let r = area(&h);
    let before = selection(&h);
    for _ in 0..3 {
        h.click_at((r.right() - 5., r.y + 5.));
    }
    assert_eq!(selection(&h), before, "scrollbar clicks selected text");
    h.move_to((r.x - 20., r.y + 100.));
    h.advance(Duration::from_secs(1));
    h.settle();
    let hidden = track(&h);
    let x = h.app.last_layout.bounds.right() - 1.;
    h.move_to((x, r.y + 100.));
    h.advance(Duration::from_millis(100));
    h.settle();
    assert!(track(&h) != hidden);
    h.move_to((r.x - 20., r.y + 100.));
    h.advance(Duration::from_secs(1));
    h.settle();
    assert!(track(&h) == hidden);
    h.press_at((x, r.y + 5.));
    h.move_to((x, r.y + 85.));
    h.frame();
    h.release_at((x, r.y + 85.));
    let dragged = h.app.active_tab_view().unwrap().scroll_y;
    assert!(dragged > 0.);
    edge(&mut h, 1., r.bottom() - 20.);
    assert!(h.app.active_tab_view().unwrap().scroll_y > dragged);
    assert!(
        h.app.active_tab_view().unwrap().scroll_y > 0.,
        "[RK-3812] Pressing the window edge beside the track should scroll a 300-line editor down, it remained at the top"
    );
}
#[test]
fn the_compact_card_border_at_the_window_edge_presses_the_editor_scrollbar() {
    let mut h = editor(&many_lines());
    configure(&mut h, r#"{"window.density.layout":"compact"}"#);
    let r = area(&h);
    assert!((h.app.last_layout.bounds.right() - r.right() - 1.).abs() < 0.01);
    h.move_to((r.x - 20., r.y + 100.));
    h.advance(Duration::from_secs(1));
    h.settle();
    let hidden = track(&h);
    h.move_to((r.right() + 0.5, r.bottom() - 20.));
    h.settle();
    assert!(track(&h) != hidden);
    edge(&mut h, 0.5, r.bottom() - 20.);
    assert!(
        h.app.active_tab_view().unwrap().scroll_y > 0.,
        "[RK-3813] A press on the compact card border half a pixel from the window edge should scroll down, it remained at the top"
    );
    let mut wrapped = editor(&many_lines());
    configure(&mut wrapped, r#"{"editor.wordWrap":"on"}"#);
    let bottom = area(&wrapped).bottom();
    edge(&mut wrapped, 1., bottom - 20.);
    assert_eq!(wrapped.app.active_tab_view().unwrap().scroll_y, 0.);
}
#[test]
fn the_window_edge_presses_the_scrollbar_of_the_group_that_is_not_active() {
    let mut h = editor(&many_lines());
    h.app.execute_command(CommandId::SPLIT_EDITOR);
    h.settle();
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    let right = area(&h);
    assert!(h.app.editor_groups.focus_group(ids[0]));
    h.settle();
    assert!(area(&h).x < right.x);
    edge(&mut h, 1., right.bottom() - 40.);
    let active = h.app.editor_groups.active_group_id;
    let top = h.app.active_tab_view().unwrap().scroll_y;
    assert!(
        active == ids[1] && top > 0.,
        "[RK-3814] An edge press should activate and scroll the right split, got active-right={} and scrolled={}",
        active == ids[1],
        top > 0.
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_window_edge_presses_the_modified_scrollbar_through_the_diff_overview() {
    let mut h = editor("hello world\nsecond line");
    let text = many_lines();
    h.app.open_synthetic_diff_tab_for_test(
        "modified.txt",
        &text,
        &text.replace("line 150\n", "line 150 changed\n"),
    );
    h.settle();
    let r = h.app.active_diff_tab().unwrap().last_rect;
    assert!(r.h > 0.);
    edge(&mut h, 1., r.bottom() - 40.);
    assert!(
        h.app.active_diff_tab().unwrap().scroll_y > 0.,
        "[RK-3815] An edge press through the diff overview should scroll the modified pane, the diff stayed at the top"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_code_editor_reads_the_scrollbar_sizes() {
    let text = format!("{}\n", "m".repeat(200)).repeat(100);
    let mut h = editor(&text);
    h.app.set_editor_cursor_blinking(false);
    let render = |h: &mut Desktop, w: u8, hgt: u8| {
        configure(h,&serde_json::json!({"editor.scrollbar.verticalScrollbarSize":w,"editor.scrollbar.horizontalScrollbarSize":hgt,"editor.scrollbar.horizontal":"visible","editor.scrollbar.vertical":"visible","editor.minimap.enabled":false}).to_string());
        let r = area(h);
        h.move_to((r.x + 100., r.y + 50.));
        h.settle();
        let s = h.snapshot();
        let mut ink = Vec::new();
        for y in r.y as usize..r.bottom() as usize {
            let i = y * s.width as usize;
            ink.extend_from_slice(&s.pixels[i + r.x as usize..i + r.right() as usize]);
        }
        ink
    };
    let small = render(&mut h, 5, 5);
    let large = render(&mut h, 30, 20);
    assert!(
        small != large,
        "[RK-3816] Setting vertical and horizontal scrollbar sizes to 30 and 20 must change the overflowing editor's tracks, all viewport pixels remained identical"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_right_click_on_a_line_the_model_lost_shows_no_menu() {
    let (mut h, at) = two_lines();
    let target = at(1., 0.05);
    shortcut(&mut h, "cmd-a");
    // Edit the model without rendering another frame before the press.
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .apply_edit(rscode_core::EditCommand::InsertText("hello world".into()));
    assert_eq!(selection(&h), (11, 11));
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.line_count(), 1);
    h.secondary_click_at(target);
    h.settle();
    let open = active_menu_rect().is_some();
    let pos = selection(&h);
    h.key(Key::Escape);
    assert!(
        !open && pos == (11, 11),
        "[RK-3817] A right click on the former second text row should leave no menu and the caret at 11, got menu={open} and {pos:?}"
    );
}

fn inlays(text: &str) -> (Desktop, f32) {
    let mut h = editor(text);
    configure(
        &mut h,
        r#"{"editor.columnSelection":true,"editor.inlayHints.enabled":"on"}"#,
    );
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    h.key(Key::Left);
    h.settle();
    let id = h.app.active_buffer_id().unwrap();
    let ink = |h: &Desktop| {
        let s = h.snapshot();
        let mut p = vec![];
        for y in origin.y as usize..(origin.y + height(h)) as usize {
            let x = y * s.width as usize + origin.x as usize;
            p.extend_from_slice(&s.pixels[x..x + 100]);
        }
        p
    };
    let before = ink(&h);
    let hints = text
        .lines()
        .enumerate()
        .map(|(i, _)| {
            serde_json::from_value(
                serde_json::json!({"position":{"line":i,"character":2},"label":"xyz"}),
            )
            .unwrap()
        })
        .collect();
    h.app.inlay_hints_mut_for_test().set_hints(id, hints);
    h.frame();
    h.settle();
    assert_eq!(
        h.app.inlay_hints().hints_for_buffer(id).len(),
        text.lines().count()
    );
    assert!(
        before != ink(&h),
        "a painted inlay is required before hit testing"
    );
    (h, origin.x + 6. * cell)
}
#[test]
#[ignore = "explicit difference suite"]
fn a_middle_click_on_injected_text_uses_its_model_column() {
    let (mut h, x) = inlays("abcd");
    let pt = (x, caret(&h).y + height(&h) * 0.5);
    middle(&mut h, pt, true, true);
    let pos = selection(&h);
    middle(&mut h, pt, false, false);
    assert!(
        pos == (3, 3),
        "[RK-3819] With xyz anchored at column 2 a middle press at visual column 6 should land on model column 3, got {pos:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_column_selection_drag_over_injected_text_uses_its_model_column() {
    let (mut h, x) = inlays("abcd\nabcd");
    let y = caret(&h).y;
    let line = height(&h);
    let end = (x, y + 1.5 * line);
    h.press_at((x, y + 0.5 * line));
    h.move_to(end);
    h.frame();
    let positions = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .as_slice()
        .iter()
        .map(|s| (s.anchor, s.head))
        .collect::<Vec<_>>();
    h.release_at(end);
    assert!(
        positions == [(3, 3), (8, 8)],
        "[RK-3820] Column selection through xyz inlays should create two carets at model column 3, got {positions:?}"
    );
}
