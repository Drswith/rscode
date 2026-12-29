//! menu.ts:1753–1826 and frostedGlass.css:11. Capture once per menu opening.
pub(crate) mod scm;
mod terminal;

use std::cell::{Cell, RefCell};

use cpui::{Bitmap, Font, Rect, Style, Ui};
use rscode_theme::Rgba8;

use crate::vsc_ui::{FLOATING_MENU_OUTER_RADIUS, STROKE_THICKNESS};
use crate::{EditorLayout, WordWrapMode, WorkbenchApp, editor_canvas::char_cell_width};

const SIGMA: f32 = 12.0;
const STEP: f32 = SIGMA / 2.0;

thread_local! {
    static PENDING_DROPDOWN: Cell<bool> = const { Cell::new(false) };
    static CLASSIC_ITEM: Cell<Option<Rect>> = const { Cell::new(None) };
    static BACKDROP: RefCell<Option<(Rect, Bitmap)>> = const { RefCell::new(None) };
}

// Defer capture until after a dropdown opens to avoid blurring unrelated clicks.
pub(super) fn request_dropdown_capture(ui: &mut Ui<'_>) {
    BACKDROP.replace(None);
    PENDING_DROPDOWN.set(true);
    ui.request_repaint();
}

pub(crate) fn capture_pending_dropdown(app: &WorkbenchApp, ui: &Ui<'_>) {
    if PENDING_DROPDOWN.replace(false)
        && super::MENU_STATE.with_borrow(|s| s.open_key.is_some_and(|key| key.is_dropdown))
    {
        BACKDROP.replace(backdrop(app, ui));
    }
}

pub(crate) fn capture(app: &WorkbenchApp, ui: &Ui<'_>) {
    CLASSIC_ITEM.set(None);
    if !app.shell_metrics.is_modern() {
        panel_labels(app, ui, |item, _, _| {
            if ui.pointer().is_some_and(|(x, y)| item.contains(x, y)) {
                CLASSIC_ITEM.set(Some(item));
            }
        });
    }
    BACKDROP.replace(backdrop(app, ui));
}

pub(super) fn action_rect(r: Rect) -> Rect {
    CLASSIC_ITEM
        .get()
        .filter(|item| r.contains(item.x + item.w * 0.5, item.y + item.h * 0.5))
        .unwrap_or(r)
}

// part.css:49–59, panelpart.css:11, paneCompositePart.css:90–100,192.
// The 35px Classic action is centered in the strip below its top border.
fn panel_labels(app: &WorkbenchApp, ui: &Ui<'_>, mut emit: impl FnMut(Rect, f32, bool)) {
    let Some(panel) = app.last_layout.panel_rect else {
        return;
    };
    let bar = app.view_containers.panel_bar;
    if bar.icons {
        return;
    }
    let modern = app.shell_metrics.is_modern();
    let height = app.shell_metrics.panel_header_height();
    // floatingPanels.css:90 and connectedPaneTabs.css:147–167.
    let mut left = panel.x + if modern { STROKE_THICKNESS } else { 8.0 };
    let pad = if modern { 16.0 } else { 10.0 + 2.0 };
    let top = panel.y
        + if modern {
            STROKE_THICKNESS
        } else {
            STROKE_THICKNESS / 2.0
        };
    for id in &app.view_containers.panel {
        if id.to_panel_tab().is_some_and(|t| {
            (t == crate::PanelTab::Problems && !app.problems_visibility)
                || (bar.unpinned[t as usize] && *id != app.view_containers.active_panel)
        }) {
            continue;
        }
        let label = if app.nls_catalog.is_empty() {
            app.shell_metrics.header_label(id.title_upper(), id.title())
        } else {
            id.localized_title(&app.nls_catalog)
        };
        let width = if modern {
            super::text_width(ui, label)
        } else {
            let font = crate::vsc_ui::system_font::classic_panel_label_font();
            if label.is_empty() {
                0.0
            } else {
                ui.font_system().measure(font, label) + font.letter_spacing
            }
        } + 2.0 * pad;
        emit(
            Rect::new(left, top, width, height),
            pad,
            *id == app.view_containers.active_panel,
        );
        left += width;
    }
}

