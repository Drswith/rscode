use super::{
    configure,
    support::{Desktop, Fixture, caret, desktop, editor, fixture, shortcut, wait_for},
};
use cpui::Key;
use cpui_test::Role;
use rscode_core::{LineDiffMark, Selection, SelectionSet};
use rscode_workbench::{DIFF_CENTER_STRIP_W, DiffTabState, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::path::Path;

const ORIGINAL: &str = "one\ntwo\nthree\nfour";
const MODIFIED: &str = "one\nTWO\nthree\ninserted\nfour";

// Use the live right buffer and a byte snapshot as the left side.
// All edits stay in memory. The temporary workspace has no Git repository.
fn pair(a: &str, b: &str, split: bool) -> (Fixture, Desktop) {
    let ws = fixture();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |app| app.workspace_index.is_some());
    h.app.side_bar_visible = false;
    h.resize(1280., 768.);
    configure(
        &mut h,
        r#"{"diffEditor.useInlineViewWhenSpaceIsLimited":false,"diffEditor.ignoreTrimWhitespace":true}"#,
    );
    h.app.open_memory_buffer("b.txt".into(), b, false);
    h.settle();
    if split {
        h.app.execute_command(CommandId::SPLIT_EDITOR);
        h.settle();
        assert_eq!(h.app.editor_groups.leaf_ids().len(), 2);
    }
    h.app
        .open_timeline_diff_tab(Path::new("b.txt"), "abc123", "", a.as_bytes())
        .unwrap();
    // Wire the snapshot to the same live-right mode used by workbench diff editing.
    h.app.active_diff_tab_mut().unwrap().source = rscode_workbench::DiffSource::WorkingTree;
    assert_eq!(state(&h).left_rope.to_string(), a);
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), b);
    (ws, h)
}
fn state(h: &Desktop) -> &DiffTabState {
    h.app.active_diff_tab().unwrap()
}

fn far_change(split: bool) -> (Fixture, Desktop) {
    let lines = (1..=40)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    pair(
        &lines,
        &lines.replace("line 30", "changed\ninserted"),
        split,
    )
}

#[test]
#[ignore = "explicit difference suite"]
fn a_first_diff_shows_in_its_group_after_another_one_became_active() {
    let (_ws, mut h) = far_change(true);
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    let id = state(&h).id;
    assert!(h.app.editor_groups.focus_group(ids[0]));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, ids[0]);
    assert!(h.app.active_diff_tab().is_none());
    // Return to the inactive group to read the caret and aligned row after layout.
    assert!(h.app.editor_groups.focus_group(ids[1]));
    h.settle();
    assert_eq!(id, state(&h).id);
    assert_eq!(
        state(&h)
            .aligned
            .rows
            .iter()
            .filter(|r| r.left_line.is_none() && r.right_line.is_some())
            .count(),
        1
    );
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    let pos = b.selections().primary();
    let expected = b.rope().line_to_char(29);
    assert!(
        pos == Selection::caret(expected),
        "[RK-3500] After first layout in an inactive group the modified caret should be on line 30, got line {}",
        1 + b.rope().char_to_line(pos.head)
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_first_change_found_before_the_layout_waits_for_the_layout_of_its_tab() {
    let (_ws, mut h) = far_change(false);
    assert_eq!(state(&h).last_rect.h, 0.);
    let index = h.app.editor_groups.active_group().unwrap().active_tab;
    let original = state(&h).left_rope.to_string();
    h.app.open_memory_buffer("c.txt".into(), &original, false);
    h.resize(850., 285.);
    h.settle();
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, 0.);
    h.app.editor_groups.active_group_mut().unwrap().active_tab = index;
    h.settle();
    assert!(state(&h).last_rect.h > 0. && state(&h).last_rect.h < 400.);
    assert!(
        state(&h).scroll_y > 0.,
        "[RK-3501] First layout of the diff tab should reveal the change on line 30, the view stayed at the top"
    );
}

fn hint(other: &str) -> bool {
    let (_ws, mut h) = pair(ORIGINAL, other, false);
    h.settle();
    h.all(Role::Label)
        .iter()
        .any(|e| e.name() == Some("Show Whitespace Differences"))
}
#[test]
#[ignore = "explicit difference suite"]
fn a_whitespace_only_diff_offers_to_show_whitespace() {
    assert!(!hint(MODIFIED));
    assert!(
        hint("one  \ntwo\nthree\nfour"),
        "[RK-3502] A trailing-whitespace-only diff should offer Show Whitespace Differences, the hint is absent"
    );
}

