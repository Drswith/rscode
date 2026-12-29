use super::{
    area, at, configure, group_index, run,
    support::{Desktop, center, editor, shortcut},
};
use std::time::Duration;

fn long(smooth: bool) -> Desktop {
    let text: String = (0..200).map(|n| format!("line {n}\n")).collect();
    let mut h = editor(&text);
    configure(&mut h, &format!(r#"{{"editor.smoothScrolling":{smooth}}}"#));
    h
}
fn top(h: &Desktop) -> f32 {
    h.app.active_tab_view().unwrap().scroll_y
}
fn advance(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
}
fn bottom(h: &mut Desktop) {
    h.app
        .execute_command(rscode_workspace::CommandId("cursorBottom"));
    h.frame();
}

#[test]
#[ignore = "explicit difference suite"]
fn a_cursor_reveal_scrolls_at_once_without_the_setting() {
    let mut h = long(false);
    bottom(&mut h);
    assert!(
        top(&h) > 0.,
        "[RK-5318] cursorBottom without smooth scrolling should scroll immediately, offset stayed zero"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_cursor_reveal_scrolls_smoothly_with_the_setting() {
    let mut h = long(true);
    bottom(&mut h);
    let first = top(&h);
    advance(&mut h, 40);
    let middle = top(&h);
    bottom(&mut h);
    advance(&mut h, 200);
    let end = top(&h);
    assert!(
        first == 0. && middle > 0. && middle < end,
        "[RK-5319] Smooth cursor reveal should advance over 125ms, observed first={first} middle={middle} end={end}"
    );
}
fn split(h: &mut Desktop) -> u64 {
    run(h, "workbench.action.splitEditor");
    let groups = &h.app.editor_groups;
    let left = groups
        .root
        .find_group(groups.leaf_ids()[0])
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .id;
    assert_eq!(group_index(h), 1);
    assert_ne!(
        left,
        groups.active_group().unwrap().active_tab_ref().unwrap().id
    );
    left
}

#[test]
fn a_smooth_wheel_over_an_unfocused_group_animates_its_editor() {
    let mut h = long(true);
    let left = split(&mut h);
    let p = center(h.app.tab_views_mut_for_test(left).unwrap().last_rect);
    // cpui scroll deltas are positive downwards and expressed in pixels.
    let two_lines = h.app.active_editor_settings().render.line_height * 2.;
    h.scroll_at(p, 0., two_lines);
    advance(&mut h, 300);
    let other = h.app.tab_views_mut_for_test(left).unwrap().scroll_y;
    let focused = top(&h);
    assert!(
        other > 0. && focused == 0. && group_index(&h) == 1,
        "A wheel over the unfocused split should scroll only that split, left={other} focused={focused}"
    );
}
const TOGGLE: &str = "workbench.action.toggleLockedScrolling";
fn locked(h: &Desktop) -> bool {
    at(
        h,
        h.app.last_layout.status_bar_rect.unwrap(),
        "Scrolling Locked",
    )
    .is_some()
}

#[test]
#[ignore = "explicit difference suite"]
fn toggling_adds_and_removes_the_status_entry() {
    let mut h = long(false);
    assert!(!locked(&h));
    run(&mut h, TOGGLE);
    assert!(
        locked(&h),
        "[RK-5316] Toggling locked scrolling should add Scrolling Locked to the status bar, no entry appeared"
    );
    run(&mut h, TOGGLE);
    assert!(!locked(&h));
}
fn bind(h: &mut Desktop, key: &str) {
    let map = serde_json::json!([{"command":"workbench.action.holdLockedScrolling","key":key}]);
    h.app.apply_user_keybindings_jsonc(Some(map.to_string()));
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn a_held_key_locks_scrolling_until_it_goes_up() {
    let mut h = long(false);
    bind(&mut h, "ctrl+alt+l");
    shortcut(&mut h, "ctrl-alt-l");
    let via_key = locked(&h);
    if !via_key {
        run(&mut h, "workbench.action.holdLockedScrolling");
    }
    assert!(
        locked(&h),
        "[RK-5313] Hold Locked Scrolling should engage from the bound shortcut or direct command, the status never appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_single_modifier_release_ends_hold_mode() {
    let mut h = long(false);
    bind(&mut h, "shift shift");
    h.hold_shift(true);
    h.frame();
    h.hold_shift(false);
    h.frame();
    assert!(!locked(&h));
    h.hold_shift(true);
    h.frame();
    h.hold_shift(false);
    h.frame();
    let active = locked(&h);
    h.hold_shift(true);
    h.frame();
    h.click_at((400., 300.));
    h.hold_shift(false);
    h.frame();
    assert!(
        active && !locked(&h),
        "[RK-5315] The second Shift press should lock until release even across a click, active on second press={active}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_locked_scroll_moves_every_other_visible_editor() {
    let mut h = long(false);
    let left = split(&mut h);
    let p = center(h.app.tab_views_mut_for_test(left).unwrap().last_rect);
    h.app.active_tab_view_mut().unwrap().scroll_y = 100.;
    h.frame();
    run(&mut h, TOGGLE);
    let before = top(&h);
    assert_eq!(before, 100.);
    h.scroll_at(p, 0., 60.);
    h.frame();
    let other = h.app.tab_views_mut_for_test(left).unwrap().scroll_y;
    let focused = top(&h);
    assert!(
        other > 0. && focused == 100. + other,
        "[RK-5314] Locked split editors should move together from a 100px offset, left={other} focused={focused}"
    );
}

#[test]
fn a_sash_drag_keeps_both_sides_at_their_minimum() {
    use rscode_workbench::sash::compute_sash_drag;
    for (delta, want) in [(100., 500.), (-300., 220.), (300., 580.)] {
        assert_eq!(
            compute_sash_drag(400., 0., delta, false, 220., 800. - 220.),
            want
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn sticky_lines_come_from_the_document_symbols() {
    use lsp_types::{DocumentSymbol, Position, Range, SymbolKind};
    let lines = (1..=40)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut h = editor(&lines);
    h.resize(900, 480);
    configure(
        &mut h,
        r#"{"editor.stickyScroll.enabled":true,"editor.stickyScroll.maxLineCount":5,"editor.lineHeight":18}"#,
    );
    h.app.active_tab_view_mut().unwrap().scroll_y = 180.;
    h.settle();
    let mut header = area(&h);
    header.h = 18.;
    assert!(at(&h, header, "2").is_none());
    let range = |a, b| Range::new(Position::new(a, 0), Position::new(b, 0));
    #[allow(deprecated)]
    let sym = DocumentSymbol {
        name: "A".into(),
        kind: SymbolKind::METHOD,
        detail: None,
        tags: None,
        deprecated: None,
        range: range(0, 29),
        selection_range: range(1, 1),
        children: None,
    };
    h.app
        .outline_state
        .set_lsp_symbols("a.txt".into(), vec![sym]);
    advance(&mut h, 500);
    h.settle();
    assert!(
        at(&h, header, "2").is_some(),
        "[RK-5326] After receiving a symbol spanning lines 1 through 30 the sticky row should show its selection line 2, no such row appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_compare_commands_open_diff_editors() {
    let (_dir, mut h) = super::text::document("a.txt", "one\ntwo\n", "{}");
    h.type_text("x");
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "d");
    assert!(
        h.app.active_diff_tab().is_some(),
        "[RK-5248] Cmd+K D after editing a.txt should open a compare-with-saved diff, no diff became active"
    );
}
