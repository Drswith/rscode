use super::{
    Desktop, labels, pixels, run, start,
    support::{center, icon, label, wait_for},
};
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::{ExplorerPaneId as Pane, ViewContainerId as View, ViewSlot as Slot};
use rscode_workspace::CommandId;
use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
type Point = (f32, f32);
fn panel(h: &Desktop) -> Rect {
    h.app.last_layout.panel_rect.unwrap()
}
fn bar(h: &Desktop) -> Rect {
    h.app.last_layout.activity_bar_rect.unwrap()
}
fn point(h: &Desktop, area: Rect, name: &str) -> Point {
    h.all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name().is_some_and(|n| n.eq_ignore_ascii_case(name))
                && area.contains(e.center().0, e.center().1)
        })
        .unwrap_or_else(|| panic!("missing {name} in {:?}", labels(h, area)))
        .center()
}
fn drag(h: &mut Desktop, from: Point, to: Point) {
    h.move_to(from);
    h.press_at(from);
    h.frame();
    h.move_to((from.0 + 10., from.1));
    h.frame();
    h.move_to(to);
    h.frame();
    h.release_at(to);
    h.settle();
}
fn move_to(h: &mut Desktop, v: View, to: Slot) {
    h.app.move_view_to_slot(v.clone(), to);
    h.settle();
    assert_eq!(h.app.view_containers.slot_of(&v), to);
}
#[test]
fn a_moved_view_is_hidden_by_the_state_of_the_container_it_is_in() {
    let (_ws, mut h) = start("{}");
    h.app.explorer_panes.set_visible(Pane::Outline, false);
    h.settle();
    let primary = h.app.last_layout.side_bar_rect.unwrap();
    assert!(
        !labels(&h, primary)
            .iter()
            .any(|s| s.eq_ignore_ascii_case("Outline"))
    );
    move_to(&mut h, View::Outline, Slot::SecondarySideBar);
    let second = h.app.last_layout.secondary_side_bar_rect.unwrap();
    let shown = labels(&h, second);
    assert_eq!(
        shown
            .iter()
            .filter(|s| s.eq_ignore_ascii_case("Outline"))
            .count(),
        1,
        "{shown:?}"
    );
    assert!(
        shown
            .iter()
            .any(|s| s == "The active editor cannot provide outline information."),
        "{shown:?}"
    );
    assert!(!h.app.explorer_panes.is_visible(Pane::Outline));
}

#[test]
#[ignore = "explicit difference suite"]
fn a_header_dropped_on_another_container_takes_the_drop_position() {
    let (_ws, mut h) = start("{}");
    move_to(&mut h, View::Problems, Slot::PrimarySideBar);
    move_to(&mut h, View::Outline, Slot::SecondarySideBar);
    run(&mut h, CommandId::VIEW_EXPLORER);
    let from = point(
        &h,
        h.app.last_layout.secondary_side_bar_rect.unwrap(),
        "Outline",
    );
    let to = point(&h, bar(&h), &icon("error"));
    drag(&mut h, from, (to.0, to.1 - 9.));
    let order = h
        .app
        .view_containers
        .primary
        .iter()
        .filter(|v| {
            matches!(
                v,
                View::Explorer | View::Outline | View::Timeline | View::Problems
            )
        })
        .collect::<Vec<_>>();
    assert!(
        order
            == [
                &View::Explorer,
                &View::Timeline,
                &View::Outline,
                &View::Problems
            ],
        "[RK-8045] Dropping Outline immediately before Problems should place it after Timeline, got {order:?}"
    );
}
struct Hold(Mutex<mpsc::Receiver<()>>);
impl rscode_vsix::HttpTransport for Hold {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, rscode_vsix::VsixError> {
        let _ = self.0.lock().unwrap().recv_timeout(Duration::from_secs(5));
        Ok(br#"{"totalSize":0,"extensions":[]}"#.to_vec())
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn a_moved_container_tab_shows_its_progress_badge() {
    let (_ws, mut h) = start("{}");
    move_to(&mut h, View::Extensions, Slot::Panel);
    h.app.extensions.search_query = "fixture".to_owned();
    let (tx, rx) = mpsc::channel();
    h.app
        .set_extensions_transport(Arc::new(Hold(Mutex::new(rx))));
    let p = panel(&h);
    assert!(
        h.all(Role::TextInput)
            .iter()
            .any(|e| p.contains(e.center().0, e.center().1))
    );
    let header = Rect::new(p.x, p.y, p.w, 31.);
    h.frame();
    h.settle();
    let idle = pixels(&h, header);
    h.app.trigger_extensions_search("fixture");
    h.advance(Duration::from_millis(400));
    h.frame();
    h.settle();
    assert!(h.app.extensions.searching);
    let busy = pixels(&h, header);
    tx.send(()).unwrap();
    wait_for(&mut h, |app| !app.extensions.searching);
    let delta = idle.iter().zip(&busy).filter(|(a, b)| a != b).count();
    assert!(
        delta > 0,
        "[RK-8046] After 400ms the relocated Extensions tab should show a 16px progress badge, no panel-header pixels changed during a pending offline search"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_drop_past_the_items_goes_after_an_unpinned_last_item() {
    let (_ws, mut h) = start("{}");
    let rect = bar(&h);
    let ext = center(label(&h, rect, &icon("extensions")));
    h.secondary_click_at(ext);
    h.settle();
    h.click(Role::Label, "Hide 'Extensions'");
    h.settle();
    let hidden = !labels(&h, rect).contains(&icon("extensions"));
    let last = center(label(&h, rect, &icon("debug-alt")));
    let gear = center(label(&h, rect, &icon("settings-gear")));
    let from = center(label(&h, rect, &icon("files")));
    drag(&mut h, from, (last.0, (gear.1 + last.1) / 2.));
    let tail = h
        .app
        .view_containers
        .primary
        .iter()
        .rev()
        .find(|v| v.show_in_activity_bar());
    assert!(
        hidden && tail == Some(&View::Explorer),
        "[RK-8047] Hiding Extensions then dragging Explorer into the trailing gap should put Explorer last. Hidden={hidden}, last={tail:?}"
    );
}
