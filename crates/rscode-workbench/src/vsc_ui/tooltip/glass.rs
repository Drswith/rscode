//! frostedGlass.css: Gaussian-filter the backing scene before compositing the hover tint.
use cpui::{Bitmap, Color, Rect, Ui};
use rscode_theme::Rgba8;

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

// frostedGlass.css:156–174 positions ::before at 50% then translates by -50%.
// Chromium snaps the anchor before translation. An odd device extent leaves
// the leading half-pixel of the filtered backdrop outside the tint.
fn tint_inset(extent: f32, scale: f32) -> f32 {
    let center = (extent * scale).round() * 0.5;
    (center.round() - center) / scale
}

#[test]
fn centered_glass_snaps_in_device_pixels() {
    assert_eq!(tint_inset(24., 1.), 0.);
    assert_eq!(tint_inset(25., 1.), 0.5);
    assert_eq!(tint_inset(25., 2.), 0.);
}

impl InputBackdrop<'_> {
    pub(super) fn bitmap(self, ui: &mut Ui<'_>, bounds: Rect, tint: Color) -> Option<Bitmap> {
        let row = self.row;
        let scale = ui.scale_factor();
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
                scale,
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
            let left = tint_inset(bounds.w, scale);
            let top = tint_inset(bounds.h, scale);
            for (i, (line, y)) in edges.chunks_exact(w).zip(vertical).enumerate() {
                let dy = (i as f32 + 1. - top).min(1.);
                for (j, (edge, x)) in line.iter().zip(&horizontal).enumerate() {
                    let dx = (j as f32 + 1. - left).min(1.);
                    let base = self
                        .surface
                        .mix(self.selection.alpha(1.0), self.selection.a * x * y);
                    let base = base.mix(border.alpha(1.), border.a * edge);
                    let c = base.mix(tint.alpha(1.0), tint.a * self.opacity * dx * dy);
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
        for (i, [r, g, b]) in pixels.into_iter().enumerate() {
            let c = Color { r, g, b, a: 1. }.mix(tint.alpha(1.), tint.a * opacity);
            // The origin and height are integral. Filter only the outward-snapped text edge.
            let coverage = edge_coverage((w - i % w) as f32 - 0.5);
            rgba.extend([c.r, c.g, c.b, coverage].map(|v| (v * 255.) as u8));
        }
        Bitmap::from_rgba(w as u32, h as u32, rgba)
    };
    ui.local_mut(key, || None, |cache| *cache = bitmap.clone());
    bitmap
}

// frostedGlass.css filters the scene, then clips the result to the padding box.
// Mirror live surfaces at the filter edges, as for the input hover.
pub(super) fn title_action(
    app: &crate::WorkbenchApp,
    ui: &mut Ui<'_>,
    bounds: Rect,
    tint: Color,
) -> Option<Bitmap> {
    let layout = &app.last_layout;
    let title = layout.title_bar_rect?;
    let opacity = chrome_opacity(app, ui)?;
    let c = &app.colors;
    // layout::render_six_zones paints the editor card before group_view::tabs.
    let (shell, inset) = if app.shell_metrics.is_floating_cards() {
        (c.shell_bg, super::STROKE_THICKNESS)
    } else {
        (c.editor_bg, 0.)
    };
    let editor = layout.editor_rect.inset(inset, inset);
    let content = editor.intersect(layout.editor_content_rect);
    let tab_height = if app.shell_metrics.mode == crate::ShellMode::ModernCompact {
        24.
    } else {
        app.shell_metrics.editor_tab_bar_height() + super::STROKE_THICKNESS
    };
    let tabs = Rect::new(content.x, content.y, content.w, tab_height.min(content.h));
    let frame = c.card_border.composite_over(c.editor_bg);
    let layers = [
        (Some(title), c.title_bar_bg, shell),
        (Some(layout.editor_rect), frame, shell),
        (Some(editor), c.editor_bg, frame),
        (Some(tabs), c.connected_tabs_bg, c.editor_bg),
        (layout.side_bar_rect, c.side_bar_bg, shell),
        (layout.secondary_side_bar_rect, c.side_bar_bg, shell),
        (layout.activity_bar_rect, c.activity_bar_bg, shell),
        (layout.panel_rect, c.panel_bg, shell),
    ];
    chrome(ui, bounds, tint, opacity, shell, layers)
}

#[derive(Clone, Copy)]
struct Toast {
    time: std::time::Duration,
    rect: Rect,
    surface: Rgba8,
    shell: Rgba8,
    status: Option<Rect>,
    status_bg: Rgba8,
    opacity: f32,
}

thread_local! {
    static TOAST: std::cell::Cell<Option<Toast>> = const { std::cell::Cell::new(None) };
}

// The overlay clears its layout rects before painting. Keep the hovered card from
// the last layout pass alongside the chrome geometry for this frame only.
pub(crate) fn capture_toast(app: &crate::WorkbenchApp, ui: &mut Ui<'_>) {
    TOAST.set(None);
    if !app.shell_metrics.is_modern() || app.notifications.rects.toast_rects.is_empty() {
        return;
    }
    let Some((x, y)) = ui.pointer() else { return };
    let Some((_, rect)) = app
        .notifications
        .rects
        .toast_rects
        .iter()
        .find(|(_, r)| r.contains(x, y))
    else {
        return;
    };
    let Some(opacity) = chrome_opacity(app, ui) else {
        return;
    };
    let c = &app.colors;
    TOAST.set(Some(Toast {
        time: ui.elapsed(),
        rect: *rect,
        surface: c.list_hover_bg.composite_over(c.notification_bg().opaque()),
        shell: c.shell_bg,
        status: app.last_layout.status_bar_rect,
        status_bg: c.status_bar_bg,
        opacity,
    }));
}

pub(super) fn toast(ui: &mut Ui<'_>, anchor: Rect, bounds: Rect, tint: Color) -> Option<Bitmap> {
    let t = TOAST.get()?;
    if ui.elapsed() != t.time || !t.rect.contains(anchor.x, anchor.y) {
        return None;
    }
    let layers = [
        (Some(t.rect), t.surface, t.shell),
        (t.status, t.status_bg, t.shell),
    ];
    chrome(ui, bounds, tint, t.opacity, t.shell, layers)
}

pub(crate) fn chrome_opacity(app: &crate::WorkbenchApp, ui: &mut Ui<'_>) -> Option<f32> {
    ui.local(("chrome-glass-opacity", app.settings_revision()), || {
        crate::quick_input::glass::opacity(app)
    })
}

fn chrome<const N: usize>(
    ui: &mut Ui<'_>,
    bounds: Rect,
    tint: Color,
    opacity: f32,
    shell: Rgba8,
    layers: [(Option<Rect>, Rgba8, Rgba8); N],
) -> Option<Bitmap> {
    let rect_key = |r: Rect| [r.x, r.y, r.w, r.h].map(f32::to_bits);
    let key = (
        "chrome-hover",
        shell,
        rect_key(bounds),
        layers.map(|(r, fg, bg)| (r.map(rect_key), fg, bg)),
        [tint.r, tint.g, tint.b, tint.a].map(f32::to_bits),
        opacity.to_bits(),
    );
    ui.local(key, || {
        let w = bounds.w as usize;
        let h = bounds.h as usize;
        let kernel = kernel();
        let base = crate::to_cpui_color(shell);
        let mut pixels = vec![[base.r, base.g, base.b]; w * h];
        for (rect, fg, bg) in layers {
            let Some(r) = rect else { continue };
            let r = r.intersect(bounds);
            if r.w <= 0. || r.h <= 0. {
                continue;
            }
            let fg = crate::to_cpui_color(fg);
            let bg = crate::to_cpui_color(bg);
            let xs = blur_span(w, r.x - bounds.x, r.w, &kernel);
            let ys = blur_span(h, r.y - bounds.y, r.h, &kernel);
            // Linearity lets us filter each surface's change from its parent independently.
            let delta = [fg.r - bg.r, fg.g - bg.g, fg.b - bg.b];
            for (line, dy) in pixels.chunks_exact_mut(w).zip(ys) {
                for (pixel, dx) in line.iter_mut().zip(&xs) {
                    for (channel, d) in pixel.iter_mut().zip(delta) {
                        *channel += d * fg.a * dx * dy;
                    }
                }
            }
        }
        let mut rgba = Vec::with_capacity(w * h * 4);
        for (i, [r, g, b]) in pixels.into_iter().enumerate() {
            let c = Color { r, g, b, a: 1. }.mix(tint.alpha(1.), tint.a * opacity);
            let coverage = padding_coverage(i % w, i / w, w, h);
            rgba.extend([c.r, c.g, c.b, coverage].map(|v| (v * 255.).round() as u8));
        }
        Bitmap::from_rgba(w as u32, h as u32, rgba)
    })
}

// frostedGlass.css ::before inherits the radius and clips to the padding box.
// Integrate a one-pixel tent filter across the rounded edge after the blur.
fn padding_coverage(x: usize, y: usize, w: usize, h: usize) -> f32 {
    let radius = super::VscHoverTooltip::corner_radius(true) - super::STROKE_THICKNESS;
    rounded_coverage(x, y, w, h, radius)
}

pub(crate) fn rounded_coverage(x: usize, y: usize, w: usize, h: usize, radius: f32) -> f32 {
    let dx = radius - (x.min(w - 1 - x) as f32 + 0.5);
    let dy = radius - (y.min(h - 1 - y) as f32 + 0.5);
    edge_coverage(radius - dx.max(0.).hypot(dy.max(0.)))
}

fn edge_coverage(inside: f32) -> f32 {
    let tail = (1. - inside.abs()).max(0.).powi(2) * 0.5;
    if inside >= 0. { 1. - tail } else { tail }
}

#[test]
fn glass_clip_is_symmetric_and_preserves_the_interior() {
    assert_eq!(padding_coverage(0, 0, 9, 7), padding_coverage(8, 6, 9, 7));
    assert!(padding_coverage(0, 0, 9, 7) < padding_coverage(0, 3, 9, 7));
    assert_eq!(padding_coverage(4, 3, 9, 7), 1.);
}

pub(crate) fn kernel() -> [f32; (2 * RADIUS + 1) as usize] {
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
