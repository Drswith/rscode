//! Port of part_view and list_scroll at edb1012d. Copyright (c) 2026 - present
//! Artur Rok, Apache-2.0. Observe pixels and actions on the mounted workbench.
use super::{
    support::{Desktop, Fixture, center, desktop, fixture, icon, label, wait_for},
    theming::{changed, editing, zones},
};
use cpui::{Key, Rect};
use cpui_test::Role;
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use rscode_workbench::{
    ActivityView, ExplorerPaneId, PanelTab, SideBarLocation, WorkbenchApp,
    vsc_ui::active_tooltip_id,
};
use rscode_workspace::{CommandId, Platform, WhenContext};
use std::{fs, time::Duration};

fn explorer() -> (Fixture, Desktop) {
    let dir = fixture();
    for i in 0..200 {
        fs::write(dir.0.join(format!("item-{i:03}.txt")), "line\n").unwrap();
    }
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![dir.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 200)
    });
    h.settle();
    let body = h.app.explorer_panes.stack.body_rects[0];
    assert!(body.h > 200.);
    label(&h, body, "item-001.txt");
    (dir, h)
}

fn crop(h: &Desktop, rect: Rect) -> Vec<u32> {
    let snapshot = h.snapshot();
    let mut pixels = vec![];
    for y in rect.y as usize..rect.bottom() as usize {
        let i = y * snapshot.width as usize;
        pixels.extend_from_slice(&snapshot.pixels[i + rect.x as usize..i + rect.right() as usize]);
    }
    assert!(!pixels.is_empty());
    pixels
}

fn point(h: &mut Desktop, pt: (f32, f32)) {
    h.move_to(pt);
    h.settle();
    h.frame();
}

#[test]
fn pane_actions_stay_visible_over_the_explorer_scrollbar() {
    let (_dir, mut h) = explorer();
    let head = h.app.explorer_panes.stack.header_rects[0];
    let rows = h.app.explorer_panes.stack.body_rects[0];
    point(&mut h, (800., 400.));
    let away = crop(&h, head);
    point(&mut h, center(rows));
    let shown = crop(&h, head);
    point(&mut h, (rows.right() - 4., center(rows).1));
    let track = crop(&h, head);
    point(&mut h, (800., 400.));
    let left = crop(&h, head);
    let states = [shown != away, shown == track, away == left];
    assert!(
        states == [true; 3],
        "[RK-7710] Explorer toolbar over list, over track and on leave {states:?}"
    );
}

#[test]
fn pane_hover_follows_layout_under_a_stationary_pointer() {
    let (_dir, mut h) = explorer();
    let body = h.app.explorer_panes.stack.body_rects[0];
    let pos = (body.x + 40., body.y + 6.);
    let head = h.app.explorer_panes.stack.header_rects[0];
    point(&mut h, (800., 400.));
    let idle = crop(&h, head);
    point(&mut h, pos);
    assert_ne!(idle, crop(&h, head));
    h.app
        .explorer_panes
        .set_expanded(ExplorerPaneId::Folders, false);
    for _ in 0..3 {
        h.frame();
    }
    let stack = &h.app.explorer_panes.stack;
    let next = stack.header_rects[1];
    let result = (next.contains(pos.0, pos.1), stack.hovered_header);
    assert!(
        result == (true, Some(1)),
        "[RK-7711] collapsing Folders without moving the pointer (over next header, hovered header) {result:?}"
    );
}

