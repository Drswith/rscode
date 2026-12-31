//! Pointerless workbench hover cards (ADR-0014 §2.1.3).

use super::kbd::StackBuf;
use std::fmt::{Display, Write};
use std::time::Duration;

use cpui::{Place, Rect, Response, Side, Ui};

use super::{STROKE_THICKNESS, VscPalette};

/// Cold initial hover delay before showing a tooltip (`100ms`).
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(100);
/// Warm neighbor handoff window after a tooltip was shown (`500ms`).
pub const TOOLTIP_WARM_WINDOW: Duration = Duration::from_millis(500);
const GAP: f32 = 4.0;
const EDGE: f32 = 2.0;

mod controller;
#[cfg(test)]
mod rokartur;
pub(super) use controller::anchor_pointer;
pub use controller::{
    HoverGroup, active_tooltip_id, hover_card_rect, is_tooltip_alt_locked, with_hover_group,
};
use controller::{InternalHoverGroup, current_internal_group};
pub(crate) use controller::{
    begin_frame, current_hover_delay, current_hover_group, end_frame, enter_hover_group,
    with_hover_delay,
};

/// Resets the warm hover controller for deterministic tests.
pub fn reset_hover_tooltip_state() {
    controller::reset();
}

/// Compact workbench tooltip.
pub struct VscHoverTooltip;

impl VscHoverTooltip {
    /// Outer corner radius in logical pixels.
    #[must_use]
    pub const fn corner_radius(modern_ui: bool) -> f32 {
        if modern_ui { 6.0 } else { 4.0 }
    }

    pub(crate) fn activity_side(app: &crate::WorkbenchApp) -> Side {
        use crate::{ActivityBarLocation, SideBarLocation};
        match app.activity_bar_location {
            ActivityBarLocation::Top => Side::Bottom,
            ActivityBarLocation::Bottom => Side::Top,
            _ if app.side_bar_location == SideBarLocation::Right => Side::Left,
            _ => Side::Right,
        }
    }

    fn anchor_pos(ui: &Ui<'_>, ar: Rect, side: Side, w: f32, h: f32) -> (Rect, Side) {
        let (win_w, win_h) = ui.window_size();
        let w = w.min((win_w - 2.0 * EDGE).max(0.0));
        let h = h.min((win_h - 2.0 * EDGE).max(0.0));
        let max_x = (win_w - EDGE - w).max(EDGE);
        let max_y = (win_h - EDGE - h).max(EDGE);
        let cx = ar.x + (ar.w - w) * 0.5;
        let cy = ar.y + (ar.h - h) * 0.5;
        use Side::{Bottom, Left, Right, Top};
        let candidates = match side {
            Right => [Right, Left, Bottom, Top],
            Left => [Left, Right, Bottom, Top],
            Bottom => [Bottom, Top, Right, Left],
            Top => [Top, Bottom, Right, Left],
        };
        let left = ar.x - GAP - w;
        let right = ar.right() + GAP;
        let top = ar.y - GAP - h;
        let bottom = ar.bottom() + GAP;
        let side = candidates
            .into_iter()
            .find(|side| match side {
                Left => (EDGE..=max_x).contains(&left),
                Right => (EDGE..=max_x).contains(&right),
                Top => (EDGE..=max_y).contains(&top),
                Bottom => (EDGE..=max_y).contains(&bottom),
            })
            .unwrap_or_else(|| match side {
                Left | Right if ar.x > win_w - ar.right() => Left,
                Left | Right => Right,
                Top | Bottom if ar.y > win_h - ar.bottom() => Top,
                Top | Bottom => Bottom,
            });
        let (x, y) = match side {
            Left => (left, cy),
            Right => (right, cy),
            Top => (cx, top),
            Bottom => (cx, bottom),
        };
        let x = x.clamp(EDGE, max_x);
        let y = y.clamp(EDGE, max_y);
        (Rect::new(x, y, w, h), side)
    }

