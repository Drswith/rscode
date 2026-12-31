//! Workbench grid, drag, relocation and isolated window restoration.
#[path = "rokartur/grid_geometry.rs"]
mod geometry;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use rscode_workbench::{
    PanelLocation, PanelTab, ViewContainerId as View, ViewSlot as Slot, WorkbenchApp,
    WorkspaceSession,
};
use rscode_workspace::{CommandId, Platform};
use std::fs;
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, shortcut};

const MAX_PANEL: CommandId = CommandId("workbench.action.toggleMaximizedPanel");
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn key(h: &mut Desktop, k: Key) {
    h.key(k);
    h.settle();
}
fn session(workspace: bool) -> (Fixture, Desktop) {
    let ws = fixture();
    if workspace {
        fs::create_dir(ws.0.join("folder")).unwrap();
        fs::write(ws.0.join("folder/a.txt"), "example\n").unwrap();
    }
    let h = open(&ws);
    (ws, h)
}
fn open(ws: &Fixture) -> Desktop {
    let root = ws.0.join("folder");
    let paths = if root.is_dir() { vec![root] } else { vec![] };
    let app = WorkbenchApp::with_options(
        paths,
        Platform::MacOs,
        None,
        Some(ws.0.join("session.jsonc")),
        false,
    );
    desktop(app)
}
fn save(ws: &Fixture, h: &Desktop) -> WorkspaceSession {
    h.app.save_session_now().unwrap();
    rscode_workbench::load_session(&ws.0.join("session.jsonc")).unwrap()
}
fn reopen(ws: &Fixture, h: Desktop) -> Desktop {
    save(ws, &h);
    drop(h);
    open(ws)
}
fn visible(h: &Desktop) -> [bool; 4] {
    let r = h.app.last_layout;
    [
        r.side_bar_rect.is_some(),
        r.editor_rect.w > 0. && r.editor_rect.h > 0.,
        r.panel_rect.is_some(),
        r.secondary_side_bar_rect.is_some(),
    ]
}
fn sized(h: &mut Desktop, width: u32, height: u32) {
    h.resize(width as f32, height as f32);
    h.settle();
}
fn drag(h: &mut Desktop, from: (f32, f32), to: (f32, f32)) {
    h.move_to(from);
    h.press_at(from);
    h.move_to(to);
    h.release_at(to);
    h.settle();
}
fn resize_side(h: &mut Desktop, delta: f32) {
    let s = h.app.last_layout.primary_sash.unwrap();
    let x = s.x + s.gap / 2.;
    let y = s.y + s.length / 2.;
    drag(h, (x, y), (x + delta, y));
}
fn both_sides(h: &mut Desktop) {
    if !h.app.side_bar_visible {
        shortcut(h, "cmd-b");
    }
    if !h.app.auxiliary_bar_visible {
        shortcut(h, "cmd-alt-b");
    }
    assert!(h.app.side_bar_visible && h.app.auxiliary_bar_visible);
}
fn maximize_secondary_button(h: &mut Desktop) {
    let rect = h.app.last_layout.secondary_side_bar_rect.unwrap();
    let button = label(
        h,
        Rect::new(rect.x, rect.y, rect.w, 42.),
        &icon("screen-full"),
    );
    h.click_at(center(button));
    h.settle();
}

#[path = "rokartur/grid_restore.rs"]
mod restore;