// The first accepted x for a press in the modified pane is observable
// even though the workbench has no dedicated sash accessibility node.
fn split_position(h: &Desktop) -> f32 {
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    let d = state(h);
    assert!(!d.inline_mode);
    (0..d.last_rect.w as i32)
        .find(|&x| d.hit_test_right_pane(x as f32, 12., b).is_some())
        .unwrap() as f32
}
#[test]
fn the_sash_resizes_the_sides_of_a_side_by_side_diff() {
    let (_ws, mut h) = pair(ORIGINAL, MODIFIED, false);
    h.settle();
    let r = state(&h).last_rect;
    let split = split_position(&h);
    // Two 15px overview lanes precede the split calculation. The modified gutter
    // accepts breakpoints, so its first editable position follows the number column.
    let seam = ((r.w - 30.) * 0.5).floor();
    let gutter = rscode_workbench::DIFF_LINE_HEIGHT + (3. * state(&h).last_cell_width).round() + 10.;
    assert!((split - seam - gutter).abs() <= 1.);
    let y = r.y + r.h * 0.5;
    for x in [r.x + seam, r.x + seam - DIFF_CENTER_STRIP_W] {
        for dx in [-3., -2., -1., 0., 1., 2.] {
            assert_eq!(h.move_to((x + dx, y)).cursor == cpui::CursorIcon::ResizeColumn,
                (-2.0..2.0).contains(&dx), "sash at {x}, offset {dx}");
        }
    }
    let pixel = |h: &Desktop, x: f32| {
        let image = h.snapshot();
        image.pixels[(y as u32 * image.width + x as u32) as usize]
    };
    let right = r.x + seam;
    let left = right - DIFF_CENTER_STRIP_W;
    let idle = [pixel(&h, right), pixel(&h, left)];
    for (i, x) in [right, left].into_iter().enumerate() {
        h.move_to((x, y));
        h.advance(std::time::Duration::from_millis(150));
        assert_eq!([pixel(&h, right), pixel(&h, left)], idle);
        h.advance(std::time::Duration::from_millis(170));
        assert_ne!(pixel(&h, x), idle[i]);
    }
    let start = (r.x + seam - 1., y);
    assert_eq!(h.move_to(start).cursor, cpui::CursorIcon::ResizeColumn);
    let end = (start.0 - 80., start.1);
    h.press_at(start);
    h.move_to(end);
    h.release_at(end);
    h.settle();
    h.move_to(start);
    h.settle();
    let delta = split_position(&h) - split;
    assert!(
        (delta + 80.).abs() <= 1.,
        "[RK-3503] Dragging the diff divider 80px left should move the modified pane by -80px, measured {delta}px after release"
    );
    // gutterFeature.ts:112–121. Its other edge drives the same split.
    let left = r.x + seam + delta - DIFF_CENTER_STRIP_W;
    h.press_at((left, y));
    h.move_to((left + 80., y));
    h.release_at((left + 80., y));
    h.settle();
    assert!((split_position(&h) - split).abs() <= 1.);
    assert!(h.app.debug_state().breakpoints.is_empty());
}

fn pane_pixels(h: &Desktop) -> [Vec<u32>; 2] {
    let d = state(h);
    let r = d.last_rect;
    let width = ((r.w - DIFF_CENTER_STRIP_W) * 0.5) as usize;
    let s = h.snapshot();
    [r.x, r.right() - width as f32].map(|left| {
        let mut ink = Vec::new();
        for y in r.y as usize..r.bottom() as usize {
            let start = y * s.width as usize + left as usize;
            ink.extend_from_slice(&s.pixels[start..start + width]);
        }
        ink
    })
}
#[test]
#[ignore = "explicit difference suite"]
fn both_diff_sides_read_the_scrollbar_sizes() {
    // Overflow both axes so even an auto-hidden scrollbar has room to show.
    let text = format!("{}\n", "m".repeat(180)).repeat(90);
    let (_ws, mut h) = pair(&text, &text.replacen("m", "X", 1), false);
    h.app.set_editor_cursor_blinking(false);
    let sizes = |h: &mut Desktop, w: u8, hgt: u8| {
        configure(
            h,
            &serde_json::json!({"diffEditor.useInlineViewWhenSpaceIsLimited":false,
 "editor.scrollbar.vertical":"visible","editor.scrollbar.horizontal":"visible",
 "editor.scrollbar.verticalScrollbarSize":w,"editor.scrollbar.horizontalScrollbarSize":hgt})
            .to_string(),
        );
        assert!(!state(h).inline_mode);
        pane_pixels(h)
    };
    let small = sizes(&mut h, 5, 5);
    let large = sizes(&mut h, 30, 20);
    let changed = [0, 1].map(|i| small[i] != large[i]);
    assert!(
        changed == [true, true],
        "[RK-3504] Changing visible 5px scrollbars to 30px vertical and 20px horizontal should affect both overflowing panes, observed visual changes {changed:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn revert_block_edits_the_modified_side_whichever_side_has_the_focus() {
    let (original, modified) = ("a\nb\nc\nd\n", "a\nX\nY\nc\nd\n");
    let (_ws, mut h) = pair(original, modified, false);
    h.settle();
    h.app.execute_command(CommandId(
        "workbench.action.compareEditor.focusSecondarySide",
    ));
    h.settle();
    let text = h.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        text == original,
        "[RK-3505] Before Revert Block the secondary-side command should focus the original document, the modified one remained active"
    );
}

