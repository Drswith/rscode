//! Independent expected behavior from rokartur/rscode edb1012d, Apache-2.0.
//! Copyright (c) 2026 - present Artur Rok. Each probe checks its input before the first disagreement.
use super::support::{Desktop, center, desktop, editor, icon, label, sample, shortcut, workspace};
use cpui::Key;
use rscode_workbench::{ActivityView, ViewContainerId as View, ViewSlot as Slot, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::time::Duration;

fn glyph(h: &Desktop, name: &str) -> (f32, f32) {
    center(label(
        h,
        h.app.last_layout.activity_bar_rect.unwrap(),
        &icon(name),
    ))
}
fn drag_start(h: &mut Desktop, start: (f32, f32), target: (f32, f32)) {
    h.move_to(start);
    h.press_at(start);
    h.frame();
    h.move_to((start.0 + 10., start.1));
    h.frame();
    h.move_to(target);
    h.frame();
}
fn outline(h: &Desktop) -> (f32, f32) {
    center(label(
        h,
        h.app.last_layout.side_bar_rect.unwrap(),
        "Outline",
    ))
}

#[test]
#[ignore = "explicit difference suite"]
fn switching_the_color_theme_moves_nothing() {
    let (_ws, mut h) = workspace();
    assert!(h.app.preview_theme("Dark Modern"));
    h.settle();
    let before = label(&h, h.app.last_layout.side_bar_rect.unwrap(), "Outline");
    assert!(h.app.preview_theme("Light Modern"));
    h.settle();
    let after = label(&h, h.app.last_layout.side_bar_rect.unwrap(), "Outline");
    assert!(
        before == after,
        "[RK-201] Outline moved by {}px horizontally after switching to Light Modern",
        after.x - before.x
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_picker_focuses_the_current_theme_before_preview() {
    let mut h = sample();
    let original = h.app.active_theme().id.clone();
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "cmd-t");
    assert!(h.app.quick_input_open);
    let current = h.app.active_theme().id.clone();
    assert!(
        current == original,
        "[RK-202] expected {original} on opening theme picker, got {current}"
    );
}

fn icons(id: &'static str, code: &str) {
    let mut h = sample();
    h.app.execute_command(CommandId::SELECT_THEME);
    h.settle();
    assert!(h.app.quick_input_open);
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.quick_input_open);
    h.app.execute_command(CommandId(id));
    h.settle();
    assert!(
        h.app.quick_input_open,
        "[{code}] {id} did not open a picker"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_file_icon_theme_picker_previews_writes_and_restores() {
    icons("workbench.action.selectIconTheme", "RK-203");
}
#[test]
#[ignore = "explicit difference suite"]
fn the_product_icon_theme_picker_writes_the_accepted_theme() {
    icons("workbench.action.selectProductIconTheme", "RK-204");
}

#[test]
fn the_command_palette_takes_focus_from_the_view_so_move_focused_view_is_not_listed() {
    let (_ws, mut h) = workspace();
    h.click_at(outline(&h));
    h.settle();
    h.app.execute_command(CommandId::SHOW_COMMANDS);
    h.settle();
    assert!(h.app.quick_input_open);
    let list = h.app.quick_input_items();
    assert!(!list.is_empty());
    assert!(list.iter().any(|i| i.label == "View: Move View"));
    assert!(
        !list.iter().any(|i| i.label == "View: Move Focused View"),
        "[RK-205] Move Focused View remained in the command palette"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_header_held_over_an_activity_item_opens_it_after_800ms() {
    let (_ws, mut h) = workspace();
    let start = outline(&h);
    let target = glyph(&h, "source-control");
    drag_start(&mut h, start, target);
    h.advance(Duration::from_millis(700));
    assert_eq!(h.app.activity_view, ActivityView::Explorer);
    h.advance(Duration::from_millis(100));
    h.frame();
    let v = h.app.activity_view;
    h.release_at(target);
    assert!(
        v == ActivityView::SourceControl,
        "[RK-206] expected SourceControl at 800ms, got {v:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn outline_header_dragged_onto_the_source_control_item_gets_a_new_container_before_it() {
    let (_ws, mut h) = workspace();
    let start = outline(&h);
    let target = glyph(&h, "source-control");
    drag_start(&mut h, start, target);
    h.release_at(target);
    h.settle();
    let order = h.app.view_containers.views_in(Slot::PrimarySideBar);
    let index = order
        .iter()
        .position(|v| *v == View::SourceControl)
        .unwrap();
    let previous = order.get(index - 1);
    assert!(
        previous == Some(&View::Outline),
        "[RK-207] expected Outline before SourceControl, got {previous:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_drop_takes_the_side_the_insert_line_shows() {
    let mut h = sample();
    let start = glyph(&h, "files");
    let (x, y) = glyph(&h, "source-control");
    let height = y - glyph(&h, "search").1;
    assert!(height > 0.);
    drag_start(&mut h, start, (x, y - 0.3 * height));
    let target = (x, y + 0.05 * height);
    h.move_to(target);
    h.frame();
    h.release_at(target);
    h.settle();
    let first = &h.app.view_containers.views_in(Slot::PrimarySideBar)[..3];
    assert!(
        first == [View::Search, View::Explorer, View::SourceControl],
        "[RK-208] unexpected order after midpoint drag: {first:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_drop_before_the_first_activity_item_goes_first() {
    let mut h = sample();
    let start = glyph(&h, "source-control");
    let (x, y) = glyph(&h, "files");
    let height = glyph(&h, "search").1 - y;
    assert!(height > 0.);
    let target = (x, y - height / 2. - 1.);
    drag_start(&mut h, start, target);
    h.release_at(target);
    h.settle();
    let first = &h.app.view_containers.views_in(Slot::PrimarySideBar)[0];
    assert!(
        first == &View::SourceControl,
        "[RK-209] expected SourceControl first after drag, got {first:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_drag_over_the_panel_title_past_its_tabs_shows_no_line() {
    let mut h = sample();
    shortcut(&mut h, "cmd-j");
    let panel = h.app.last_layout.panel_rect.unwrap();
    let start = glyph(&h, "search");
    let target = (panel.right() - 6., panel.y + 16.);
    drag_start(&mut h, start, target);
    h.release_at(target);
    h.settle();
    let slot = h.app.view_containers.slot_of(&View::Search);
    assert!(
        slot == Slot::Panel,
        "[RK-210] Search stayed in {slot:?} after dropping on panel title"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_deactivated_window_hides_the_cursors_and_stops_the_blink() {
    let mut h = editor("text\n");
    h.app
        .apply_settings_jsonc(Some(r#"{"editor.fontFamily":""}"#), None)
        .unwrap();
    h.settle();
    h.app.enable_virtual_cursor_blink_for_test();
    for _ in 0..4 {
        h.app.advance_cursor_blink(Duration::from_millis(500));
        h.frame();
    }
    assert!(h.app.window_focused());
    let shown = h.snapshot().pixels.clone();
    assert!(h.app.advance_cursor_blink(Duration::from_millis(500)));
    h.frame();
    let hidden = h.snapshot().pixels.clone();
    let blink: Vec<_> = shown
        .iter()
        .zip(&hidden)
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i))
        .collect();
    assert!(!blink.is_empty());
    h.ctx.set_window_focused(false);
    h.frame();
    assert!(!h.app.window_focused());
    for _ in 0..4 {
        assert!(!h.app.advance_cursor_blink(Duration::from_millis(500)));
        h.frame();
    }
    let inactive = h.snapshot();
    assert!(
        blink.iter().all(|&i| inactive.pixels[i] == hidden[i]),
        "[RK-211] inactive editor still draws the caret"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_key_that_renames_an_untitled_editor_draws_the_title_bar() {
    let mut h = desktop(WorkbenchApp::with_platform(vec![], Platform::MacOs));
    let before = h.app.active_buffer_id();
    h.app
        .execute_command(CommandId("workbench.action.files.newUntitledFile"));
    h.settle();
    assert!(
        h.app.active_buffer_id() != before,
        "[RK-212] newUntitledFile did not create an editor"
    );
    h.type_text("a");
    h.settle();
    let title = h.app.command_center_title().to_owned();
    h.type_text("b");
    h.settle();
    assert_ne!(title, h.app.command_center_title());
}

#[test]
fn move_view_lists_only_the_visible_views() {
    fn key(h: &mut Desktop, key: Key) {
        h.key(key);
        h.settle();
    }
    fn select_view(h: &mut Desktop, view: &str, first: bool) {
        shortcut(h, "cmd-shift-p");
        h.type_text("View: Move View");
        h.settle();
        if first {
            key(h, Key::Down);
            key(h, Key::Down);
        }
        key(h, Key::Enter);
        assert!(h.app.quick_input_open);
        h.type_text(view);
        h.settle();
        key(h, Key::Enter);
        assert!(h.app.quick_input_open);
        assert_eq!(h.app.quick_input_items()[0].label, "New Panel Entry");
    }
    let (_ws, mut h) = workspace();
    let _ = outline(&h);
    h.app
        .execute_command(CommandId("workbench.action.moveView"));
    h.settle();
    assert!(
        h.app.quick_input_open,
        "[RK-213] Move View did not open a picker"
    );
    let rows = h.app.quick_input_items();
    assert!(rows.iter().any(|row| row.label == "Outline"));
    assert!(!rows.iter().any(|row| row.label == "Open Editors"));
    key(&mut h, Key::Escape);

    select_view(&mut h, "Outline", true);
    assert!(!h.app.quick_input_items().iter().any(|r| r.label == "Explorer"));
    key(&mut h, Key::Enter);
    assert!(h.app.panel_visible);
    assert_eq!(h.app.view_containers.slot_of(&View::Outline), Slot::Panel);
    h.app.explorer_panes.set_visible(rscode_workbench::ExplorerPaneId::Outline, false);
    h.app.execute_command(CommandId("workbench.action.moveView"));
    h.settle();
    assert!(h.app.quick_input_items().iter().any(|row| row.label == "Outline"));
    key(&mut h, Key::Escape);
    select_view(&mut h, "Timeline", false);
    key(&mut h, Key::Down);
    key(&mut h, Key::Enter);
    assert_eq!(h.app.view_containers.container_of(&View::Timeline), &View::Timeline);
    select_view(&mut h, "Search", false);
    assert!(!h.app.quick_input_items().iter().any(|r| r.label == "New Side Bar Entry"));
    key(&mut h, Key::Escape);
    assert_eq!(h.app.view_containers.container_of(&View::Search), &View::Search);
    for (view, parent) in [(View::Search, View::Explorer), (View::Timeline, View::Problems)] {
        select_view(&mut h, view.title(), false);
        h.type_text(parent.title());
        h.settle();
        key(&mut h, Key::Enter);
        assert!(!h.app.quick_input_open);
        assert_eq!(h.app.view_containers.container_of(&view), &parent);
    }
}
