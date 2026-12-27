//! Skinless VS Code `1.151.1` compact directional hover tooltip primitive (`ADR-0008` Decision A,
//! `ADR-0009` Decision A).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/platform/hover/browser/hover.css` (`.with-pointer` `3px` radius,
//!   `.compact` `12px` font / `19px` line-height / `2px 8px` padding -> `25px` outer height)
//! - `$VSCODE_SRC/src/vs/base/browser/ui/hover/hoverWidget.css`
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css:12` (`92%`
//!   alpha `editorHoverWidget.background` in Modern UI)
//!
//! Renders `editorHoverWidget.background` + `1px` `editorHoverWidget.border` + `4px` (Modern) /
//! `3px` (Classic) corner radius + `5px` directional caret triangle pointing toward the anchor +
//! inline parenthesized plain text `Label (⌘B)` (zero 3D keycap badges, zero `8px` pill), backed
//! by a deterministic zero-steady-alloc hover controller using `ui.elapsed()`:
//! - `100ms` initial hover delay (`request_repaint_after` only while pending)
//! - `500ms` warm neighbor instant handoff (`0ms` switch, zero perpetual repaints when idle)
//! - `Alt` modifier locks the currently visible tooltip open until `Escape` or click

use super::kbd::StackBuf;
use std::cell::Cell;
use std::fmt::{Display, Write};
use std::time::Duration;

use cpui::{Color, Id, Key, Place, Rect, Response, Side, Ui};

use super::{STROKE_THICKNESS, VscPalette};

/// Cold initial hover delay before showing a tooltip (`100ms`).
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(100);
/// Warm neighbor handoff window after a tooltip was shown (`500ms`).
pub const TOOLTIP_WARM_WINDOW: Duration = Duration::from_millis(500);
/// Directional pointer caret height pointing toward the anchor element (`3px` protrusion
/// matching `hover.css`: `6px` rotated square at `left/top/right/bottom: -3px`).
pub const TOOLTIP_CARET_SIZE: f32 = 3.0;
/// Classic hover tooltip corner radius (`3px`, matching `ref-dom-boxes.json`).
const TOOLTIP_RADIUS_CLASSIC: f32 = 3.0;

#[derive(Clone, Copy, Debug, Default)]
struct HoverTooltipState {
    pending_id: Option<Id>,
    pending_since: Option<Duration>,
    active_id: Option<Id>,
    last_active_at: Option<Duration>,
    hidden_id: Option<Id>,
    alt_locked: bool,
}

thread_local! {
    static TOOLTIP_STATE: Cell<HoverTooltipState> = Cell::new(HoverTooltipState::default());
}

/// Resets the global warm hover tooltip controller (for deterministic tests).
pub fn reset_hover_tooltip_state() {
    TOOLTIP_STATE.with(|s| s.set(HoverTooltipState::default()));
}

/// Returns the `Id` of the currently active/visible tooltip, if any.
#[must_use]
pub fn active_tooltip_id() -> Option<Id> {
    TOOLTIP_STATE.with(|s| s.get().active_id)
}

/// Returns `true` when the currently visible tooltip is locked open via `Alt`.
#[must_use]
pub fn is_tooltip_alt_locked() -> bool {
    TOOLTIP_STATE.with(|s| s.get().alt_locked)
}

/// Locked skinless VS Code hover tooltip card.
pub struct VscHoverTooltip;

impl VscHoverTooltip {
    /// Outer corner radius (`3px` with caret pointer per `$VSCODE_SRC/src/vs/platform/hover/browser/hover.css` & `ref-dom-boxes.json`).
    #[must_use]
    pub const fn corner_radius(_modern_ui: bool) -> f32 {
        TOOLTIP_RADIUS_CLASSIC
    }

    /// Evaluates the deterministic `100ms`/`500ms`/`Alt`-lock state machine for `anchor`.
    /// Returns `true` when the tooltip should render this frame.
    fn should_show(ui: &mut Ui<'_>, anchor: &Response, resource_delay: Option<Duration>) -> bool {
        let delay = resource_delay.unwrap_or(TOOLTIP_DELAY);
        let now = ui.elapsed();
        let id = anchor.id();
        let hovered = anchor.hovered();
        let clicked = anchor.clicked();
        let pressed = ui.input().pressed;
        let escaped = ui.input().keys.contains(&Key::Escape);
        let alt_held = ui.input().shortcuts.iter().any(|s| s.mods.alt);

        let mut repaint_after: Option<Duration> = None;
        let show = TOOLTIP_STATE.with(|cell| {
            let mut st = cell.get();

            if st.hidden_id == Some(id) && !hovered {
                st.hidden_id = None;
            }
            // A click may arrive before the first hover timer is armed.
            if clicked {
                st.hidden_id = Some(id);
            }
            if escaped || clicked {
                if st.active_id == Some(id) || st.pending_id == Some(id) {
                    st.active_id = None;
                    st.pending_id = None;
                    st.pending_since = None;
                    st.alt_locked = false;
                    st.hidden_id = Some(id);
                }
                cell.set(st);
                return false;
            }
            if pressed && st.alt_locked && st.active_id == Some(id) {
                st.alt_locked = false;
                st.active_id = None;
                cell.set(st);
                return false;
            }

            // If another tooltip is locked open via Alt, keep it locked until Escape or click.
            if st.alt_locked && st.active_id != Some(id) {
                cell.set(st);
                return false;
            }

            if st.hidden_id == Some(id) {
                cell.set(st);
                return false;
            }

            if hovered && !ui.input().down {
                if st.active_id == Some(id) {
                    st.last_active_at = Some(now);
                    if alt_held {
                        st.alt_locked = true;
                    }
                    cell.set(st);
                    return true;
                }

                let warm = st.active_id.is_some()
                    || st
                        .last_active_at
                        .is_some_and(|t| now.saturating_sub(t) < TOOLTIP_WARM_WINDOW);
                // hoverService.ts:153: only grouped hovers hand off immediately.
                if warm && resource_delay.is_none() {
                    st.active_id = Some(id);
                    st.pending_id = None;
                    st.pending_since = None;
                    st.last_active_at = Some(now);
                    st.alt_locked = alt_held;
                    cell.set(st);
                    return true;
                }

                if st.pending_id != Some(id) {
                    st.pending_id = Some(id);
                    st.pending_since = Some(now);
                    repaint_after = Some(delay);
                    cell.set(st);
                    return false;
                }

                let since = st.pending_since.unwrap_or(now);
                let elapsed = now.saturating_sub(since);
                if elapsed >= delay {
                    st.active_id = Some(id);
                    st.pending_id = None;
                    st.pending_since = None;
                    st.last_active_at = Some(now);
                    st.alt_locked = alt_held;
                    cell.set(st);
                    return true;
                }

                repaint_after = Some(delay - elapsed);
                cell.set(st);
                return false;
            }

            // Not hovered: handle Alt lock or clear active/pending cleanly without repaint loops.
            if st.active_id == Some(id) {
                if alt_held || st.alt_locked {
                    st.alt_locked = true;
                    st.last_active_at = Some(now);
                    cell.set(st);
                    return true;
                }
                st.active_id = None;
                st.last_active_at = Some(now);
            }
            if st.pending_id == Some(id) {
                st.pending_id = None;
                st.pending_since = None;
            }
            cell.set(st);
            false
        });

        if let Some(delay) = repaint_after {
            ui.request_repaint_after(delay);
        }
        show
    }

    /// Computes a viewport-clamped anchor origin and resolved facing side relative to `anchor`.
    fn anchor_pos(ui: &Ui<'_>, ar: Rect, side: Side, est_w: f32, est_h: f32) -> ((f32, f32), Side) {
        let (win_w, win_h) = ui.window_size();
        let gap = TOOLTIP_CARET_SIZE;
        // hoverWidget.ts computeXCordinate centers the client box and clamps the outer edge.
        let edge = 2.0;
        let centered = ar.x + (ar.w - est_w) * 0.5 + STROKE_THICKNESS;
        let (raw_x, raw_y) = match side {
            Side::Top => (centered, ar.y - est_h - gap),
            Side::Bottom => (centered, ar.y + ar.h + gap),
            Side::Left => (ar.x - est_w - gap, (ar.y + (ar.h - est_h) * 0.5).floor()),
            Side::Right => (ar.x + ar.w + gap, (ar.y + (ar.h - est_h) * 0.5).floor()),
        };
        // clientWidth is an integer. The border takes one pixel of the edge inset.
        let x = if raw_x < 0.0 && matches!(side, Side::Top | Side::Bottom) {
            ar.x + edge
        } else if raw_x + est_w >= win_w {
            (win_w - est_w.round() - edge + STROKE_THICKNESS).max(0.0)
        } else {
            raw_x.max(0.0)
        };
        let (y, resolved_side) = match side {
            Side::Left | Side::Right => {
                let yy = raw_y.clamp(4.0, (win_h - est_h - 4.0).max(4.0));
                (yy, side)
            }
            Side::Top | Side::Bottom => {
                if raw_y + est_h <= win_h - 4.0 && raw_y >= 4.0 {
                    (raw_y, side)
                } else if ar.y + ar.h + gap + est_h <= win_h - 4.0 {
                    (ar.y + ar.h + gap, Side::Bottom)
                } else {
                    ((ar.y - est_h - gap).max(4.0), Side::Top)
                }
            }
        };
        ((x, y), resolved_side)
    }

    /// Renders a `5px` directional caret triangle bridging the tooltip card border toward `anchor`.
    fn render_caret(
        ui: &mut Ui<'_>,
        card: Rect,
        anchor: Rect,
        side: Side,
        bg: Color,
        border: Color,
    ) {
        if card.w <= 0.0 || card.h <= 0.0 {
            return;
        }
        let anchor_cx = anchor.x + anchor.w * 0.5;
        let center = card.x + card.w * 0.5;
        let tip = if (anchor.x..=anchor.x + anchor.w).contains(&center) {
            center
        } else {
            anchor_cx
        };
        let anchor_cy = anchor.y + anchor.h * 0.5;
        let span = TOOLTIP_CARET_SIZE * 2.0 + 1.0; // 7px wide base for symmetric 3px peak
        let depth = TOOLTIP_CARET_SIZE + 1.0; // 4px (3px peak + 1px seam cover)

        match side {
            Side::Bottom => {
                let cx = (tip - span * 0.5).clamp(
                    card.x + 5.0,
                    (card.x + card.w - span - 5.0).max(card.x + 5.0),
                );
                let cy = card.y - TOOLTIP_CARET_SIZE;
                ui.overlay(Place::At(cx, cy)).children(|ui| {
                    ui.canvas(span, depth).paint(|p| {
                        for r in 0..3_usize {
                            let rf = r as f32;
                            let outer_w = rf * 2.0 + 1.0;
                            let outer_x = (span - outer_w) * 0.5;
                            p.rect(Rect::new(outer_x, rf, outer_w, 1.0), border);
                            if r >= 1 {
                                let inner_w = (r - 1) as f32 * 2.0 + 1.0;
                                let inner_x = (span - inner_w) * 0.5;
                                p.rect(Rect::new(inner_x, rf, inner_w, 1.0), bg);
                            }
                        }
                    });
                });
            }
            Side::Top => {
                let cx = (tip - span * 0.5).clamp(
                    card.x + 5.0,
                    (card.x + card.w - span - 5.0).max(card.x + 5.0),
                );
                let cy = card.y + card.h - 1.0;
                ui.overlay(Place::At(cx, cy)).children(|ui| {
                    ui.canvas(span, depth).paint(|p| {
                        p.rect(Rect::new(1.0, 0.0, span - 2.0, 1.0), bg);
                        for r in 0..3_usize {
                            let inv = 2 - r;
                            let rf = (r + 1) as f32;
                            let outer_w = inv as f32 * 2.0 + 1.0;
                            let outer_x = (span - outer_w) * 0.5;
                            p.rect(Rect::new(outer_x, rf, outer_w, 1.0), border);
                            if inv >= 1 {
                                let inner_w = (inv - 1) as f32 * 2.0 + 1.0;
                                let inner_x = (span - inner_w) * 0.5;
                                p.rect(Rect::new(inner_x, rf, inner_w, 1.0), bg);
                            }
                        }
                    });
                });
            }
            Side::Right => {
                // hover.css rotates a 6px square 135 degrees, projecting 4px beyond the card.
                let cx = card.x - depth;
                let span = depth * 2.0;
                let cy = (anchor_cy - span * 0.5).floor().clamp(
                    card.y + 4.0,
                    (card.y + card.h - span - 4.0).max(card.y + 4.0),
                );
                ui.overlay(Place::At(cx, cy)).children(|ui| {
                    ui.canvas(depth + 1.0, span).paint(|p| {
                        for c in 0..4_usize {
                            let cf = c as f32;
                            let outer_h = cf * 2.0 + 2.0;
                            let outer_y = (span - outer_h) * 0.5;
                            p.rect(Rect::new(cf, outer_y, 1.0, outer_h), border);
                            if c >= 1 {
                                let inner_h = cf * 2.0;
                                let inner_y = (span - inner_h) * 0.5;
                                p.rect(Rect::new(cf, inner_y, 1.0, inner_h), bg);
                            }
                        }
                        p.rect(Rect::new(depth, 1.0, 1.0, span - 2.0), bg);
                    });
                });
            }
            Side::Left => {
                let cx = card.x + card.w - 1.0;
                let cy = (anchor_cy - span * 0.5).clamp(
                    card.y + 4.0,
                    (card.y + card.h - span - 4.0).max(card.y + 4.0),
                );
                ui.overlay(Place::At(cx, cy)).children(|ui| {
                    ui.canvas(depth, span).paint(|p| {
                        p.rect(Rect::new(0.0, 1.0, 1.0, span - 2.0), bg);
                        for c in 0..3_usize {
                            let inv = 2 - c;
                            let cf = (c + 1) as f32;
                            let outer_h = inv as f32 * 2.0 + 1.0;
                            let outer_y = (span - outer_h) * 0.5;
                            p.rect(Rect::new(cf, outer_y, 1.0, outer_h), border);
                            if inv >= 1 {
                                let inner_h = (inv - 1) as f32 * 2.0 + 1.0;
                                let inner_y = (span - inner_h) * 0.5;
                                p.rect(Rect::new(cf, inner_y, 1.0, inner_h), bg);
                            }
                        }
                    });
                });
            }
        }
    }

    /// Renders a positioned compact hover tooltip card inside `ui.overlay`.
    pub fn show_at(ui: &mut Ui<'_>, pos: (f32, f32), content: impl FnOnce(&mut Ui<'_>)) -> Rect {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        // Use opaque `editorHoverWidget.background` (pure-CPU has no backdrop blur; translucent
        // alpha leaks crisp explorer/editor glyphs behind the card vs Electron's blurred glass).
        let bg = pal.hover_widget_bg;
        // Exact `--vscode-shadow-lg: 0 0 12px rgba(0, 0, 0, 0.14)` (`hover.css:20`, `style.css:70`).
        let shadow_color = pal.widget_shadow.alpha(0.14);
        let (_, resp) = ui
            // Place::At would clamp a second time to cpui's 4px float gap.
            .overlay(Place::Edge(Side::Left))
            .offset(pos.0, pos.1)
            .min_h(25.0)
            .bg(bg)
            .border(STROKE_THICKNESS, pal.hover_widget_border)
            .rounded(radius)
            .shadow(12, 0, shadow_color)
            .px(8.0)
            .py(2.0)
            .justify_center()
            .items_center()
            .children_with_response(content);
        resp.rect()
    }

    /// Renders a compact hover tooltip card with a `5px` directional caret pointing toward `anchor`.
    pub fn show_at_with_caret(
        ui: &mut Ui<'_>,
        pos: (f32, f32),
        anchor: Rect,
        side: Side,
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let pal = VscPalette::current();
        let bg = pal.hover_widget_bg;
        let card_rect = Self::show_at(ui, pos, content);
        Self::render_caret(ui, card_rect, anchor, side, bg, pal.hover_widget_border);
        card_rect
    }

    /// Attaches a stateful warm-delay compact tooltip displaying inline plain text `Label (⌘B)`
    /// with a `5px` directional caret pointing toward `anchor` (zero 3D keycap badges, zero
    /// allocations when hidden).
    pub fn show_attached(
        ui: &mut Ui<'_>,
        anchor: &Response,
        label: impl Display,
        shortcut: Option<impl Display>,
        side: Side,
    ) -> Option<Rect> {
        if !Self::should_show(ui, anchor, None) {
            return None;
        }
        Self::render_label(ui, anchor.rect(), label, shortcut, side)
    }

    // editorTabsControl.ts getHoverTitle: resource labels use the managed hover delay.
    pub(crate) fn show_tab_title(ui: &mut Ui<'_>, anchor: &Response, label: impl Display, delay: Duration) {
        if Self::should_show(ui, anchor, Some(delay)) {
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Bottom);
        }
    }

    // titlebarpart.css: the quick-pick action sits inside the capsule's border.
    pub(crate) fn show_inner_action(ui: &mut Ui<'_>, anchor: &Response, label: impl Display) {
        if Self::should_show(ui, anchor, None) {
            let mut rect = anchor.rect();
            rect.y += STROKE_THICKNESS;
            rect.h -= 2.0 * STROKE_THICKNESS;
            Self::render_label(ui, rect, label, None::<&str>, Side::Bottom);
        }
    }

    // inputBox.ts setTooltip and hoverService.ts resolveMouseStyleHoverTarget.
    pub(crate) fn show_input_hint(ui: &mut Ui<'_>, input: &Response, rect: Rect, label: &str) {
        if Self::should_show(ui, input, None)
            && let Some((x, _)) = ui.pointer()
        {
            let (w, h) = ui.window_size();
            let width = ui.font_system().measure(cpui::Font::ui(12.0), label) + 18.0;
            let left = (x + 10.0).min((w - width - 2.0).max(0.0));
            let top = if rect.y >= 25.0 {
                rect.y - 25.0
            } else {
                (rect.y + rect.h).min((h - 25.0).max(0.0))
            };
            Self::show_at(ui, (left, top), |ui| {
                ui.text(label)
                    .text_size(12)
                    .text_color(VscPalette::current().hover_widget_fg);
            });
        }
    }

    fn render_label(
        ui: &mut Ui<'_>,
        anchor: Rect,
        label: impl Display,
        shortcut: Option<impl Display>,
        side: Side,
    ) -> Option<Rect> {
        let measure = |value: &dyn Display| {
            let mut buffer = StackBuf::<512>::new();
            if write!(buffer, "{value}").is_err() {
                return ui.window_size().0;
            }
            ui.font_system()
                .measure(cpui::Font::ui(12.0), buffer.as_str())
        };
        let mut width = measure(&label) + 16.0;
        if let Some(sc) = &shortcut {
            width += measure(&format_args!(" ({sc})"));
        }
        let (pos, resolved_side) = Self::anchor_pos(ui, anchor, side, width, 25.0);
        let pal = VscPalette::current();
        let rect = Self::show_at_with_caret(ui, pos, anchor, resolved_side, |ui| {
            ui.row().gap(0.0).items_center().children(|ui| {
                ui.text(label)
                    .text_size(12.0)
                    .text_color(pal.hover_widget_fg);
                if let Some(sc) = shortcut {
                    ui.text(format_args!(" ({sc})"))
                        .text_size(12.0)
                        .text_color(pal.hover_widget_fg);
                }
            });
        });
        Some(rect)
    }

    /// Renders a compact single-line `Label (⌘B)` tooltip with a `5px` directional caret anchored
    /// relative to `anchor` when `visible` is `true` (zero allocations when hidden).
    pub fn show_label_near(
        ui: &mut Ui<'_>,
        anchor: &Response,
        visible: bool,
        label: &str,
        shortcut: Option<&str>,
    ) -> Option<Rect> {
        if !visible {
            return None;
        }
        Self::render_label(ui, anchor.rect(), label, shortcut, Side::Bottom)
    }
}
