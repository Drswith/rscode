//! Skinless VS Code `1.151.1` dual-mode edge-flush overlay scroll area (`ADR-0008` Decision A,
//! `ADR-0009` Decision A).
//!
//! Sole whitelisted wrapper around `ui.scroll().scrollbar(Scrollbar::Never)` in `rscode-workbench`:
//! suppresses `cpui`'s built-in scrollbars completely and renders VS Code's `0px` edge-flush
//! overlay thumb differentiating `ShellMode`:
//! - `Classic`: `10px` square (`0px` corner radius) edge-flush thumb
//! - `Modern`: `6px` thin rounded (`3px` corner radius) edge-flush thumb
//! - Minimum thumb height `20px`
//! - 3-state `scrollbarSlider.{background, hoverBackground, activeBackground}` colors
//! - Thumb drag & track click page up/down
//! - `800ms` linear fade on leave or after the 500ms scroll timeout (scrollbars.css,
//!   strictly zero repaints when settled/idle)
//! - `3px` top `scrollbar.shadow` strip when `scroll_offset > 0`
//! - Zero steady-frame heap allocations (`ui.local_mut` with `Copy` state)

use std::time::Duration;

use cpui::{Color, Motion, Rect, Response, Scrollbar, Style, Ui};

use super::{SCROLLBAR_MODERN_WIDTH, SCROLLBAR_WIDTH, VscPalette};

thread_local! {
    static SAMPLE_POINT: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
    static SAMPLE_CLIP: std::cell::Cell<Option<Rect>> = const { std::cell::Cell::new(None) };
}

/// Return the scroll viewport containing the input point. Accessibility label
/// bounds alone include rows hidden under fixed headers and adjacent panes.
pub fn observe_scroll_viewport(point: (f32, f32), draw: impl FnOnce()) -> Option<Rect> {
    SAMPLE_POINT.set(Some(point));
    SAMPLE_CLIP.set(None);
    draw();
    SAMPLE_POINT.set(None);
    SAMPLE_CLIP.take()
}

/// Modern UI scrollbar thumb corner radius (`3px` pill end-caps on `6px` width).
pub const SCROLLBAR_MODERN_RADIUS: f32 = 3.0;
/// Minimum vertical scrollbar thumb height (`20px`).
pub const SCROLLBAR_MIN_THUMB_HEIGHT: f32 = 20.0;
/// Top scroll shadow strip height when scrolled (`3px`).
pub const SCROLLBAR_SHADOW_HEIGHT: f32 = 3.0;
/// Time a scroll outside the hovered viewport keeps the thumb visible (`500ms`).
pub const SCROLLBAR_HIDE_DELAY: Duration = Duration::from_millis(500);

