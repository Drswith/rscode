//! Pure mathematical 4-order sequential rectangle slicing engine (`DRS-318`, `ADR-0004` Decision D).
//!
//! Zero heap allocations, zero UI side effects, mathematically disjoint visible rects.

use cpui::Rect;

use super::types::{
    ACTIVITY_BAR_ROW_HEIGHT, ActivityBarLocation, CENTERED_EDITOR_MAX_WIDTH,
    DEFAULT_AUXILIARY_BAR_WIDTH, DEFAULT_PANEL_WIDTH, LayoutConfig, MAX_PANEL_HEIGHT,
    MAX_PANEL_WIDTH, MAX_SIDE_BAR_WIDTH, MIN_EDITOR_HEIGHT, MIN_EDITOR_WIDTH, MIN_PANEL_HEIGHT,
    MIN_PANEL_WIDTH, MIN_SIDE_BAR_WIDTH, PanelAlignment, PanelLocation, SashSlot,
    SideBarLocation, TITLE_BAR_HEIGHT, WorkbenchRects,
};
use crate::sash::{DEFAULT_PANEL_HEIGHT, DEFAULT_SIDE_BAR_WIDTH, SashAxis, SashId};
use crate::shell_metrics::ShellMetrics;

// layoutService.ts:80-103: only the gap between cards follows panels.spacing.
pub(super) fn outer_gutter(metrics: ShellMetrics) -> f32 {
    if metrics.is_floating_cards() { crate::DEFAULT_CARD_SPACING } else { 0.0 }
}

