//! Locked VS Code `1.151.1` editor tab and panel composite tab primitives (`ADR-0005` Decision A).

use cpui::{Color, CursorIcon, Response, Style, Ui};

use super::floating_menu::{clear_post_menu_close_hover_pointer, post_menu_close_hover_pointer};
use super::{
    EDITOR_TAB_CLASSIC_HEIGHT, EDITOR_TAB_CONNECTED_HEIGHT, EDITOR_TAB_CONNECTED_RADIUS,
    EDITOR_TAB_PILL_HEIGHT, EDITOR_TAB_PILL_RADIUS, PANEL_TAB_CLASSIC_HEIGHT,
    PANEL_TAB_MODERN_HEIGHT, PANEL_TAB_RADIUS, STROKE_THICKNESS,
};

/// Visual tab style locked to `specs/vscode-1.151.1-live-dom.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VscEditorTabStyle {
    /// Modern UI connected tab (`31px`, `4px` radius, `1px` border, zero `2px` top blue bar).
    #[default]
    Connected,
    /// Modern UI pill tab (`31px`, `6px` radius, zero `2px` top blue bar).
    Pill,
    /// Legacy Classic tab (`35px`, `0px` radius, optional `2px` top accent bar).
    Classic,
}

/// Visual color set for [`VscEditorTab`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscTabColors {
    /// Background when active.
    pub active_bg: Color,
    /// Text color when active.
    pub active_fg: Color,
    /// Background when inactive.
    pub inactive_bg: Color,
    /// Text color when inactive.
    pub inactive_fg: Color,
    /// Hover background for inactive tabs.
    pub hover_bg: Color,
    /// Border stroke color (`1px`).
    pub border: Color,
    /// Top accent bar color (only drawn in `Classic` mode).
    pub accent: Color,
}

/// Locked VS Code editor tab primitive (`Connected`, `Pill`, or `Classic`).
pub struct VscEditorTab;

impl VscEditorTab {
    /// Expected logical height for the given tab style.
    #[must_use]
    pub const fn height(style: VscEditorTabStyle) -> f32 {
        match style {
            VscEditorTabStyle::Connected => EDITOR_TAB_CONNECTED_HEIGHT,
            VscEditorTabStyle::Pill => EDITOR_TAB_PILL_HEIGHT,
            VscEditorTabStyle::Classic => EDITOR_TAB_CLASSIC_HEIGHT,
        }
    }

    /// Expected corner radius for the given tab style.
    #[must_use]
    pub const fn radius(style: VscEditorTabStyle) -> f32 {
        match style {
            VscEditorTabStyle::Connected => EDITOR_TAB_CONNECTED_RADIUS,
            VscEditorTabStyle::Pill => EDITOR_TAB_PILL_RADIUS,
            VscEditorTabStyle::Classic => 0.0,
        }
    }

    /// Renders a single editor tab and returns its interaction [`Response`].
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        style: VscEditorTabStyle,
        active: bool,
        colors: VscTabColors,
    ) -> Response {
        let h = Self::height(style);
        let r = Self::radius(style);
        let bg = if active { colors.active_bg } else { colors.inactive_bg };
        let fg = if active { colors.active_fg } else { colors.inactive_fg };
        let mut s = Style::row()
            .h(h)
            .min_w(if matches!(style, VscEditorTabStyle::Classic) {
                72.0
            } else {
                64.0
            })
            .max_w(240.0)
            .pl(10.0)
            .pr(8.0)
            .gap(8.0)
            .items_center()
            .bg(bg);
        if r > 0.0 {
            if matches!(style, VscEditorTabStyle::Connected) {
                s = s.rounded_t(r);
            } else {
                s = s.rounded(r);
            }
        }
        if active && matches!(style, VscEditorTabStyle::Pill) {
            s = s.border(STROKE_THICKNESS, colors.border);
        }
        let is_connected_active = active && matches!(style, VscEditorTabStyle::Connected);
        let (_, resp) = ui
            .container(s)
            .hover(|st| if active { st } else { st.bg(colors.hover_bg) })
            .children_with_response(|ui| {
                if is_connected_active {
                    // 1px top/left/right outline with 0px bottom border so tab connects seamlessly down.
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .right(0.0)
                            .top(0.0)
                            .h(STROKE_THICKNESS)
                            .bg(colors.border),
                    );
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .bottom(0.0)
                            .w(STROKE_THICKNESS)
                            .bg(colors.border),
                    );
                    ui.container(
                        Style::row()
                            .absolute()
                            .right(0.0)
                            .top(0.0)
                            .bottom(0.0)
                            .w(STROKE_THICKNESS)
                            .bg(colors.border),
                    );
                    ui.text(label).text_size(13).truncate().text_color(fg);
                } else if active && matches!(style, VscEditorTabStyle::Classic) {
                    ui.container(Style::column().h_fill().justify_between()).children(|ui| {
                        ui.container(Style::row().w_fill().h(2.0).bg(colors.accent));
                        ui.text(label).text_size(13).truncate().text_color(fg);
                        ui.container(Style::row().w_fill().h(1.0));
                    });
                } else {
                    ui.text(label).text_size(13).truncate().text_color(fg);
                }
            });
        let post_close_hovered = post_menu_close_hover_pointer()
            .is_some_and(|(px, py)| super::pixel_bounds(resp.rect()).contains(px, py));
        if resp.hovered() || post_close_hovered {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if post_close_hovered {
            clear_post_menu_close_hover_pointer();
            ui.request_repaint();
        }
        resp
    }
}

