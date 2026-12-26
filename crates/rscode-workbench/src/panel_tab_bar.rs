//! Bottom panel connected/classic tab bar primitives extracted from `panels_shell.rs`.

use cpui::{Color, Response, Style, Ui};

const PANEL_SHOULDER_RADIUS: f32 = 6.0;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_modern_connected_panel_tab(
    ui: &mut Ui<'_>,
    label: &str,
    active: bool,
    prev_is_active: bool,
    next_is_active: bool,
    slot_h: f32,
    active_bg: Color,
    inactive_bg: Color,
    card_border: Color,
    hover_bg: Color,
    active_fg: Color,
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
                ui.container(Style::row().h_fill().px(10).gap(4).items_center())
                    .children(|ui| {
                        ui.text(label)
                            .text_size(11)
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
        ui.container(
            Style::row()
                .h(slot_h)
                .px(10)
                .gap(4)
                .bg(inactive_bg)
                .rounded_t(r)
                .items_center(),
        )
        .hover(|s| s.bg(hover_bg))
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
            ui.text(label)
                .text_size(11)
                .font_medium()
                .text_color(inactive_fg);
            if show_badge {
                render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
            }
        })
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