/// Computes all exact non-overlapping zone rectangles, centered gutters, gap spacers,
/// and interactive `SashSlot` descriptors for a frame.
#[must_use]
pub fn compute_workbench_rects(
    bounds: Rect,
    config: LayoutConfig,
    metrics: ShellMetrics,
) -> WorkbenchRects {
    let safe_bounds = Rect::new(bounds.x, bounds.y, bounds.w.max(0.0), bounds.h.max(0.0));
    let is_modern = metrics.is_modern() && !config.zen_mode;
    let gap = if is_modern { metrics.spacing.max(0.0) } else { 0.0 };
    let outer_pad = if config.zen_mode { 0.0 } else { outer_gutter(metrics) };

    let mut out = WorkbenchRects {
        bounds: safe_bounds,
        title_bar_rect: None,
        status_bar_rect: None,
        activity_bar_rect: None,
        primary_outer_rect: None,
        side_bar_rect: None,
        secondary_side_bar_rect: None,
        panel_rect: None,
        editor_rect: safe_bounds,
        editor_content_rect: safe_bounds,
        centered_gutter_left: None,
        centered_gutter_right: None,
        primary_sash: None,
        auxiliary_sash: None,
        panel_sash: None,
        gap_rects: [None; 8],
        gap_count: 0,
        gap,
    };

    let mut rem = safe_bounds;

    if !config.zen_mode && rem.h > 0.0 {
        let (bar, rest) = slice_top(rem, TITLE_BAR_HEIGHT.min(rem.h));
        out.title_bar_rect = Some(bar);
        rem = rest;
    }
    if !config.zen_mode && config.status_bar_visible && rem.h > 0.0 {
        let (bar, rest) = slice_bottom(rem, metrics.status_bar_height().min(rem.h));
        out.status_bar_rect = Some(bar);
        rem = rest;
        if outer_pad > 0.0 && rem.h > outer_pad {
            let (pad_b, rest_b) = slice_bottom(rem, outer_pad);
            out.push_gap(pad_b);
            rem = rest_b;
        }
    }

    let use_outer_ab =
        !config.zen_mode && matches!(config.activity_bar_location, ActivityBarLocation::Default);
    if use_outer_ab {
        let ab_w = metrics.activity_bar_width().min(rem.w);
        match config.side_bar_location {
            SideBarLocation::Left => {
                if outer_pad > 0.0 && rem.w > outer_pad {
                    let (pad_l, rest_l) = slice_left(rem, outer_pad);
                    out.push_gap(pad_l);
                    rem = rest_l;
                }
                let (ab, rest) = slice_left(rem, ab_w);
                out.activity_bar_rect = Some(ab);
                rem = rest;
                if outer_pad > 0.0 && rem.w > outer_pad {
                    let (pad, rest2) = slice_right(rem, outer_pad);
                    out.push_gap(pad);
                    rem = rest2;
                }
            }
            SideBarLocation::Right => {
                if outer_pad > 0.0 && rem.w > outer_pad {
                    let (pad_r, rest_r) = slice_right(rem, outer_pad);
                    out.push_gap(pad_r);
                    rem = rest_r;
                }
                let (ab, rest) = slice_right(rem, ab_w);
                out.activity_bar_rect = Some(ab);
                rem = rest;
                if outer_pad > 0.0 && rem.w > outer_pad {
                    let (pad, rest2) = slice_left(rem, outer_pad);
                    out.push_gap(pad);
                    rem = rest2;
                }
            }
        }
    } else if outer_pad > 0.0 && rem.w > outer_pad * 2.0 {
        let (pad_l, rest1) = slice_left(rem, outer_pad);
        let (pad_r, rest2) = slice_right(rest1, outer_pad);
        out.push_gap(pad_l);
        out.push_gap(pad_r);
        rem = rest2;
    }

    let has_primary = config.side_bar_visible && !config.zen_mode;
    let has_aux = config.auxiliary_bar_visible && !config.zen_mode;
    let has_panel = config.panel_visible && !config.zen_mode;

    let raw_primary_w = if has_primary {
        config.side_bar_width.clamp(MIN_SIDE_BAR_WIDTH, MAX_SIDE_BAR_WIDTH)
    } else {
        0.0
    };
    let raw_aux_w = if has_aux {
        let width = config.auxiliary_bar_width.clamp(MIN_SIDE_BAR_WIDTH, MAX_SIDE_BAR_WIDTH);
        // layoutService.ts: the rightmost card owns its leading gap and outer gutter.
        // On the left the outer pad was sliced above and the editor owns the gap.
        match config.side_bar_location {
            SideBarLocation::Left => (width - gap - outer_pad).max(0.0),
            SideBarLocation::Right => width,
        }
    } else {
        0.0
    };

    let (left_is_primary, raw_left_w, raw_right_w) = match config.side_bar_location {
        SideBarLocation::Left => (true, raw_primary_w, raw_aux_w),
        SideBarLocation::Right => (false, raw_aux_w, raw_primary_w),
    };
    let has_left = raw_left_w > 0.0;
    let has_right = raw_right_w > 0.0;

    let horiz_gaps = (if has_left { gap } else { 0.0 })
        + (if has_right { gap } else { 0.0 })
        + (if has_panel && !config.panel_location.is_horizontal() {
            gap
        } else {
            0.0
        });
    let panel_raw_w = if has_panel && !config.panel_location.is_horizontal() {
        config.panel_width.clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH)
    } else {
        0.0
    };
    let available_for_sides = (rem.w - MIN_EDITOR_WIDTH - horiz_gaps).max(0.0);
    let (left_w, right_w, side_panel_w) =
        budget_three(raw_left_w, raw_right_w, panel_raw_w, available_for_sides);

    let vert_gap = if has_panel && config.panel_location.is_horizontal() && !config.panel_height.is_infinite() {
        gap
    } else {
        0.0
    };
    let panel_h = if has_panel && config.panel_location.is_horizontal() {
        if config.panel_height.is_infinite() {
            rem.h.max(0.0)
        } else {
            config
                .panel_height
                .clamp(MIN_PANEL_HEIGHT, MAX_PANEL_HEIGHT)
                .min((rem.h - MIN_EDITOR_HEIGHT - vert_gap).max(0.0))
        }
    } else {
        0.0
    };

    let mut left_bar_rect: Option<Rect> = None;
    let mut right_bar_rect: Option<Rect> = None;

    if has_panel && config.panel_location.is_horizontal() {
        let is_top = matches!(config.panel_location, PanelLocation::Top);
        match config.panel_alignment {
            PanelAlignment::Center => {
                if has_left {
                    left_bar_rect = Some(out.slice_bar(&mut rem, left_w, gap, true, left_is_primary));
                }
                if has_right {
                    right_bar_rect = Some(out.slice_bar(&mut rem, right_w, gap, false, left_is_primary));
                }
                out.editor_rect = out.slice_panel_h(rem, panel_h, gap, is_top, config.panel_location);
            }
            PanelAlignment::Justify => {
                rem = out.slice_panel_h(rem, panel_h, gap, is_top, config.panel_location);
                if has_left {
                    left_bar_rect = Some(out.slice_bar(&mut rem, left_w, gap, true, left_is_primary));
                }
                if has_right {
                    right_bar_rect = Some(out.slice_bar(&mut rem, right_w, gap, false, left_is_primary));
                }
                out.editor_rect = rem;
            }
            PanelAlignment::Left => {
                if has_right {
                    right_bar_rect = Some(out.slice_bar(&mut rem, right_w, gap, false, left_is_primary));
                }
                rem = out.slice_panel_h(rem, panel_h, gap, is_top, config.panel_location);
                if has_left {
                    left_bar_rect = Some(out.slice_bar(&mut rem, left_w, gap, true, left_is_primary));
                }
                out.editor_rect = rem;
            }
            PanelAlignment::Right => {
                if has_left {
                    left_bar_rect = Some(out.slice_bar(&mut rem, left_w, gap, true, left_is_primary));
                }
                rem = out.slice_panel_h(rem, panel_h, gap, is_top, config.panel_location);
                if has_right {
                    right_bar_rect = Some(out.slice_bar(&mut rem, right_w, gap, false, left_is_primary));
                }
                out.editor_rect = rem;
            }
        }
    } else {
        if has_left {
            left_bar_rect = Some(out.slice_bar(&mut rem, left_w, gap, true, left_is_primary));
        }
        if has_right {
            right_bar_rect = Some(out.slice_bar(&mut rem, right_w, gap, false, left_is_primary));
        }
        if has_panel {
            let (panel, pg, editor) = match config.panel_location {
                PanelLocation::Left => slice_left_with_gap(rem, side_panel_w, gap),
                _ => slice_right_with_gap(rem, side_panel_w, gap),
            };
            out.panel_rect = Some(panel);
            if let Some(gr) = pg {
                out.push_gap(gr);
            }
            out.panel_sash = Some(make_panel_sash(&panel, gr_size(pg), config.panel_location));
            out.editor_rect = editor;
        } else {
            out.editor_rect = rem;
        }
    }

    if left_is_primary {
        out.primary_outer_rect = left_bar_rect;
        out.secondary_side_bar_rect = right_bar_rect;
    } else {
        out.primary_outer_rect = right_bar_rect;
        out.secondary_side_bar_rect = left_bar_rect;
    }

    if let Some(primary) = out.primary_outer_rect {
        match config.activity_bar_location {
            ActivityBarLocation::Top if !config.zen_mode => {
                let (ab, sb) = slice_top(primary, ACTIVITY_BAR_ROW_HEIGHT.min(primary.h));
                out.activity_bar_rect = Some(ab);
                out.side_bar_rect = Some(sb);
            }
            ActivityBarLocation::Bottom if !config.zen_mode => {
                let (ab, sb) = slice_bottom(primary, ACTIVITY_BAR_ROW_HEIGHT.min(primary.h));
                out.activity_bar_rect = Some(ab);
                out.side_bar_rect = Some(sb);
            }
            _ => {
                out.side_bar_rect = Some(primary);
            }
        }
    }

    if config.centered_layout && out.editor_rect.w > CENTERED_EDITOR_MAX_WIDTH {
        let er = out.editor_rect;
        let gutter = (er.w - CENTERED_EDITOR_MAX_WIDTH) * 0.5;
        out.centered_gutter_left = Some(Rect::new(er.x, er.y, gutter, er.h));
        out.editor_content_rect = Rect::new(er.x + gutter, er.y, CENTERED_EDITOR_MAX_WIDTH, er.h);
        out.centered_gutter_right = Some(Rect::new(
            er.x + gutter + CENTERED_EDITOR_MAX_WIDTH,
            er.y,
            gutter,
            er.h,
        ));
    } else {
        out.editor_content_rect = out.editor_rect;
    }

    out
}