fn changed(before: &str, after: &str) -> Desktop {
    let mut h = editor(before);
    shortcut(&mut h, "cmd-a");
    h.type_text(after);
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), after);
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    h
}
fn marks(h: &Desktop) -> Vec<(u32, LineDiffMark)> {
    h.app.active_buffer_entry().unwrap().gutter_diff.clone()
}

#[test]
#[ignore = "explicit difference suite"]
fn a_deleted_first_line_shows_at_the_top_of_line_one() {
    let mut h = changed("x\na\nb\nc", "a\nb");
    configure(&mut h, r#"{"editor.lineHeight":20}"#);
    let fg = h.app.active_theme().colors.editor_error_fg.to_rgb_u32();
    let r = h.app.active_tab_view().unwrap().last_rect;
    let s = h.snapshot();
    let left = r.x as usize;
    let right = caret(&h).x as usize;
    let origin = caret(&h).y as i32;
    let ink = |y: i32| {
        let line = y as usize * s.width as usize;
        s.pixels[line + left..line + right]
            .iter()
            .any(|p| p & 0xffffff == fg)
    };
    let tops: Vec<_> = (origin..origin + 40)
        .filter(|y| ink(*y) && !ink(y - 1))
        .enumerate()
        .map(|(row, y)| y - origin - 20 * row as i32)
        .collect();
    assert!(
        tops == [0, 16],
        "[RK-3506] Leading and trailing deletions should place their glyphs at offsets 0px (clipped from -4) and 16px, got {tops:?}"
    );
}

#[test]
fn an_action_with_more_edits_than_the_log_holds_is_diffed_at_once() {
    let text = |word: &str| format!("{}{word}\n{}", "a\n".repeat(2200), "b\n".repeat(500));
    let mut h = changed(&text("two"), &text("TWO"));
    assert_eq!(marks(&h).last().unwrap().0 + 1, 2201);
    let selections = (0..1100)
        .map(|i| Selection::range(4 * i, 4 * i + 2))
        .collect();
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .set_selections(SelectionSet::from_selections(selections, 0));
    h.key(Key::Backspace);
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.line_count(),
        1602
    );
    let last = marks(&h).last().unwrap().0 + 1;
    assert_eq!(last, 1101);
}

fn quick_diff() -> Desktop {
    let mut h = changed("one\ntwo\nthree", "one\nTWO\nthree");
    h.app.set_editor_cursor_blinking(false);
    h.frame();
    assert_eq!(marks(&h), [(1, LineDiffMark::Modified)]);
    h
}

fn viewport_below_second_line(h: &Desktop) -> Vec<u32> {
    let r = h.app.active_tab_view().unwrap().last_rect;
    let first = (r.y + 2. * h.app.active_editor_settings().render.line_height).ceil() as usize;
    let s = h.snapshot();
    let mut pixels = Vec::new();
    for row in first..r.bottom() as usize {
        let i = row * s.width as usize;
        pixels.extend_from_slice(&s.pixels[i + r.x as usize..i + r.right() as usize]);
    }
    pixels
}
#[test]
#[ignore = "explicit difference suite"]
fn quick_diff_peek_body_is_an_editor_of_the_model() {
    let mut h = quick_diff();
    let before = viewport_below_second_line(&h);
    h.app
        .execute_command(CommandId("editor.action.dirtydiff.next"));
    h.settle();
    let after = viewport_below_second_line(&h);
    assert!(
        before != after,
        "[RK-3511] Next quick diff should render an embedded editor below the modified second line, every pixel below the change remained identical"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn closing_the_quick_diff_in_another_group_removes_its_zone() {
    let mut h = quick_diff();
    let start = caret(&h);
    let line_three = (
        start.x + 1.,
        start.y + 2.5 * h.app.active_editor_settings().render.line_height,
    );
    h.app
        .execute_command(CommandId("editor.action.dirtydiff.next"));
    h.settle();
    // A view zone below line two should intercept the old line-three hit.
    h.click_at(line_three);
    h.settle();
    let head = super::support::selection(&h).1;
    let b = &h.app.active_buffer_entry().unwrap().buffer;
    let line = b.rope().char_to_line(head) + 1;
    assert!(
        line != 3,
        "[RK-3512] Before moving the editor the peek zone should occupy the old line-three hit area, a click still reached line 3"
    );
}
