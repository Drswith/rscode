use super::support::{Desktop, caret, editor, selection, two_lines};
use cpui::Key;
use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;

fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}

#[test]
fn character_bounds_follow_the_text() {
    let mut h = editor("abc");
    let first = caret(&h);
    h.key(Key::Right);
    h.settle();
    let second = caret(&h);
    h.key(Key::Right);
    h.settle();
    let third = caret(&h);
    let advance = second.x - first.x;
    assert!(advance > 0. && first.h > 0.);
    assert_eq!(first.y, third.y);
    assert!((third.x - first.x - 2. * advance).abs() < 0.01);
}

#[test]
fn the_ime_caret_inside_the_marked_text_places_the_cursor() {
    let mut h = editor("ab");
    h.key(Key::End);
    h.settle();
    let baseline = caret(&h);
    h.ctx.input.preedit.push_str("かな");
    h.ctx.input.preedit_cursor = Some(("か".len(), "か".len()));
    h.frame();
    let inside = caret(&h);
    assert_eq!(text(&h), "ab");
    h.compose("かな");
    let end = caret(&h);
    assert!(inside.x > baseline.x);
    assert!((inside.x - baseline.x - (end.x - inside.x)).abs() < 0.01);
    h.type_text("かな");
    h.settle();
    assert_eq!(text(&h), "abかな");
    assert_eq!(selection(&h), (4, 4));
    assert_eq!(caret(&h).x, end.x);
}

#[test]
fn a_key_ending_a_composition_reaches_the_workbench() {
    for (key, expected, position) in [
        (Key::Enter, "한\n", 2),
        (Key::Escape, "한", 1),
        (Key::Backspace, "", 0),
        (Key::Left, "한", 0),
    ] {
        let mut h = editor("");
        h.compose("한");
        assert!(text(&h).is_empty());
        h.type_text("한");
        h.key(key);
        h.settle();
        assert_eq!(text(&h), expected, "{key:?}");
        assert_eq!(selection(&h), (position, position), "{key:?}");
    }
}

#[test]
fn text_clicks_select_words_and_lines() {
    let (mut h, point) = two_lines();
    for (row, col, clicks, expected) in [(0., 7., 2, (6, 11)), (1., 2., 3, (12, 23))] {
        for _ in 0..clicks {
            h.click_at(point(row, col));
        }
        h.settle();
        assert_eq!(selection(&h), expected);
    }
}

#[test]
fn the_editor_menu_moves_the_cursor_to_the_pointer_unless_a_selection_holds_it() {
    let (mut h, point) = two_lines();
    h.secondary_click_at(point(1., 3.2));
    h.settle();
    assert!(active_menu_rect().is_some());
    assert_eq!(selection(&h), (15, 15));
    h.key(Key::Escape);
    h.settle();
    h.drag_at(point(0., 0.), point(0., 5.));
    h.settle();
    assert_eq!(selection(&h), (0, 5));
    h.secondary_click_at(point(0., 5.));
    h.settle();
    assert!(active_menu_rect().is_some());
    assert_eq!(selection(&h), (0, 5));
    h.key(Key::Escape);
    h.settle();
    assert!(active_menu_rect().is_none());
    h.type_text("hi");
    h.settle();
    assert_eq!(text(&h), "hi world\nsecond line");
}
