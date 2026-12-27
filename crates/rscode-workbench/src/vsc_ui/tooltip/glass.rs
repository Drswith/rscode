//! CPU backdrop filter for compact hover cards (frostedGlass.css).
use super::{VscHoverTooltip, VscPalette};
use cpui::{Color, Rect, Ui};

impl VscHoverTooltip {
    // Horizontal pass over the finite span of the vertically filtered card.
    pub(super) fn blur_chrome(ui: &mut Ui<'_>, bg: Color, center: Color, width: f32) {
        const SIGMA: i32 = 12;
        let outside = VscPalette::current().surface_bg.mix(bg, 0.80);
        let mut cdf = [0.0; (6 * SIGMA + 2) as usize];
        for i in 0..=6 * SIGMA {
            cdf[i as usize + 1] =
                cdf[i as usize] + (-0.5 * ((i - 3 * SIGMA) as f32 / SIGMA as f32).powi(2)).exp();
        }
        let integral = |x: f32| {
            cdf[((x.round() as i32 + 3 * SIGMA).clamp(0, 6 * SIGMA + 1)) as usize]
                / cdf[cdf.len() - 1]
        };
        ui.container(cpui::Style::row().absolute().inset(1).overflow_hidden())
            .children(|ui| {
                ui.canvas(width, 23.0).paint(|p| {
                    let stride = 3.0 * SIGMA as f32;
                    let mut x = 0.0;
                    while x < width {
                        let step = stride.min(width - x);
                        // Keep the complete sample footprint inside the padding box at the trailing edge.
                        let mid = x.min((width - stride).max(0.0)) + stride.min(width) * 0.5;
                        // Integrate the straight span between the overlay’s rounded corners.
                        let inset = 12.0_f32.min(width * 0.5);
                        let coverage = integral(width - inset - mid) - integral(inset - mid);
                        p.rect(Rect::new(x, 0.0, step, 23.0), outside.mix(center, coverage));
                        x += step;
                    }
                });
            });
    }

    // frostedGlass.css: blur the list behind the padding box before applying the tint.
    pub(super) fn blur_row(
        ui: &mut Ui<'_>,
        bg: Color,
        row: Color,
        bounds: Rect,
        caps: Option<Rect>,
    ) {
        let ink = VscPalette::current().list_focus_fg;
        let metrics = ui.font_system().metrics(cpui::Font::ui(11.0));
        const SIGMA: i32 = 12;
        let extent = 3 * SIGMA;
        let width = bounds.w;
        let height = bounds.h;
        let coverage = |pos: f32, end: f32, lo: f32, hi: f32| {
            let mut sum = 0.0;
            let mut inside = 0.0;
            for i in -extent..=extent {
                let weight = (-0.5 * (i as f32 / SIGMA as f32).powi(2)).exp();
                let p = (pos + i as f32).rem_euclid(2.0 * end);
                let sample = p.min(2.0 * end - p);
                sum += weight;
                if (lo..hi).contains(&sample) {
                    inside += weight;
                }
            }
            inside / sum
        };
        ui.container(cpui::Style::row().absolute().left(1).top(1))
            .children(|ui| {
                ui.canvas(width, height).paint(|p| {
                    let vertical: [f32; 23] = std::array::from_fn(|y| {
                        coverage(y as f32 + 0.5, height, bounds.y, bounds.y + 22.0)
                    });
                    let mut x = 0.0;
                    while x < width {
                        let step = (SIGMA as f32 / 2.0).min(width - x);
                        let mid = x + step * 0.5;
                        let h = coverage(mid, width, 0.0, bounds.x);
                        // keybindingLabel.css: min-width 12px + 5px padding + 1px border; 2px margins.
                        let keys = caps.map_or(0.0, |r| {
                            let border =
                                2.0 * (r.w + r.h - 2.0) * VscPalette::current().kbd_border.a;
                            let area = border + metrics.cell * metrics.x_height * 0.5;
                            coverage(mid, width, r.x, r.right()) * area
                                / (r.w.max(1.0) * r.h.max(1.0))
                        });
                        for (y, v) in vertical.into_iter().enumerate() {
                            let under = row.mix(ink, keys);
                            p.rect(
                                Rect::new(x, y as f32, step, 1.0),
                                bg.mix(under, (1.0 - 0.80) * h * v),
                            );
                        }
                        x += step;
                    }
                });
            });
    }
}