fn brightness(c: Rgba8) -> f32 {
    f32::from(c.r) + f32::from(c.g) + f32::from(c.b)
}

// shortcut: approximate editor glyph coverage until cpui exposes backdrop filtering.
fn editor_ink(
    app: &WorkbenchApp,
    ui: &Ui<'_>,
    mut add: impl FnMut(f32, f32, f32),
    full: f32,
) -> Option<(Rect, Rect, Rect, Rect)> {
    let group = app.editor_groups.active_group()?;
    let tab = group.active_tab_ref()?;
    let view = app.tab_views.get(&tab.id)?;
    let entry = app.active_buffer_entry()?;
    let opts = &app.editor_settings_for_lang(entry.language).render;
    let rect = view.last_rect;
    if rect.w <= 0.0
        || rect.h <= 0.0
        || !view.folded_lines.is_empty()
        || opts.word_wrap != WordWrapMode::Off
        || view.scroll_x != 0.0
    {
        return None;
    }
    let metrics = ui.font_system().metrics(Font::mono(opts.font_size));
    let buf = &entry.buffer;
    let layout = EditorLayout::compute_with_metrics(
        buf.line_count(),
        metrics.cell,
        opts.line_height,
        opts.line_numbers,
    );
    let colors = &app.colors;
    // Preserve the contrast of colored tokens when projecting onto a single density plane.
    let contrast = |fg| (brightness(fg) - brightness(colors.editor_bg)).abs();
    // minimapCharRenderer.ts:17–18 softens dark glyphs on light surfaces, as in Quick Input.
    let soften = if app.is_dark_theme { 1.0 } else { 50.0 / 60.0 };
    let caret = buf.selections().primary();
    // Capture runs before editor_input updates the caret (contextmenu.ts:119–132).
    let mut head = caret.is_caret().then_some(caret.head);
    if let Some((x, y)) = ui.pointer()
        && rect.contains(x, y)
        && x - rect.x >= layout.code_origin_x
        && let crate::editor_canvas::EditorHitTarget::Text { char_idx } =
            crate::editor_canvas::hit_test_editor_point_with_options(
                buf,
                &layout,
                &entry.syntax.folds,
                &[],
                view.scroll_x,
                view.scroll_y,
                x - rect.x,
                y - rect.y,
                opts.tab_width,
                None,
            )
        && !buf
            .selections()
            .as_slice()
            .iter()
            .any(|s| (s.start()..=s.end()).contains(&char_idx))
    {
        head = Some(char_idx);
    }
    let current = head
        .filter(|_| opts.render_line_highlight)
        .map(|idx| buf.char_to_point(idx).line as usize);
    for line in (view.scroll_y / layout.line_h) as usize..buf.rope().len_lines() {
        let y = layout.pad_top + (line as f32 + 0.5) * layout.line_h - view.scroll_y;
        if y >= rect.h {
            break;
        }
        // currentLineHighlight.ts:193–195, applied below text before backdrop blur.
        if current == Some(line) {
            let fill = colors
                .editor_line_highlight_bg
                .composite_over(colors.editor_bg);
            let mut x = rect.x + layout.code_origin_x;
            while x < rect.right() {
                let span = STEP.min(rect.right() - x);
                add(
                    x + span * 0.5,
                    rect.y + y,
                    span * layout.line_h * contrast(fill) / full,
                );
                x += STEP;
            }
        }
        let spans = entry
            .syntax
            .line_highlights
            .get(line)
            .map_or(&[][..], Vec::as_slice);
        let mut spans = spans.iter().peekable();
        let mut byte = 0;
        let mut col = 0;
        for ch in buf.rope().line(line).chars() {
            let cells = char_cell_width(ch, col, opts.tab_width);
            let width = cells as f32 * layout.cell_w;
            let x = layout.code_origin_x + col as f32 * layout.cell_w + width * 0.5;
            if x >= rect.w {
                break;
            }
            col += cells;
            if !ch.is_whitespace() {
                // minimapCharRenderer.ts blockRenderChar: half coverage of the glyph body.
                while spans.peek().is_some_and(|s| s.byte_range.end <= byte) {
                    spans.next();
                }
                let fg = spans
                    .peek()
                    .filter(|s| s.byte_range.contains(&byte))
                    .and_then(|s| {
                        app.active_theme
                            .style_for_span(s, opts.bracket_pair_colorization)
                            .fg
                    })
                    .unwrap_or(colors.editor_fg);
                add(
                    rect.x + x,
                    rect.y + y,
                    width * metrics.x_height * 0.5 * soften * contrast(fg) / full,
                );
            }
            byte += ch.len_utf8();
        }
    }
    let (tabs, active, checked_panel) = chrome_ink(app, ui, rect, group, tab, &mut add);
    Some((rect, tabs, active, checked_panel))
}

