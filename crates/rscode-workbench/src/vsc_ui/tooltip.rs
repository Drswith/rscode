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
//! - Configured workbench delay or `100ms` outside the workbench (`request_repaint_after` only while pending)
//! - Instant neighbor handoff for `200ms` in the workbench or `500ms` in standalone widgets
//! - `Alt` modifier locks the currently visible tooltip open until `Escape` or click

use super::kbd::StackBuf;
use std::cell::Cell;
use std::fmt::{Display, Write};
use std::time::Duration;

use cpui::{Color, Place, Rect, Response, Side, Ui};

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

mod controller;
#[cfg(test)]
mod rokartur;
use controller::{InternalHoverGroup, current_internal_group};
pub(super) use controller::anchor_pointer;
pub(crate) use controller::{begin_frame, end_frame, enter_hover_group, current_hover_delay, current_hover_group, with_hover_delay};
pub use controller::{HoverGroup, active_tooltip_id, is_tooltip_alt_locked, with_hover_group};

#[derive(Clone, Copy, Debug, Default)]
struct HoverTelemetry {
    caret_render_count: u64,
    last_caret: Option<(Rect, Rect, Side)>,
}

thread_local! {
    static HOVER_TELEMETRY: Cell<HoverTelemetry> = Cell::new(HoverTelemetry::default());
}

/// Resets the global warm hover tooltip controller (for deterministic tests).
pub fn reset_hover_tooltip_state() {
    controller::reset();
    HOVER_TELEMETRY.with(|t| t.set(HoverTelemetry::default()));
}

/// Returns the total number of caret nodes rendered since the last reset (for deterministic tests).
#[must_use]
pub fn hover_caret_render_count() -> u64 {
    HOVER_TELEMETRY.with(|t| t.get().caret_render_count)
}

