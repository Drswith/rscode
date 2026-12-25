//! Locked VS Code `1.151.1` chrome bar items: Command Center, Icon Button, Activity Bar Item,
//! and Status Bar Item (`ADR-0005` Decision A).

use cpui::{Color, CursorIcon, Response, Style, Ui};

use super::{
    ACTIVITY_BAR_ITEM_CLASSIC_SIZE, ACTIVITY_BAR_ITEM_MODERN_SIZE, ACTIVITY_BAR_ITEM_RADIUS,
    COMMAND_CENTER_HEIGHT, COMMAND_CENTER_RADIUS, LAYOUT_CONTROL_RADIUS, LAYOUT_CONTROL_SIZE,
    STATUS_BAR_ITEM_CLASSIC_HEIGHT, STATUS_BAR_ITEM_MODERN_HEIGHT, STATUS_BAR_ITEM_RADIUS,
    STROKE_THICKNESS,
};

/// Locked Title Bar Command Center capsule (`22px` height, `6px` radius, `1px` border).
pub struct VscCommandCenter;

impl VscCommandCenter {
    /// Renders the centered Command Center trigger capsule.
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        width: f32,
        bg: Color,
        fg: Color,
        border: Color,
        hover_bg: Color,
    ) -> Response {
        let (_, resp) = ui
            .container(
                Style::row()
                    .w(width.clamp(180.0, 600.0))
                    .h(COMMAND_CENTER_HEIGHT)
                    .px(8.0)
                    .gap(6.0)
                    .rounded(COMMAND_CENTER_RADIUS)
                    .border(STROKE_THICKNESS, border)
                    .bg(bg)
                    .center(),
            )
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                ui.text(label).text_size(12).truncate().text_color(fg);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp
    }
}

/// Locked `22x22` Title Bar / Panel / Pane header icon button (`4px` radius).
pub struct VscIconButton;

impl VscIconButton {
    /// Renders a square `22x22` icon button with hover background fill.
    pub fn show(
        ui: &mut Ui<'_>,
        hover_bg: Color,
        content: impl FnOnce(&mut Ui<'_>, bool),
    ) -> Response {
        let pointer = ui.pointer();
        let mut hovered = false;
        let (_, resp) = ui
            .container(
                Style::row()
                    .size(LAYOUT_CONTROL_SIZE, LAYOUT_CONTROL_SIZE)
                    .rounded(LAYOUT_CONTROL_RADIUS)
                    .center(),
            )
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                hovered = pointer.is_some();
                content(ui, hovered);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp
    }
}

/// Locked Activity Bar item (`36x36`, `6px` radius in Modern; `48x48` flush in Classic).
pub struct VscActivityBarItem;

impl VscActivityBarItem {
    /// Expected square item dimension.
    #[must_use]
    pub const fn size(is_modern: bool) -> f32 {
        if is_modern {
            ACTIVITY_BAR_ITEM_MODERN_SIZE
        } else {
            ACTIVITY_BAR_ITEM_CLASSIC_SIZE
        }
    }

    /// Renders an Activity Bar item with immediate hover background and active indicator.
    pub fn show(
        ui: &mut Ui<'_>,
        is_modern: bool,
        active: bool,
        active_bg: Color,
        hover_bg: Color,
        active_border: Color,
        content: impl FnOnce(&mut Ui<'_>, bool),
    ) -> Response {
        let sz = Self::size(is_modern);
        let mut s = Style::row().size(sz, sz).center();
        if is_modern {
            s = s.rounded(ACTIVITY_BAR_ITEM_RADIUS);
            if active {
                s = s.bg(active_bg);
            }
        }
        let (_, resp) = ui
            .container(s)
            .hover(|st| if active && is_modern { st } else { st.bg(hover_bg) })
            .children_with_response(|ui| {
                if !is_modern && active {
                    ui.container(Style::row().w(2.0).h(sz).bg(active_border));
                }
                content(ui, active);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp
    }
}

/// Locked Status Bar clickable item (`20px` + `4px` radius in Modern; `22px` flush in Classic).
pub struct VscStatusBarItem;

impl VscStatusBarItem {
    /// Expected logical height.
    #[must_use]
    pub const fn height(is_modern: bool) -> f32 {
        if is_modern {
            STATUS_BAR_ITEM_MODERN_HEIGHT
        } else {
            STATUS_BAR_ITEM_CLASSIC_HEIGHT
        }
    }

    /// Renders a Status Bar item with `statusBarItem.hoverBackground` hover highlight.
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        is_modern: bool,
        fg: Color,
        hover_bg: Color,
    ) -> Response {
        let h = Self::height(is_modern);
        let mut s = Style::row().h(h).px(6.0).gap(4.0).items_center();
        if is_modern {
            s = s.rounded(STATUS_BAR_ITEM_RADIUS);
        }
        let (_, resp) = ui
            .container(s)
            .hover(|st| st.bg(hover_bg))
            .children_with_response(|ui| {
                ui.text(label).text_size(12).text_color(fg);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp
    }
}
