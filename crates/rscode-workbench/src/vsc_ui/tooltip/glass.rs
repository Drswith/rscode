//! frostedGlass.css: Gaussian-filter the backing scene before compositing the hover tint.
use cpui::{Bitmap, Color, Rect, Ui};

const SIGMA: f32 = 12.0;
const RADIUS: i32 = (3.0 * SIGMA) as i32;

#[derive(Clone, Copy)]
pub(crate) struct InputBackdrop<'a> {
    pub caps: &'a [Rect],
    pub surface: Color,
    pub selection: Color,
    pub row: Rect,
    pub opacity: f32,
}

impl InputBackdrop<'_> {
    pub(super) fn bitmap(self, ui: &mut Ui<'_>, bounds: Rect, tint: Color) -> Option<Bitmap> {
        let row = self.row;
        let border = super::VscPalette::current().list_focus_fg.alpha(0.30);
        let mut rects = [[0; 4]; 10];
        for (r, bits) in self.caps.iter().zip(&mut rects) {
            *bits = [r.x - bounds.x, r.y - bounds.y, r.w, r.h].map(f32::to_bits);
        }
        let key = (
            "input-hover-backdrop",
            [
                bounds.w,
                bounds.h,
                row.x - bounds.x,
                row.y - bounds.y,
                row.w,
                row.h,
                self.opacity,
            ]
            .map(f32::to_bits),
            rects,
            [self.surface, self.selection, tint, border]
                .map(|c| [c.r, c.g, c.b, c.a].map(f32::to_bits)),
        );
        ui.local(key, || {
            let w = bounds.w.ceil() as usize;
            let h = bounds.h.ceil() as usize;
            let kernel = kernel();
            // A rectangular selection is separable. Mirror at the filter edges.
            let horizontal = blur_span(w, row.x - bounds.x, row.w, &kernel);
            let vertical = blur_span(h, row.y - bounds.y, row.h, &kernel);
            let mut edges = vec![0.0_f32; w * h];
            for cap in self.caps {
                for (inset, sign) in [(0., 1.), (super::STROKE_THICKNESS, -1.)] {
                    let xs = blur_span(w, cap.x - bounds.x + inset, cap.w - 2. * inset, &kernel);
                    let ys = blur_span(h, cap.y - bounds.y + inset, cap.h - 2. * inset, &kernel);
                    for (line, y) in edges.chunks_exact_mut(w).zip(ys) {
                        for (pixel, x) in line.iter_mut().zip(&xs) {
                            *pixel += sign * x * y;
                        }
                    }
                }
            }
            let mut rgba = Vec::with_capacity(w * h * 4);
            for (line, y) in edges.chunks_exact(w).zip(vertical) {
                for (edge, x) in line.iter().zip(&horizontal) {
                    let base = self
                        .surface
                        .mix(self.selection.alpha(1.0), self.selection.a * x * y);
                    let base = base.mix(border.alpha(1.), border.a * edge);
                    let c = base.mix(tint.alpha(1.0), tint.a * self.opacity);
                    rgba.extend([c.r, c.g, c.b, 1.0].map(|v| (v * 255.).round() as u8));
                }
            }
            Bitmap::from_rgba(w as u32, h as u32, rgba)
        })
    }
}