    /// Renders a positioned compact hover tooltip inside an overlay.
    pub fn show_at(ui: &mut Ui<'_>, pos: (f32, f32), content: impl FnOnce(&mut Ui<'_>)) -> Rect {
        Self::card(ui, pos, None, content)
    }

    fn card(
        ui: &mut Ui<'_>,
        pos: (f32, f32),
        size: Option<(f32, f32)>,
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let bg = pal.hover_widget_bg.alpha(1.0);
        let stroke = pal.hover_widget_border;
        let border = bg.mix(stroke.alpha(1.0), stroke.a);
        let style = cpui::Style::row()
            .bg(bg)
            .border(STROKE_THICKNESS, border)
            .rounded(radius)
            .px(8.0)
            .py(2.0)
            .center();
        let style = match size {
            Some((w, h)) => style.size(w, h).overflow_hidden(),
            None => style.min_h(25.0),
        };
        // Place::At would clamp a second time to cpui's 4px float gap.
        let (_, resp) = ui
            .overlay(Place::Edge(Side::Left))
            .offset(pos.0, pos.1)
            .rounded(radius)
            .shadow(12, 0, pal.widget_shadow.alpha(0.14))
            .children_with_response(|ui| {
                ui.container(style).children(content);
            });
        resp.rect()
    }

    /// Uses the measured size because overlay responses lag layout by one frame.
    pub fn show_near(
        ui: &mut Ui<'_>,
        size: (f32, f32),
        anchor: Rect,
        side: Side,
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let (card, _) = Self::anchor_pos(ui, anchor, side, size.0, size.1);
        Self::card(ui, (card.x, card.y), Some((card.w, card.h)), content);
        Self::remember_card(None, card, anchor);
        card
    }

    pub(crate) fn should_show_attached(ui: &mut Ui<'_>, anchor: &Response) -> bool {
        let group = current_internal_group(ui, anchor);
        Self::should_show(ui, anchor, current_hover_delay(), group, None)
    }

    /// Attaches a delayed compact label with an optional inline shortcut.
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
                let card = Self::render_label(ui, rect, text.as_str(), None::<&str>, side)?;
                Self::remember_card(Some(text.as_str()), card, rect);
                return Some(card);
            }
        } else if !Self::should_show_attached(ui, anchor) {
            return None;
        }
        Self::render_label(ui, anchor.rect(), label, shortcut, side)
    }

    pub(crate) fn show_in_bounds(
        ui: &mut Ui<'_>,
        anchor: &Response,
        bounds: Rect,
        label: &str,
        shortcut: Option<impl Display>,
        side: Side,
    ) {
        let group = current_internal_group(ui, anchor);
        if Self::should_show(ui, anchor, current_hover_delay(), group, Some(bounds)) {
            Self::render_label(ui, bounds, label, shortcut, side);
        }
    }

    pub(crate) fn show_title_action(
        ui: &mut Ui<'_>,
        anchor: &Response,
        label: &str,
        shortcut: Option<impl Display>,
        app: &crate::WorkbenchApp,
    ) {
        let delay = Self::managed_delay(app);
        if Self::should_show(
            ui,
            anchor,
            delay,
            InternalHoverGroup::Group(HoverGroup::TitleBar),
            None,
        ) {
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
        if Self::should_show(
            ui,
            anchor,
            delay,
            InternalHoverGroup::Group(HoverGroup::EditorTabs),
            None,
        ) {
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Bottom);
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
        let ms = app
            .shell_preferences
            .hover_delay_ms
            .unwrap_or(if mac { 1500 } else { 500 });
        Duration::from_millis(ms)
    }

    // statusbarPart.ts enables instantHover while respecting the configured cold delay.
    pub(crate) fn show_status_item(
        ui: &mut Ui<'_>,
        anchor: &Response,
        bounds: Rect,
        label: impl Display,
        shortcut: Option<impl Display>,
    ) {
        if Self::should_show(
            ui,
            anchor,
            current_hover_delay(),
            InternalHoverGroup::Group(HoverGroup::StatusBar),
            Some(bounds),
        ) {
            Self::render_label(ui, bounds, label, shortcut, Side::Top);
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

    pub(crate) fn show_picker_row(
        ui: &mut Ui<'_>,
        anchor: &Response,
        label: crate::tooltip::ResourceLabel<'_>,
    ) {
        // tree.css reserves the 16px twistie and 6px gap before the folder label.
        let inset = 8. + if label.is_dir { 22. } else { 0. };
        if Self::over_tree_label(ui, anchor, inset) && Self::should_show_attached(ui, anchor) {
            Self::render_mouse_label(ui, anchor.rect(), label);
        }
    }

    pub(crate) fn show_mouse_label(ui: &mut Ui<'_>, anchor: &Response, text: impl Display) {
        Self::show_mouse_label_at(ui, anchor, anchor.rect(), text);
    }

    pub(crate) fn show_mouse_label_at(
        ui: &mut Ui<'_>,
        owner: &Response,
        bounds: Rect,
        text: impl Display,
    ) {
        if Self::should_show_label(ui, owner, current_hover_delay(), None, &text) {
            Self::render_mouse_label(ui, bounds, text);
        }
    }

    pub(crate) fn show_element_label(ui: &mut Ui<'_>, anchor: &Response, text: impl Display) {
        if Self::should_show_label(ui, anchor, current_hover_delay(), None, &text) {
            Self::render_compact_label(ui, anchor.rect(), text, None, Side::Top);
        }
    }

    fn render_mouse_label(ui: &mut Ui<'_>, rect: Rect, text: impl Display) {
        if let Some((x, _)) = anchor_pointer() {
            Self::render_compact_label(ui, rect, text, Some(x), Side::Bottom);
        }
    }

    pub(super) fn render_compact_label(
        ui: &mut Ui<'_>,
        rect: Rect,
        path: impl Display,
        mouse_x: Option<f32>,
        side: Side,
    ) {
        let (win_w, win_h) = ui.window_size();
        let max_width = (win_w - 2.0 * EDGE - 18.0).clamp(1.0, 500.0);
        let mut buffer = StackBuf::<1024>::new();
        let font = cpui::Font::new(super::system_font::system_font().kind, 12.0);
        let complete = write!(buffer, "{path}").is_ok();
        let measured = if complete {
            ui.font_system().measure(font, buffer.as_str())
        } else {
            max_width
        };
        let width = measured.ceil().min(max_width) + 18.0;
        let height = 6.0 + 19.0 * (measured / max_width).ceil().max(1.0);
        let (mut card, side) = Self::anchor_pos(ui, rect, side, width, height);
        if matches!(side, Side::Top | Side::Bottom) {
            card.x = mouse_x
                .map_or(rect.x, |x| x + 10.0)
                .clamp(EDGE, (win_w - EDGE - card.w).max(EDGE));
        }
        let (card, anchor) = Self::leaving_label()
            .filter(|(old, _)| old.right() <= win_w - EDGE && old.bottom() <= win_h - EDGE)
            .unwrap_or((card, rect));
        Self::remember_card(complete.then_some(buffer.as_str()), card, anchor);
        Self::card(ui, (card.x, card.y), Some((card.w, card.h)), |ui| {
            ui.text(path)
                .w((card.w - 18.0).max(0.0))
                .font(font.kind)
                .text_size(font.size)
                .line_height(19)
                .text_color(VscPalette::current().hover_widget_fg);
        });
    }

    // titlebarpart.css: the quick-pick action sits inside the capsule's border.
    pub(crate) fn show_inner_action(ui: &mut Ui<'_>, anchor: &Response, label: impl Display) {
        Self::inner_action(ui, anchor, label, None);
    }

    pub(crate) fn show_command_center(
        ui: &mut Ui<'_>,
        anchor: &Response,
        label: impl Display,
        app: &crate::WorkbenchApp,
    ) {
        Self::inner_action(ui, anchor, label, Some(app));
    }

    fn inner_action(
        ui: &mut Ui<'_>,
        anchor: &Response,
        label: impl Display,
        app: Option<&crate::WorkbenchApp>,
    ) {
        let (delay, group) = match app {
            Some(app) => (
                Self::managed_delay(app),
                InternalHoverGroup::Group(HoverGroup::TitleBar),
            ),
            None => (current_hover_delay(), current_internal_group(ui, anchor)),
        };
        if Self::should_show(ui, anchor, delay, group, None) {
            Self::render_label(ui, anchor.rect(), label, None::<&str>, Side::Bottom);
        }
    }

    // inputBox.ts setTooltip and hoverService.ts resolveMouseStyleHoverTarget.
    pub(crate) fn show_input_hint(ui: &mut Ui<'_>, input: &Response, rect: Rect, label: &str) {
        // The input uses its own delayed hover, separate from QuickInputHoverDelegate.
        let (group, hit) = match current_internal_group(ui, input) {
            InternalHoverGroup::Group(HoverGroup::QuickInput) => (
                InternalHoverGroup::Local(input.id()),
                rect.inset(STROKE_THICKNESS, STROKE_THICKNESS),
            ),
            group => (group, rect),
        };
        if Self::should_show(ui, input, current_hover_delay(), group, Some(hit))
            && let Some((x, _)) = anchor_pointer()
        {
            Self::render_compact_label(ui, rect, label, Some(x), Side::Top);
        }
    }

    pub(crate) fn show_activity(
        ui: &mut Ui<'_>,
        anchor: &Response,
        id: &crate::view_containers::ViewContainerId,
        unsaved: usize,
        app: &crate::WorkbenchApp,
        ctx: rscode_workspace::WhenContext,
    ) {
        let delay = Self::managed_delay(app);
        if Self::should_show(
            ui,
            anchor,
            delay,
            InternalHoverGroup::Group(HoverGroup::ActivityBar),
            None,
        ) {
            let side = Self::activity_side(app);
            let label = id.tooltip_label();
            let shortcut = id
                .focus_command()
                .and_then(|c| crate::tooltip::resolve_command_chord(&app.keymap, c, ctx))
                .map(|ch| crate::tooltip::DisplayChord::new(ch, app.keymap.platform()));
            if *id == crate::view_containers::ViewContainerId::Explorer && unsaved > 0 {
                let plural = if unsaved == 1 { "" } else { "s" };
                let desc = format_args!("{unsaved} unsaved file{plural}");
                match shortcut {
                    Some(sc) => Self::render_label(
                        ui,
                        anchor.rect(),
                        format_args!("{label} ({sc}) - {desc}"),
                        None::<&str>,
                        side,
                    ),
                    None => Self::render_label(
                        ui,
                        anchor.rect(),
                        format_args!("{label} - {desc}"),
                        None::<&str>,
                        side,
                    ),
                };
            } else {
                Self::render_label(ui, anchor.rect(), label, shortcut, side);
            }
        }
    }

    pub(crate) fn render_label(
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
        // cpui rounds each text node independently before laying out the row.
        let width = match &shortcut {
            Some(sc) => measure(&label).ceil() + measure(&format_args!(" ({sc})")).ceil(),
            None => measure(&label).ceil(),
        } + 18.0;
        let width = width.min((ui.window_size().0 - 2.0 * EDGE).max(18.0));
        let fg = VscPalette::current().hover_widget_fg;
        Some(Self::show_near(ui, (width, 25.0), anchor, side, |ui| {
            ui.row()
                .w(width - 18.0)
                .gap(0.0)
                .items_center()
                .children(|ui| {
                    ui.text(label).text_size(12.0).text_color(fg);
                    if let Some(sc) = shortcut {
                        ui.text(format_args!(" ({sc})"))
                            .text_size(12.0)
                            .text_color(fg);
                    }
                });
        }))
    }

    /// Renders a compact label below the anchor when visible.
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