/// Returns `(thumb_width, corner_radius)` for the active [`ShellMode`](crate::ShellMode).
///
/// - `Classic` (`modern_ui == false`): `(10.0, 0.0)` square edge-flush thumb
/// - `Modern` (`modern_ui == true`): `(6.0, 3.0)` thin rounded edge-flush thumb
#[inline]
#[must_use]
pub const fn scrollbar_geometry(modern_ui: bool) -> (f32, f32) {
    if modern_ui {
        (SCROLLBAR_MODERN_WIDTH, SCROLLBAR_MODERN_RADIUS)
    } else {
        (SCROLLBAR_WIDTH, 0.0)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct VscScrollBarState {
    initialized: bool,
    last_offset: f32,
    last_width: f32,
    active_until: Duration,
    pointer: Option<(f32, f32)>,
    mouse_over: bool,
    dragging: bool,
    grab_offset: f32,
}

impl VscScrollBarState {
    fn visibility(&mut self, now: Duration, scrolled: bool) -> (bool, Option<Duration>) {
        if self.mouse_over || self.dragging {
            self.active_until = Duration::ZERO;
            return (true, None);
        }
        if scrolled {
            self.active_until = now + SCROLLBAR_HIDE_DELAY;
        }
        let wait = self.active_until.checked_sub(now).filter(|d| !d.is_zero());
        (wait.is_some(), wait)
    }
}

#[test]
fn scrollbar_only_schedules_a_timeout_for_unheld_scrolls() {
    let mut state = VscScrollBarState::default();
    let now = Duration::from_secs(1);
    assert_eq!(state.visibility(now, false), (false, None));
    assert_eq!(
        state.visibility(now, true),
        (true, Some(SCROLLBAR_HIDE_DELAY))
    );
    assert_eq!(
        state.visibility(now + SCROLLBAR_HIDE_DELAY, false),
        (false, None)
    );
    state.mouse_over = true;
    assert_eq!(state.visibility(now, true), (true, None));
    state.mouse_over = false;
    state.dragging = true;
    assert_eq!(state.visibility(now, false), (true, None));
    state.dragging = false;
    assert_eq!(state.visibility(now, false), (false, None));
}

/// Computes the vertical thumb `(y, height)` relative to the viewport top for `metrics`.
/// Returns `None` when the content fits inside the viewport.
#[inline]
#[must_use]
pub fn compute_thumb_geometry(viewport_h: f32, extent_h: f32, offset: f32) -> Option<(f32, f32)> {
    if extent_h <= viewport_h + 0.5 || viewport_h <= 0.0 {
        return None;
    }
    let max_offset = (extent_h - viewport_h).max(1.0);
    // scrollbarState.ts:142–153 floors the slider and rounds its position.
    let thumb_h = (viewport_h * viewport_h / extent_h)
        .floor()
        .max(SCROLLBAR_MIN_THUMB_HEIGHT)
        .min(viewport_h);
    let max_travel = (viewport_h - thumb_h).max(0.0);
    let thumb_y = max_travel * (offset / max_offset).clamp(0.0, 1.0);
    Some((thumb_y.round(), thumb_h))
}

#[test]
fn thumb_floors_size_and_rounds_position() {
    assert_eq!(
        compute_thumb_geometry(100.0, 300.0, 100.0),
        Some((34.0, 33.0))
    );
}

/// Locked skinless VS Code scroll area backed by `ui.scroll().scrollbar(Scrollbar::Never)`.
pub struct VscScrollArea {
    fill: bool,
    w_fill: bool,
    h: Option<f32>,
    max_h: Option<f32>,
    settings_tree: Option<bool>,
    sticky_header: bool,
    resumed_opacity: Option<f32>,
    list_padding_bottom: f32,
    pad_x: f32,
    pad_y: f32,
    bg: Option<Color>,
}

impl Default for VscScrollArea {
    fn default() -> Self {
        Self::new()
    }
}

impl VscScrollArea {
    /// Creates a new vertical VS Code scroll area (defaults to non-filling unless `.fill()` or
    /// explicit sizing is requested).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            fill: false,
            w_fill: false,
            h: None,
            max_h: None,
            settings_tree: None,
            sticky_header: false,
            resumed_opacity: None,
            list_padding_bottom: 0.0,
            pad_x: 0.0,
            pad_y: 0.0,
            bg: None,
        }
    }

    /// Expands to fill the parent along both axes.
    #[must_use]
    pub const fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Expands horizontally to fill the parent width.
    #[must_use]
    pub const fn w_fill(mut self) -> Self {
        self.w_fill = true;
        self
    }

    /// Sets an explicit viewport height in logical pixels.
    #[must_use]
    pub const fn h(mut self, height: f32) -> Self {
        self.h = Some(height);
        self
    }

    /// Sets a maximum viewport height in logical pixels.
    #[must_use]
    pub const fn max_h(mut self, max_height: f32) -> Self {
        self.max_h = Some(max_height);
        self
    }

    /// Settings uses the workbench scrollbar width and can finish a fade after filtering.
    pub(crate) const fn settings_tree(mut self, filtered: bool) -> Self {
        self.settings_tree = Some(filtered);
        self
    }

    // listView.ts:927 uses getContentHeight, excluding the list element's CSS padding.
    pub(crate) const fn list_padding_bottom(mut self, padding: f32) -> Self {
        self.list_padding_bottom = padding;
        self
    }

    // A picker can reopen during the mouseleave transition while its list was unmounted.
    pub(crate) const fn resume_fade(mut self, opacity: Option<f32>) -> Self {
        self.resumed_opacity = opacity;
        self
    }

    /// tree.css:124 places the sticky header above the scroll shadow, below the thumb.
    pub(crate) const fn sticky_header(mut self, visible: bool) -> Self {
        self.sticky_header = visible;
        self
    }

    /// Sets horizontal inner content padding (keeping the overlay scrollbar flush to the edge).
    #[must_use]
    pub const fn px(mut self, px: f32) -> Self {
        self.pad_x = px;
        self
    }

    /// Sets vertical inner content padding (keeping the overlay scrollbar flush to the edge).
    #[must_use]
    pub const fn py(mut self, py: f32) -> Self {
        self.pad_y = py;
        self
    }

    /// Sets an optional background fill color on the scroll viewport.
    #[must_use]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    /// No-op compatibility marker: `VscScrollArea` always clips its viewport.
    #[must_use]
    pub const fn overflow_hidden(self) -> Self {
        self
    }

    /// Renders the scrollable content with a flat rectangular VS Code overlay scrollbar.
    pub fn children<R>(self, ui: &mut Ui<'_>, f: impl FnOnce(&mut Ui<'_>) -> R) -> R {
        let (out, _) = self.children_with_response(ui, f);
        out
    }

    /// Renders the scrollable content and returns `(closure_result, scroll_response)`.
    pub fn children_with_response<R>(
        self,
        ui: &mut Ui<'_>,
        f: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> (R, Response) {
        let mut outer_style = Style::stack().overflow_hidden();
        if self.fill {
            outer_style = outer_style.fill();
        } else if self.w_fill {
            outer_style = outer_style.w_fill();
        }
        if let Some(h) = self.h {
            outer_style = outer_style.h(h);
        }
        if let Some(mh) = self.max_h {
            outer_style = outer_style.max_h(mh);
        }
        if let Some(bg) = self.bg {
            outer_style = outer_style.bg(bg);
        }

        let mut inner_out: Option<(R, Response)> = None;
        let pal = VscPalette::current();
        let now = ui.elapsed();
        let ptr = ui.input().pointer;
        let pressed = ui.input().pressed;
        let down = ui.input().down;
        let cancel = ui.input().cancel;

        ui.container(outer_style).children(|ui| {
            let mut sc = ui.scroll().scrollbar(Scrollbar::Never);
            if self.fill {
                sc = sc.fill();
            } else {
                sc = sc.w_fill();
                if let Some(h) = self.h {
                    sc = sc.h(h);
                }
                if let Some(mh) = self.max_h {
                    sc = sc.max_h(mh);
                }
            }
            if self.pad_x > 0.0 {
                sc = sc.px(self.pad_x);
            }
            if self.pad_y > 0.0 {
                sc = sc.py(self.pad_y);
            }
            let (res, scroll_resp) = sc.children_with_response(f);
            let metrics = ui.scroll_metrics(&scroll_resp).unwrap_or_default();
            let rect = scroll_resp.rect();
            if SAMPLE_POINT.get().is_some_and(|(x, y)| rect.contains(x, y))
                && SAMPLE_CLIP.get().is_none()
            {
                SAMPLE_CLIP.set(Some(rect));
            }
            let viewport_h = if rect.h > 0.0 {
                rect.h
            } else {
                metrics.viewport
            };
            // modernUI.contribution.ts and roundedCorners.css
            let (bar_w, bar_radius) = if self.settings_tree.is_some() && pal.modern_ui {
                (8.0, super::CORNER_RADIUS_SMALL)
            } else {
                scrollbar_geometry(pal.modern_ui)
            };
            let viewport_h = (viewport_h - self.list_padding_bottom).max(0.0);
            let track_x = (rect.x + rect.w - bar_w).max(rect.x);
            let track_rect =
                super::hit::visible_bounds(Rect::new(track_x, rect.y, bar_w, viewport_h), rect);
            let thumb_geom = compute_thumb_geometry(
                viewport_h,
                metrics.extent - self.list_padding_bottom,
                metrics.offset,
            );

            let (show_thumb, thumb_color, next_offset, remaining) =
                ui.local_mut(scroll_resp.id(), VscScrollBarState::default, |state| {
                    // scrollable.ts:143 and scrollableElement.ts:603 also reveal on sash resize.
                    let scroll_changed = state.initialized
                        && ((metrics.offset - state.last_offset).abs() > 0.25
                            || (state.last_width > 0.0 && rect.w != state.last_width));
                    state.last_width = rect.w;
                    state.initialized = true;
                    state.last_offset = metrics.offset;

                    // scrollableElement.ts listens for mouseover, not a stationary pointer
                    // under a newly opened list.
                    let inside = ptr.is_some_and(|(x, y)| super::pixel_bounds(rect).contains(x, y));
                    state.mouse_over = inside
                        && (self.settings_tree.is_some() || self.resumed_opacity.is_none())
                        && (state.mouse_over || state.pointer != ptr || pressed);
                    state.pointer = ptr;
                    let Some((thumb_y, thumb_h)) = thumb_geom else {
                        state.dragging = false;
                        state.active_until = Duration::ZERO;
                        return (false, pal.scrollbar_bg, None, None);
                    };

                    let thumb_rect = super::hit::visible_bounds(
                        Rect::new(track_x, rect.y + thumb_y, bar_w, thumb_h),
                        track_rect,
                    );
                    let bar_hovered = ptr.is_some_and(|(px, py)| track_rect.contains(px, py));
                    let thumb_hovered = ptr.is_some_and(|(px, py)| thumb_rect.contains(px, py));
                    let mut requested_offset: Option<f32> = None;

                    if pressed && bar_hovered {
                        if let Some((_, py)) = ptr {
                            if thumb_hovered {
                                state.dragging = true;
                                state.grab_offset = py - thumb_rect.y;
                            } else {
                                let max_off = metrics.max_offset();
                                let page = (viewport_h * 0.85).max(20.0);
                                let target = if py < thumb_rect.y {
                                    (metrics.offset - page).max(0.0)
                                } else {
                                    (metrics.offset + page).min(max_off)
                                };
                                requested_offset = Some(target);
                            }
                        }
                    } else if state.dragging {
                        if !down || cancel {
                            state.dragging = false;
                        } else if let Some((_, py)) = ptr {
                            let max_travel = (viewport_h - thumb_h).max(1.0);
                            let t =
                                ((py - state.grab_offset - rect.y) / max_travel).clamp(0.0, 1.0);
                            requested_offset = Some(t * metrics.max_offset());
                        }
                    }

                    let (visible, wait) =
                        state.visibility(now, scroll_changed || requested_offset.is_some());
                    let color = if state.dragging {
                        pal.scrollbar_active_bg
                    } else if thumb_hovered || bar_hovered {
                        pal.scrollbar_hover_bg
                    } else {
                        pal.scrollbar_bg
                    };

                    (visible, color, requested_offset, wait)
                });

            if let Some(off) = next_offset {
                ui.set_scroll_offset(&scroll_resp, off);
            }

            if let Some(wait) = remaining {
                ui.request_repaint_after(wait);
            }

            // 3px top scrollbar.shadow strip whenever scrolled below the top edge.
            if !self.sticky_header && metrics.offset > 0.5 {
                scroll_shadow(ui, 0.0, 0.0, pal.scrollbar_shadow);
            }

            // scrollbars.css .visible and .invisible.fade respect reduced motion.
            let opacity = ui.animate_with(
                ("scrollbar", scroll_resp.id()),
                f32::from(show_thumb),
                Motion::new(if show_thumb { 0.1 } else { 0.8 }).linear(),
            );
            let opacity = if let Some(remaining) = self.resumed_opacity.filter(|_| !show_thumb) {
                let holding = self.settings_tree.is_some() && remaining == 1.0;
                if !holding
                    && remaining > 0.0
                    && (thumb_geom.is_some() || self.settings_tree == Some(true))
                {
                    ui.request_repaint();
                }
                remaining
            } else {
                opacity
            };
            // scrollbarState.ts returns the entire track when the filtered content fits.
            let filtered =
                self.settings_tree == Some(true) && viewport_h > 0.0 && thumb_geom.is_none();
            if opacity > 0.0 && (thumb_geom.is_some() || filtered) {
                let thumb_color = thumb_color.alpha(thumb_color.a * opacity);
                let (thumb_y, thumb_h) = thumb_geom.unwrap_or((0.0, viewport_h));
                ui.container(
                    Style::column()
                        .absolute()
                        .right(0.0)
                        .top(0.0)
                        .bottom(0.0)
                        .w(bar_w)
                        .rounded(0.0),
                )
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .top(thumb_y)
                            .w(bar_w)
                            .h(thumb_h)
                            .rounded(bar_radius)
                            .bg(thumb_color),
                    )
                    .children(|_| {});
                });
            }

            inner_out = Some((res, scroll_resp));
        });

        inner_out.expect("scroll area closure executed once")
    }
}

// scrollbars.css:42–46 clips the 6px inset shadow to 3px, inset 3px on the left.
pub(crate) fn scroll_shadow(ui: &mut Ui<'_>, top: f32, inset: f32, shadow: Color) {
    let weights = std::array::from_fn::<_, 9, _>(|i| (-0.5 * ((i + 1) as f32 / 3.0).powi(2)).exp());
    let mut tail = weights.iter().sum::<f32>();
    let norm = 1.0 + tail * 2.0;
    for (i, weight) in weights.into_iter().take(3).enumerate() {
        ui.container(
            Style::row()
                .absolute()
                .left(3.0 + inset)
                .right(inset)
                .top(top + i as f32)
                .h(1)
                .bg(shadow.alpha(shadow.a * tail / norm)),
        );
        tail -= weight;
    }
}
