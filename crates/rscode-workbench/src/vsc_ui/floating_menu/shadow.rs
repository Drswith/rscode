//! menu.ts:1515,1740 and style.css:70 — a single Gaussian shadow of the rounded menu.
use std::cell::RefCell;

use cpui::{Bitmap, Color, Rect, Style, Ui};

use super::metrics::SHADOW_BLUR;
use crate::vsc_ui::FLOATING_MENU_OUTER_RADIUS;

const SIGMA: f32 = SHADOW_BLUR / 2.;
const PAD: usize = (3. * SIGMA) as usize;

struct Shadow {
    size: (usize, usize),
    color: Color,
    image: Bitmap,
}

thread_local! {
    static CACHE: RefCell<[Option<Shadow>; 2]> = const { RefCell::new([None, None]) };
}

pub(super) fn paint(ui: &mut Ui<'_>, rect: Rect, color: Color, submenu: bool) {
    let size = (rect.w as usize, rect.h as usize);
    CACHE.with_borrow_mut(|cache| {
        let slot = &mut cache[usize::from(submenu)];
        if slot
            .as_ref()
            .is_none_or(|s| s.size != size || s.color != color)
        {
            *slot = raster(size, color).map(|image| Shadow { size, color, image });
        }
        if let Some(shadow) = slot {
            let pad = PAD as f32;
            ui.container(Style::row().absolute().left(-pad).top(-pad))
                .children(|ui| {
                    ui.image(&shadow.image)
                        .size(rect.w + 2. * pad, rect.h + 2. * pad);
                });
        }
    });
}

// Integrate the horizontal Gaussian over each scanline of the rounded box.
// Only the two corner arcs have a variable span.
fn raster(size: (usize, usize), color: Color) -> Option<Bitmap> {
    let (w, h) = size;
    let (width, height) = (w + 2 * PAD, h + 2 * PAD);
    let r = FLOATING_MENU_OUTER_RADIUS as usize;
    if w < 2 * r || h < 2 * r {
        return None;
    }
    let mut sum = [0.; 2 * PAD + 2];
    for i in 0..=2 * PAD {
        sum[i + 1] = sum[i] + (-0.5 * ((i as f32 - PAD as f32) / SIGMA).powi(2)).exp();
    }
    let cdf = |x: usize| sum[x.min(2 * PAD + 1)] / sum[2 * PAD + 1];
    let span = |x: usize, len: usize, inset: usize| {
        cdf((x + 1).saturating_sub(inset)) - cdf((x + 1 + inset).saturating_sub(len))
    };
    let mut data = vec![0; width * height * 4];
    let rgb = [color.r, color.g, color.b].map(|v| (v * 255.).round() as u8);
    for y in 0..height.div_ceil(2) {
        let middle = span(y, h, r);
        for x in 0..width.div_ceil(2) {
            let mut area = middle * span(x, w, 0);
            if y < 2 * PAD + r {
                for i in 0..r {
                    let dy = r as f32 - i as f32 - 0.5;
                    let inset = r - ((r * r) as f32 - dy * dy).sqrt().round() as usize;
                    let weight = span(y, h, i) - span(y, h, i + 1);
                    area += weight * span(x, w, inset);
                }
            }
            // Apply coverage to the 8-bit shadow alpha.
            let alpha = (area * (color.a * 255.).floor()) as u8;
            for row in [y, height - y - 1] {
                for col in [x, width - x - 1] {
                    let off = (row * width + col) * 4;
                    data[off..off + 3].copy_from_slice(&rgb);
                    data[off + 3] = alpha;
                }
            }
        }
    }
    Bitmap::from_rgba(width as u32, height as u32, data)
}

#[test]
fn shadow_is_symmetric_and_softens_the_corners() {
    let color = crate::vsc_ui::VscPalette::current()
        .widget_shadow
        .alpha(0.14);
    let image = raster((160, 34), color).unwrap();
    let (w, h) = image.size();
    let alpha = |x, y| image.rgba()[(y * w as usize + x) * 4 + 3];
    let mid = w as usize / 2;
    assert!(alpha(mid, PAD - 1) > alpha(PAD, PAD - 1));
    assert!(alpha(mid, PAD - 1) > alpha(mid, 0));
    for y in 0..PAD {
        assert_eq!(alpha(mid, y), alpha(mid, h as usize - 1 - y));
    }
}