#[test]
fn explorer_slider_hover_only_changes_its_sidebar() {
    let (_dir, mut h) = explorer();
    let r = h.app.explorer_panes.stack.body_rects[0];
    let track = (r.right() - 3., r.y + r.h * 0.75);
    let slider = (track.0, r.y + 4.);
    point(&mut h, center(r));
    point(&mut h, track);
    let strip = Rect::new(r.right() - 8., r.y, 8., r.h * 0.1);
    let away = crop(&h, strip);
    let before = zones(&mut h);
    point(&mut h, slider);
    let changed_ink = crop(&h, strip) != away;
    let entered = changed(&before, &mut h);
    let before = zones(&mut h);
    point(&mut h, track);
    let left = changed(&before, &mut h);
    let restored = crop(&h, strip) == away;
    assert!(
        entered == ["side"] && left == ["side"] && changed_ink && restored,
        "[RK-7712] Explorer slider hover ink changed={changed_ink}, restored={restored}, regions in={entered:?}, out={left:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_right_window_edge_pages_the_list() {
    let (_dir, mut h) = explorer();
    h.app.apply_settings_jsonc(Some(r#"{"workbench.sideBar.location":"right","workbench.activityBar.location":"top","workbench.list.scrollByPage":true}"#),None).unwrap();
    h.settle();
    assert_eq!(h.app.side_bar_location, SideBarLocation::Right);
    let body = h.app.explorer_panes.stack.body_rects[0];
    let edge = (h.snapshot().width as f32 - 1., body.bottom() - 20.);
    assert!(body.right() > edge.0 - 12.);
    assert_eq!(h.app.explorer_panes.ux.scroll_y, 0.);
    let strip = Rect::new(body.right() - 10., body.y, 10., body.h * 0.1);
    point(&mut h, (500., 350.));
    let before = crop(&h, strip);
    point(&mut h, edge);
    let shown = crop(&h, strip) != before;
    h.click_at(edge);
    h.settle();
    let delta = h.app.explorer_panes.ux.scroll_y;
    assert!(
        shown && (delta - body.h).abs() <= 1.,
        "[RK-7713] right window edge revealed Explorer slider={shown}, page={}px, scrolled {delta}px",
        body.h
    );
}

#[test]
fn explorer_scroll_closes_the_visible_row_hover() {
    let (_dir, mut h) = explorer();
    let body = h.app.explorer_panes.stack.body_rects[0];
    let row = center(label(&h, body, "item-004.txt"));
    point(&mut h, row);
    h.advance(Duration::from_millis(1700));
    let initial = active_tooltip_id().is_some();
    let pos = center(label(&h, body, "item-004.txt"));
    h.scroll_at(pos, 0., 50.);
    h.advance(Duration::from_millis(1000));
    let after = active_tooltip_id().is_some();
    let offset = h.app.explorer_panes.ux.scroll_y;
    assert!(offset > 0.);
    assert!(
        initial && !after,
        "[RK-7714] Explorer row hover before and 1s after scroll: {initial}, {after}"
    );
}

fn problems() -> (Fixture, Desktop) {
    let (dir, mut h) = editing(&"line\n".repeat(100));
    h.app.diagnostics_mut_for_test().set_diagnostics(
        dir.0.join("a.txt"),
        Some(&dir.0),
        (0..100)
            .map(|i| Diagnostic {
                range: Range::new(Position::new(i, 0), Position::new(i, 1)),
                severity: Some(DiagnosticSeverity::ERROR),
                message: format!("bad {i}"),
                ..Default::default()
            })
            .collect(),
    );
    h.app.execute_command(CommandId::VIEW_PROBLEMS);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Problems);
    (dir, h)
}

#[test]
fn problems_wheel_moves_fifty_pixels_and_reveals_a_thumb() {
    let (_dir, mut h) = problems();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let msg = label(&h, panel, "bad 4");
    let strip = Rect::new(panel.right() - 12., panel.y + 36., 12., panel.h - 42.);
    point(&mut h, (850., 140.));
    let away = crop(&h, strip);
    point(&mut h, center(panel));
    let bar = crop(&h, strip) != away;
    h.scroll_at(center(panel), 0., 50.);
    h.settle();
    let y = label(&h, panel, "bad 4").y;
    let delta = msg.y - y;
    assert!(
        delta == 50. && bar,
        "[RK-7715] Problems wheel displacement {delta}px, right-edge thumb appeared={bar}"
    );
}

#[test]
fn first_dirty_key_updates_badge_and_open_editors() {
    let (_dir, mut h) = editing(&"line\n".repeat(20));
    h.app
        .explorer_panes
        .set_visible(ExplorerPaneId::OpenEditors, true);
    h.app.execute_command(CommandId::TOGGLE_PANEL);
    h.settle();
    label(&h, h.app.explorer_panes.stack.body_rects[0], "a.txt");
    let before = zones(&mut h);
    h.type_text("a");
    h.settle();
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    assert_eq!(buf.text().lines().next(), Some("aline"));
    assert!(buf.is_dirty() && h.app.when_context().contains(WhenContext::EDITOR_FOCUS));
    let parts = changed(&before, &mut h);
    assert!(
        parts.contains(&"activity") && parts.contains(&"side"),
        "[RK-7716] first dirty keystroke with Open Editors changed {parts:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn cursor_bottom_enables_go_back_in_the_title_bar() {
    let (_dir, mut h) = editing(&"line\n".repeat(200));
    assert_eq!(h.app.nav_back_len(), 0);
    let before = zones(&mut h);
    h.app.execute_command(CommandId("cursorBottom"));
    h.advance(Duration::from_secs(2));
    let history = h.app.nav_back_len();
    let parts = changed(&before, &mut h);
    let moved = h.app.active_tab_view().unwrap().scroll_y > 0.;
    assert!(
        history > 0 && moved && parts.contains(&"title"),
        "[RK-7717] cursorBottom, history={history}, scrolled={moved}, changed regions {parts:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn activity_keyboard_focus_uses_active_ink_without_selecting() {
    let (_dir, mut h) = explorer();
    let area = h.app.last_layout.activity_bar_rect.unwrap();
    let search = label(&h, area, &icon("search"));
    let colors = &h.app.active_theme().colors;
    let active = colors.activity_bar_fg.to_rgb_u32();
    let inactive = colors.activity_bar_inactive_fg.to_rgb_u32();
    let contains = |h: &Desktop, color: u32| crop(h, search).iter().any(|v| v & 0xffffff == color);
    let before = contains(&h, inactive);
    h.app
        .execute_command(CommandId("workbench.action.focusActivityBar"));
    h.settle();
    h.key(Key::Down);
    h.settle();
    let applied = contains(&h, active);
    let unchecked = h.app.activity_view == ActivityView::Explorer;
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.activity_view, ActivityView::Search);
    assert!(
        before && applied && unchecked,
        "[RK-7718] Search icon keyboard focus: inactive before={before}, active ink after={applied}, still unchecked={unchecked}"
    );
}

fn wheel_changes_visible_labels(h: &mut Desktop, r: Rect, prefix: &str) -> bool {
    let positions = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .filter(|e| r.contains(e.center().0, e.center().1))
            .filter_map(|e| {
                let text = e.name()?;
                text.starts_with(prefix)
                    .then(|| (text.to_string(), e.rect().y as i32))
            })
            .collect::<Vec<_>>()
    };
    point(h, center(r));
    let before = positions(h);
    assert!(!before.is_empty(), "no visible {prefix} label");
    for delta in [80., -80.] {
        h.scroll_at(center(r), 0., delta);
        h.settle();
        let after = positions(h);
        if !after.is_empty() && before != after {
            return true;
        }
    }
    false
}

#[test]
fn debug_console_panel_scrolls_visible_repl_output() {
    let (_dir, mut h) = editing("x");
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    for i in 0..100 {
        h.app.debug_state_mut().push_output(
            rscode_workbench::DebugOutputKind::Stdout,
            format!("console {i:03}"),
        );
    }
    h.app.execute_command(CommandId::TOGGLE_PANEL);
    h.app.panel_tab = PanelTab::DebugConsole;
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    assert!(
        wheel_changes_visible_labels(&mut h, panel, "console "),
        "[RK-7720] Debug Console ignores the wheel over 100 rows"
    );
}

#[test]
fn notification_center_scrolls_older_items() {
    use rscode_workbench::notifications::{
        NotificationProgress, NotificationSeverity, NotificationSource,
    };
    let (_dir, mut h) = editing("x");
    for i in 0..30 {
        h.app.notifications.push(
            NotificationSeverity::Info,
            format!("message {i:02}"),
            NotificationSource::Extension("test".into()),
            NotificationProgress::None,
            vec![],
            vec![],
            false,
            None,
        );
    }
    h.app.execute_command(CommandId("notifications.showList"));
    h.settle();
    let panel = h.app.notifications.rects.center_rect.unwrap();
    assert!(
        wheel_changes_visible_labels(&mut h, panel, "message "),
        "[RK-7721] Notification Center ignores the wheel over 30 messages"
    );
}

#[test]
fn open_editors_list_has_its_own_scroll_area() {
    let (_dir, mut h) = editing("x");
    for i in 0..40 {
        h.app
            .open_memory_buffer(format!("file-{i:02}.txt").into(), "x", false);
    }
    h.app
        .explorer_panes
        .set_visible(ExplorerPaneId::OpenEditors, true);
    h.settle();
    let list = h.app.explorer_panes.stack.body_rects[0];
    assert!(
        wheel_changes_visible_labels(&mut h, list, "file-"),
        "[RK-7722] Open Editors does not scroll 40 files independently"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_keyboard_hover_then_list_scroll() {
    let (_dir, mut h) = explorer();
    let r = h.app.explorer_panes.stack.body_rects[0];
    h.click_at(center(label(&h, r, "item-004.txt")));
    h.settle();
    point(&mut h, (800., 400.));
    for id in ["list.focusParent", "list.showHover"] {
        h.app.execute_command(CommandId(id));
        h.settle();
    }
    let shown = active_tooltip_id().is_some();
    h.app.execute_command(CommandId("list.scrollDown"));
    h.advance(Duration::from_secs(1));
    let dismissed = active_tooltip_id().is_none();
    assert!(
        shown && dismissed,
        "[RK-7725] Explorer list.showHover shown={shown}, hidden after list.scrollDown={dismissed}"
    );
}
