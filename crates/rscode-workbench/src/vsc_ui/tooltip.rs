//! Skinless VS Code `1.151.1` compact directional hover tooltip primitive (`ADR-0008` Decision A,
//! `ADR-0009` Decision A).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/platform/hover/browser/hover.css` (`.with-pointer` `3px` radius,
//!   `.compact` `12px` font / `19px` line-height / `2px 8px` padding -> `25px` outer height)
//! - `$VSCODE_SRC/src/vs/base/browser/ui/hover/hoverWidget.css`
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css`
//!   (`backdrop-filter: blur(12px)`). Without a backdrop, use the opaque hover surface.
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

pub(crate) mod glass;
pub(crate) use glass::{InputBackdrop, capture_toast};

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
                        let along = extent - row as f32 - 0.5;
                        let d = along.abs();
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
                                (inner - (distance - d + along) + 0.5).clamp(0.0, 1.0)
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

    fn border(pal: VscPalette, bg: Color) -> Color {
        // hover.css paints background under the translucent border (CSS border-box).
        let stroke = pal.hover_widget_border;
        bg.mix(stroke.alpha(1.0), stroke.a)
    }

    /// Renders a positioned compact hover tooltip card inside `ui.overlay`.
    pub fn show_at(ui: &mut Ui<'_>, pos: (f32, f32), content: impl FnOnce(&mut Ui<'_>)) -> Rect {
        let pal = VscPalette::current();
        Self::card(ui, pos, Self::corner_radius(pal.modern_ui), false, None, content)
    }

    fn card(
        ui: &mut Ui<'_>,
        pos: (f32, f32),
        radius: f32,
        clipped: bool,
        backdrop: Option<(cpui::Bitmap, Rect)>,
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let pal = VscPalette::current();
        let bg = pal.hover_widget_bg;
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
                let border = Self::border(pal, bg);
                let style = cpui::Style::row()
                    .min_h(25.0)
                    .bg(bg.alpha(1.0))
                    .border(STROKE_THICKNESS, border)
                    .rounded(radius)
                    .px(8.0)
                    .py(2.0)
                    .center();
                ui.container(style).children(|ui| {
                    if let Some((scene, bounds)) = backdrop {
                        // The antialiased padding-box clip reveals the inner edge of the frame.
                        let layer = cpui::Style::row().absolute().left(1).top(1);
                        ui.container(if clipped { layer.bg(border) } else { layer }).children(|ui| {
                            ui.image(&scene).size(bounds.w, bounds.h);
                        });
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
        let bg = pal.hover_widget_bg;
        let card_rect = Self::show_at(ui, pos, content);
        Self::render_caret(ui, card_rect, anchor, side, bg, Self::border(pal, bg));
        card_rect
    }

    pub(crate) fn should_show_attached(ui: &mut Ui<'_>, anchor: &Response) -> bool {
        Self::should_show(ui, anchor, TOOLTIP_DELAY, Some(HoverGroup::Workbench), None)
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
        if !Self::should_show_attached(ui, anchor) {
            return None;
        }
        Self::render_label(ui, anchor.rect(), label, shortcut, side, None)
    }

    pub(crate) fn show_title_action(ui: &mut Ui<'_>, anchor: &Response, label: &str, shortcut: Option<impl Display>, app: &crate::WorkbenchApp) {
        // Retain the custom menu bar's warm handoff when it owns the title bar.
        let (delay, group) = if app.native_menubar_active {
            (Self::managed_delay(app), HoverGroup::TitleBar)
        } else {
            (TOOLTIP_DELAY, HoverGroup::Workbench)
        };
        if Self::should_show(ui, anchor, delay, Some(group), None) {
            Self::render_label(ui, anchor.rect(), label, shortcut, Side::Bottom, Some(app));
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
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Bottom, None);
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
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Top, None);
        }
    }

    // titlebarpart.css: the quick-pick action sits inside the capsule's border.
    pub(crate) fn show_inner_action(ui: &mut Ui<'_>, anchor: &Response, label: impl Display) {
        Self::inner_action(ui, anchor, label, None);
    }

    pub(crate) fn show_command_center(
        ui: &mut Ui<'_>, anchor: &Response, label: impl Display, app: &crate::WorkbenchApp,
    ) {
        Self::inner_action(ui, anchor, label, Some(app));
    }

    fn inner_action(
        ui: &mut Ui<'_>, anchor: &Response, label: impl Display, app: Option<&crate::WorkbenchApp>,
    ) {
        let (delay, group) = match app {
            Some(app) => (Self::managed_delay(app), HoverGroup::TitleBar),
            None => (TOOLTIP_DELAY, HoverGroup::Workbench),
        };
        if Self::should_show(ui, anchor, delay, Some(group), None) {
            let mut rect = anchor.rect();
            rect.y += STROKE_THICKNESS;
            rect.h -= 2.0 * STROKE_THICKNESS;
            Self::render_label(ui, rect, label, None::<&str>, Side::Bottom, app);
        }
    }

    // inputBox.ts setTooltip and hoverService.ts resolveMouseStyleHoverTarget.
    pub(crate) fn show_input_hint(
        ui: &mut Ui<'_>,
        input: &Response,
        rect: Rect,
        label: &str,
        scene: Option<InputBackdrop<'_>>,
    ) {
        if Self::should_show(ui, input, TOOLTIP_DELAY, Some(HoverGroup::Workbench), Some(rect))
            && let Some((x, _)) = ui.pointer()
        {
            let (w, h) = ui.window_size();
            // style.css:12, hover.css:37–49: compact text inherits the system family.
            let font = cpui::Font::new(super::system_font::system_font().kind, 12.0);
            let width = ui.font_system().measure(font, label).ceil() + 18.0;
            let left = (x + 10.0).min((w - width - 2.0).max(0.0));
            let top = if rect.y >= 25.0 {
                rect.y - 25.0
            } else {
                // hoverWidget.ts computes target.bottom - 2 for the input inside its outline.
                (rect.y + rect.h - STROKE_THICKNESS).min((h - 25.0).max(0.0))
            };
            let pal = VscPalette::current();
            let radius = if pal.modern_ui { super::CORNER_RADIUS_LARGE } else { 5.0 };
            let bounds = Rect::new(left + 1.0, top + 1.0, width - 2.0, 23.0);
            let backdrop = scene.filter(|s| s.row.y < bounds.bottom() && s.row.bottom() > bounds.y);
            let image = backdrop.and_then(|s| s.bitmap(ui, bounds, pal.hover_widget_bg));
            Self::card(ui, (left, top), radius, false, image.map(|b| (b, bounds)), |ui| {
                ui.text(label).font(font.kind).text_size(font.size).line_height(19).text_color(pal.hover_widget_fg);
            });
        }
    }

    pub(crate) fn show_activity(
        ui: &mut Ui<'_>, anchor: &Response, label: &str, cmd: Option<rscode_workspace::CommandId>,
        app: &crate::WorkbenchApp, ctx: rscode_workspace::WhenContext,
    ) {
        if Self::should_show(ui, anchor, TOOLTIP_DELAY, Some(HoverGroup::Workbench), None) {
            let shortcut = cmd.and_then(|c| crate::tooltip::resolve_command_chord(&app.keymap, c, ctx))
                .map(|ch| crate::tooltip::DisplayChord::new(ch, app.keymap.platform()));
            Self::render_label(ui, anchor.rect(), label, shortcut, Side::Right, Some(app));
        }
    }

    fn render_label(
        ui: &mut Ui<'_>,
        anchor: Rect,
        label: impl Display,
        shortcut: Option<impl Display>,
        side: Side,
        app: Option<&crate::WorkbenchApp>,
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
        // Clip the backdrop to the padding box, leaving both border strokes intact.
        let bounds = Rect::new(pos.0 + 1., pos.1 + 1., (width - 2. * STROKE_THICKNESS).floor(), 23.);
        let chrome = matches!(resolved_side, Side::Top | Side::Bottom);
        let backdrop = match (pal.modern_ui, chrome, app) {
            (true, true, Some(app)) => glass::title_action(app, ui, bounds, pal.hover_widget_bg),
            (true, true, None) => glass::toast(ui, anchor, bounds, pal.hover_widget_bg),
            (true, false, Some(app)) => glass::explorer(app, ui, bounds, pal.hover_widget_bg),
            _ => None,
        }.map(|b| (b, bounds));
        let rect = Self::card(ui, pos, Self::corner_radius(pal.modern_ui), chrome, backdrop, |ui| {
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
        let bg = pal.hover_widget_bg;
        Self::render_caret(ui, rect, anchor, resolved_side, bg, Self::border(pal, bg));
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
        Self::render_label(ui, anchor.rect(), label, shortcut, Side::Bottom, None)
    }
}
