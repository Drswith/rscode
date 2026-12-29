//! Bottom panel connected/classic tab bar primitives extracted from `panels_shell.rs`.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/panel/media/panelpart.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/connectedPaneTabs.css`
//!
//! Modern UI invariant: ONLY the active panel tab renders `.rounded_t(6.0)` + concave shoulders.
//! Inactive panel tab hover renders a `22px` high (`5px` top/bottom margin inside `32px` slot)
//! uniform 4-corner [`VscInsetTabPillStyle`] (`#313233` Dark 2026 / `#DDDDE0` Light 2026).

use cpui::{Color, Response, Style, Ui};

use crate::vsc_ui::VscInsetTabPillStyle;

const PANEL_SHOULDER_RADIUS: f32 =
    crate::vsc_ui::CORNER_RADIUS_MEDIUM + crate::vsc_ui::STROKE_THICKNESS;

pub(super) fn panel_slot_width(ui: &Ui<'_>, modern: bool, icons: bool, label: &str, badge: usize) -> f32 {
    let width = match (icons, modern) {
        (true, true) => 16. + 20.,
        (true, false) => 16. + 20. + 4.,
        (false, true) => crate::vsc_ui::floating_menu::text_width(ui, label) + 32.,
        (false, false) => {
            let font = crate::vsc_ui::system_font::classic_panel_label_font();
            ui.font_system().measure(font, label) + font.letter_spacing + 20. + 4.
        }
    };
    if badge == 0 {
        return width.round();
    }
    let mut buf = [0; 20];
    let text = format_usize_stack(badge, &mut buf);
    let font = cpui::Font::ui(10.).weight(cpui::FontWeight::MEDIUM);
    width.round() + 4. + (ui.font_system().measure(font, text).ceil() + 8.).max(16.)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_modern_connected_panel_tab(
    ui: &mut Ui<'_>,
    id: u64,
    hovered: bool,
    carry: &mut f32,
    label: &str,
    icon: Option<&str>,
    active: bool,
    prev_is_active: bool,
    next_is_active: bool,
    show_left_divider: bool,
    slot_h: f32,
    active_bg: Color,
    inactive_bg: Color,
    card_border: Color,
    tab_divider: Color,
    hover_pill_bg: Color,
    active_fg: Color,
    hover_fg: Color,
    inactive_fg: Color,
    show_badge: bool,
    problems_total: usize,
    badge_bg: Color,
    badge_fg: Color,
) -> (cpui::Rect, Response) {
    let r = PANEL_SHOULDER_RADIUS;
    // connectedPaneTabs.css:162–190. All states own the same action item.
    let (pad, width) = if icon.is_some() {
        (10.0, 16.0)
    } else {
        (16.0, crate::vsc_ui::floating_menu::text_width(ui, label))
    };
    // The checked item's z-index owns its trailing fractional pixel. Carry the
    // remainder into the next slot so the label and menu center never move.
    let left = *carry;
    let end = left + width;
    let right = if active { end.ceil() } else { end.floor() } - end;
    *carry = -right;
    let bg = if active { active_bg } else { inactive_bg };
    let slot = Style::row()
        .h(slot_h)
        .pl(pad + left)
        .pr(pad + right)
        .gap(4)
        .bg(bg)
        .items_center();
    let (_, response) = ui.key(id, |ui| {
        ui.container(slot).children_with_response(|ui| {
            if active {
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
            } else {
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .bottom(0.0)
                        .h(1.0)
                        .bg(card_border),
                );
                if show_left_divider {
                    render_panel_tab_divider(ui, tab_divider);
                }
                if prev_is_active {
                    render_panel_concave_shoulder(ui, true, active_bg, inactive_bg, card_border);
                }
                if next_is_active {
                    render_panel_concave_shoulder(ui, false, active_bg, inactive_bg, card_border);
                }
                // tabs.css:894–903. The inset indicator never takes pointer input.
                if hovered {
                    let inset = if icon.is_some() { 6.0 } else { 2.0 };
                    let pill = VscInsetTabPillStyle {
                        slot_height: slot_h,
                        inset_y: if icon.is_some() { 4.0 } else { 5.0 },
                        hover_bg: hover_pill_bg,
                        ..Default::default()
                    };
                    ui.container(
                        pill.surface(true)
                            .absolute()
                            .top(pill.inset_y)
                            .left(inset + left)
                            .right(inset + right),
                    );
                }
            }
            let fg = if active {
                active_fg
            } else if hovered {
                hover_fg
            } else {
                inactive_fg
            };
            panel_label(ui, label, icon, fg, Some(active));
            if show_badge {
                render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
            }
        })
    });
    let mut item = response.rect();
    item.x += left;
    item.w -= left + right;
    (item, response)
}

pub(super) fn panel_label(ui: &mut Ui<'_>, label: &str, icon: Option<&str>, fg: Color, modern_active: Option<bool>) {
    if let Some(glyph) = icon.and_then(crate::vsc_ui::codicon_glyph) {
        ui.text(glyph).font(crate::vsc_ui::active_codicon_font()).text_size(16).text_color(fg);
    } else if modern_active.is_some() {
        // tabs.css:924–928 uses the same regular body face in both states.
        // Measure and draw with the exact same active system font (zero SF Pro vs Font::ui split).
        let font = crate::vsc_ui::system_font::system_font();
        let width = crate::vsc_ui::floating_menu::text_width(ui, label);
        let ink = ui.font_system().measure(font, label).ceil();
        ui.container(Style::row().w(width).items_center()).children(|ui| {
            ui.text(label)
                .w(ink)
                .font(font.kind)
                .letter_spacing(font.letter_spacing)
                .text_size(font.size)
                .font_normal()
                .text_color(fg);
        });
    } else {
        let font = crate::vsc_ui::system_font::classic_panel_label_font();
        ui.text(label)
            .font(font.kind)
            .letter_spacing(font.letter_spacing)
            .text_size(font.size)
            .font_normal()
            .text_color(fg);
    }
}

pub(super) fn render_panel_tab_divider(ui: &mut Ui<'_>, tab_divider: Color) {
    ui.container(Style::row().absolute().left(0.0).top(0.0).bottom(1.0).w(1.0).center())
        .children(|ui| {
            ui.container(Style::row().w(1).h(16).bg(tab_divider))
                .children(|_| {});
        });
}

pub(super) fn render_panel_action_divider(ui: &mut Ui<'_>) {
    // actionbar.css:89–97. In Modern the parent gap supplies the trailing margin
    // before global actions (padding.css:90–94).
    let pal = crate::vsc_ui::VscPalette::current();
    let trailing = if pal.modern_ui { 0 } else { 4 };
    ui.container(Style::row().pl(4).pr(trailing).h(22).items_center())
        .children(|ui| {
            ui.container(Style::row().w(1).h(16).bg(pal.disabled_fg))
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
