//! CPU approximation of modernUI/browser/media/frostedGlass.css's padding-box layer.
use cpui::{Bitmap, Font, Rect, Style, Ui};

use crate::{EditorLayout, WordWrapMode, WorkbenchApp, editor_canvas::char_cell_width};

// Sample twice per standard deviation of backdrop-filter: blur(12px).
const SIGMA: f32 = 12.0;
const STEP: f32 = SIGMA / 2.0;

pub(super) fn paint(app: &WorkbenchApp, ui: &mut Ui<'_>, rect: Rect) {
    let Some(tab) = app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
    else {
        return;
    };
    let Some(view) = app.tab_views.get(&tab.id) else {
        return;
    };
    let Some(entry) = app.active_buffer_entry() else {
        return;
    };
    let opts = &app.editor_settings_for_lang(entry.language).render;
    let canvas = view.last_rect;
    // shortcut: leave the solid surface on unsupported layouts until cpui exposes the framebuffer.
    if !view.folded_lines.is_empty()
        || opts.word_wrap != WordWrapMode::Off
        || canvas.w <= 0.0
        || canvas.h <= 0.0
        || view.scroll_x != 0.0
        || rect.w <= 0.0
    {
        return;
    }
    let c = &app.colors;
    let fonts = ui.font_system().clone();
    let metrics = fonts.metrics(Font::mono(opts.font_size));
    let buf = &entry.buffer;
    let labels = &tab.breadcrumbs[..tab.breadcrumbs.len().min(16)]; // group_view::render_breadcrumbs
    let title_bottom = app
        .last_layout
        .title_bar_rect
        .map_or(0.0, |bar| bar.bottom());
    let editor_visible = app.last_layout.editor_rect.h > 0.0;
    let panel = app.last_layout.panel_rect;
    let bar = app.view_containers.panel_bar;
    let key = (
        "quick-glass",
        tab.id,
        buf.version(),
        app.settings_revision(),
        fonts.revision(),
        labels,
        [
            title_bottom,
            canvas.x,
            canvas.y,
            canvas.w,
            canvas.h,
            view.scroll_y,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
        ]
        .map(f32::to_bits),
        (c.editor_bg, editor_visible, app.is_dark_theme),
        (
            c.editor_fg,
            c.panel_bg,
            c.panel_title_inactive_fg,
            c.panel_title_active_fg,
        ),
        (
            panel.map(|r| [r.x, r.y, r.w, r.h].map(f32::to_bits)),
            bar.icons,
            bar.unpinned,
            bar.ports_hidden,
            app.problems_visibility,
            &app.view_containers.panel,
            &app.view_containers.active_panel,
            app.nls().locale(),
            app.shell_metrics.mode as u8,
        ),
        c.quick_input_bg,
        (
            c.title_bar_bg,
            c.widget_surface.widget_shadow,
            c.breadcrumb.foreground,
        ),
    );
    let layer = ui.local(key, || {
        let settings = app.resolved_settings();
        if settings
            .effective_value("workbench.modernUIFrostedGlass", None)
            .is_some_and(|v| v.as_bool() == Some(false))
            || settings
                .effective_value("workbench.reduceTransparency", None)
                .is_some_and(|v| v == "on")
        {
            return None;
        }
        // layoutService.ts ModernUIFrostedGlassOpacity overrides the CSS fallback.
        let configured = settings
            .effective_value("workbench.modernUIFrostedGlassOpacity", None)
            .and_then(|v| v.as_f64())
            .map(|v| v.clamp(50.0, 100.0) as f32 / 100.0);
        let opacity = configured.unwrap_or(0.80);
        let fallback = configured.unwrap_or(0.92);
        if opacity >= 1.0 {
            return None;
        }
        let w = (rect.w / STEP).ceil() as usize;
        let h = (rect.h / STEP).ceil() as usize;
        let mut density = vec![0.0; w * h];
        let layout = EditorLayout::compute_with_metrics(
            buf.line_count(),
            metrics.cell,
            opts.line_height,
            opts.line_numbers,
        );
        // editortitlecontrol.css: the breadcrumb strip sits directly above the text canvas.
        let crumbs = crate::vsc_ui::BREADCRUMBS_HEIGHT;
        let font = Font::ui(13.0);
        let mut add_ink = |x: f32, y: f32, area: f32| {
            let x = (x - rect.x) * w as f32 / rect.w;
            let y = (y - rect.y) * h as f32 / rect.h;
            scatter(&mut density, w, h, x, y, area);
        };
        // connectedPaneTabs.css:147–167 and floatingPanels.css:90.
        if let Some(panel) = panel.filter(|p| !bar.icons && p.y < rect.bottom() + 3.0 * SIGMA) {
            let y = panel.y + 1.0 + app.shell_metrics.panel_header_height() * 0.5;
            let mut left = panel.x + 1.0;
            let height = fonts.metrics(font).x_height;
            let mut tab_label = |label: &str, active: bool| {
                let width = fonts.measure(font, label);
                let mut x = left + 16.0;
                let end = (x + width)
                    .min(panel.right())
                    .min(rect.right() + 3.0 * SIGMA);
                // shortcut: approximate glyph fill at half x-height until cpui exposes the underlying pixels.
                let coverage = if active {
                    0.5
                } else {
                    0.5 * c.panel_title_inactive_fg.a as f32 / 255.0
                };
                while x < end {
                    let span = STEP.min(end - x);
                    add_ink(x + span * 0.5, y, span * height * coverage);
                    x += STEP;
                }
                left += width + 2.0 * 16.0;
            };
            for id in &app.view_containers.panel {
                let active = *id == app.view_containers.active_panel;
                if id.to_panel_tab().is_some_and(|t| {
                    (t == crate::PanelTab::Problems && !app.problems_visibility)
                        || (bar.unpinned[t as usize] && !active)
                }) {
                    continue;
                }
                tab_label(id.localized_title(&app.nls_catalog), active);
            }
            if !bar.ports_hidden {
                tab_label("Ports", false);
            }
        }
        // A maximized panel covers the last editor view, including its breadcrumbs.
        if editor_visible {
            let path_segments = tab.rel_path.components().count();
            let label_height = fonts.metrics(font).x_height;
            let mut left = canvas.x + 16.0;
            for (index, name) in labels.iter().enumerate() {
                if index > 0 {
                    left += 16.0;
                }
                let icon = if index + 1 >= path_segments {
                    16.0 + 6.0
                } else {
                    0.0
                };
                let width = icon + fonts.measure(font, name);
                let mut x = left;
                while x < left + width && x < canvas.right() {
                    let span = STEP.min(left + width - x);
                    add_ink(
                        x + span * 0.5,
                        canvas.y - crumbs * 0.5,
                        span * label_height * 0.5,
                    );
                    x += STEP;
                }
                left += width;
            }
            // minimapCharRenderer.ts:18 softens dark glyphs on light backgrounds.
            let soften = if app.is_dark_theme { 1.0 } else { 50.0 / 60.0 };
            let first = (view.scroll_y / layout.line_h) as usize;
            for line in first..buf.rope().len_lines() {
                let y =
                    canvas.y + layout.pad_top + (line as f32 + 0.5) * layout.line_h - view.scroll_y;
                if y > canvas.bottom().min(rect.bottom() + 3.0 * SIGMA) {
                    break;
                }
                if y < rect.y - 3.0 * SIGMA {
                    continue;
                }
                let mut col = 0;
                for ch in buf.rope().line(line).chars() {
                    let cells = char_cell_width(ch, col, opts.tab_width);
                    let width = cells as f32 * layout.cell_w;
                    let x =
                        canvas.x + layout.code_origin_x + col as f32 * layout.cell_w + width * 0.5;
                    if x > canvas.right().min(rect.right() + 3.0 * SIGMA) {
                        break;
                    }
                    col += cells;
                    if ch.is_whitespace() || x < rect.x - 3.0 * SIGMA {
                        continue;
                    }
                    // minimapCharRenderer.ts blockRenderChar: half coverage of the glyph body.
                    let area = width * metrics.x_height * 0.5 * soften;
                    add_ink(x, y, area);
                }
            }
        }
        // shortcut: keep the shadow-edge approximation for unsampled chrome until cpui exposes the backdrop.
        let chrome = c
            .quick_input_bg
            .mix(c.widget_surface.widget_shadow.opaque(), 0.15 * 0.5);
        let crumb_fg = c.breadcrumb.foreground.composite_over(chrome);
        let title = c.title_bar_bg.mix(
            c.widget_surface
                .widget_shadow
                .composite_over(c.title_bar_bg),
            0.15 * 0.5,
        );
        let mut rgba = Vec::with_capacity(w * h * 4);
        for (i, ink) in density.into_iter().enumerate() {
            let x = rect.x + (i % w) as f32 * rect.w / w as f32;
            let y = rect.y + (i / w) as f32 * rect.h / h as f32;
            let (under, tint) = if y < title_bottom {
                (title, opacity)
            } else if panel.is_some_and(|p| {
                p.contains(x, y) && y < p.y + app.shell_metrics.panel_header_height()
            }) {
                (c.panel_bg.mix(c.panel_title_active_fg, ink), opacity)
            } else if editor_visible && canvas.contains(x, y) {
                (c.editor_bg.mix(c.editor_fg, ink), opacity)
            } else {
                (chrome.mix(crumb_fg, ink), fallback)
            };
            let px = under.mix(c.quick_input_bg, tint);
            rgba.extend_from_slice(&[px.r, px.g, px.b, px.a]);
        }
        Bitmap::from_rgba(w as u32, h as u32, rgba)
    });
    if let Some(layer) = layer {
        ui.container(Style::row().absolute().inset(1).overflow_hidden())
            .children(|ui| {
                ui.image(&layer).size(rect.w, rect.h);
            });
    }
}