impl WorkbenchRects {
    // layoutService.ts:206-264, floatingPanels.css:198. With the editor hidden,
    // the last visible side bar owns the outer gutter inside its grid slot.
    pub(super) fn primary_card_rect(&self) -> Option<Rect> {
        let mut card = self.primary_outer_rect?;
        if self.editor_rect.h == 0.0 && self.secondary_side_bar_rect.is_none()
            && let Some(panel) = self.panel_rect
        {
            let gutter = self.gap.min(card.w);
            if panel.x < card.x {
                card.x += gutter;
            }
            card.w -= gutter;
        }
        Some(card)
    }

    fn slice_bar(
        &mut self,
        rem: &mut Rect,
        width: f32,
        gap: f32,
        is_left_bar: bool,
        left_is_primary: bool,
    ) -> Rect {
        let (bar, g, rest) = if is_left_bar {
            slice_left_with_gap(*rem, width, gap)
        } else {
            slice_right_with_gap(*rem, width, gap)
        };
        *rem = rest;
        if let Some(gr) = g {
            self.push_gap(gr);
        }
        let gsz = gr_size(g);
        let is_primary = is_left_bar == left_is_primary;
        let slot = SashSlot {
            id: if is_primary {
                SashId::SideBar
            } else {
                SashId::AuxiliaryBar
            },
            axis: SashAxis::Vertical,
            x: if is_left_bar { bar.x + bar.w } else { bar.x - gsz },
            y: bar.y,
            length: bar.h,
            gap: gsz,
            invert: !is_left_bar,
            min: MIN_SIDE_BAR_WIDTH,
            max: MAX_SIDE_BAR_WIDTH,
            default_size: if is_primary {
                DEFAULT_SIDE_BAR_WIDTH
            } else {
                DEFAULT_AUXILIARY_BAR_WIDTH
            },
        };
        if is_primary {
            self.primary_sash = Some(slot);
        } else {
            self.auxiliary_sash = Some(slot);
        }
        bar
    }

