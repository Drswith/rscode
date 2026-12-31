//! Panel header tabs and toolbar primitives (ADR-0014).

use cpui::{Color, Response, Style, Ui};

use crate::vsc_ui::VscInsetTabPillStyle;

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
pub(super) fn render_modern_pill_panel_tab(
    ui: &mut Ui<'_>,
    id: u64,
    hovered: bool,
    label: &str,
    icon: Option<&str>,
    pill: VscInsetTabPillStyle,
    count: usize,
    badge_bg: Color,
    badge_fg: Color,
) -> Response {
    // Keep the full slot clickable, including the gap between adjacent fills.
    let slot = Style::row().h(pill.slot_height).px(pill.pad_x).gap(4).items_center();
    ui.key(id, |ui| {
        ui.container(slot).children_with_response(|ui| {
            if pill.active || hovered {
                ui.container(pill.surface(hovered).absolute().top(pill.inset_y).left(2).right(2));
            }
            let fg = if hovered && !pill.active { pill.hover_fg } else { pill.fg };
            panel_label(ui, label, icon, fg, true);
            if count > 0 {
                render_problem_count_badge(ui, count, badge_bg, badge_fg);
            }
        }).1
    })
}

pub(super) fn panel_label(ui: &mut Ui<'_>, label: &str, icon: Option<&str>, fg: Color, modern: bool) {
    if let Some(glyph) = icon.and_then(crate::vsc_ui::codicon_glyph) {
        ui.text(glyph).font(crate::vsc_ui::active_codicon_font()).text_size(16).text_color(fg);
    } else if modern {
        // tabs.css:924–928 uses the same regular body face in both states.
        // Measure and draw with the exact same active system font (zero SF Pro vs Font::ui split).
        let font = crate::vsc_ui::system_font::system_font();
        let width = crate::vsc_ui::floating_menu::text_width(ui, label).round();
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
