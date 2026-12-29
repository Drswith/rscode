use super::{
    configure,
    support::{Desktop, caret, center, editor},
};
use cpui::{Key, Pinch, Rect};
use cpui_test::{Harness, Setup};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use std::time::Duration;

fn animated(setting: &str) -> Desktop {
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts).motion(true), app);
    h.app
        .open_memory_buffer("a.txt".into(), &"              \n".repeat(4), false);
    configure(
        &mut h,
        &format!(
            r#"{{"editor.cursorSmoothCaretAnimation":"{setting}","editor.lineHeight":18,"editor.renderWhitespace":"none"}}"#
        ),
    );
    h.app.set_editor_cursor_blinking(false);
    h.frame();
    h
}

fn pixel(h: &Desktop, x: i32, y: i32) -> u32 {
    let s = h.snapshot();
    s.pixels[y as usize * s.width as usize + x as usize] & 0xffffff
}

// Look for painted cursor ink inside the spaces, independently from the IME target.
fn painted(h: &Desktop, origin: Rect) -> (i32, i32, i32, i32) {
    let (x0, y0) = (origin.x.round() as i32, origin.y.round() as i32);
    let fg = h.app.active_theme().colors.editor_cursor_fg.to_rgb_u32();
    let (mut x1, mut y1, mut x2, mut y2) = (i32::MAX, i32::MAX, 0, 0);
    for y in y0..y0 + 72 {
        for x in x0..x0 + 112 {
            if pixel(h, x, y) == fg {
                x1 = x1.min(x);
                y1 = y1.min(y);
                x2 = x2.max(x);
                y2 = y2.max(y);
            }
        }
    }
    assert!(
        x2 > 0,
        "cursor ink missing at {origin:?}, expected {fg:x}, got {:x}",
        pixel(h, x0, y0 + 5)
    );
    (x1 - x0, y1 - y0, x2 - x1 + 1, y2 - y1 + 1)
}

