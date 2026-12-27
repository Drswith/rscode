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
    let terminal = app
        .terminal_paint_snapshot
        .filter(|snap| {
            panel.is_some()
                && app.panel_tab == crate::PanelTab::Terminal
                && snap.last_rect.y < rect.bottom() + 3.0 * SIGMA
                && snap.last_rect.bottom() > rect.y - 3.0 * SIGMA
        })
        .and_then(|snap| Some((snap, app.terminals.get(snap.session_index)?)));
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
        (
            c.quick_input_bg,
            terminal.map(|(snap, session)| {
                let r = snap.last_rect;
                (
                    session.id,
                    session.revision(),
                    session.display_offset(),
                    [r.x, r.y, r.w, r.h, app.terminal_cell_width, snap.line_height, snap.font_size]
                        .map(f32::to_bits),
                    snap.palette.foreground,
                    snap.palette.background,
                )
            }),
        ),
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
        // terminal.css and terminal_panel/paint.rs: include the visible grid in the blur.
        if let Some((snap, session)) = terminal {
            let cell = app.terminal_cell_width;
            let height = fonts.metrics(Font::mono(snap.font_size)).x_height;
            let top = snap.last_rect.y + crate::terminal_panel::TERMINAL_PAD_Y;
            let left = snap.last_rect.x + 20.0 + crate::vsc_ui::STROKE_THICKNESS;
            for row in 0..session.rows {
                let y = top + (f32::from(row) + 0.5) * snap.line_height;
                if y > rect.bottom() + 3.0 * SIGMA {
                    break;
                }
                if y < rect.y - 3.0 * SIGMA {
                    continue;
                }
                for (col, glyph) in session.display_row(row).iter().enumerate() {
                    let x = left + (col as f32 + 0.5) * cell;
                    if x > rect.right() + 3.0 * SIGMA {
                        break;
                    }
                    if x >= rect.x - 3.0 * SIGMA && !glyph.ch.is_whitespace() {
                        add_ink(x, y, cell * height * 0.5);
                    }
                }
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
            } else if let Some((snap, _)) = terminal.filter(|(s, _)| s.last_rect.contains(x, y)) {
                (snap.palette.background.mix(snap.palette.foreground, ink), opacity)
            } else if panel.is_some_and(|p| p.contains(x, y)) {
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

// frostedGlass.css: the hover blurs the focused keycaps as well as the row.
pub(super) fn hint_keys(ui: &mut Ui<'_>, keys: Rect, card: Rect, pal: crate::vsc_ui::VscPalette) {
    let left = (keys.x - 3.0 * SIGMA).max(card.x + 1.0);
    let right = (keys.right() + 3.0 * SIGMA).min(card.right() - 1.0);
    if left >= right || keys.h <= 0.0 {
        return;
    }
    // Tint both the row and its foreground through the same glass layer.
    let ink = pal.list_focus_fg.mix(pal.hover_widget_bg, 0.80);
    let height = card.h - 2.0;
    let width = right - left;
    let metrics = ui.font_system().metrics(Font::ui(11.0));
    let image = ui.local(
        (
            "hover-keycaps",
            [
                left - keys.x,
                keys.y - card.y,
                keys.w,
                keys.h,
                width,
                metrics.x_height,
                metrics.cell,
                ink.r,
                ink.g,
                ink.b,
                ink.a,
            ]
            .map(f32::to_bits),
        ),
        || {
            let w = (width / STEP).ceil() as usize;
            let h = (height / STEP).ceil() as usize;
            let mut grid = vec![0.0; w * h];
            // keybindingLabel.css: 12px minimum content, 5px padding, 1px border, 4px gap.
            let count = ((keys.w + 4.0) / 28.0).round().max(1.0);
            let stride = (keys.w + 4.0) / count;
            let center = (keys.y + keys.h * 0.5 - card.y - 1.0) / STEP;
            for i in 0..count as usize {
                let x = (keys.x - left + (i as f32 + 0.5) * stride - 2.0) / STEP;
                // shortcut: integrate the 30% border and glyph body until cpui exposes backdrop pixels.
                let border = 2.0 * (stride - 4.0 + keys.h - 2.0) * 0.30;
                scatter(
                    &mut grid,
                    w,
                    h,
                    x,
                    center,
                    border + metrics.cell * metrics.x_height * 0.5,
                );
            }
            let mut rgba = Vec::with_capacity(w * h * 4);
            for coverage in grid {
                let alpha = coverage.min(1.0) * ink.a;
                rgba.extend([ink.r, ink.g, ink.b, alpha].map(|v| (v * 255.0).round() as u8));
            }
            Bitmap::from_rgba(w as u32, h as u32, rgba)
        },
    );
    let Some(image) = image else {
        return;
    };
    ui.container(Style::row().absolute().left(left - card.x).top(1))
        .children(|ui| {
            ui.image(&image).size(width, height);
        });
}
