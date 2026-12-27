//! Bottom panel connected/classic tab bar primitives extracted from `panels_shell.rs`.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/panel/media/panelpart.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/connectedPaneTabs.css`
//!
//! Modern UI invariant: ONLY the active panel tab renders `.rounded_t(6.0)` + concave shoulders.
//! Inactive panel tab hover renders a `22px` high (`5px` top/bottom margin inside `32px` slot)
//! uniform 4-corner [`VscInsetTabPill`] (`#313233` Dark 2026 / `#DDDDE0` Light 2026).

use cpui::{Color, Response, Style, Ui};

use crate::vsc_ui::{VscInsetTabPill, VscInsetTabPillStyle};

const PANEL_SHOULDER_RADIUS: f32 = crate::vsc_ui::CORNER_RADIUS_MEDIUM + crate::vsc_ui::STROKE_THICKNESS;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_modern_connected_panel_tab(
    ui: &mut Ui<'_>,
    id: u64,
    label: &str,
    icon: Option<&str>,
    active: bool,
    prev_is_active: bool,
    next_is_active: bool,
    slot_h: f32,
    active_bg: Color,
    inactive_bg: Color,
    card_border: Color,
    hover_pill_bg: Color,
    active_fg: Color,
    hover_fg: Color,
    inactive_fg: Color,
    show_badge: bool,
    problems_total: usize,
    badge_bg: Color,
    badge_fg: Color,
) -> ((), Response) {
    let r = PANEL_SHOULDER_RADIUS;
    if active {
        // layout/panel.rs starts the strip at this key, inside the card stroke.
        let first = id == 0x7a00_0000;
        if first {
            let inset = crate::shell_metrics::DEFAULT_CARD_SPACING - 2.0;
            ui.container(Style::row().w(inset).h(slot_h).bg(active_bg));
        }
        ui.container(Style::row().h(slot_h).bg(active_bg).items_center())
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .top(r)
                        .bottom(r)
                        .w(1.0)
                        .bg(card_border),
                );
                render_panel_convex_top_corner(ui, true, active_bg, inactive_bg, card_border);
                // connectedPaneTabs.css uses 16px inline padding inside the card edge.
                ui.container(Style::row().h_fill().pl(if first { 17 } else { 16 }).pr(16).gap(4).items_center())
                    .children(|ui| {
                        panel_label(ui, label, icon, active_fg, Some(true));
                        if show_badge {
                            render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
                        }
                    });
                ui.container(
                    Style::row()
                        .absolute()
                        .right(0.0)
                        .top(r)
                        .bottom(r)
                        .w(1.0)
                        .bg(card_border),
                );
                render_panel_convex_top_corner(ui, false, active_bg, inactive_bg, card_border);
            })
    } else {
        let (slot_resp, _) = ui
            .container(Style::row().h(slot_h).pl(if prev_is_active { 2 } else { 1 }).pr(1).bg(inactive_bg).items_center())
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .bottom(0.0)
                        .h(1.0)
                        .bg(card_border),
                );
                if prev_is_active {
                    render_panel_concave_shoulder(ui, true, active_bg, inactive_bg, card_border);
                }
                if next_is_active {
                    render_panel_concave_shoulder(ui, false, active_bg, inactive_bg, card_border);
                }
                // ADR-0012 §2.5 excludes the 1px seam from the 32px rail.
                let pill_style = VscInsetTabPillStyle {
                    slot_height: crate::vsc_ui::PANEL_TAB_MODERN_HEIGHT,
                    inset_y: 5.0,
                    pad_x: 14.0,
                    radius: 4.0,
                    bg: crate::transparent(),
                    hover_bg: hover_pill_bg,
                    fg: inactive_fg,
                    hover_fg,
                    active: false,
                };
                VscInsetTabPill::render(ui, id, pill_style, true, |ui, fg| {
                    panel_label(ui, label, icon, fg, Some(false));
                    if show_badge {
                        render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
                    }
                })
            });
        ((), slot_resp)
    }
}