fn backdrop(app: &WorkbenchApp, ui: &Ui<'_>) -> Option<(Rect, Bitmap)> {
    if !app.shell_metrics.is_modern() {
        return None;
    }
    let opacity = crate::quick_input::glass::opacity(app)?;
    let bounds = app.last_layout.bounds;
    let w = (bounds.w / STEP).ceil() as usize;
    let h = (bounds.h / STEP).ceil() as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let mut density = vec![0.0; w * h];
    let mut add = |x: f32, y: f32, area: f32| {
        let col = (x - bounds.x) / STEP;
        let row = (y - bounds.y) / STEP;
        if (0.0..w as f32).contains(&col) && (0.0..h as f32).contains(&row) {
            density[row as usize * w + col as usize] += area / (STEP * STEP);
        }
    };
    let colors = &app.colors;
    let full = (brightness(colors.editor_fg) - brightness(colors.editor_bg)).abs().max(1.);
    let editor = editor_ink(app, ui, &mut add, full);
    let sidebars = [app.last_layout.side_bar_rect, app.last_layout.secondary_side_bar_rect];
    if editor.is_none() && sidebars.iter().all(Option::is_none) {
        return None;
    }
    let (rect, tabs, active, checked_panel) = editor.unwrap_or_default();
    list_ink(app, ui, |x, y, area, fg, bg| {
        let delta = (brightness(fg.composite_over(bg)) - brightness(bg)).abs();
        add(x, y, area * delta / full);
    });
    let panel = app.last_layout.panel_rect.filter(|_| editor.is_some());
    let header = app.shell_metrics.panel_header_height() + STROKE_THICKNESS;
    // menu.ts:1825 blurs the connected tab rail along with its foreground.
    let rail = panel.map(|r| {
        let mut surface = vec![0.; w * h];
        for (i, point) in surface.iter_mut().enumerate() {
            let x = bounds.x + (i % w) as f32 * STEP;
            let y = bounds.y + (i / w) as f32 * STEP;
            if r.contains(x, y) && y < r.y + header && !checked_panel.contains(x, y) {
                *point = 1.;
            }
        }
        blur(&surface, w, h)
    });
    let mut rgba = Vec::with_capacity(w * h * 4);
    for (i, ink) in blur(&density, w, h).into_iter().enumerate() {
        let x = bounds.x + (i % w) as f32 * STEP;
        let y = bounds.y + (i / w) as f32 * STEP;
        // connectedPaneTabs.css:149.
        let strip = panel.is_some_and(|r| r.contains(x, y) && y < r.y + header);
        let crumbs = x >= rect.x && x < rect.right() && y < rect.y && y >= tabs.bottom();
        let on_tab = tabs.contains(x, y);
        let in_panel = panel.is_some_and(|p| p.contains(x, y));
        // A sidebar remains behind the glass even when the workspace has no open tab.
        let sidebar = sidebars.iter().flatten().any(|r| r.contains(x, y));
        let sampled = rect.contains(x, y) || in_panel || on_tab || crumbs || ink != 0.;
        if !sidebar && (editor.is_none() || !sampled) {
            rgba.extend_from_slice(&[0; 4]);
            continue;
        }
        // connectedEditorTabs.css:113–116 and breadcrumbscontrol.css.
        let bg = if rect.contains(x, y) || active.contains(x, y) {
            colors.editor_bg
        } else if crumbs {
            colors.breadcrumb.background
        } else if in_panel {
            colors
                .panel_bg
                .mix(colors.connected_tabs_bg, rail.as_ref().map_or(0., |v| v[i]))
        } else if on_tab {
            colors.connected_tabs_bg
        } else if sidebar {
            colors.side_bar_bg
        } else {
            colors.menu.background
        };
        let fg = if crumbs {
            colors.breadcrumb.foreground.composite_over(bg)
        } else if checked_panel.contains(x, y) {
            colors.modern_tab_active_fg.composite_over(bg)
        } else if strip {
            colors.panel_title_inactive_fg.composite_over(bg)
        } else if sidebar {
            colors.side_bar_fg.composite_over(bg)
        } else if on_tab && !active.contains(x, y) {
            colors.tab_inactive_fg.composite_over(bg)
        } else {
            colors.editor_fg
        };
        let under = bg.mix(fg, ink);
        let pixel = under.mix(colors.menu.background, opacity);
        rgba.extend_from_slice(&[pixel.r, pixel.g, pixel.b, pixel.a]);
    }
    Some((bounds, Bitmap::from_rgba(w as u32, h as u32, rgba)?))
}