#[test]
#[ignore = "explicit difference suite"]
fn each_cursor_style_draws_its_own_box() {
    let mut h = animated("off");
    configure(
        &mut h,
        r#"{"editor.cursorStyle":"line","editor.lineHeight":18,"editor.fontSize":12}"#,
    );
    let origin = caret(&h);
    h.key(Key::Right);
    h.key(Key::Right);
    h.settle();
    let target = caret(&h);
    let (x, y, w, height) = painted(&h, origin);
    let dx = x - (target.x - origin.x).round() as i32;
    assert!(
        (dx, y, w, height) == (-1, 0, 2, 18),
        "[RK-3400] Line cursor should start 1px left at row top and cover 2x18, observed offset ({dx},{y}) and {w}x{height}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn selection_corners_follow_the_neighbor_lines() {
    let mut h = editor("                 \n");
    configure(
        &mut h,
        r#"{"editor.roundedSelection":true,"editor.renderWhitespace":"none","editor.lineHeight":18}"#,
    );
    h.key(Key::Right);
    h.settle();
    let r = caret(&h);
    let x = r.x.round() as i32;
    let y = r.y.round() as i32;
    for _ in 0..4 {
        h.shortcut(cpui::Shortcut::parse("shift-right").unwrap());
    }
    h.settle();
    assert_eq!(super::support::selection(&h), (1, 5));
    let fill = pixel(&h, x + 8, y + 8);
    assert_ne!(fill, pixel(&h, x - 3, y + 8));
    let square = [pixel(&h, x, y) == fill, pixel(&h, x, y + 17) == fill];
    assert!(
        square == [false, false],
        "[RK-3401] A one-line selection rounds both leading corners, observed square fills {square:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn pinch_zooms_editor_text_only_with_mouse_wheel_zoom() {
    let mut h = editor("pinch here");
    let pos = center(h.app.active_tab_view().unwrap().last_rect);
    let spread = |h: &mut Desktop| {
        h.move_to(pos);
        h.ctx.input.pinch = Some(Pinch {
            factor: 1.1,
            center: pos,
        });
        h.frame();
        h.settle();
        h.app.active_editor_settings().render.font_size
    };
    let before = h.app.active_editor_settings().render.font_size;
    assert_eq!(spread(&mut h), before);
    configure(&mut h, r#"{"editor.mouseWheelZoom":true}"#);
    let zoom = spread(&mut h);
    assert!(
        zoom > before,
        "[RK-3402] Spreading two fingers with mouseWheelZoom enabled must enlarge editor text, font size remained unchanged"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_moved_cursor_eases_from_its_last_box_over_80ms() {
    let mut h = animated("explicit");
    let origin = caret(&h);
    h.key(Key::Right);
    h.advance(Duration::from_millis(100));
    let before = painted(&h, origin);
    let cell = caret(&h).x - origin.x;
    h.click_at((origin.x + 9. * cell, origin.y + 63.));
    let after = painted(&h, origin);
    let target = caret(&h);
    assert!(
        (target.x - origin.x - 9. * cell).abs() < 1. && (target.y - origin.y - 54.).abs() < 1.,
        "{origin:?} {target:?}"
    );
    assert!(
        before == after,
        "[RK-3403] An explicit move should begin at the previous painted box, observed an immediate jump"
    );
    h.advance(Duration::from_millis(40));
    let half = painted(&h, origin);
    h.advance(Duration::from_millis(40));
    let last = painted(&h, origin);
    assert!(before.0 < half.0 && half.0 < last.0 && before.1 < half.1 && half.1 < last.1);
}

#[test]
#[ignore = "explicit difference suite"]
fn the_animation_pauses_as_upstream() {
    let mut h = animated("explicit");
    let origin = caret(&h);
    h.key(Key::Right);
    h.advance(Duration::from_millis(100));
    let before = painted(&h, origin);
    h.type_text(" ");
    let explicit = painted(&h, origin);
    assert!(explicit.0 > before.0);
    configure(
        &mut h,
        r#"{"editor.lineHeight":18,"editor.cursorSmoothCaretAnimation":"on"}"#,
    );
    let start = painted(&h, origin);
    h.type_text(" ");
    let after = painted(&h, origin);
    assert!(
        after == start,
        "[RK-3404] Typing should glide in on mode and move immediately in explicit mode, both moved immediately"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_move_during_a_transition_starts_where_the_cursor_shows() {
    let mut h = animated("on");
    let origin = caret(&h);
    h.app.goto_line_in_active_tab(1, Some(6));
    h.frame();
    h.advance(Duration::from_millis(40));
    let midway = painted(&h, origin);
    h.app.goto_line_in_active_tab(1, Some(10));
    h.frame();
    let again = painted(&h, origin);
    assert!(
        midway == again,
        "[RK-3405] A second move at 40ms should start at the currently displayed cursor, observed a jump"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_animations_follow_view_cursors_css() {
    let mut h = editor("    ");
    configure(&mut h, r#"{"editor.cursorBlinking":"smooth"}"#);
    h.app.enable_virtual_cursor_blink_for_test();
    h.frame();
    let r = caret(&h);
    let ink = |h: &Desktop| pixel(h, r.x.round() as i32, r.y.round() as i32 + 6);
    let solid = ink(&h);
    assert_eq!(
        solid,
        h.app.active_theme().colors.editor_cursor_fg.to_rgb_u32()
    );
    h.app.advance_cursor_blink(Duration::from_millis(600));
    h.frame();
    let at600 = ink(&h);
    assert!(
        at600 == solid,
        "[RK-3406] Smooth blinking must still be solid at 600ms, observed the cursor disappear"
    );
    h.app.advance_cursor_blink(Duration::from_millis(100));
    h.frame();
    let faded = ink(&h);
    let bg = pixel(&h, r.x.round() as i32 + 5, r.y.round() as i32 + 6);
    assert!(
        faded != bg && faded != solid,
        "Smooth blinking should fade halfway at 700ms, observed no intermediate opacity"
    );
}

fn wrapped(indent: &str) -> (Desktop, Rect, f32) {
    let deep = " ".repeat(28);
    let mut h = editor(&format!(
        "{{\n    aaaa bbbb cccc dddd eeee ffff\n{deep}x\n\n{deep}y\n}}\n"
    ));
    configure(
        &mut h,
        &format!(
            r#"{{"editor.wordWrap":"wordWrapColumn","editor.wordWrapColumn":20,"editor.wrappingIndent":"{indent}","editor.tabSize":4,"editor.guides.indentation":true,"editor.lineHeight":18}}"#
        ),
    );
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - origin.x;
    h.key(Key::Left);
    h.settle();
    assert!(cell > 0.);
    (h, origin, cell)
}

fn guide(h: &Desktop, origin: Rect, cell: f32, row: i32) -> Option<i32> {
    let (x, y) = (origin.x.round() as i32, origin.y.round() as i32 + 18 * row);
    let bg = pixel(h, x + 2, y + 1);
    (x..=x + (4. * cell).round() as i32).find(|&i| (y + 1..y + 17).all(|j| pixel(h, i, j) != bg))
}

#[test]
#[ignore = "explicit difference suite"]
fn a_wrapping_indent_repeats_the_indent_guides() {
    let (h, origin, cell) = wrapped("same");
    let first = guide(&h, origin, cell, 1);
    let next = guide(&h, origin, cell, 2);
    assert!(
        first.is_some() && first == next,
        "[RK-3408] Wrapping with same indent must repeat a vertical guide at the first row's x, observed presence {:?}",
        [first.is_some(), next.is_some()]
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn without_a_wrapping_indent_wrapped_view_lines_have_no_indent_guides() {
    let (h, origin, cell) = wrapped("none");
    let first = guide(&h, origin, cell, 1);
    let next = guide(&h, origin, cell, 2);
    assert!(
        first.is_some() && next.is_none(),
        "[RK-3409] Wrapping without indentation should draw a guide on the first row only, observed presence {:?}",
        [first.is_some(), next.is_some()]
    );
}

// part_view/tests.rs measures painted placement in addition to the editor's
// cursor model. Keep the style checks independent so a missing style can't hide another.
fn style_box(style: &str) -> (i32, i32, i32, i32) {
    let mut h = animated("on");
    configure(
        &mut h,
        &format!(
            r#"{{"editor.cursorStyle":"{style}","editor.lineHeight":18,"editor.renderWhitespace":"none","workbench.reduceMotion":"off","editor.cursorSmoothCaretAnimation":"on"}}"#
        ),
    );
    let origin = caret(&h);
    painted(&h, origin)
}
#[test]
#[ignore = "explicit difference suite"]
fn part_underline_reaches_the_bottom_of_the_row() {
    let line = style_box("line");
    let under = style_box("underline");
    assert!(under.2 > 2 && under.3 == 2 && under.1 + under.3 == 18);
    assert!(
        line.2 == 2 && line.0 == under.0 && line.1 + line.3 == under.1 + under.3,
        "[RK-7700] cursor (x,y,width,height) line {line:?}, underline {under:?} should share a bottom edge"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn part_thin_underline_is_one_pixel() {
    let under = style_box("underline");
    let thin = style_box("underline-thin");
    assert!(
        thin == (under.0, under.1 + 1, under.2, 1) && under.2 > 2 && under.3 == 2,
        "[RK-7701] cursor underline {under:?}, underline-thin {thin:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn part_thin_line_is_one_pixel() {
    let line = style_box("line");
    let thin = style_box("line-thin");
    assert!(
        thin.2 == 1 && thin.3 == line.3 && line.2 == 2,
        "[RK-7702] cursor line {line:?}, line-thin {thin:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn part_block_outline_is_hollow() {
    let mut h = animated("on");
    configure(
        &mut h,
        r#"{"editor.cursorStyle":"block-outline","editor.lineHeight":18,"editor.cursorSmoothCaretAnimation":"on","workbench.reduceMotion":"off"}"#,
    );
    let origin = caret(&h);
    let (x, y, w, height) = painted(&h, origin);
    let fg = h.app.active_theme().colors.editor_cursor_fg.to_rgb_u32();
    let ink = |i, j| {
        pixel(
            &h,
            origin.x.round() as i32 + x + i,
            origin.y.round() as i32 + y + j,
        ) == fg
    };
    let middle = height / 2;
    let under = style_box("underline");
    assert!(
        w == under.2
            && height == 18
            && ink(0, middle)
            && ink(w - 1, middle)
            && !ink(w / 2, middle)
            && ink(w / 2, 0)
            && ink(w / 2, height - 1),
        "[RK-7703] block-outline measured {w}x{height}, expected hollow {}x18",
        under.2
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn part_cursor_down_respects_explicit_and_reduced_motion() {
    let trajectory = |reduce: &str| {
        let mut h = animated("explicit");
        configure(
            &mut h,
            &format!(
                r#"{{"editor.cursorSmoothCaretAnimation":"explicit","editor.renderWhitespace":"none","workbench.reduceMotion":"{reduce}","editor.lineHeight":18}}"#
            ),
        );
        let origin = caret(&h);
        let y = |h: &Desktop| painted(h, origin).1;
        let start = y(&h);
        h.key(Key::Down);
        let first = y(&h) - start;
        h.advance(Duration::from_millis(40));
        let mid = y(&h) - start;
        h.advance(Duration::from_millis(40));
        let end = y(&h) - start;
        assert_eq!(end, 18);
        [first, mid, end]
    };
    let smooth = trajectory("off");
    let reduced = trajectory("on");
    assert!(
        smooth[0] == 0 && (1..18).contains(&smooth[1]) && reduced == [18; 3],
        "[RK-7704] vertical displacement at 0,40,80ms with explicit {smooth:?}, reduced motion {reduced:?}"
    );
}
