//! Component assertions derived from rokartur/rscode edb1012d, editor_view.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//!
//! File-level diff cases use the common single comparison canvas. They do
//! not model the surrounding multi-file list or a merge editor in the test.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use support::Desktop;

fn configure(h: &mut Desktop, settings: serde_json::Value) {
    h.app
        .apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    h.settle();
}

fn pixels(h: &Desktop, x: usize, y: usize, w: usize, ht: usize) -> Vec<u32> {
    let s = h.snapshot();
    let mut crop = Vec::with_capacity(w * ht);
    for row in y..y + ht {
        let start = row * s.width as usize + x;
        crop.extend_from_slice(&s.pixels[start..start + w]);
    }
    crop
}
#[path = "rokartur/rendering/components.rs"]
mod components;
#[path = "rokartur/rendering/diff.rs"]
mod diff;
#[path = "rokartur/rendering/tabs.rs"]
mod tabs;
