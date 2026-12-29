use super::file;
use super::support::{Desktop, center};
use std::time::Duration;
fn scroll(h: &Desktop) -> (f32, f32) {
    let tab = h.app.active_tab_view().unwrap();
    (tab.scroll_x, tab.scroll_y)
}
fn drag(ms: u64, dx: f32, dy: f32) -> (f32, f32) {
    let (_ws, mut h) = file("a.txt", &("x".repeat(360) + "\n").repeat(120));
    h.app
        .apply_settings_jsonc(
            Some(r#"{"editor.scrollOnMiddleClick":true,"editor.wordWrap":"off"}"#),
            None,
        )
        .unwrap();
    h.frame();
    h.settle();
    let origin = center(h.app.last_layout.editor_rect);
    h.scroll_at(origin, 0., 250.);
    h.settle();
    let before = scroll(&h);
    assert!(before.1 > 25.);
    h.ctx.input.pointer = Some(origin);
    h.ctx.input.middle_pressed = true;
    h.ctx.input.middle_down = true;
    h.frame();
    h.ctx.input.pointer = Some((origin.0 + dx, origin.1 + dy));
    h.ctx.input.middle_down = true;
    h.advance(Duration::from_millis(ms));
    let after = scroll(&h);
    (after.0 - before.0, after.1 - before.1)
}
#[test]
#[ignore = "explicit difference suite"]
fn middle_scroll_after_32ms_subtracts_the_five_pixel_dead_zone() {
    assert_eq!(drag(32, 3., -5.), (0., 0.));
    let delta = drag(32, 12., -25.);
    assert!(
        delta == (7., -20.),
        "[RK-4620] middle drag scroll after 32ms {delta:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn middle_scroll_after_16ms_moves_half_as_far() {
    let delta = drag(16, 12., -25.);
    assert!(
        delta == (3.5, -10.),
        "[RK-4621] middle drag scroll after 16ms {delta:?}"
    );
}