pub(crate) fn sample_span(mut x: f32, end: f32, mut emit: impl FnMut(f32, f32)) {
    while x < end {
        let span = STEP.min(end - x);
        emit(x + span * 0.5, span);
        x += STEP;
    }
}

fn chrome_ink(
    app: &WorkbenchApp,
    ui: &Ui<'_>,
    rect: Rect,
    group: &crate::EditorGroup,
    tab: &crate::EditorTab,
    mut add: impl FnMut(f32, f32, f32),
) -> (Rect, Rect, Rect) {
    let bounds = app.last_layout.bounds;
    let body = ui
        .font_system()
        .metrics(Font::ui(super::metrics::FONT_SIZE))
        .x_height;
    let mut label = |x: f32, y: f32, width: f32| {
        sample_span(x, (x + width).min(bounds.right()), |x, span| {
            add(x, y, span * body * 0.5);
        });
    };
    // breadcrumbscontrol.css, tabs.css:229–242 and connectedEditorTabs.css:130.
    let crumbs = crate::vsc_ui::BREADCRUMBS_HEIGHT;
    let mut x = rect.x + 16.0;
    let paths = tab.rel_path.components().count();
    for (idx, name) in tab.breadcrumbs.iter().take(16).enumerate() {
        let width = super::text_width(ui, name) + if idx + 1 >= paths { 16.0 + 6.0 } else { 0.0 };
        // The 16px separator belongs to the preceding item (breadcrumbsWidget.ts).
        let separator = if idx + 1 < tab.breadcrumbs.len() {
            16.0
        } else {
            0.0
        };
        label(x, rect.y - crumbs * 0.5, width + separator);
        x += width + separator;
    }
    // group_view::render_breadcrumbs appends the active symbol to path-only tabs.
    if tab.kind == crate::TabKind::Text
        && paths > 0
        && paths < 16
        && paths == tab.breadcrumbs.len()
        && let Some(entry) = app.active_buffer_entry()
    {
        let symbols = &entry.syntax.symbols;
        let line = tab.cursor_line.saturating_sub(1);
        let end = symbols.partition_point(|s| *s.line_range.start() <= line);
        if let Some(symbol) = symbols[end.saturating_sub(256)..end]
            .iter()
            .filter(|s| s.line_range.contains(&line))
            .min_by_key(|s| s.line_range.end().saturating_sub(*s.line_range.start()))
            .or_else(|| symbols.first())
        {
            label(
                x,
                rect.y - crumbs * 0.5,
                16.0 + 16.0 + 6.0 + super::text_width(ui, &symbol.name),
            );
        }
    }
    let mut x = rect.x;
    let mut active = Rect::default();
    let height = app.shell_metrics.editor_tab_bar_height();
    let top = rect.y - crumbs - height;
    for item in &group.tabs {
        if x >= rect.right() {
            break;
        }
        let width = 20.0 + super::text_width(ui, &item.title);
        let y = top + height * 0.5;
        if item.id == tab.id {
            active = Rect::new(x, top, 6.0 + width + 28.0, height);
        }
        label(x + 6.0, y, width);
        if item.id == tab.id || item.is_dirty {
            label(x + 6.0 + width + (28.0 - 16.0) * 0.5, y, 16.0);
        }
        x += 6.0 + width + 28.0;
    }
    let tabs = Rect::new(rect.x, top, (x - rect.x).min(rect.w), height);
    let mut checked_panel = Rect::default();
    panel_labels(app, ui, |item, pad, checked| {
        if checked {
            checked_panel = item;
        }
        label(item.x + pad, item.y + item.h * 0.5, item.w - 2.0 * pad);
    });
    (tabs, active, checked_panel)
}