// Use the menu's glyph-area samples within three sigma of the hover, including
// the Explorer header. Cache by geometry and colors so scrolling invalidates it.
pub(super) fn explorer(
    app: &crate::WorkbenchApp,
    ui: &mut Ui<'_>,
    bounds: Rect,
    tint: Color,
) -> Option<Bitmap> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    if !app.side_bar_visible || app.activity_view != crate::ActivityView::Explorer {
        return None;
    }
    let opacity = crate::quick_input::glass::opacity(app)?;
    let w = bounds.w as usize;
    let h = bounds.h.ceil() as usize;
    let surface = crate::to_cpui_color(app.colors.side_bar_bg);
    let samples = |ui: &Ui<'_>, emit: &mut dyn FnMut(f32, f32, f32, Color)| {
        let margin = RADIUS as f32;
        let region = Rect::new(
            bounds.x - margin,
            bounds.y - margin,
            bounds.w + 2. * margin,
            bounds.h + 2. * margin,
        );
        let mut sample = |x, y, area, fg| {
            if region.contains(x, y) {
                emit(x - bounds.x, y - bounds.y, area, crate::to_cpui_color(fg));
            }
        };
        // VscPaneStack: 8px inset, 16px chevron, 4px gap before the workspace title.
        if let Some(idx) =
            app.explorer_panes
                .visible_ordinal(crate::ExplorerPaneId::Folders, true, true)
        {
            let header = app.explorer_panes.stack.header_rects[idx];
            let mut buf = [0; 64];
            let title = app.write_explorer_workspace_header(&mut buf);
            let font = cpui::Font::ui(11.);
            let left = header.x + 8. + 16. + 4.;
            let right = left + ui.font_system().measure(font, title);
            let body = ui.font_system().metrics(font).x_height;
            crate::vsc_ui::floating_menu::glass::sample_span(left, right, |x, span| {
                sample(
                    x,
                    header.y + header.h * 0.5,
                    span * body * 0.5,
                    app.colors.side_bar_fg,
                );
            });
        }
        crate::vsc_ui::floating_menu::glass::explorer_ink(app, ui, |x, y, area, fg, _| {
            sample(x, y, area, fg)
        });
    };
    let mut hash = DefaultHasher::new();
    let mut empty = true;
    samples(ui, &mut |x, y, area, c| {
        empty = false;
        [x, y, area, c.r, c.g, c.b, c.a]
            .map(f32::to_bits)
            .hash(&mut hash);
    });
    if empty {
        return None;
    }
    let key = (
        "explorer-hover",
        w,
        h,
        hash.finish(),
        opacity.to_bits(),
        [surface, tint].map(|c| [c.r, c.g, c.b, c.a].map(f32::to_bits)),
    );
    if let Some(bitmap) = ui.local(key, || None::<Bitmap>) {
        return Some(bitmap);
    }
    let bitmap = {
        let kernel = kernel();
        let norm = kernel.iter().sum::<f32>();
        let weight = |i: usize, p: f32| {
            kernel
                .get((i as i32 - p.floor() as i32 + RADIUS) as usize)
                .copied()
                .unwrap_or_default()
                / norm
        };
        let mut pixels = vec![[surface.r, surface.g, surface.b]; w * h];
        samples(ui, &mut |x, y, area, c| {
            let start = (x.floor() as i32 - RADIUS).max(0) as usize;
            let end = w.min((x.floor() as i32 + RADIUS + 1).max(0) as usize);
            for (j, line) in pixels.chunks_exact_mut(w).enumerate() {
                let dy = weight(j, y);
                if dy == 0.0 {
                    continue;
                }
                for (i, pixel) in line.iter_mut().enumerate().take(end).skip(start) {
                    let dx = weight(i, x);
                    for (d, delta) in
                        pixel
                            .iter_mut()
                            .zip([c.r - surface.r, c.g - surface.g, c.b - surface.b])
                    {
                        *d += delta * area * c.a * dx * dy;
                    }
                }
            }
        });
        // Match Quick Input’s 8-bit source-over conversion.
        let mut rgba = Vec::with_capacity(w * h * 4);
        for [r, g, b] in pixels {
            let c = Color { r, g, b, a: 1. }.mix(tint.alpha(1.), tint.a * opacity);
            rgba.extend([c.r, c.g, c.b, 1.].map(|v| (v * 255.) as u8));
        }
        Bitmap::from_rgba(w as u32, h as u32, rgba)
    };
    ui.local_mut(key, || None, |cache| *cache = bitmap.clone());
    bitmap
}

fn kernel() -> [f32; (2 * RADIUS + 1) as usize] {
    std::array::from_fn(|i| (-0.5 * ((i as i32 - RADIUS) as f32 / SIGMA).powi(2)).exp())
}

fn blur_span(size: usize, start: f32, len: f32, kernel: &[f32]) -> Vec<f32> {
    let sum: f32 = kernel.iter().sum();
    let extent = size as i32;
    (0..extent)
        .map(|i| {
            let mut value = 0.0;
            for (k, weight) in kernel.iter().enumerate() {
                let p = (i + k as i32 - (kernel.len() / 2) as i32).rem_euclid(2 * extent);
                let sample = p.min(2 * extent - 1 - p) as f32 + 0.5;
                if (start..start + len).contains(&sample) {
                    value += weight;
                }
            }
            value / sum
        })
        .collect()
}

#[test]
fn reflected_filter_preserves_uniform_surfaces() {
    assert_eq!(blur_span(3, 0., 3., &[1., 2., 1.]), [1.; 3]);
    assert_eq!(blur_span(3, 1., 1., &[1., 2., 1.]), [0.25, 0.5, 0.25]);
}