/// Returns the most recently rendered `(caret_rect, anchor_rect, side)` (for deterministic tests).
#[must_use]
pub fn last_hover_caret_rect() -> Option<(Rect, Rect, Side)> {
    HOVER_TELEMETRY.with(|t| t.get().last_caret)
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

    /// Computes a viewport-clamped anchor origin and resolved facing side relative to `anchor`.
    fn anchor_pos(ui: &Ui<'_>, ar: Rect, side: Side, est_w: f32, est_h: f32) -> ((f32, f32), Side) {
        let (win_w, win_h) = ui.window_size();
        let gap = TOOLTIP_CARET_SIZE;
        // hoverWidget.ts computeXCordinate centers the client box and clamps the outer edge.
        let edge = 2.0;
        let centered = ar.x + (ar.w - est_w) * 0.5 + STROKE_THICKNESS;
        // hoverWidget.ts:523 anchors the bottom at center + clientHeight/2, excluding borders.
        let client_h = est_h - 2.0 * STROKE_THICKNESS;
        let side_y = ar.y + (ar.h + client_h) * 0.5 - est_h;
        let (raw_x, raw_y) = match side {
            Side::Top => (centered, ar.y - est_h - gap),
            Side::Bottom => (centered, ar.y + ar.h + gap),
            Side::Left => (ar.x - est_w - gap, side_y),
            Side::Right => (ar.x + ar.w + gap, side_y),
        };
        // clientWidth is an integer. The border takes one pixel of the edge inset.
        let x = if raw_x < 0.0 && matches!(side, Side::Top | Side::Bottom) {
            ar.x + edge
        } else if raw_x + est_w >= win_w {
            (win_w - est_w.round() - edge + STROKE_THICKNESS).max(0.0)
        } else {
            raw_x.max(0.0)
        }
        .round();
        let (y, resolved_side) = match side {
            Side::Left | Side::Right => {
                let yy = raw_y.clamp(4.0, (win_h - est_h - 4.0).max(4.0)).round();
                (yy, side)
            }
            Side::Top | Side::Bottom => {
                if raw_y + est_h <= win_h - 4.0 && raw_y >= 4.0 {
                    (raw_y.round(), side)
                } else if ar.y + ar.h + gap + est_h <= win_h - 4.0 {
                    ((ar.y + ar.h + gap).round(), Side::Bottom)
                } else {
                    ((ar.y - est_h - gap).max(4.0).round(), Side::Top)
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
        let card = Rect::new(card.x.round(), card.y.round(), card.w.round(), card.h.round());
        let radius = TOOLTIP_CARET_SIZE * std::f32::consts::SQRT_2;
        let extent = radius.round();
        let vertical = matches!(side, Side::Top | Side::Bottom);
        // Center on the current anchor independently of card rounding and viewport shifts.
        let center = if vertical {
            anchor.x + anchor.w * 0.5
        } else {
            anchor.y + anchor.h * 0.5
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
        let (x, y) = (x.round(), y.round());
        let (w, h) = if vertical { (span, depth) } else { (depth, span) };
        HOVER_TELEMETRY.with(|t| {
            let mut m = t.get();
            m.caret_render_count = m.caret_render_count.saturating_add(1);
            m.last_caret = Some((Rect::new(x, y, w, h), anchor, side));
            t.set(m);
        });
        // cpui hits the overlay itself even with a passive canvas. Keep its hit box
        // empty so a caret overlapping the last pixel of a row lets the wheel through.
        ui.overlay(Place::Edge(Side::Left))
            .offset(x, y)
            .w(0)
            .h(0)
            .children(|ui| {
                ui.canvas(w, h).pointer_events_none().paint(|p| {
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
                            // Keep the top/bottom peak solid and antialias the side diagonals.
                            let inside = if vertical && d > TOOLTIP_CARET_SIZE - STROKE_THICKNESS {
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
    /// Supply the measured outer size since cpui resolves overlay layout after this frame.
    pub fn show_at_with_caret(
        ui: &mut Ui<'_>,
        pos: (f32, f32),
        card_size: (f32, f32),
        anchor: Rect,
        side: Side,
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let pal = VscPalette::current();
        let bg = pal.hover_widget_bg;
        let target_card = Rect::new(
            pos.0.round(),
            pos.1.round(),
            card_size.0.round(),
            card_size.1.round(),
        );
        let _ = Self::show_at(ui, (target_card.x, target_card.y), content);
        Self::render_caret(ui, target_card, anchor, side, bg, Self::border(pal, bg));
        target_card
    }

    pub(crate) fn should_show_attached(ui: &mut Ui<'_>, anchor: &Response) -> bool {
        let group = current_internal_group(ui, anchor);
        Self::should_show(ui, anchor, current_hover_delay(), group, None)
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
        if shortcut.is_none() {
            if !Self::should_show_label(ui, anchor, current_hover_delay(), None, &label) {
                return None;
            }
            let mut text = StackBuf::<512>::new();
            if write!(text, "{label}").is_ok() {
                let rect = Self::leaving_label().map_or(anchor.rect(), |(_, rect)| rect);
                let card = Self::render_label(ui, rect, text.as_str(), None::<&str>, side, None)?;
                Self::remember_card(Some(text.as_str()), card, rect);
                return Some(card);
            }
        } else if !Self::should_show_attached(ui, anchor) {
            return None;
        }
        Self::render_label(ui, anchor.rect(), label, shortcut, side, None)
    }

    pub(crate) fn show_in_bounds(
        ui: &mut Ui<'_>, anchor: &Response, bounds: Rect, label: &str, shortcut: Option<impl Display>, side: Side,
    ) {
        let group = current_internal_group(ui, anchor);
        if Self::should_show(ui, anchor, current_hover_delay(), group, Some(bounds)) {
            Self::render_label(ui, bounds, label, shortcut, side, None);
        }
    }

    pub(crate) fn show_title_action(ui: &mut Ui<'_>, anchor: &Response, label: &str, shortcut: Option<impl Display>, app: &crate::WorkbenchApp) {
        let delay = Self::managed_delay(app);
        if Self::should_show(ui, anchor, delay, InternalHoverGroup::Group(HoverGroup::TitleBar), None) {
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
        if Self::should_show(ui, anchor, delay, InternalHoverGroup::Group(HoverGroup::EditorTabs), None) {
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Bottom, None);
        }
    }

    pub(crate) fn should_show_in_group(
        ui: &mut Ui<'_>,
        anchor: &Response,
        delay: Duration,
        group: HoverGroup,
    ) -> bool {
        Self::should_show(ui, anchor, delay, InternalHoverGroup::Group(group), None)
    }

    // workbench.contribution.ts:794 defaults for managed text hovers.
    pub(crate) fn managed_delay(app: &crate::WorkbenchApp) -> Duration {
        let mac = app.keymap.platform() == rscode_workspace::Platform::MacOs;
        let ms = app.shell_preferences.hover_delay_ms.unwrap_or(if mac { 1500 } else { 500 });
        Duration::from_millis(ms)
    }

    // statusbarPart.ts enables instantHover while respecting the configured cold delay.
    pub(crate) fn show_status_item(
        ui: &mut Ui<'_>, anchor: &Response, bounds: Rect, label: impl Display, shortcut: Option<impl Display>,
    ) {
        if Self::should_show(ui, anchor, current_hover_delay(), InternalHoverGroup::Group(HoverGroup::StatusBar), Some(bounds)) {
            Self::render_label(ui, bounds, label, shortcut, Side::Top, None);
        }
    }

    // explorerViewer.ts & hoverWidget.ts: pointerless compact path hover anchored below the cursor.
    pub(crate) fn show_explorer_row(ui: &mut Ui<'_>, anchor: &Response, path: impl Display) {
        let delay = current_hover_delay();
        if !Self::should_show(
            ui,
            anchor,
            delay,
            InternalHoverGroup::Group(HoverGroup::ExplorerTree),
            None,
        ) {
            return;
        }
        Self::render_mouse_label(ui, anchor.rect(), path);
    }

    // Tree indentation belongs to the row for clicks, but not to its icon label for hover.
    pub(crate) fn over_tree_label(ui: &Ui<'_>, row: &Response, inset: f32) -> bool {
        ui.pointer().is_some_and(|(x, _)| x >= row.rect().x + inset)
    }

    pub(crate) fn show_picker_row(ui: &mut Ui<'_>, anchor: &Response, label: crate::tooltip::ResourceLabel<'_>) {
        // tree.css reserves the 16px twistie and 6px gap before the folder label.
        let inset = 8. + if label.is_dir { 22. } else { 0. };
        if Self::over_tree_label(ui, anchor, inset) && Self::should_show_attached(ui, anchor) {
            Self::render_mouse_label(ui, anchor.rect(), label);
        }
    }

    pub(crate) fn show_mouse_label(ui: &mut Ui<'_>, anchor: &Response, text: impl Display) {
        Self::show_mouse_label_at(ui, anchor, anchor.rect(), text);
    }

    pub(crate) fn show_mouse_label_at(ui: &mut Ui<'_>, owner: &Response, bounds: Rect, text: impl Display) {
        if Self::should_show_label(ui, owner, current_hover_delay(), None, &text) {
            Self::render_mouse_label(ui, bounds, text);
        }
    }

    pub(crate) fn show_element_label(ui: &mut Ui<'_>, anchor: &Response, text: impl Display) {
        if Self::should_show_label(ui, anchor, current_hover_delay(), None, &text) {
            Self::render_compact_label(ui, anchor.rect(), text, None);
        }
    }

    fn render_mouse_label(ui: &mut Ui<'_>, rect: Rect, text: impl Display) {
        if let Some((x, _)) = anchor_pointer() {
            Self::render_compact_label(ui, rect, text, Some(x));
        }
    }

    fn render_compact_label(ui: &mut Ui<'_>, rect: Rect, path: impl Display, mouse_x: Option<f32>) {
        let (win_w, win_h) = ui.window_size();
        // hoverWidget.css caps .hover-contents at 500px before padding and border.
        let max_width = (win_w - 2.0 - 18.0).clamp(1.0, 500.0);
        let mut buffer = StackBuf::<1024>::new();
        let font = cpui::Font::new(super::system_font::system_font().kind, 12.0);
        let complete = write!(buffer, "{path}").is_ok();
        let measured = if complete {
            ui.font_system().measure(font, buffer.as_str())
        } else {
            max_width
        };
        let width = (measured.min(max_width) + 18.0).round();
        let height = (6.0 + 19.0 * (measured / max_width).ceil().max(1.0)).round();
        // hoverWidget.ts: plain element labels open above, mouse delegates below and to the right.
        let x = mouse_x.map_or(rect.x, |x| x + 10.0);
        let left = x.round().clamp(2.0, (win_w - width - 2.0).max(2.0));
        let above = rect.y.round() - height;
        let below = rect.bottom().round();
        let top = if (mouse_x.is_some() || above < 4.0) && below + height <= win_h - 4.0 {
            below
        } else {
            above.max(4.0)
        };
        let pal = VscPalette::current();
        let radius = if pal.modern_ui { super::CORNER_RADIUS_LARGE } else { 5.0 };
        let bg = pal.hover_widget_bg;
        let border = Self::border(pal, bg);
        let shadow = pal.widget_shadow.alpha(0.14);
        let card = cpui::Style::column()
            .max_w(max_width + 18.0)
            .rounded(radius)
            .border(STROKE_THICKNESS, border)
            .px(8.0)
            .py(2.0)
            .bg(bg.alpha(1.0));
        Self::remember_card(complete.then_some(buffer.as_str()), Rect::new(left, top, width, height), rect);
        ui.overlay(Place::Edge(Side::Left))
            .offset(left, top)
            .rounded(radius)
            .shadow(12, 0, shadow)
            .children(|ui| {
                ui.container(card).children(|ui| {
                    ui.text(path)
                        .font(font.kind)
                        .text_size(font.size)
                        .line_height(19)
                        .text_color(pal.hover_widget_fg);
                });
            });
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
            Some(app) => (Self::managed_delay(app), InternalHoverGroup::Group(HoverGroup::TitleBar)),
            None => (current_hover_delay(), current_internal_group(ui, anchor)),
        };
        if Self::should_show(ui, anchor, delay, group, None) {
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
        // The input uses its own delayed hover, separate from QuickInputHoverDelegate.
        let (group, hit) = match current_internal_group(ui, input) {
            InternalHoverGroup::Group(HoverGroup::QuickInput) =>
                (InternalHoverGroup::Local(input.id()), rect.inset(STROKE_THICKNESS, STROKE_THICKNESS)),
            group => (group, rect),
        };
        if Self::should_show(ui, input, current_hover_delay(), group, Some(hit))
            && let Some((x, _)) = anchor_pointer()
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
            Self::remember_card(None, Rect::new(left, top, width, 25.0), rect);
            let bounds = Rect::new(left + 1.0, top + 1.0, width - 2.0, 23.0);
            let backdrop = scene.filter(|s| s.row.y < bounds.bottom() && s.row.bottom() > bounds.y);
            let image = backdrop.and_then(|s| s.bitmap(ui, bounds, pal.hover_widget_bg));
            Self::card(ui, (left, top), radius, false, image.map(|b| (b, bounds)), |ui| {
                ui.text(label).font(font.kind).text_size(font.size).line_height(19).text_color(pal.hover_widget_fg);
            });
        }
    }

    pub(crate) fn show_activity(
        ui: &mut Ui<'_>, anchor: &Response, id: &crate::view_containers::ViewContainerId, unsaved: usize,
        app: &crate::WorkbenchApp, ctx: rscode_workspace::WhenContext,
    ) {
        let delay = Self::managed_delay(app);
        if Self::should_show(ui, anchor, delay, InternalHoverGroup::Group(HoverGroup::ActivityBar), None) {
            let label = id.tooltip_label();
            let shortcut = id.focus_command().and_then(|c| crate::tooltip::resolve_command_chord(&app.keymap, c, ctx))
                .map(|ch| crate::tooltip::DisplayChord::new(ch, app.keymap.platform()));
            if *id == crate::view_containers::ViewContainerId::Explorer && unsaved > 0 {
                let plural = if unsaved == 1 { "" } else { "s" };
                let desc = format_args!("{unsaved} unsaved file{plural}");
                match shortcut {
                    Some(sc) => Self::render_label(ui, anchor.rect(), format_args!("{label} ({sc}) - {desc}"), None::<&str>, Side::Right, Some(app)),
                    None => Self::render_label(ui, anchor.rect(), format_args!("{label} - {desc}"), None::<&str>, Side::Right, Some(app)),
                };
            } else {
                Self::render_label(ui, anchor.rect(), label, shortcut, Side::Right, Some(app));
            }
        }
    }

    pub(crate) fn render_label(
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
        // cpui rounds each text node independently before laying out the row.
        let width = match &shortcut {
            Some(sc) => measure(&label).ceil() + measure(&format_args!(" ({sc})")).ceil(),
            None => measure(&label),
        } + 16.0;
        let chrome = matches!(side, Side::Top | Side::Bottom);
        let est_w = if chrome { width.round() } else { width.ceil() };
        let est_h = 25.0;
        let (pos, resolved_side) = Self::anchor_pos(ui, anchor, side, est_w, est_h);
        let target_card_rect = Rect::new(pos.0.round(), pos.1.round(), est_w, est_h);
        let pal = VscPalette::current();
        // Clip the backdrop to the padding box, leaving both border strokes intact.
        let bounds = Rect::new(
            target_card_rect.x + 1.0,
            target_card_rect.y + 1.0,
            est_w - 2.0 * STROKE_THICKNESS,
            23.0,
        );
        let backdrop = match (pal.modern_ui, chrome, app) {
            (true, true, Some(app)) => glass::title_action(app, ui, bounds, pal.hover_widget_bg),
            (true, true, None) => glass::toast(ui, anchor, bounds, pal.hover_widget_bg),
            (true, false, Some(app)) => glass::explorer(app, ui, bounds, pal.hover_widget_bg),
            _ => None,
        }.map(|b| (b, bounds));
        let _ = Self::card(
            ui,
            (target_card_rect.x, target_card_rect.y),
            Self::corner_radius(pal.modern_ui),
            true,
            backdrop,
            |ui| {
                ui.row().w(est_w - 16.0).gap(0.0).items_center().children(|ui| {
                    ui.text(label)
                        .text_size(12.0)
                        .text_color(pal.hover_widget_fg);
                    if let Some(sc) = shortcut {
                        ui.text(format_args!(" ({sc})"))
                            .text_size(12.0)
                            .text_color(pal.hover_widget_fg);
                    }
                });
            },
        );
        let bg = pal.hover_widget_bg;
        // Same-frame deterministic caret placement: never use lagged overlay `resp.rect()`.
        Self::render_caret(ui, target_card_rect, anchor, resolved_side, bg, Self::border(pal, bg));
        Self::remember_card(None, target_card_rect, anchor);
        Some(target_card_rect)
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
