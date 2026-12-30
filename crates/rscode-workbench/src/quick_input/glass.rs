//! CPU approximation of modernUI/browser/media/frostedGlass.css's padding-box layer.
use cpui::{Bitmap, Font, Rect, Style, Ui};

use crate::{EditorLayout, WordWrapMode, WorkbenchApp, editor_canvas::char_cell_width};

// Sample twice per standard deviation of backdrop-filter: blur(12px).
const SIGMA: f32 = 12.0;
const STEP: f32 = SIGMA / 2.0;

pub(crate) fn opacity(app: &WorkbenchApp) -> Option<f32> {
    // frostedGlass.css excludes both high-contrast schemes from all glass surfaces.
    if app.active_theme().is_high_contrast() {
        return None;
    }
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
    (opacity < 1.0).then_some(opacity)
}

pub(super) fn paint(app: &WorkbenchApp, ui: &mut Ui<'_>, rect: Rect) {
    let Some(group) = app.editor_groups.active_group() else { return };
    let tab = group.active_tab_ref();
    let editor_terminal = app.terminal_editor_id().and_then(|id| {
        app.terminal_split.editor_snapshots.iter().flatten()
            .find(|(session, _)| *session == id)
            .and_then(|entry| app.editor_terminal_snapshot(Some(*entry)))
    });
    let text = tab.and_then(|t| app.tab_views.get(&t.id).zip(app.tab_buffer_entry(t)));
    let canvas = match (editor_terminal, text) {
        (Some(snap), _) => snap.last_rect,
        // group_view paints a single empty group without a tab strip.
        (_, None) if group.tabs.is_empty() && app.editor_groups.leaf_count() == 1 =>
            app.last_layout.editor_rect,
        // shortcut: folded/wrapped text needs a layout-aware ink sampler.
        (_, Some((view, entry))) if view.folded_lines.is_empty() && view.scroll_x == 0.0
            && app.editor_settings_for_lang(entry.language).render.word_wrap == WordWrapMode::Off =>
            view.last_rect,
        _ => return,
    };
    if canvas.w <= 0.0 || canvas.h <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let c = &app.colors;
    let fonts = ui.font_system().clone();
    let labels = tab.map_or(&[][..], |t| &t.breadcrumbs[..t.breadcrumbs.len().min(16)]);
    let title_bottom = app
        .last_layout
        .title_bar_rect
        .map_or(0.0, |bar| bar.bottom());
    let editor_visible = app.last_layout.editor_rect.h > 0.0;
    let panel = app.last_layout.panel_rect;
    let bar = app.view_containers.panel_bar;
    let terminals = [
        app.terminal_paint_snapshot
            .filter(|_| panel.is_some() && app.panel_tab == crate::PanelTab::Terminal),
        editor_terminal.filter(|_| editor_visible),
    ].map(|snap| {
        let snap = snap.filter(|s| s.last_rect.y < rect.bottom() + 3.0 * SIGMA
            && s.last_rect.bottom() > rect.y - 3.0 * SIGMA)?;
        Some((snap, app.terminals.get(snap.session_index)?))
    });
    let key = (
        "quick-glass",
        tab.map(|t| t.id),
        text.map(|(_, entry)| entry.buffer.version()),
        app.settings_revision(),
        fonts.revision(),
        labels,
        [
            title_bottom,
            canvas.x,
            canvas.y,
            canvas.w,
            canvas.h,
            text.map_or(0.0, |(view, _)| view.scroll_y),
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
            (bar.ports_hidden, app.view_containers.ports_in_secondary),
            app.problems_visibility,
            (&app.view_containers.panel, &app.view_containers.children),
            &app.view_containers.active_panel,
            app.nls().locale(),
            app.shell_metrics.mode as u8,
        ),
        (
            c.quick_input_bg,
            terminals.map(|term| term.map(|(snap, session)| {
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
            })),
        ),
        (
            c.title_bar_bg, c.connected_tabs_bg,
            c.breadcrumb.foreground,
            c.side_bar_bg,
            app.last_layout.sidebars()
                .map(|bar| bar.map(|r| [r.x, r.y, r.w, r.h].map(f32::to_bits))),
        ),
    );
    let layer = ui.local(key, || {
        let opacity = opacity(app)?;
        let w = (rect.w / STEP).ceil() as usize;
        let h = (rect.h / STEP).ceil() as usize;
        let mut density = vec![0.0; w * h];
        // editortitlecontrol.css: the breadcrumb strip sits directly above the text canvas.
        let crumbs = crate::vsc_ui::BREADCRUMBS_HEIGHT;
        let font = crate::vsc_ui::system_font::system_font();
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
            for entry in app.view_containers.panel_entries() {
                let Some((_, id)) = entry else {
                    tab_label("Ports", false);
                    continue;
                };
                let active = *id == app.view_containers.active_panel;
                if id.to_panel_tab().is_some_and(|t| {
                    (t == crate::PanelTab::Problems && !app.problems_visibility)
                        || (bar.unpinned[t as usize] && !active)
                }) {
                    continue;
                }
                tab_label(id.localized_title(&app.nls_catalog), active);
            }
        }
        // terminal.css and terminal_panel/paint.rs: include the visible grid in the blur.
        for (snap, session) in terminals.into_iter().flatten() {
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
        if editor_visible && let (Some(tab), Some((view, entry))) = (tab, text) {
            let opts = &app.editor_settings_for_lang(entry.language).render;
            let metrics = fonts.metrics(Font::mono(opts.font_size));
            let buf = &entry.buffer;
            let layout = EditorLayout::compute_with_metrics(
                buf.line_count(),
                metrics.cell,
                opts.line_height,
                opts.line_numbers,
            );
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
        // The connected tab strip lies above the breadcrumb row.
        let chrome = c.connected_tabs_bg;
        let crumb_fg = c.breadcrumb.foreground.composite_over(chrome);
        let title = c.title_bar_bg;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for (i, ink) in density.into_iter().enumerate() {
            let x = rect.x + (i % w) as f32 * rect.w / w as f32;
            let y = rect.y + (i / w) as f32 * rect.h / h as f32;
            let under = if y < title_bottom {
                title
            } else if let Some((snap, _)) = terminals.iter().flatten()
                .find(|(s, _)| s.last_rect.contains(x, y)) {
                snap.palette.background.mix(snap.palette.foreground, ink)
            } else if panel.is_some_and(|p| p.contains(x, y)) {
                c.panel_bg.mix(c.panel_title_active_fg, ink)
            } else if app.last_layout.sidebar_contains(x, y) {
                c.side_bar_bg
            } else if editor_visible && canvas.contains(x, y) {
                c.editor_bg.mix(c.editor_fg, ink)
            } else {
                chrome.mix(crumb_fg, ink)
            };
            // Composite the glass into the 8-bit backdrop before uploading it.
            let tint = c.quick_input_bg;
            let alpha = opacity * f32::from(tint.a) / 255.0;
            let channel = |s: u8, d: u8| (f32::from(s) * alpha + f32::from(d) * (1.0 - alpha)) as u8;
            rgba.extend([channel(tint.r, under.r), channel(tint.g, under.g), channel(tint.b, under.b), 255]);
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
