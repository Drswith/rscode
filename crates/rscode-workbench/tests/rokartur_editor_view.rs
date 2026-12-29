//! Editor-view behavior from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.

#[path = "rokartur/editor_view/canvas.rs"]
mod canvas;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

fn configure(h: &mut support::Desktop, settings: &str) {
    h.app.apply_settings_jsonc(Some(settings), None).unwrap();
    h.settle();
}
#[path = "rokartur/editor_view/diffs.rs"]
mod diffs;
#[path = "rokartur/editor_view/tabs.rs"]
mod tabs;
#[path = "rokartur/editor_view/text.rs"]
mod text;
