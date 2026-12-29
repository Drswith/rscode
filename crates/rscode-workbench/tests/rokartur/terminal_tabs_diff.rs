//! Upstream terminal expectations still different in the CPU workbench.
use super::terminal_fixture::{Desktop, history, pane, terminal, viewport_y, wheel};
use cpui::Key;
use cpui_test::Role;
use rscode_workbench::PanelLocation;
use rscode_workspace::CommandId;
use std::time::Duration;

fn advance(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
}

#[test]
#[ignore = "explicit difference suite"]
fn a_physical_mouse_wheel_scrolls_the_terminal_smoothly_with_smooth_scrolling() {
    let mut h = history(true);
    wheel(&mut h, 3.);
    advance(&mut h, 40);
    let middle = viewport_y(&h);
    advance(&mut h, 88);
    let end = viewport_y(&h);
    assert!(
        0 < middle && middle < end,
        "[RK-301] expected intermediate row at 40ms, got {middle} of {end}"
    );
    advance(&mut h, 300);
    assert_eq!(viewport_y(&h), end);
}

#[test]
#[ignore = "explicit difference suite"]
fn a_second_physical_notch_mid_animation_restarts_from_the_current_position() {
    let mut h = history(true);
    wheel(&mut h, 3.);
    advance(&mut h, 40);
    let middle = viewport_y(&h);
    assert!(middle > 0);
    wheel(&mut h, -3.);
    let after = viewport_y(&h);
    assert!(
        middle == after,
        "[RK-302] reverse notch jumped from row {middle} to {after}"
    );
    advance(&mut h, 128);
    assert_eq!(viewport_y(&h), 0);
}