fn list_ink(app: &WorkbenchApp, ui: &Ui<'_>, mut add: impl FnMut(f32, f32, f32, Rgba8, Rgba8)) {
    let c = &app.colors;
    let body = ui
        .font_system()
        .metrics(Font::ui(super::metrics::FONT_SIZE))
        .x_height;
    // activitybarPart.ts:53–82,119–142 and floatingPanels.css:337–374.
    if let Some(rail) = app.last_layout.activity_bar_rect {
        let compact = app.shell_metrics.mode == crate::ShellMode::ModernCompact;
        let (height, gap, icon) = if app.shell_metrics.activity_bar_compact {
            (28., 0., 16.)
        } else {
            (36., if compact { 4. } else { 8. }, 24.)
        };
        let x = rail.x + rail.w / 2.;
        let mut y = rail.y + if compact { 2. } else { 4. } + height / 2.;
        for id in app
            .view_containers
            .primary
            .iter()
            .filter(|id| id.show_in_activity_bar())
        {
            add(
                x,
                y,
                icon * body * 0.5,
                c.activity_bar_inactive_fg,
                c.activity_bar_bg,
            );
            // activityBar.css:249–267, including the compact badge.
            if *id == crate::view_containers::ViewContainerId::SourceControl
                && app.scm_view.uncommitted_badge_str().is_some()
            {
                let (top, diameter) = if app.shell_metrics.activity_bar_compact {
                    (13., 13.)
                } else {
                    (18., 16.)
                };
                let radius = diameter * 0.5;
                add(
                    x + height * 0.5 - 3. - radius,
                    y - height * 0.5 + top + radius,
                    std::f32::consts::PI * radius * radius,
                    c.button.background,
                    c.activity_bar_bg,
                );
            }
            y += height + gap;
        }
    }
    scm::sample(app, ui, body, &mut add);
    terminal::sample(app, ui, &mut add);
    explorer_ink(app, ui, add);
}

