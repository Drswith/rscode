//! Preferences controls shared only by the preference fixtures.
use super::support::{Desktop, center, icon, label};
use cpui::Rect;

pub fn preferences_rect(h: &Desktop) -> Rect {
    let r = h.app.last_layout.bounds;
    rscode_workbench::preferences_modal::preferences_modal_rect(r.w, r.h, false)
}

pub fn dock_preferences_json(h: &mut Desktop) {
    assert!(h.app.preferences_modal_open());
    let id = h.app.active_buffer_id().unwrap();
    let mut header = preferences_rect(h);
    header.h = 34.;
    let dock = label(h, header, &icon("link-external"));
    h.click_at(center(dock));
    h.settle();
    assert!(!h.app.preferences_modal_open());
    assert_eq!(h.app.active_buffer_id(), Some(id));
}
