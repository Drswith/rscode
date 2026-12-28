//! scmHistoryViewPane.ts::_getHoverOptions and scm.css .history-item-hover.
//! Sibling rows share a warm hover, while action icons have their own text.
use crate::vsc_ui::tooltip::current_hover_delay;
use crate::vsc_ui::{HoverGroup, TOOLTIP_CARET_SIZE, VscHoverTooltip, VscPalette};
use cpui::{Response, Side, Ui};
use rscode_workspace::GitHistoryCommit;

pub(super) fn show(ui: &mut Ui<'_>, row: &Response, commit: &GitHistoryCommit) {
    if !VscHoverTooltip::should_show_in_group(
        ui,
        row,
        current_hover_delay(),
        HoverGroup::ScmHistory,
    ) {
        return;
    }
    let pal = VscPalette::current();
    let anchor = row.rect();
    let (w, h) = ui.window_size();
    let font = cpui::Font::new(crate::vsc_ui::system_font::system_font().kind, 12.);
    let mut natural = ui.font_system().measure(font, &commit.author)
        + 12.
        + ui.font_system().measure(font, &commit.date);
    for line in [&commit.subject, &commit.stats] {
        natural = natural.max(ui.font_system().measure(font, line));
    }
    let width = natural.ceil().clamp(120., 500.).min((w - 22.).max(1.));
    let rows = if commit.stats.is_empty() { 3. } else { 4. };
    let height = rows * 19. + (rows - 1.) * 4.;
    let outer = (width + 18., height + 6.);
    let right = anchor.x + anchor.w + TOOLTIP_CARET_SIZE;
    let (x, side) = if right + outer.0 <= w {
        (right, Side::Right)
    } else {
        (
            (anchor.x - outer.0 - TOOLTIP_CARET_SIZE).max(0.),
            Side::Left,
        )
    };
    let top = (anchor.y + (anchor.h - outer.1) * 0.5).clamp(0., (h - outer.1).max(0.));
    VscHoverTooltip::show_at_with_caret(ui, (x, top), outer, anchor, side, |ui| {
        // Clipped flex children have no intrinsic height. The body must use
        // the same measured content box that positioned its caret.
        ui.column()
            .size(width, height)
            .gap(4)
            .overflow_hidden()
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .h(19)
                    .gap(8)
                    .items_center()
                    .children(|ui| {
                        ui.text(commit.author.as_str())
                            .font(font.kind)
                            .text_size(font.size)
                            .font_semibold()
                            .truncate()
                            .text_color(pal.hover_widget_fg);
                        ui.text(commit.date.as_str())
                            .font(font.kind)
                            .text_size(font.size)
                            .truncate()
                            .text_color(pal.hover_widget_fg);
                    });
                for line in std::iter::once(&commit.subject)
                    .chain((!commit.stats.is_empty()).then_some(&commit.stats))
                {
                    ui.text(line.as_str())
                        .font(font.kind)
                        .text_size(font.size)
                        .line_height(19)
                        .w_fill()
                        .truncate()
                        .text_color(pal.hover_widget_fg);
                }
                ui.row()
                    .w_fill()
                    .h(19)
                    .gap(8)
                    .items_center()
                    .children(|ui| {
                        ui.text(commit.short_hash.as_str())
                            .mono()
                            .text_size(font.size)
                            .text_color(pal.hover_widget_fg);
                        for reference in &commit.refs {
                            ui.text(reference.name.as_str())
                                .font(font.kind)
                                .text_size(font.size)
                                .truncate()
                                .text_color(pal.hover_widget_fg);
                        }
                    });
            });
    });
}
