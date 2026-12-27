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

const PANEL_SHOULDER_RADIUS: f32 = 6.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_modern_connected_panel_tab(
    ui: &mut Ui<'_>,
    id: u64,
    label: &str,
    active: bool,
    is_first: bool,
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
                let pad_left = if is_first { 19 } else { 16 };
                ui.container(Style::row().h_fill().pl(pad_left).pr(14).pt(1.0).gap(4).items_center())
                    .children(|ui| {
                        ui.text(label)
                            .text_size(13)
                            .font_medium()
                            .text_color(active_fg);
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
        let mut inner_resp = None;
        let (_, outer_resp) = ui
            .container(Style::row().h(slot_h).px(1.0).bg(inactive_bg).items_center())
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
                // Center a 24px pill in the 33px connected strip.
                let pill_style = VscInsetTabPillStyle {
                    slot_height: slot_h,
                    inset_y: 4.5,
                    pad_x: 14.0,
                    radius: 4.0,
                    bg: Color::hex(0x000000).alpha(0.0),
                    hover_bg: hover_pill_bg,
                    fg: inactive_fg,
                    hover_fg,
                    active: false,
                };
                inner_resp = Some(VscInsetTabPill::show(ui, id, pill_style, |ui, fg| {
                    ui.text(label)
                        .text_size(13)
                        .font_normal()
                        .text_color(fg);
                    if show_badge {
                        render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
                    }
                }));
            });
        ((), inner_resp.unwrap_or(outer_resp))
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
            ui.container(Style::row().w(1).h(12).bg(tab_divider))
                .children(|_| {});
        });
}

pub(super) fn render_panel_action_divider(ui: &mut Ui<'_>, tab_divider: Color) {
    ui.container(Style::row().w(5).h(22).center())
        .children(|ui| {
            ui.container(Style::row().w(1).h(14).bg(tab_divider))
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
