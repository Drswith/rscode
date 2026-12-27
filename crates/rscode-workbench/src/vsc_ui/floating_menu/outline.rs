//! menu.ts:1641,1852 and baseSizes.ts:90. The inset outline is painted over
//! the hover fill, with both radii sharing the same corner centers.
use cpui::{Color, Rect, Sizing, Style, Ui};

use crate::vsc_ui::{FLOATING_MENU_INNER_RADIUS as RADIUS, STROKE_THICKNESS as STROKE};

pub(super) fn paint(ui: &mut Ui<'_>, color: Color) {
    let scale = ui.scale_factor();
    ui.container(Style::row().absolute().inset(0))
        .children(|ui| {
            ui.canvas(Sizing::FILL, Sizing::FILL)
                .pointer_events_none()
                .paint(|p| {
                    let (w, h) = p.size();
                    if w < 2.0 * RADIUS || h < 2.0 * RADIUS {
                        return;
                    }
                    for y in [0.0, h - STROKE] {
                        p.rect(Rect::new(RADIUS, y, w - 2.0 * RADIUS, STROKE), color);
                    }
                    for x in [0.0, w - STROKE] {
                        p.rect(Rect::new(x, RADIUS, STROKE, h - 2.0 * RADIUS), color);
                    }
                    let step = scale.recip();
                    let extent = (RADIUS * scale).round() as usize;
                    for i in 0..extent {
                        for j in 0..extent {
                            let x = i as f32 * step;
                            let y = j as f32 * step;
                            let alpha = coverage(x, y, step);
                            if alpha > 0.0 {
                                let ink = color.alpha(color.a * alpha);
                                for left in [x, w - x - step] {
                                    for top in [y, h - y - step] {
                                        p.rect(Rect::new(left, top, step, step), ink);
                                    }
                                }
                            }
                        }
                    }
                });
        });
}

// Supersample the annulus on a 4×4 subpixel grid.
fn coverage(x: f32, y: f32, step: f32) -> f32 {
    let mut hits = 0;
    for i in 0..4 {
        for j in 0..4 {
            let dx = RADIUS - x - (i as f32 + 0.5) * step / 4.0;
            let dy = RADIUS - y - (j as f32 + 0.5) * step / 4.0;
            hits += i32::from(
                ((RADIUS - STROKE).powi(2)..RADIUS.powi(2)).contains(&(dx * dx + dy * dy)),
            );
        }
    }
    hits as f32 / 16.0
}

#[test]
fn inset_outline_is_symmetric_and_leaves_the_interior_clear() {
    assert_eq!(coverage(0., 0., 1.), 0.);
    assert_eq!(coverage(4., 4., 1.), 0.);
    assert_eq!(coverage(1., 2., 1.), coverage(2., 1., 1.));
    assert!(coverage(0., 5., 1.) > 0.);
}
