//! Editor menus and view placement from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.

#[path = "rokartur/view_actions/editor.rs"]
mod editor;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

fn configure(h: &mut support::Desktop, settings: &str) {
    h.app.apply_settings_jsonc(Some(settings), None).unwrap();
    h.settle();
}
#[path = "rokartur/view_actions/groups.rs"]
mod groups;
#[path = "rokartur/view_actions/locations.rs"]
mod locations;