    fn slice_panel_h(
        &mut self,
        rem: Rect,
        panel_h: f32,
        gap: f32,
        is_top: bool,
        loc: PanelLocation,
    ) -> Rect {
        let (panel, g, rest) = slice_horizontal_panel(rem, panel_h, gap, is_top);
        self.panel_rect = Some(panel);
        if let Some(gr) = g {
            self.push_gap(gr);
        }
        // splitview.ts:1444, sash.css:45-48: no resize target when the editor is hidden.
        self.panel_sash = (rest.h > 0.0).then(|| make_panel_sash(&panel, gr_size(g), loc));
        rest
    }
}

fn make_panel_sash(panel: &Rect, gap: f32, loc: PanelLocation) -> SashSlot {
    match loc {
        PanelLocation::Bottom => SashSlot {
            id: SashId::Panel,
            axis: SashAxis::Horizontal,
            x: panel.x,
            y: panel.y - gap,
            length: panel.w,
            gap,
            invert: true,
            min: MIN_PANEL_HEIGHT,
            max: MAX_PANEL_HEIGHT,
            default_size: DEFAULT_PANEL_HEIGHT,
        },
        PanelLocation::Top => SashSlot {
            id: SashId::Panel,
            axis: SashAxis::Horizontal,
            x: panel.x,
            y: panel.y + panel.h,
            length: panel.w,
            gap,
            invert: false,
            min: MIN_PANEL_HEIGHT,
            max: MAX_PANEL_HEIGHT,
            default_size: DEFAULT_PANEL_HEIGHT,
        },
        PanelLocation::Left => SashSlot {
            id: SashId::Panel,
            axis: SashAxis::Vertical,
            x: panel.x + panel.w,
            y: panel.y,
            length: panel.h,
            gap,
            invert: false,
            min: MIN_PANEL_WIDTH,
            max: MAX_PANEL_WIDTH,
            default_size: DEFAULT_PANEL_WIDTH,
        },
        PanelLocation::Right => SashSlot {
            id: SashId::Panel,
            axis: SashAxis::Vertical,
            x: panel.x - gap,
            y: panel.y,
            length: panel.h,
            gap,
            invert: true,
            min: MIN_PANEL_WIDTH,
            max: MAX_PANEL_WIDTH,
            default_size: DEFAULT_PANEL_WIDTH,
        },
    }
}