fn scatter(grid: &mut [f32], w: usize, h: usize, x: f32, y: f32, area: f32) {
    const RADIUS: usize = (3.0 * SIGMA / STEP) as usize;
    let weight = area / (std::f32::consts::TAU * SIGMA * SIGMA);
    let left = (x as usize).saturating_sub(RADIUS);
    let right = w.min(x as usize + RADIUS + 1);
    let gaussian = |i: usize, center: f32| {
        let d = (i as f32 + 0.5 - center) * STEP / SIGMA;
        (-0.5 * d * d).exp()
    };
    let mut horizontal = [0.0; 2 * RADIUS + 1];
    for i in left..right {
        horizontal[i - left] = gaussian(i, x);
    }
    for j in (y as usize).saturating_sub(RADIUS)..h.min(y as usize + RADIUS + 1) {
        let row = weight * gaussian(j, y);
        for i in left..right {
            grid[j * w + i] += row * horizontal[i - left];
        }
    }
}

#[test]
fn blur_preserves_ink_and_is_symmetric() {
    let mut grid = [0.; 16 * 16];
    scatter(&mut grid, 16, 16, 8., 8., STEP * STEP);
    assert!((grid.iter().sum::<f32>() - 1.0).abs() < 0.01);
    assert_eq!(grid[7 * 16 + 7], grid[8 * 16 + 8]);
    assert!(grid[7 * 16 + 7] > grid[6 * 16 + 7]);
}