#[test]
#[ignore = "explicit difference suite"]
fn a_late_notch_extends_the_terminal_scroll_past_the_first_deadline() {
    let mut h = history(true);
    wheel(&mut h, 3.);
    advance(&mut h, 112);
    let first = viewport_y(&h);
    wheel(&mut h, 3.);
    advance(&mut h, 16);
    let middle = viewport_y(&h);
    advance(&mut h, 112);
    let end = viewport_y(&h);
    assert!(
        first < middle && middle < end,
        "[RK-303] expected increasing rows at 112/128/240ms, got {first}/{middle}/{end}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn an_outward_trackpad_delta_keeps_the_pending_wheel_animation_at_the_boundary() {
    let mut h = history(true);
    let bottom = h.app.active_terminal().unwrap().scrollback_len();
    wheel(&mut h, 1000.);
    let r = pane(&h);
    h.scroll_at((r.x + r.w / 2., r.y + r.h / 2.), 0., 81.);
    let landed = viewport_y(&h);
    assert!(
        landed == 0,
        "[RK-304] boundary update moved before first frame, reached bottom={}",
        landed == bottom
    );
    advance(&mut h, 40);
    assert!((1..bottom).contains(&viewport_y(&h)));
    advance(&mut h, 88);
    assert_eq!(viewport_y(&h), bottom);
}

#[test]
#[ignore = "explicit difference suite"]
fn immediate_scroll_and_input_supersede_the_first_smooth_scrolling_frame() {
    let mut h = history(true);
    wheel(&mut h, 3.);
    h.app
        .execute_command(CommandId("workbench.action.terminal.scrollToTop"));
    advance(&mut h, 128);
    let row = viewport_y(&h);
    assert!(row == 0, "[RK-305] scrollToTop left viewport at row {row}");
    h.app
        .execute_command(CommandId("workbench.action.terminal.scrollToBottom"));
    let bottom = viewport_y(&h);
    assert_eq!(bottom, h.app.active_terminal().unwrap().scrollback_len());
    wheel(&mut h, -3.);
    h.type_text("x");
    advance(&mut h, 128);
    assert_eq!(viewport_y(&h), bottom);
}

fn two(left: bool) -> Desktop {
    let mut h = terminal(if left {
        r#"{"terminal.integrated.tabs.location":"left"}"#
    } else {
        "{}"
    });
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    assert_eq!(h.app.terminals().len(), 2);
    h
}

// Exclude the card stroke. The tab strip includes its own 1px separator.
fn width(h: &Desktop) -> f32 {
    h.app.last_layout.panel_rect.unwrap().right() - 1. - pane(h).right()
}
fn drag(h: &mut Desktop, from: (f32, f32), dx: f32) {
    let to = (from.0 + dx, from.1);
    h.move_to(from);
    h.press_at(from);
    h.move_to(to);
    h.release_at(to);
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn dragging_the_tabs_sash_resizes_the_list_and_stores_its_width() {
    let mut h = two(false);
    h.resize(1800, 768);
    h.settle();
    let start = pane(&h);
    assert_eq!(width(&h), 120.);
    drag(&mut h, (start.right(), start.y + 40.), -100.);
    let actual = width(&h);
    assert!(
        actual == 220.,
        "[RK-306] expected 220px after sash drag, got {actual}px"
    );
    assert_eq!(pane(&h).w, start.w - 100.);
    for (delta, expected) in [(-900., 500.), (430., 80.), (30., 46.)] {
        let x = pane(&h).right();
        drag(&mut h, (x, start.y + 40.), delta);
        assert_eq!(width(&h), expected);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn the_tabs_sash_is_at_the_right_of_a_list_at_the_left() {
    let mut h = two(true);
    let list_width = |h: &Desktop| pane(h).x - 10. - h.app.last_layout.panel_rect.unwrap().x - 1.;
    let r = pane(&h);
    assert_eq!(list_width(&h), 120.);
    for (dx, expected) in [(40., 160.), (-97., 80.), (-18., 46.)] {
        let x = pane(&h).x - 10.;
        drag(&mut h, (x, r.y + 40.), dx);
        let actual = list_width(&h);
        assert!(
            actual == expected,
            "[RK-307] expected left list width {expected}px, got {actual}px"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn a_double_click_on_the_tabs_sash_fits_the_labels_then_collapses_the_list() {
    let mut h = two(false);
    h.resize(1800, 768);
    h.app
        .active_terminal_mut()
        .unwrap()
        .set_process_title("a name longer than the list");
    h.settle();
    let double_click = |h: &mut Desktop| {
        let r = pane(h);
        let p = (r.right(), r.y + 40.);
        h.click_at(p);
        h.click_at(p);
        h.settle();
        width(h)
    };
    assert_eq!(width(&h), 120.);
    let ideal = double_click(&mut h);
    assert!(
        ideal > 120.,
        "[RK-308] double click did not fit title, width {ideal}px"
    );
    assert_eq!(double_click(&mut h), 46.);
    assert_eq!(double_click(&mut h), ideal);
}

#[test]
#[ignore = "explicit difference suite"]
fn each_panel_orientation_keeps_its_own_tabs_width() {
    let mut h = two(false);
    h.resize(1800, 768);
    h.app.panel_location = PanelLocation::Right;
    h.settle();
    let actual = width(&h);
    assert!(
        actual == 46.,
        "[RK-309] expected a 46px vertical list, got {actual}px"
    );
    let r = pane(&h);
    drag(&mut h, (r.right(), r.y + 40.), -100.);
    assert_eq!(width(&h), 146.);
    h.app.panel_location = PanelLocation::Bottom;
    h.settle();
    assert_eq!(width(&h), 120.);
}

fn drag_to_editor(h: &mut Desktop, from: (f32, f32)) {
    h.move_to(from);
    h.press_at(from);
    for pt in [
        (from.0 - 10., from.1 - 10.),
        (from.0 - 20., from.1 - 60.),
        (495., 195.),
        (500., 200.),
    ] {
        h.move_to(pt);
    }
    h.release_at((500., 200.));
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn dragging_a_terminal_tab_over_an_editor_group_moves_it_into_the_group() {
    let mut h = two(false);
    let first = h.app.terminals()[0].id;
    let second = h.app.terminals()[1].id;
    let from = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| {
            e.name() == Some("shell")
                && e.center().0 > pane(&h).right()
                && e.center().1 > pane(&h).y
        })
        .map(|e| e.center())
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    drag_to_editor(&mut h, from);
    let groups = h.app.terminal_split_groups();
    assert!(
        groups.len() == 1 && groups[0].session_ids == [second],
        "[RK-310] expected second panel group only, got {} groups",
        groups.len()
    );
    assert_eq!(h.app.active_terminal().unwrap().id, first);
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_the_single_terminal_tab_over_an_editor_group_moves_it_into_the_group() {
    let mut h = terminal("{}");
    let id = h.app.active_terminal().unwrap().id;
    let from = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("shell") && e.center().1 < pane(&h).y)
        .unwrap()
        .center();
    drag_to_editor(&mut h, from);
    let groups = h.app.terminal_split_groups();
    assert!(
        groups.is_empty(),
        "[RK-311] single terminal stayed in {} panel groups",
        groups.len()
    );
    assert_eq!(h.app.active_terminal().unwrap().id, id);
}

#[test]
#[ignore = "explicit difference suite"]
fn in_tab_focus_mode_tab_leaves_the_terminal() {
    let mut h = terminal("{}");
    h.key(Key::Tab);
    h.settle();
    assert!(h.app.terminal_focused);
    h.app
        .execute_command(CommandId("editor.action.toggleTabFocusMode"));
    h.key(Key::Tab);
    h.settle();
    assert!(
        !h.app.terminal_focused,
        "[RK-312] Tab retained terminal focus with Tab Focus Mode requested"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn terminals_move_between_the_editor_area_and_the_panel() {
    let mut h = terminal("{}");
    h.app.execute_command(CommandId::TERMINAL_KILL);
    h.settle();
    h.app
        .execute_command(CommandId("workbench.action.createTerminalEditorSameGroup"));
    h.settle();
    assert!(
        !h.app.terminals().is_empty(),
        "[RK-314] createTerminalEditorSameGroup created no terminal"
    );
    assert!(h.app.terminal_split_groups().is_empty());
    h.app
        .execute_command(CommandId("workbench.action.terminal.moveToTerminalPanel"));
    h.settle();
    assert_eq!(h.app.terminal_split_groups().len(), 1);
    let id = h.app.active_terminal().unwrap().id;
    h.app
        .execute_command(CommandId("workbench.action.terminal.moveToEditor"));
    h.settle();
    assert_eq!(h.app.active_terminal().unwrap().id, id);
    assert!(h.app.terminal_split_groups().is_empty());
}