/// Visible prefix of a composite bar, with an optional active tab from the tail.
#[derive(Clone, Copy)]
pub struct FittingTabs {
    prefix: usize,
    active: Option<usize>,
}

impl FittingTabs {
    /// Visual position after overflow, or None when the tab belongs in the menu.
    pub fn position(self, index: usize) -> Option<usize> {
        (index < self.prefix || self.active == Some(index)).then_some(index.min(self.prefix))
    }
}

/// compositeBar.ts:534–596 keeps the active tab when the overflow button fits beside it.
pub fn fitting_tabs(
    widths: impl Iterator<Item = f32> + Clone,
    active: Option<usize>,
    limit: f32,
    overflow: f32,
) -> FittingTabs {
    let mut total = 0.;
    let mut active_width = 0.;
    let mut count = 0;
    for width in widths.clone() {
        if active == Some(count) {
            active_width = width;
        }
        total += width;
        count += 1;
    }
    let active = active.filter(|&i| i < count);
    if total <= limit {
        return FittingTabs { prefix: count, active };
    }
    let mut remaining = limit - overflow - active_width;
    if remaining < 0. {
        return FittingTabs { prefix: 0, active: None };
    }
    let prefix = widths.enumerate().take_while(|&(i, width)| {
        if Some(i) != active {
            remaining -= width;
        }
        remaining >= 0.
    }).count();
    FittingTabs { prefix, active }
}

/// Locked VS Code panel composite tab primitive (Problems / Output / Debug Console / Terminal).
pub struct VscPanelTab;

impl VscPanelTab {
    /// Expected logical height (`32px` modern, `35px` classic).
    #[must_use]
    pub const fn height(is_modern: bool) -> f32 {
        if is_modern {
            PANEL_TAB_MODERN_HEIGHT
        } else {
            PANEL_TAB_CLASSIC_HEIGHT
        }
    }

    /// Renders a panel composite tab with optional diagnostic badge count.
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        is_modern: bool,
        active: bool,
        badge_count: Option<u32>,
        colors: VscTabColors,
    ) -> Response {
        let h = Self::height(is_modern);
        let fg = if active { colors.active_fg } else { colors.inactive_fg };
        let mut s = Style::row().h(h).px(8.0).gap(4.0).items_center();
        if is_modern {
            s = s.rounded(PANEL_TAB_RADIUS);
            if active {
                s = s.bg(colors.active_bg);
            }
        }
        let (_, resp) = ui
            .container(s)
            .hover(|st| if active { st } else { st.bg(colors.hover_bg) })
            .children_with_response(|ui| {
                ui.container(Style::column().h_fill().justify_between()).children(|ui| {
                    ui.container(Style::row().gap(4.0).items_center().h(h - 2.0)).children(|ui| {
                        ui.text(label).text_size(11).text_color(fg);
                        if let Some(count) = badge_count
                            && count > 0
                        {
                            let mut buf = [0u8; 16];
                            let text = format_u32_stack(count, &mut buf);
                            ui.container(
                                Style::row()
                                    .h(16.0)
                                    .min_w(16.0)
                                    .px(4.0)
                                    .rounded(8.0)
                                    .bg(colors.hover_bg)
                                    .center(),
                            )
                            .children(|ui| {
                                ui.text(text).text_size(10).text_color(colors.active_fg);
                            });
                        }
                    });
                    if !is_modern && active {
                        ui.container(Style::row().w_fill().h(STROKE_THICKNESS).bg(colors.accent));
                    }
                });
            });
        let post_close_hovered = post_menu_close_hover_pointer()
            .is_some_and(|(px, py)| super::pixel_bounds(resp.rect()).contains(px, py));
        if resp.hovered() || post_close_hovered {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if post_close_hovered {
            clear_post_menu_close_hover_pointer();
            ui.request_repaint();
        }
        resp
    }
}