// scrollbars.css:42–46 clips the 6px inset shadow to 3px, inset 3px on the left.
// shortcut: use the Classic dark widget shadow RGB until scrollbar.shadow is exposed.
pub(super) fn scroll_shadow(ui: &mut Ui<'_>, top: f32, shadow: cpui::Color) {
    let weights = std::array::from_fn::<_, 9, _>(|i| (-0.5 * ((i + 1) as f32 / 3.0).powi(2)).exp());
    let mut tail = weights.iter().sum::<f32>();
    let norm = 1.0 + tail * 2.0;
    for (i, weight) in weights.into_iter().take(3).enumerate() {
        ui.container(
            Style::row()
                .absolute()
                .left(4)
                .right(1)
                .top(top + i as f32)
                .h(1)
                .bg(shadow.alpha(tail / norm)),
        );
        tail -= weight;
    }
}

// frostedGlass.css also blurs the focused row's transparent keycaps behind the input hint.
pub(crate) fn hint_keys(ui: &mut Ui<'_>, keys: &str, edge: f32, width: f32, center: f32) {
    use crate::vsc_ui::{KEYBINDING_LABEL_HEIGHT, VscPalette, kbd::for_each_mac_or_plain_key};

    if keys.is_empty() || edge <= 0.0 {
        return;
    }
    let pal = VscPalette::current();
    let fonts = ui.font_system().clone();
    let font = Font::ui(11.0);
    let ink = pal.hover_widget_bg.mix(pal.list_focus_fg, 1.0 - 0.80);
    let key = (
        "hint-keys",
        keys,
        fonts.revision(),
        [edge, width, center, ink.r, ink.g, ink.b, ink.a].map(f32::to_bits),
    );
    let w = (width / STEP).ceil() as usize;
    let h = (25.0 / STEP).ceil() as usize;
    let layer = ui.local(key, || {
        let mut density = vec![0.0; w * h];
        // keybindingLabel.css: 12px min content width, 5px padding, 1px stroke.
        let mut x = edge - 4.0; // modernUI padding.css
        let mut caps = Vec::new();
        for step in keys.split_whitespace().rev() {
            for part in step.split('+').rev().filter(|part| !part.is_empty()) {
                for_each_mac_or_plain_key(part, |cap| caps.push(cap));
                for cap in caps.drain(..).rev() {
                    let advance = fonts.measure(font, cap);
                    let cap_w = advance.max(12.0) + 12.0;
                    // quickInput.css: focused border uses 30% currentColor.
                    let border = 2.0 * (cap_w + KEYBINDING_LABEL_HEIGHT - 2.0) * 0.3;
                    let glyph = advance * fonts.metrics(font).x_height * 0.5;
                    scatter(
                        &mut density,
                        w,
                        h,
                        (x - cap_w * 0.5) / STEP,
                        center / STEP,
                        border + glyph,
                    );
                    x -= cap_w + 4.0;
                }
            }
            x -= 6.0;
        }
        let mut rgba = Vec::with_capacity(w * h * 4);
        for coverage in density {
            let alpha = coverage * ink.a;
            rgba.extend([ink.r, ink.g, ink.b, alpha].map(|c| (c * 255.0).round() as u8));
        }
        Bitmap::from_rgba(w as u32, h as u32, rgba)
    });
    let Some(layer) = layer else { return };
    ui.container(Style::row().absolute().inset(1).overflow_hidden())
        .children(|ui| {
            ui.image(&layer).size(w as f32 * STEP, h as f32 * STEP);
        });
}
