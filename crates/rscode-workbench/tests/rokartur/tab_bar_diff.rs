//! Headless ports of the pinned workbench's editor group and tab bar scenarios.
use super::support::{self, Desktop, center, selection};
use super::tab_fixture::{files, grid, names, open, run, tab};
use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
use rscode_workspace::CommandId;

fn blank(h: &Desktop) -> (f32, f32) {
    let button = h
        .app
        .group_more_button_rect_for_test(h.app.editor_groups.active_group_id)
        .unwrap();
    (button.x - 170., center(button).1)
}
#[test]
#[ignore = "explicit difference suite"]
fn the_tab_bar_menu_checks_the_current_mode() {
    let (_ws, mut h) = files(1);
    h.secondary_click_at(blank(&h));
    h.settle();
    let entries = active_menu_entries();
    let checks = entries.iter().find_map(|item| match item {
        VscMenuEntry::Submenu {
            label, children, ..
        } if label == "Tab Bar" => Some(
            children
                .iter()
                .map(|entry| match entry {
                    VscMenuEntry::Item { label, checked, .. } => (label.as_str(), *checked),
                    _ => panic!("unexpected tab mode"),
                })
                .collect::<Vec<_>>(),
        ),
        _ => None,
    });
    assert!(
        checks.as_deref()
            == Some(&[
                ("Multiple Tabs", true),
                ("Single Tab", false),
                ("Hidden", false)
            ]),
        "[RK-101] expected default tab mode checks, got {checks:?}"
    );
}
fn menu() -> Vec<String> {
    active_menu_entries()
        .into_iter()
        .map(|entry| match entry {
            VscMenuEntry::Separator => "---".to_owned(),
            VscMenuEntry::Item {
                label, disabled, ..
            } => {
                if disabled {
                    format!("({label})")
                } else {
                    label
                }
            }
            VscMenuEntry::Submenu { label, .. } => format!("{label} >"),
        })
        .collect()
}
#[test]
#[ignore = "explicit difference suite"]
fn blank_tab_bar_menu_order() {
    let (_ws, mut h) = files(1);
    h.secondary_click_at(blank(&h));
    h.settle();
    let actual = menu();
    assert!(
        actual
            == [
                "New Text File",
                "Open File...",
                "---",
                "New Terminal",
                "---",
                "Split Up",
                "Split Down",
                "Split Left",
                "Split Right",
                "---",
                "Move into New Window",
                "Copy into New Window",
                "---",
                "Tab Bar >",
                "Editor Actions Position >",
                "---",
                "Configure Tabs"
            ],
        "[RK-102] tab bar menu was {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn empty_group_context_menu_order() {
    let (_ws, mut h) = files(1);
    run(&mut h, CommandId::CLOSE_EDITOR_GROUP);
    assert!(names(&h).is_empty());
    h.secondary_click_at(center(h.app.last_layout.editor_rect));
    h.settle();
    let actual = menu();
    assert!(
        actual
            == [
                "New Text File",
                "Open File...",
                "---",
                "New Terminal",
                "---",
                "Split Up",
                "Split Down",
                "Split Left",
                "Split Right",
                "---",
                "New Window",
                "---",
                "Lock Group"
            ],
        "[RK-103] empty group menu was {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn double_clicking_the_blank_rail_appends_an_untitled_editor() {
    let (_ws, mut h) = files(2);
    let p = tab(&h, "a.txt");
    h.click_at(p);
    h.click_at(p);
    h.settle();
    assert_eq!(names(&h), ["a.txt", "b.txt"]);
    let p = blank(&h);
    h.click_at(p);
    h.click_at(p);
    h.settle();
    let active = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .map(|t| (t.title.as_str(), t.is_preview));
    let titles = names(&h);
    assert!(
        titles == ["a.txt", "b.txt", "Untitled-1"] && active == Some(("Untitled-1", false)),
        "[RK-104] expected appended pinned Untitled-1, got {titles:?} active {active:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_context_command_anchors_below_caret() {
    let (_ws, mut h) = files(1);
    h.app.goto_line_in_active_tab(2, Some(4));
    h.settle();
    let caret = support::caret(&h);
    assert_eq!(selection(&h), (15, 15));
    run(&mut h, CommandId("editor.action.showContextMenu"));
    assert_eq!(selection(&h), (15, 15));
    let anchor = rscode_workbench::vsc_ui::floating_menu::active_menu_rect();
    assert!(
        anchor.is_some_and(|r| r.x >= caret.x - 1. && r.y >= caret.y - 1.),
        "[RK-105] expected context menu at caret, got {anchor:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editing_a_split_shifts_the_left_cursor() {
    let (_ws, mut h) = files(1);
    h.app.goto_line_in_active_tab(1, Some(7));
    h.settle();
    assert_eq!(selection(&h), (6, 6));
    run(&mut h, CommandId::SPLIT_EDITOR);
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    h.type_text(">> ");
    h.settle();
    h.click_at(tab(&h, "a.txt"));
    h.settle();
    assert_eq!(grid(&h).1, 0);
    let actual = selection(&h);
    assert!(
        actual == (9, 9),
        "[RK-106] expected shifted cursor at 9, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn disabling_preview_pins_the_existing_preview_too() {
    let (_ws, mut h) = files(0);
    open(&mut h, "a.txt", true);
    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.editor.enablePreview":false}"#), None)
        .unwrap();
    open(&mut h, "b.txt", true);
    open(&mut h, "c.txt", true);
    h.app.apply_settings_jsonc(None, None).unwrap();
    open(&mut h, "d.txt", true);
    let actual = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .tabs
        .iter()
        .map(|t| t.is_preview)
        .collect::<Vec<_>>();
    assert!(
        actual == [false, false, false, true],
        "[RK-107] expected three pinned tabs then a preview, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn enabling_a_positive_limit_trims_to_the_active_editor() {
    let (_ws, mut h) = files(0);
    for (enabled, limit) in [(true, 0), (false, 1), (true, 1)] {
        let cfg = format!(
            r#"{{"workbench.editor.limit.enabled":{enabled},"workbench.editor.limit.value":{limit}}}"#
        );
        h.app.apply_settings_jsonc(Some(&cfg), None).unwrap();
        h.settle();
        if limit == 0 {
            open(&mut h, "a.txt", false);
            open(&mut h, "b.txt", false);
        }
        if !enabled || limit == 0 {
            assert_eq!(names(&h), ["a.txt", "b.txt"]);
        }
    }
    let actual = names(&h);
    assert!(
        actual == ["b.txt"],
        "[RK-108] expected only b.txt after enabling editor limit, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn reopen_closed_editor_brings_back_the_last_closed_file() {
    let (_ws, mut h) = files(2);
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(names(&h), ["a.txt"]);
    run(&mut h, CommandId("workbench.action.reopenClosedEditor"));
    let actual = names(&h);
    assert!(
        actual == ["a.txt", "b.txt"],
        "[RK-109] expected reopened b.txt, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn close_group_merges_its_editors_into_the_most_recent_group() {
    let (_ws, mut h) = files(2);
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    assert_eq!(grid(&h), (vec![vec!["a.txt"], vec!["b.txt"]], 1));
    run(&mut h, CommandId("workbench.action.closeGroup"));
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["a.txt", "b.txt"]], 0),
        "[RK-110] expected merged tabs in first group, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_layouts_add_and_merge_groups() {
    let (_ws, mut h) = files(1);
    run(
        &mut h,
        CommandId("workbench.action.editorLayoutTwoByTwoGrid"),
    );
    let count = grid(&h).0.len();
    assert!(count == 4, "[RK-111] expected four groups, got {count}");
    run(&mut h, CommandId("workbench.action.focusFourthEditorGroup"));
    assert_eq!(grid(&h).1, 3);
    run(&mut h, CommandId("workbench.action.editorLayoutSingle"));
    assert_eq!(grid(&h), (vec![vec!["a.txt"]], 0));
}
fn new_group(command: &'static str, index: usize, id: &str) {
    let (_ws, mut h) = files(1);
    run(&mut h, CommandId(command));
    let mut expected = vec![vec!["a.txt"]];
    expected.insert(index, vec![]);
    let actual = grid(&h);
    assert!(
        actual == (expected, index),
        "[{id}] expected new group at {index}, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn new_group_right_activates_empty_group() {
    new_group("workbench.action.newGroupRight", 1, "RK-112");
}
#[test]
#[ignore = "explicit difference suite"]
fn new_group_left_activates_empty_group() {
    new_group("workbench.action.newGroupLeft", 0, "RK-113");
}
#[test]
#[ignore = "explicit difference suite"]
fn new_group_below_activates_empty_group() {
    new_group("workbench.action.newGroupBelow", 1, "RK-114");
}
#[test]
#[ignore = "explicit difference suite"]
fn new_group_above_activates_empty_group() {
    new_group("workbench.action.newGroupAbove", 0, "RK-115");
}
#[test]
#[ignore = "explicit difference suite"]
fn pin_chord_moves_the_active_editor_first() {
    let (_ws, mut h) = files(3);
    support::shortcut(&mut h, "cmd-k");
    support::shortcut(&mut h, "shift-enter");
    let actual = names(&h);
    assert!(
        actual == ["c.txt", "a.txt", "b.txt"],
        "[RK-117] expected pinned c.txt first, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn title_more_menu_order() {
    let (_ws, mut h) = files(1);
    let button = h
        .app
        .group_more_button_rect_for_test(h.app.editor_groups.active_group_id)
        .unwrap();
    h.click_at(center(button));
    h.settle();
    let actual = menu();
    assert!(
        actual
            == [
                "Show Opened Editors",
                "---",
                "Close All",
                "Close Saved",
                "---",
                "Enable Preview Editors",
                "---",
                "Lock Group",
                "---",
                "Configure Editors"
            ],
        "[RK-118] title menu was {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_locked_group_opens_a_different_file_in_the_unlocked_group() {
    let (_ws, mut h) = files(2);
    run(&mut h, CommandId::SPLIT_EDITOR);
    run(&mut h, CommandId("workbench.action.lockEditorGroup"));
    open(&mut h, "a.txt", false);
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["a.txt", "b.txt"], vec!["b.txt"]], 0),
        "[RK-119] expected a.txt in first group, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn previous_recent_editor_crosses_group_boundaries() {
    let (_ws, mut h) = files(3);
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    run(
        &mut h,
        CommandId("workbench.action.openPreviousRecentlyUsedEditor"),
    );
    let active = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .map(|t| t.title.as_str());
    assert!(
        active == Some("b.txt"),
        "[RK-120] expected previous b.txt, got {active:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn tab_drag_to_editor_edge_splits_to_the_right() {
    let (_ws, mut h) = files(2);
    let (x, y) = tab(&h, "b.txt");
    let r = h.app.last_layout.editor_rect;
    let edge = (r.right() - 20., r.y + 235.);
    h.move_to((x, y));
    h.press_at((x, y));
    for p in [
        (x + 10., y + 10.),
        (x + 20., y + 60.),
        (edge.0 - 5., edge.1 - 5.),
        edge,
    ] {
        h.move_to(p);
    }
    h.release_at(edge);
    h.settle();
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["a.txt"], vec!["b.txt"]], 1),
        "[RK-122] expected right edge split, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn group_local_limit_preserves_each_groups_most_recent_file() {
    let (_ws, mut h) = files(0);
    let limits = |h: &mut Desktop, value: u32| {
        let cfg = format!(
            r#"{{"workbench.editor.limit.enabled":true,"workbench.editor.limit.perEditorGroup":true,"workbench.editor.limit.value":{value}}}"#
        );
        h.app.apply_settings_jsonc(Some(&cfg), None).unwrap();
        h.settle();
    };
    limits(&mut h, 2);
    open(&mut h, "a.txt", false);
    open(&mut h, "b.txt", false);
    h.click_at(tab(&h, "a.txt"));
    h.settle();
    run(&mut h, CommandId::SPLIT_EDITOR);
    open(&mut h, "b.txt", false);
    h.click_at(tab(&h, "a.txt"));
    h.settle();
    assert_eq!(grid(&h), (vec![vec!["a.txt", "b.txt"]; 2], 0));
    limits(&mut h, 1);
    let actual = grid(&h);
    assert!(
        actual == (vec![vec!["a.txt"], vec!["b.txt"]], 0),
        "[RK-124] expected most recent editor in each group, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_context_command_shows_editor_menu_actions() {
    let (_ws, mut h) = files(1);
    h.app.goto_line_in_active_tab(2, Some(4));
    h.settle();
    run(&mut h, CommandId("editor.action.showContextMenu"));
    let actual = menu();
    assert!(
        actual
            == [
                "(Go to Definition)",
                "(Go to Declaration)",
                "(Go to Type Definition)",
                "(Go to Implementations)",
                "(Go to References)",
                "Peek >",
                "---",
                "Change All Occurrences",
                "Refactor...",
                "Toggle Block Comment Around Lines",
                "---",
                "Cut",
                "Copy",
                "Paste",
                "---",
                "Command Palette..."
            ],
        "[RK-125] editor context menu was {actual:?}"
    );
}