fn format_u32_stack(mut val: u32, buf: &mut [u8; 16]) -> &str {
    if val == 0 {
        return "0";
    }
    let mut i = buf.len();
    while val > 0 {
        i -= 1;
        buf[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}

// hoverService.ts resolveMouseStyleHoverTarget and hoverWidget.ts computeYCordinate.
// File labels use the managed delay and a compact card without an arrow.
pub(crate) fn resource_hover(
    ui: &mut Ui<'_>,
    anchor: &Response,
    path: impl std::fmt::Display,
    delay: std::time::Duration,
    tab_seam: Option<f32>,
    backdrop: impl FnOnce(&mut Ui<'_>, cpui::Rect) -> Option<cpui::Bitmap>,
) {
    use std::fmt::Write;
    if !super::VscHoverTooltip::should_show_label(
        ui,
        anchor,
        delay,
        Some(if tab_seam.is_some() { super::HoverGroup::EditorTabs } else { super::HoverGroup::Breadcrumbs }),
        &path,
    ) {
        return;
    }
    let mut text = super::kbd::StackBuf::<1024>::new();
    let (w, h) = ui.window_size();
    let r = anchor.rect();
    // iconLabel.ts:268 and multiEditorTabsControl.ts:1049 override the resource target for tabs.
    let (x, below, max_width) = if let Some(seam) = tab_seam {
        let Some((x, _)) = super::tooltip::anchor_pointer() else { return };
        (x, r.bottom() - seam, (w - 18.0).clamp(1.0, 500.0))
    } else {
        // Anchor at the item center. Reserve compact padding within the hoverWidget.css:34 cap.
        (r.x + r.w / 2.0, r.bottom(), ((w - 2.0).min(500.0) - 16.0).max(1.0))
    };
    let complete = write!(text, "{path}").is_ok();
    let measured = if complete {
        ui.font_system().measure(cpui::Font::ui(12.0), text.as_str())
    } else {
        max_width
    };
    let width = measured.min(max_width) + 18.0;
    let height = 6.0 + 19.0 * (measured / max_width).ceil().max(1.0);
    let left = (x.round() + 10.0).min((w - width - 2.0).max(0.0));
    let top = if below + height > h { (r.y - height).max(0.0) } else { below };

    // roundedCorners.css:200 overrides hover.css's 5px radius in Modern UI.
    let pal = super::VscPalette::current();
    let radius = if pal.modern_ui { super::CORNER_RADIUS_LARGE } else { 5.0 };
    let bg = pal.hover_widget_bg;
    let edge = pal.hover_widget_border;
    // hover.css paints the border over the widget background.
    let border = bg.mix(edge.alpha(1.0), edge.a);
    // hover.css:47–48 compact contents padding is 2px 8px inside the 1px border.
    let card = Style::column()
        .max_w(max_width + 18.0)
        .rounded(radius)
        .border(STROKE_THICKNESS, border)
        .p(STROKE_THICKNESS);
    let shadow = pal.widget_shadow.alpha(0.14); // style.css --vscode-shadow-lg
    let card_rect = super::VscHoverTooltip::leaving_label()
        .map_or(cpui::Rect::new(left, top, width.round(), height), |(card, _)| card);
    let bounds = card_rect.inset(STROKE_THICKNESS, STROKE_THICKNESS);
    if complete {
        super::VscHoverTooltip::remember_label(text.as_str(), card_rect, r);
    }
    let glass = if pal.modern_ui { backdrop(ui, bounds) } else { None };
    let card = card.bg(if glass.is_some() { border } else if pal.modern_ui { bg.alpha(1.0) } else { bg });
    ui.overlay(cpui::Place::Edge(cpui::Side::Left))
        .offset(card_rect.x, card_rect.y)
        .rounded(radius)
        .shadow(12, 0, shadow)
        .children(|ui| {
            ui.container(card).children(|ui| {
                if let Some(layer) = glass {
                    // frostedGlass.css:156–174 clips the filtered layer to the padding box.
                    ui.container(Style::row().absolute().inset(STROKE_THICKNESS)).children(|ui| {
                        ui.image(&layer).size(cpui::Sizing::FILL, cpui::Sizing::FILL);
                    });
                }
                ui.container(Style::column().px(8).py(2)).children(|ui| {
                    ui.text(path).text_size(12).line_height(19).text_color(pal.hover_widget_fg);
                });
            });
        });
}