pub(super) fn panel_label(ui: &mut Ui<'_>, label: &str, icon: Option<&str>, fg: Color, modern_active: Option<bool>) {
    if let Some(glyph) = icon.and_then(crate::vsc_ui::codicon_glyph) {
        ui.text(glyph).font(crate::vsc_ui::active_codicon_font()).text_size(16).text_color(fg);
    } else if modern_active == Some(true) {
        let width = crate::vsc_ui::floating_menu::text_width(ui, label).ceil();
        let ink = ui.font_system().measure(cpui::Font::ui(13.0), label).ceil();
        ui.container(Style::row().w(width).items_center()).children(|ui| {
            ui.text(label).w(ink).text_size(13).font_normal().text_color(fg);
        });
    } else if modern_active.is_some() {
        // tabs.css:926 uses regular body text for both states.
        ui.text(label).text_size(13).font_normal().text_color(fg);
    } else {
        ui.text(label).text_size(11).font_semibold().text_color(fg);
    }
}

pub(super) fn render_panel_tab_divider(
    ui: &mut Ui<'_>,
    tab_h: f32,
    rail_bg: Color,
    card_border: Color,
    tab_divider: Color,
) {
    ui.container(Style::row().w(1).h(tab_h).bg(rail_bg).center())
        .children(|ui| {
            ui.container(
                Style::row()
                    .absolute()
                    .left(0.0)
                    .right(0.0)
                    .bottom(0.0)
                    .h(1.0)
                    .bg(card_border),
            );
            ui.container(Style::row().w(1).h(16).bg(tab_divider))
                .children(|_| {});
        });
}

pub(super) fn render_panel_action_divider(ui: &mut Ui<'_>, tab_divider: Color) {
    // actionbar.css: 1px separator with a 4px horizontal margin.
    let margin = if crate::vsc_ui::VscPalette::current().modern_ui { 2 } else { 4 };
    ui.container(Style::row().w(1 + 2 * margin).h(22).center())
        .children(|ui| {
            ui.container(Style::row().w(1).h(16).bg(tab_divider))
                .children(|_| {});
        });
}

pub(super) fn render_panel_concave_shoulder(
    ui: &mut Ui<'_>,
    on_left_edge: bool,
    active_bg: Color,
    inactive_bg: Color,
    card_border: Color,
) {
    let r = PANEL_SHOULDER_RADIUS;
    let d = r * 2.0;
    let (box_style, circle_style) = if on_left_edge {
        (
            Style::row()
                .absolute()
                .left(-1.0)
                .bottom(0.0)
                .size(r + 1.0, r)
                .bg(active_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(0.0)
                .top(-r)
                .size(d, d)
                .rounded(r)
                .bg(inactive_bg)
                .border(1.0, card_border),
        )
    } else {
        (
            Style::row()
                .absolute()
                .right(-1.0)
                .bottom(0.0)
                .size(r + 1.0, r)
                .bg(active_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(-r + 1.0)
                .top(-r)
                .size(d, d)
                .rounded(r)
                .bg(inactive_bg)
                .border(1.0, card_border),
        )
    };
    ui.container(box_style).children(|ui| {
        ui.container(circle_style);
    });
}

fn render_panel_convex_top_corner(
    ui: &mut Ui<'_>,
    on_left: bool,
    active_bg: Color,
    inactive_bg: Color,
    card_border: Color,
) {
    let r = PANEL_SHOULDER_RADIUS;
    let d = r * 2.0;
    let (box_style, circle_style) = if on_left {
        (
            Style::row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(r, r)
                .bg(inactive_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(d, d)
                .rounded(r)
                .bg(active_bg)
                .border(1.0, card_border),
        )
    } else {
        (
            Style::row()
                .absolute()
                .right(0.0)
                .top(0.0)
                .size(r, r)
                .bg(inactive_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(-r)
                .top(0.0)
                .size(d, d)
                .rounded(r)
                .bg(active_bg)
                .border(1.0, card_border),
        )
    };
    ui.container(box_style).children(|ui| {
        ui.container(circle_style);
    });
}

pub(super) fn render_problem_count_badge(
    ui: &mut Ui<'_>,
    count: usize,
    bg: Color,
    fg: Color,
) {
    let mut buf = [0u8; 20];
    let text = format_usize_stack(count, &mut buf);
    ui.container(
        Style::row()
            .h(16)
            .min_w(16)
            .px(4)
            .rounded(8)
            .bg(bg)
            .center(),
    )
    .children(|ui| {
        ui.text(text).text_size(10).font_medium().text_color(fg);
    });
}

fn format_usize_stack(mut val: usize, buf: &mut [u8; 20]) -> &str {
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