pub(crate) fn explorer_ink(app: &WorkbenchApp, ui: &Ui<'_>, mut add: impl FnMut(f32, f32, f32, Rgba8, Rgba8)) {
    let c = &app.colors;
    let body = ui.font_system().metrics(Font::ui(super::metrics::FONT_SIZE)).x_height;
    let panes = &app.explorer_panes;
    if app.side_bar_visible
        && app.activity_view == crate::ActivityView::Explorer
        && let Some(idx) = panes.visible_ordinal(crate::ExplorerPaneId::Folders, true, true)
        && let Some(index) = &app.workspace_index
        && panes.ux.compact_folders
        && !panes.ux.filter.open
    {
        let viewport = panes.stack.body_rects[idx];
        let row_h = crate::vsc_ui::EXPLORER_TREE_ROW_HEIGHT;
        let first = (panes.ux.scroll_y / row_h) as usize;
        for (i, row) in index.compact_tree_rows().iter().enumerate().skip(first) {
            let y = viewport.y + (i as f32 + 0.5) * row_h - panes.ux.scroll_y;
            if y >= viewport.bottom() {
                break;
            }
            // padding.css:42,71, abstractTree.ts:353,400 and tree.css:45–55.
            let inset = if app.shell_metrics.mode == crate::ShellMode::ModernCompact {
                2.0
            } else {
                4.0
            };
            let x = viewport.x + inset + (1.0 + f32::from(row.depth)) * 8.0;
            // listWidget.ts:980–985 and iconlabel.css:17–20.
            // explorerView.ts:713–717 moves the selection before opening the menu.
            let selected = ui
                .pointer()
                .filter(|&(x, y)| viewport.contains(x, y))
                .map_or(panes.ux.focused_node_id == Some(row.node_id), |(_, py)| {
                    (py - y).abs() < row_h * 0.5
                });
            if selected {
                sample_span(viewport.x + inset, viewport.right() - inset, |x, span| {
                    add(
                        x,
                        y,
                        span * row_h,
                        c.list_inactive_selection_bg,
                        c.side_bar_bg,
                    );
                });
            }
            if !row.is_dir {
                add(x + 8.0, y, 16.0 * body * 0.5, c.icon_fg, c.side_bar_bg);
            }
            // tree.css:45–55 reserves a twistie and 6px of whitespace before the label.
            let left = x + 16.0 + 6.0;
            let right = (left + super::text_width(ui, &row.name)).min(viewport.right());
            sample_span(left, right, |x, span| {
                add(x, y, span * body * 0.5, c.side_bar_fg, c.side_bar_bg);
            });
        }
    }
}

fn blur(grid: &[f32], w: usize, h: usize) -> Vec<f32> {
    const RADIUS: usize = (3.0 * SIGMA / STEP) as usize;
    let kernel = std::array::from_fn::<_, { RADIUS + 1 }, _>(|i| {
        (-0.5 * (i as f32 * STEP / SIGMA).powi(2)).exp()
    });
    let norm = 2.0 * kernel.iter().sum::<f32>() - kernel[0];
    let pass = |src: &[f32], width, height| {
        let mut dst = vec![0.0; src.len()];
        for (y, row) in src.chunks_exact(width).enumerate() {
            for x in 0..width {
                let mut sum = 0.0;
                for i in x.saturating_sub(RADIUS)..width.min(x + RADIUS + 1) {
                    sum += row[i] * kernel[x.abs_diff(i)];
                }
                dst[x * height + y] = sum / norm;
            }
        }
        dst
    };
    pass(&pass(grid, w, h), h, w)
}

pub(super) fn paint(ui: &mut Ui<'_>, menu: Rect) {
    BACKDROP.with_borrow(|snapshot| {
        let Some((rect, bitmap)) = snapshot else {
            return;
        };
        let overlap = menu.intersect(*rect);
        if overlap.w <= 0.0 || overlap.h <= 0.0 {
            return;
        }
        ui.container(
            Style::row()
                .absolute()
                .inset(STROKE_THICKNESS)
                .rounded(FLOATING_MENU_OUTER_RADIUS - STROKE_THICKNESS)
                .overflow_hidden(),
        )
        .children(|ui| {
            ui.container(
                Style::row()
                    .absolute()
                    .left(rect.x - menu.x - STROKE_THICKNESS)
                    .top(rect.y - menu.y - STROKE_THICKNESS),
            )
            .children(|ui| {
                ui.image(bitmap).size(rect.w, rect.h);
            });
        });
    });
}

#[cfg(test)]
mod tests;
