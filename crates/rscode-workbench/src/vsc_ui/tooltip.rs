//! Skinless VS Code `1.151.1` compact directional hover tooltip primitive (`ADR-0008` Decision A,
//! `ADR-0009` Decision A).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/platform/hover/browser/hover.css` (`.with-pointer` `3px` radius,
//!   `.compact` `12px` font / `19px` line-height / `2px 8px` padding -> `25px` outer height)
//! - `$VSCODE_SRC/src/vs/base/browser/ui/hover/hoverWidget.css`
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css:12` (`92%`
//!   fallback, Electron uses `ModernUIFrostedGlassOpacity.Default` in layoutService.ts).
//!
//! Renders `editorHoverWidget.background` + `1px` `editorHoverWidget.border` + `3px`
//! corner radius with a rotated `6px` directional pointer toward the anchor +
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

// hoverService.ts:153 only shares warm hovers within the same delegate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HoverGroup {
    Workbench,
    TitleBar,
    StatusBar,
}

#[derive(Clone, Copy, Debug, Default)]
struct HoverTooltipState {
    last_group: Option<HoverGroup>,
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
    fn should_show(
        ui: &mut Ui<'_>,
        anchor: &Response,
        delay: Duration,
        group: Option<HoverGroup>,
        bounds: Option<Rect>,
    ) -> bool {
        let now = ui.elapsed();
        let id = anchor.id();
        let hovered = bounds.map_or_else(
            || anchor.hovered(),
            |r| ui.pointer().is_some_and(|(x, y)| r.contains(x, y)),
        );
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
                if warm && group.is_some() && st.last_group == group {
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
                    st.last_group = group;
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

    // hover.css rotates a 6px bordered square. Its half diagonal projects beyond the card.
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
        let radius = TOOLTIP_CARET_SIZE * std::f32::consts::SQRT_2;
        let extent = radius.floor();
        let vertical = matches!(side, Side::Top | Side::Bottom);
        // hoverWidget.ts uses clientWidth / clientHeight, excluding both border strokes.
        let center = if vertical {
            // Keep the pointer anchored to the target when the viewport shifts the card.
            anchor.x + anchor.w * 0.5
        } else if card.h - 2.0 * STROKE_THICKNESS > anchor.h {
            anchor.y + anchor.h * 0.5
        } else {
            card.y + card.h * 0.5 - STROKE_THICKNESS
        };
        let (lo, hi) = if vertical {
            (card.x + extent, card.x + card.w - extent)
        } else {
            (card.y + extent, card.y + card.h - extent)
        };
        let start = center.clamp(lo, hi.max(lo)).round() - extent;
        let depth = extent + STROKE_THICKNESS;
        let span = extent * 2.0;
        let (x, y) = match side {
            Side::Bottom => (start, card.y - extent),
            Side::Top => (start, card.y + card.h - STROKE_THICKNESS),
            Side::Right => (card.x - extent, start),
            Side::Left => (card.x + card.w - STROKE_THICKNESS, start),
        };
        let (w, h) = if vertical { (span, depth) } else { (depth, span) };
        ui.overlay(Place::Edge(Side::Left))
            .offset(x, y)
            .children(|ui| {
                ui.canvas(w, h).paint(|p| {
                    for row in 0..depth as usize {
                        let d = (extent - row as f32 - 0.5).abs();
                        for col in 0..span as usize {
                            let distance = (col as f32 + 0.5 - extent).abs() + d;
                            let coverage = (radius - distance + 0.5).clamp(0.0, 1.0);
                            if coverage == 0.0 {
                                continue;
                            }
                            let inner = radius - STROKE_THICKNESS * std::f32::consts::SQRT_2;
                            let inside = if d > TOOLTIP_CARET_SIZE - STROKE_THICKNESS {
                                0.0
                            } else {
                                (inner - distance + 0.5).clamp(0.0, 1.0)
                            };
                            let color = border.mix(bg, inside).alpha(coverage);
                            let a = col as f32;
                            let b = row as f32;
                            let (x, y) = match side {
                                Side::Bottom => (a, b),
                                Side::Top => (a, extent - b),
                                Side::Right => (b, a),
                                Side::Left => (extent - b, a),
                            };
                            p.rect(Rect::new(x, y, 1.0, 1.0), color);
                        }
                    }
                });
            });
    }

    fn surface(pal: VscPalette) -> Color {
        let bg = pal.hover_widget_bg;
        if pal.modern_ui {
            // shortcut: approximate frostedGlass.css over the shadow until cpui supports backdrop blur.
            bg.mix(pal.widget_shadow.alpha(1.0), (1.0 - 0.92) * 0.14)
        } else {
            bg
        }
    }

    fn border(pal: VscPalette, bg: Color) -> Color {
        // hover.css paints background under the translucent border (CSS border-box).
        let stroke = pal.hover_widget_border;
        bg.mix(stroke.alpha(1.0), stroke.a)
    }

    /// Renders a positioned compact hover tooltip card inside `ui.overlay`.
    pub fn show_at(ui: &mut Ui<'_>, pos: (f32, f32), content: impl FnOnce(&mut Ui<'_>)) -> Rect {
        let pal = VscPalette::current();
        Self::card(ui, pos, Self::corner_radius(pal.modern_ui), None, content)
    }

    fn card(
        ui: &mut Ui<'_>,
        pos: (f32, f32),
        radius: f32,
        backdrop: Option<(Color, f32, f32)>,
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let pal = VscPalette::current();
        let bg = Self::surface(pal);
        // Exact `--vscode-shadow-lg: 0 0 12px rgba(0, 0, 0, 0.14)` (`hover.css:20`, `style.css:70`).
        let shadow_color = pal.widget_shadow.alpha(0.14);
        let (_, resp) = ui
            // Place::At would clamp a second time to cpui's 4px float gap.
            .overlay(Place::Edge(Side::Left))
            .offset(pos.0, pos.1)
            // The CPU distance falloff needs a separate rounded contour for the blurred corners.
            .rounded(12)
            .shadow(12, 0, shadow_color)
            .children_with_response(|ui| {
                let mut style = cpui::Style::row()
                    .min_h(25.0)
                    .bg(bg)
                    .border(STROKE_THICKNESS, Self::border(pal, bg))
                    .rounded(radius)
                    .px(8.0)
                    .py(2.0)
                    .center();
                if pal.modern_ui && let Some((row, _, _)) = backdrop {
                    // layoutService.ts: 80% opacity. Approximate the blur across the row boundary.
                    let glass = pal.hover_widget_bg;
                    let row_glass = glass.mix(row, 1.0 - 0.80);
                    // Extend the transition by one blur radius across the card.
                    let ramp = (25.0 / (25.0 + 12.0)) * 0.5;
                    style = style.bg_gradient(cpui::Gradient::linear(
                        180.0,
                        glass.mix(row_glass, 0.75 - ramp * 0.5),
                        glass.mix(row_glass, 0.75 + ramp * 0.5),
                    ));
                }
                ui.container(style).children(|ui| {
                    if let Some((_, edge, width)) = backdrop.filter(|_| pal.modern_ui) {
                        // frostedGlass.css: approximate the row edge over ±2σ of blur(12px).
                        let spread = 4.0 * 12.0;
                        let outside = pal.hover_widget_bg.mix(shadow_color.alpha(1.0), shadow_color.a * (1.0 - 0.80));
                        ui.container(cpui::Style::row().absolute().left((edge - spread * 0.5).clamp(1.0, width - 1.0))
                            .top(1).bottom(1).right((width - edge - spread * 0.5).clamp(1.0, width - 1.0))
                            .bg_gradient(cpui::Gradient::linear(90.0, outside.alpha(0.0), outside)));
                        ui.container(cpui::Style::row().absolute().left((edge + spread * 0.5).clamp(1.0, width - 1.0))
                            .right(1).top(1).bottom(1).bg(outside));
                    } else if pal.modern_ui {
                        // shortcut: approximate the padding-box edge over the blurred border and shadow.
                        let stroke = Self::border(pal, bg);
                        let underlay = stroke.mix(shadow_color.alpha(1.0), shadow_color.a);
                        ui.container(
                            cpui::Style::row()
                                .absolute()
                                .top(STROKE_THICKNESS)
                                .left(12)
                                .right(12)
                                .h(STROKE_THICKNESS)
                                .bg(underlay.alpha(1.0 - 0.92)),
                        );
                    }
                    content(ui);
                });
            });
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
        let bg = Self::surface(pal);
        let card_rect = Self::show_at(ui, pos, content);
        Self::render_caret(ui, card_rect, anchor, side, bg, Self::border(pal, bg));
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
        if !Self::should_show(ui, anchor, TOOLTIP_DELAY, Some(HoverGroup::Workbench), None) {
            return None;
        }
        Self::render_label(ui, anchor.rect(), label, shortcut, side)
    }

    pub(crate) fn show_title_action(ui: &mut Ui<'_>, anchor: &Response, label: &str, shortcut: Option<impl Display>, app: &crate::WorkbenchApp) {
        // Retain the custom menu bar's warm handoff when it owns the title bar.
        let (delay, group) = if app.native_menubar_active {
            (Self::managed_delay(app), HoverGroup::TitleBar)
        } else {
            (TOOLTIP_DELAY, HoverGroup::Workbench)
        };
        if Self::should_show(ui, anchor, delay, Some(group), None) {
            Self::render_label(ui, anchor.rect(), label, shortcut, Side::Bottom);
        }
    }

    // editorTabsControl.ts getHoverTitle: resource labels use the managed hover delay.
    pub(crate) fn show_tab_title(
        ui: &mut Ui<'_>,
        anchor: &Response,
        label: impl Display,
        delay: Duration,
    ) {
        if Self::should_show(ui, anchor, delay, None, None) {
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Bottom);
        }
    }

    // workbench.contribution.ts:794 defaults for managed text hovers.
    pub(crate) fn managed_delay(app: &crate::WorkbenchApp) -> Duration {
        let mac = app.keymap.platform() == rscode_workspace::Platform::MacOs;
        let ms = app.resolved_settings().effective_value("workbench.hover.delay", None)
            .and_then(|value| value.as_u64()).unwrap_or(if mac { 1500 } else { 500 });
        Duration::from_millis(ms)
    }

    // statusbarPart.ts enables instantHover while respecting the configured cold delay.
    pub(crate) fn show_status_item(ui: &mut Ui<'_>, anchor: &Response, label: &str, delay: Duration) {
        if Self::should_show(ui, anchor, delay, Some(HoverGroup::StatusBar), None) {
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Top);
        }
    }

    // titlebarpart.css: the quick-pick action sits inside the capsule's border.
    pub(crate) fn show_inner_action(ui: &mut Ui<'_>, anchor: &Response, label: impl Display) {
        Self::inner_action(ui, anchor, label, TOOLTIP_DELAY, HoverGroup::Workbench);
    }

    pub(crate) fn show_command_center(ui: &mut Ui<'_>, anchor: &Response, label: impl Display, delay: Duration) {
        Self::inner_action(ui, anchor, label, delay, HoverGroup::TitleBar);
    }

    fn inner_action(ui: &mut Ui<'_>, anchor: &Response, label: impl Display, delay: Duration, group: HoverGroup) {
        if Self::should_show(ui, anchor, delay, Some(group), None) {
            let mut rect = anchor.rect();
            rect.y += STROKE_THICKNESS;
            rect.h -= 2.0 * STROKE_THICKNESS;
            Self::render_label(ui, rect, label, None::<&str>, Side::Bottom);
        }
    }

    // inputBox.ts setTooltip and hoverService.ts resolveMouseStyleHoverTarget.
    pub(crate) fn show_input_hint(
        ui: &mut Ui<'_>,
        input: &Response,
        rect: Rect,
        label: &str,
        first_row: Option<(Color, &str)>,
    ) {
        if Self::should_show(ui, input, TOOLTIP_DELAY, Some(HoverGroup::Workbench), Some(rect))
            && let Some((x, _)) = ui.pointer()
        {
            let (w, h) = ui.window_size();
            let width = ui.font_system().measure(cpui::Font::ui(12.0), label) + 18.0;
            let left = (x.floor() + 10.0).min((w - width - 2.0).max(0.0));
            let top = if rect.y >= 25.0 {
                rect.y - 25.0
            } else {
                // hoverWidget.ts computes target.bottom - 2 for the input inside its outline.
                (rect.y + rect.h - STROKE_THICKNESS).min((h - 25.0).max(0.0))
            };
            let modern = VscPalette::current().modern_ui;
            let radius = if modern { super::CORNER_RADIUS_LARGE } else { 5.0 };
            let edge = rect.right() - left;
            let backdrop = first_row.filter(|_| top > rect.y)
                .map(|(row, _)| (row, edge, width));
            Self::card(ui, (left, top), radius, backdrop, |ui| {
                if modern && backdrop.is_some() && let Some((_, keys)) = first_row {
                    crate::quick_input::glass::hint_keys(ui, keys, edge, width, rect.bottom() + 6.0 + 11.0 - top);
                }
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