#[test]
#[ignore = "explicit difference suite"]
fn no_folder_starts_with_a_hidden_sidebar() {
    let (_ws, h) = session(false);
    assert!(
        h.app.last_layout.side_bar_rect.is_none(),
        "[RK-2013] empty window showed the sidebar"
    );
}
#[test]
fn cmd_b_updates_visibility_for_the_next_window() {
    let (ws, mut h) = session(false);
    if h.app.side_bar_visible {
        shortcut(&mut h, "cmd-b");
    }
    for show in [true, false, true] {
        shortcut(&mut h, "cmd-b");
        assert_eq!(h.app.last_layout.side_bar_rect.is_some(), show);
        assert_eq!(save(&ws, &h).side_bar_visible, show);
    }
    let h = reopen(&ws, h);
    assert!(h.app.last_layout.side_bar_rect.is_some());
}
#[test]
fn cmd_j_shows_the_saved_panel_below_the_editor() {
    let (ws, mut h) = session(false);
    shortcut(&mut h, "cmd-j");
    let r = h.app.last_layout;
    let p = r.panel_rect.unwrap();
    assert!(p.h > 0. && r.editor_rect.h > 0.);
    assert!(p.y >= r.editor_rect.bottom());
    assert!(save(&ws, &h).panel_visible);
    let h = reopen(&ws, h);
    assert_eq!(h.app.last_layout.panel_rect, Some(p));
}
#[test]
fn maximizing_panel_hides_editor() {
    let (_ws, mut h) = session(false);
    for visible in [true, false, true] {
        shortcut(&mut h, "cmd-j");
        assert_eq!(h.app.panel_visible, visible);
    }
    run(&mut h, MAX_PANEL);
    assert!(h.app.is_panel_maximized());
    assert_eq!(h.app.last_layout.editor_rect.h, 0.);
}
#[test]
#[ignore = "explicit difference suite"]
fn cmd_j_closes_and_unmaximizes_the_panel() {
    let (_ws, mut h) = session(false);
    shortcut(&mut h, "cmd-j");
    run(&mut h, MAX_PANEL);
    assert!(h.app.is_panel_maximized());
    shortcut(&mut h, "cmd-j");
    let state = (h.app.panel_visible, h.app.is_panel_maximized());
    assert!(
        state == (false, false),
        "[RK-2014] closing maximized panel left {state:?}"
    );
}
#[test]
fn closing_maximized_panel_returns_room_to_the_editor() {
    let (_ws, mut h) = session(false);
    shortcut(&mut h, "cmd-j");
    let layout = h.app.last_layout;
    let height = layout.editor_rect.h + layout.panel_rect.unwrap().h + layout.gap;
    run(&mut h, MAX_PANEL);
    shortcut(&mut h, "cmd-j");
    assert_eq!(h.app.last_layout.editor_rect.h, height);
    shortcut(&mut h, "cmd-alt-b");
    assert_eq!(visible(&h), [true, true, false, true]);
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_panel_to_the_title_snaps_the_editor() {
    let (_ws, mut h) = session(false);
    shortcut(&mut h, "cmd-j");
    let s = h.app.last_layout.panel_sash.unwrap();
    let x = s.x + s.length / 2.;
    drag(&mut h, (x, s.y + s.gap / 2.), (x, 40.));
    let state = (h.app.is_panel_maximized(), h.app.last_layout.editor_rect.h);
    assert!(
        state == (true, 0.),
        "[RK-2015] panel snap at title {state:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_from_under_title_restores_the_editor() {
    let (_ws, mut h) = session(false);
    shortcut(&mut h, "cmd-j");
    run(&mut h, MAX_PANEL);
    let x = center(h.app.last_layout.panel_rect.unwrap()).0;
    assert_eq!(h.app.last_layout.editor_rect.h, 0.);
    drag(&mut h, (x, 37.), (x, 335.));
    assert!(
        visible(&h)[1] && !h.app.is_panel_maximized(),
        "[RK-2016] dragging the snapped editor from the title did not restore it"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn dragging_hidden_panel_up_from_status_restores_it() {
    let (_ws, mut h) = session(false);
    shortcut(&mut h, "cmd-j");
    shortcut(&mut h, "cmd-j");
    assert!(h.app.last_layout.panel_rect.is_none());
    let r = h.app.last_layout;
    let x = center(r.editor_rect).0;
    let y = r.status_bar_rect.unwrap().y - 2.;
    drag(&mut h, (x, y), (x, y - 200.));
    assert!(
        visible(&h)[2],
        "[RK-2017] hidden panel stayed closed after status-edge drag"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn hidden_panel_retains_its_status_edge_sash() {
    let (_ws, h) = session(false);
    let r = h.app.last_layout;
    let status = r.status_bar_rect.unwrap();
    assert!(r.panel_rect.is_none());
    let actual = r.panel_sash.map(|s| (s.y, s.gap));
    assert!(
        actual == Some((status.y - 4., 4.)),
        "[RK-2018] hidden panel sash {actual:?}"
    );
}
#[test]
fn resized_sidebar_is_stored_and_reopened() {
    let (ws, mut h) = session(true);
    let w = h.app.last_layout.side_bar_rect.unwrap().w;
    resize_side(&mut h, 40.);
    assert_eq!(h.app.last_layout.side_bar_rect.unwrap().w, w + 40.);
    assert_eq!(save(&ws, &h).side_bar_width, w + 40.);
    let h = reopen(&ws, h);
    assert_eq!(h.app.last_layout.side_bar_rect.unwrap().w, w + 40.);
}
#[test]
#[ignore = "explicit difference suite"]
fn shrinking_resized_sidebar_past_half_minimum_hides_it() {
    let (_ws, mut h) = session(true);
    resize_side(&mut h, 40.);
    let w = h.app.last_layout.side_bar_rect.unwrap().w;
    resize_side(&mut h, 80. - w);
    let actual = h.app.last_layout.side_bar_rect.map(|r| r.w);
    assert!(
        actual.is_none(),
        "[RK-2019] sidebar after second drag {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn zen_mode_activates_centered_layout() {
    let (_ws, mut h) = session(true);
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "z");
    assert!(
        h.app.zen_mode && h.app.centered_layout,
        "[RK-2020] Zen mode did not center the editor"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn double_escape_leaves_restored_zen_mode() {
    let (ws, mut h) = session(true);
    shortcut(&mut h, "cmd-k");
    shortcut(&mut h, "z");
    let mut h = reopen(&ws, h);
    assert!(h.app.zen_mode);
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    let actual = (
        h.app.zen_mode,
        visible(&h)[0],
        h.app.last_layout.status_bar_rect.is_some(),
        h.app.centered_layout,
    );
    assert!(
        actual == (false, true, true, false),
        "[RK-2021] double Escape after restoring Zen {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn activity_bar_toggle_restores_the_previous_location() {
    let (_ws, mut h) = session(true);
    let toggle = "workbench.action.toggleActivityBarVisibility";
    let actual = ["workbench.action.activityBarLocation.top", toggle, toggle].map(|id| {
        run(&mut h, CommandId(id));
        h.app.activity_bar_location.as_str()
    });
    assert!(
        actual == ["top", "hidden", "top"],
        "[RK-2022] activity bar locations {actual:?}"
    );
}

#[path = "rokartur/grid_views.rs"]
mod views;
