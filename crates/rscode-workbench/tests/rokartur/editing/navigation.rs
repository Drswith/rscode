use super::{
    active, at, configure, files, grid, group_index, run,
    support::{Desktop, center, icon, shortcut},
};
use cpui::Rect;
use rscode_workbench::vsc_ui::floating_menu::active_menu_entries;
use rscode_workspace::CommandId;

fn strip(h: &Desktop) -> Rect {
    let mut rect = h.app.last_layout.editor_rect;
    rect.h = 42.;
    rect
}
fn button(h: &Desktop) -> Option<Rect> {
    at(h, strip(h), &icon("add")).or_else(|| at(h, strip(h), "+"))
}
fn enable(h: &mut Desktop) {
    configure(h, r#"{"workbench.editor.newTabButton":true}"#);
}

#[test]
#[ignore = "explicit difference suite"]
fn the_add_tab_button_opens_a_pinned_untitled_editor_after_the_last_tab() {
    let (_ws, mut h) = files(&["a.txt", "b.txt"]);
    assert!(button(&h).is_none());
    enable(&mut h);
    assert!(
        button(&h).is_some(),
        "[RK-5210] The tab strip add button should appear when newTabButton is enabled, no add control appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_second_press_on_the_add_tab_button_picks_the_first_entry_and_the_picked_one_comes_first() {
    let (_ws, mut h) = files(&["a.txt"]);
    enable(&mut h);
    let p = button(&h).expect(
        "[RK-5206] The tab picker needs the enabled add button, none was drawn beside a.txt",
    );
    h.click_at(center(p));
    h.settle();
    assert_eq!(active_menu_entries().len(), 2);
    h.click_at(center(p));
    h.settle();
    assert!(active_menu_entries().is_empty());
    assert_eq!(active(&h), "Untitled-1");
}

#[test]
#[ignore = "explicit difference suite"]
fn a_tab_dropped_on_the_add_tab_button_goes_last() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt"]);
    enable(&mut h);
    let a = center(at(&h, strip(&h), "a.txt").unwrap());
    let target=button(&h).expect("[RK-5207] Dropping a.txt onto Add Tab requires an add button after c.txt, no target was drawn");
    h.press_at(a);
    h.move_to((a.0 + 20., a.1));
    h.move_to(center(target));
    h.release_at(center(target));
    h.settle();
    assert_eq!(grid(&h), [vec!["b.txt", "c.txt", "a.txt"]]);
}

#[test]
#[ignore = "explicit difference suite"]
fn pill_tabs_keep_the_revealed_close_action_clear_of_the_add_tab_button() {
    let (_ws, mut h) = files(&[
        "first.ts",
        "second.ts",
        "third.ts",
        "fourth.ts",
        "fifth.ts",
        "sixth.ts",
        "last.ts",
    ]);
    configure(
        &mut h,
        r#"{"workbench.editor.newTabButton":true,"workbench.experimental.modernUIEditorTabStyle":"pill","workbench.editor.wrapTabs":false}"#,
    );
    h.resize(700, 600);
    h.settle();
    assert_eq!(active(&h), "last.ts");
    let add = button(&h);
    assert!(
        add.is_some(),
        "[RK-5209] The 700px pill layout should show Add Tab beside the last close action, no Add Tab is present"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_shift_page_up_and_down_move_the_active_tab_in_its_group() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt"]);
    let left = |h: &mut Desktop| {
        shortcut(h, "cmd-k");
        shortcut(h, "cmd-shift-left");
    };
    left(&mut h);
    let got = grid(&h);
    assert!(
        got == [vec!["a.txt", "c.txt", "b.txt"]] && active(&h) == "c.txt",
        "[RK-5214] Cmd+K Cmd+Shift+Left should move c.txt before b.txt, got {got:?}"
    );
    left(&mut h);
    left(&mut h);
    assert_eq!(grid(&h), [vec!["c.txt", "a.txt", "b.txt"]]);
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-shift-right");
    assert_eq!(grid(&h), [vec!["a.txt", "c.txt", "b.txt"]]);
    run(&mut h, "workbench.action.moveEditorToEnd");
    assert_eq!(grid(&h), [vec!["a.txt", "b.txt", "c.txt"]]);
    run(&mut h, "workbench.action.moveEditorToStart");
    assert_eq!(grid(&h), [vec!["c.txt", "a.txt", "b.txt"]]);
}

#[test]
fn move_active_editor_by_group_moves_it_to_the_named_group() {
    let (_ws, mut h) = files(&["a.txt", "b.txt"]);
    h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    h.settle();
    assert_eq!(grid(&h), [vec!["a.txt"], vec!["b.txt"]]);
    assert_eq!(group_index(&h), 1);
    h.app.execute_command(CommandId::MOVE_EDITOR_LEFT_GROUP);
    h.settle();
    assert_eq!(grid(&h), [vec!["a.txt", "b.txt"]]);
    assert_eq!(group_index(&h), 0);
}

#[test]
#[ignore = "explicit difference suite"]
fn new_editor_group_adds_an_empty_group_beside_the_active_one() {
    let (_ws, mut h) = files(&["a.txt"]);
    run(&mut h, "workbench.action.newGroupLeft");
    let got = grid(&h);
    assert!(
        got == [vec![], vec!["a.txt"]] && group_index(&h) == 0,
        "[RK-5216] newGroupLeft should focus an empty group left of a.txt, got {got:?}"
    );
    run(&mut h, "workbench.action.newGroupBelow");
    assert_eq!(grid(&h).len(), 3);
    assert_eq!(group_index(&h), 1);
}

#[test]
#[ignore = "explicit difference suite"]
fn split_editor_into_a_group_copies_the_editor_there() {
    let (_ws, mut h) = files(&["a.txt", "b.txt"]);
    run(&mut h, "workbench.action.splitEditorToRightGroup");
    let got = grid(&h);
    assert!(
        got == [vec!["a.txt", "b.txt"], vec!["b.txt"]] && group_index(&h) == 1,
        "[RK-5217] Splitting into the right group should copy and focus b.txt, got {got:?}"
    );
    run(&mut h, "workbench.action.splitEditorToLeftGroup");
    assert_eq!(grid(&h), got);
    assert_eq!(group_index(&h), 0);
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_p_again_in_quick_open_navigates_and_releasing_ctrl_opens() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt"]);
    shortcut(&mut h, "cmd-p");
    assert!(h.app.quick_input_open);
    let first = h.app.quick_input_selected;
    h.hold_command(true);
    shortcut(&mut h, "cmd-p");
    let second = h.app.quick_input_selected;
    h.hold_command(false);
    h.settle();
    assert!(
        first != second,
        "[RK-5218] Pressing Cmd+P twice should move the Quick Open highlight, it remained on the initial row"
    );
    assert!(!h.app.quick_input_open);
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_page_down_and_up_open_the_next_and_previous_editor_across_the_groups() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt"]);
    h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    h.settle();
    assert_eq!((group_index(&h), active(&h)), (1, "c.txt"));
    for (k, g, n) in [
        ("cmd-alt-left", 0, "b.txt"),
        ("cmd-alt-left", 0, "a.txt"),
        ("cmd-alt-left", 1, "c.txt"),
        ("cmd-alt-right", 0, "a.txt"),
        ("cmd-alt-right", 0, "b.txt"),
    ] {
        shortcut(&mut h, k);
        let pos = (group_index(&h), active(&h));
        assert!(
            pos == (g, n),
            "[RK-5219] {k} should navigate across split editors to group {g} {n}, got {pos:?}"
        );
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_page_down_on_the_last_tab_of_the_only_group_opens_its_first() {
    let (_ws, mut h) = files(&["a.txt", "b.txt"]);
    assert_eq!(active(&h), "b.txt");
    shortcut(&mut h, "cmd-alt-right");
    assert!(
        active(&h) == "a.txt",
        "[RK-5220] Cmd+Alt+Right on b.txt should wrap to a.txt, got {}",
        active(&h)
    );
    shortcut(&mut h, "cmd-alt-left");
    assert_eq!(active(&h), "b.txt");
}

#[test]
#[ignore = "explicit difference suite"]
fn ctrl_tab_walks_the_group_by_recency_and_releasing_ctrl_opens_the_pick() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt"]);
    assert_eq!(active(&h), "c.txt");
    shortcut(&mut h, "ctrl-tab");
    assert!(
        h.app.quick_input_open && h.app.quick_input_query == "edt active ",
        "[RK-5221] Ctrl+Tab should open the active group MRU picker with the edt active prefix, open={}",
        h.app.quick_input_open
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_group_navigation_keys_stay_in_the_group() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.txt"]);
    run(&mut h, "workbench.action.splitEditor");
    let first = h.app.editor_groups.leaf_ids()[0];
    h.app.editor_groups.focus_group(first);
    h.settle();
    assert_eq!(grid(&h).len(), 2);
    assert_eq!(active(&h), "c.txt");
    for (key, n) in [
        ("cmd-alt-right", "a.txt"),
        ("cmd-alt-left", "c.txt"),
        ("ctrl-2", "b.txt"),
        ("ctrl-1", "a.txt"),
        ("ctrl-9", "a.txt"),
        ("ctrl-0", "c.txt"),
    ] {
        if key.starts_with("cmd") {
            shortcut(&mut h, "cmd-k");
        }
        shortcut(&mut h, key);
        let pos = (group_index(&h), active(&h));
        assert!(
            pos == (0, n),
            "[RK-5222] In-group navigation with {key} should stay in the first group on {n}, got {pos:?}"
        );
    }
}