/// Clamps an overlay of size `(w, h)` strictly inside `viewport` with optional `margin`.
#[must_use]
pub fn clamp_overlay_to_viewport(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    viewport: Rect,
    margin: f32,
) -> (f32, f32) {
    let min_x = viewport.x + margin;
    let min_y = viewport.y + margin;
    let max_x = (viewport.x + viewport.w - w - margin).max(min_x);
    let max_y = (viewport.y + viewport.h - h - margin).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Positions a caret-following overlay (`Completion`, `Hover`, `CodeAction`, `Rename`)
/// flipping above/below the caret when needed and clamping strictly inside `viewport`.
#[must_use]
pub fn anchor_overlay_near_caret(
    caret_pos: (f32, f32),
    line_h: f32,
    overlay_size: (f32, f32),
    prefer_above: bool,
    viewport: Rect,
    gap: f32,
) -> (f32, f32) {
    let (w, h) = overlay_size;
    let max_x = (viewport.x + viewport.w - w).max(viewport.x);
    let x = caret_pos.0.clamp(viewport.x, max_x);

    let above_y = caret_pos.1 - h - gap;
    let below_y = caret_pos.1 + line_h + gap;
    let bottom_limit = viewport.y + viewport.h;

    let y = if prefer_above {
        if above_y >= viewport.y { above_y } else { below_y }
    } else if below_y + h <= bottom_limit || above_y < viewport.y {
        below_y
    } else {
        above_y
    };

    let max_y = (bottom_limit - h).max(viewport.y);
    (x, y.clamp(viewport.y, max_y))
}

fn slice_left(rect: Rect, w: f32) -> (Rect, Rect) {
    let sw = w.clamp(0.0, rect.w);
    (
        Rect::new(rect.x, rect.y, sw, rect.h),
        Rect::new(rect.x + sw, rect.y, rect.w - sw, rect.h),
    )
}

fn slice_right(rect: Rect, w: f32) -> (Rect, Rect) {
    let sw = w.clamp(0.0, rect.w);
    let rem_w = rect.w - sw;
    (
        Rect::new(rect.x + rem_w, rect.y, sw, rect.h),
        Rect::new(rect.x, rect.y, rem_w, rect.h),
    )
}

fn slice_top(rect: Rect, h: f32) -> (Rect, Rect) {
    let sh = h.clamp(0.0, rect.h);
    (
        Rect::new(rect.x, rect.y, rect.w, sh),
        Rect::new(rect.x, rect.y + sh, rect.w, rect.h - sh),
    )
}

fn slice_bottom(rect: Rect, h: f32) -> (Rect, Rect) {
    let sh = h.clamp(0.0, rect.h);
    let rem_h = rect.h - sh;
    (
        Rect::new(rect.x, rect.y + rem_h, rect.w, sh),
        Rect::new(rect.x, rect.y, rect.w, rem_h),
    )
}

fn slice_left_with_gap(rect: Rect, w: f32, gap: f32) -> (Rect, Option<Rect>, Rect) {
    let (sliced, after_bar) = slice_left(rect, w);
    let g = gap.min(after_bar.w);
    if g > 0.0 {
        let (gap_rect, rest) = slice_left(after_bar, g);
        (sliced, Some(gap_rect), rest)
    } else {
        (sliced, None, after_bar)
    }
}

fn slice_right_with_gap(rect: Rect, w: f32, gap: f32) -> (Rect, Option<Rect>, Rect) {
    let (sliced, before_bar) = slice_right(rect, w);
    let g = gap.min(before_bar.w);
    if g > 0.0 {
        let (gap_rect, rest) = slice_right(before_bar, g);
        (sliced, Some(gap_rect), rest)
    } else {
        (sliced, None, before_bar)
    }
}

fn slice_horizontal_panel(rect: Rect, h: f32, gap: f32, is_top: bool) -> (Rect, Option<Rect>, Rect) {
    if is_top {
        let (panel, after) = slice_top(rect, h);
        let g = gap.min(after.h);
        if g > 0.0 {
            let (gap_rect, rest) = slice_top(after, g);
            (panel, Some(gap_rect), rest)
        } else {
            (panel, None, after)
        }
    } else {
        let (panel, before) = slice_bottom(rect, h);
        let g = gap.min(before.h);
        if g > 0.0 {
            let (gap_rect, rest) = slice_bottom(before, g);
            (panel, Some(gap_rect), rest)
        } else {
            (panel, None, before)
        }
    }
}

fn gr_size(g: Option<Rect>) -> f32 {
    g.map_or(0.0, |r| r.w.min(r.h))
}

fn budget_three(a: f32, b: f32, c: f32, available: f32) -> (f32, f32, f32) {
    let sum = a + b + c;
    if sum <= available || sum <= f32::EPSILON {
        return (a, b, c);
    }
    let scale = (available / sum).clamp(0.0, 1.0);
    (a * scale, b * scale, c * scale)
}

#[cfg(test)]
mod tests {
    use super::{LayoutConfig, Rect, ShellMetrics, compute_workbench_rects};

    #[test]
    fn maximized_panel_changes_card_gutter_without_moving_sash() {
        let bounds = Rect::new(0.0, 0.0, 1280.0, 800.0);
        let metrics = ShellMetrics::modern_default();
        let config = LayoutConfig { panel_visible: true, ..LayoutConfig::default() };
        let normal = compute_workbench_rects(bounds, config, metrics);
        let maximized = compute_workbench_rects(bounds, LayoutConfig {
            panel_height: f32::INFINITY, ..config
        }, metrics);
        let adjacent = compute_workbench_rects(bounds, LayoutConfig {
            auxiliary_bar_visible: true, panel_height: f32::INFINITY, ..config
        }, metrics);
        assert_eq!(adjacent.primary_outer_rect, maximized.primary_outer_rect);
        assert_eq!(adjacent.primary_card_rect(), normal.primary_card_rect());
        assert_eq!(normal.primary_sash, maximized.primary_sash);
        assert!(normal.panel_sash.is_some() && maximized.panel_sash.is_none());
        assert_eq!(normal.primary_card_rect().unwrap().w - metrics.spacing,
                   maximized.primary_card_rect().unwrap().w);
    }

    #[test]
    fn right_auxiliary_grid_width_includes_floating_margins() {
        let config = LayoutConfig { auxiliary_bar_visible: true, ..LayoutConfig::default() };
        let bounds = Rect::new(0.0, 0.0, 1280.0, 800.0);
        for metrics in [ShellMetrics::modern_default(), ShellMetrics::modern_compact()] {
            let layout = compute_workbench_rects(bounds, config, metrics);
            assert_eq!(layout.editor_rect.x + layout.editor_rect.w, bounds.w - config.auxiliary_bar_width);
        }
    }
}
