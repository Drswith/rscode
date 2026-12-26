//! Locked VS Code `1.151.1` chrome bar items: Command Center, Icon Button, Activity Bar Item,
//! and Status Bar Item (`ADR-0005` Decision A).

use cpui::{Color, CursorIcon, FontKind, Response, Style, Ui};

use super::{
    ACTIVITY_BAR_ITEM_CLASSIC_SIZE, ACTIVITY_BAR_ITEM_MODERN_SIZE, ACTIVITY_BAR_ITEM_RADIUS,
    COMMAND_CENTER_HEIGHT, COMMAND_CENTER_RADIUS, LAYOUT_CONTROL_RADIUS, LAYOUT_CONTROL_SIZE,
    STATUS_BAR_ITEM_CLASSIC_HEIGHT, STATUS_BAR_ITEM_MODERN_HEIGHT, STATUS_BAR_ITEM_RADIUS,
    STROKE_THICKNESS, VscPalette, active_codicon_font, codicon_glyph,
};

/// Locked Title Bar Command Center capsule (`24px` height, `6px` radius, `1px` border).
pub struct VscCommandCenter;

impl VscCommandCenter {
    /// Computes the symmetric desired capsule width (`38vw`, clamped `[240, 600]`).
    #[must_use]
    pub fn desired_width(window_width: f32) -> f32 {
        (window_width * 0.382).clamp(240.0, 600.0)
    }

    /// Renders the centered Command Center trigger capsule wired directly to `CommandCenterTokens`
    /// (`commandCenter.background/border/foreground` idle, `active*` on hover).
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        width: f32,
        bg: Color,
        fg: Color,
        border: Color,
        hover_bg: Color,
    ) -> Response {
        Self::show_styled(ui, label, width, bg, fg, border, hover_bg, border)
    }

    /// Renders the Command Center capsule using the active thread-local [`VscPalette`].
    pub fn show_palette(ui: &mut Ui<'_>, label: &str, width: f32) -> Response {
        let pal = VscPalette::current();
        Self::show_styled(
            ui,
            label,
            width,
            pal.cmd_bg,
            pal.cmd_fg,
            pal.cmd_border,
            pal.cmd_active_bg,
            pal.cmd_active_border,
        )
    }

    /// Renders the Command Center capsule with explicit idle and hover border/fill tokens.
    #[allow(clippy::too_many_arguments)]
    pub fn show_styled(
        ui: &mut Ui<'_>,
        label: &str,
        width: f32,
        bg: Color,
        fg: Color,
        border: Color,
        hover_bg: Color,
        hover_border: Color,
    ) -> Response {
        let is_modern = VscPalette::current().modern_ui;
        let codicon_font = active_codicon_font();
        let search_glyph = codicon_glyph("search");
        let mut style = Style::row()
            .w(width.clamp(0.0, 600.0))
            .h(COMMAND_CENTER_HEIGHT)
            .rounded(COMMAND_CENTER_RADIUS)
            .border(STROKE_THICKNESS, border)
            .bg(bg);
        style = if is_modern {
            style.pl(8.0).pr(8.0).items_center().justify_start()
        } else {
            style.px(10.0).gap(6.0).center()
        };
        let (_, resp) = ui
            .container(style)
            .hover(|s| s.bg(hover_bg).border(STROKE_THICKNESS, hover_border))
            .children_with_response(|ui| {
                if !is_modern {
                    if let Some(ch) = search_glyph
                        && codicon_font != FontKind::Ui
                    {
                        ui.text(ch)
                            .font(codicon_font)
                            .text_size(12.0)
                            .text_color(fg);
                    } else {
                        ui.text("Q").text_size(11.0).text_color(fg);
                    }
                }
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
    /// Renders a square `22x22` icon button with hover and `MouseDown` pressed background fills.
    pub fn show(
        ui: &mut Ui<'_>,
        hover_bg: Color,
        content: impl FnOnce(&mut Ui<'_>, bool),
    ) -> Response {
        let active_bg = VscPalette::current().toolbar_active_bg;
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
            .active(|s| s.bg(active_bg))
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
