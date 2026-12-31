//! notificationsViewer.ts:544–559 and button.ts:385–388. Button titles share
//! a hover delegate and use the same system face as the action labels.
use cpui::{Font, Response, Side, Ui};

use crate::vsc_ui::{STROKE_THICKNESS, VscHoverTooltip, VscPalette};

pub(super) fn show(ui: &mut Ui<'_>, button: &Response, label: &str, font: Font) {
    if !VscHoverTooltip::should_show_attached(ui, button) {
        return;
    }
    let anchor = button.rect();
    // hover.css:8–20,37–48. The 8px content padding is inside the border.
    let w = ui.window_size().0;
    let natural = ui.font_system().measure(font, label);
    let available = (w - 2. * (8. + STROKE_THICKNESS + 2.)).clamp(1., 700.);
    let text_w = natural.min(available);
    VscHoverTooltip::show_near(
        ui,
        (text_w + 18., 25.),
        anchor,
        Side::Bottom,
        |ui| {
            // Keep the CSS content width fractional while the glyph run rounds out.
            ui.row()
                .w(text_w + 2. * STROKE_THICKNESS)
                .px(STROKE_THICKNESS)
                .children(|ui| {
                    let title = ui
                        .text(label)
                        .font(font.kind)
                        .text_size(font.size)
                        .text_color(VscPalette::current().hover_widget_fg);
                    if natural > available {
                        title.w(available).truncate();
                    } else {
                        title.w(natural.ceil());
                    }
                });
        },
    );
}

#[test]
fn button_titles_wait_then_handoff_and_stay_dismissed_until_leave() {
    use crate::vsc_ui::{TOOLTIP_DELAY, active_tooltip_id};
    use cpui::Key;
    use cpui_test::{Harness, Role};
    use std::time::Duration;

    struct Buttons;
    impl cpui::App for Buttons {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.row().gap(10).children(|ui| {
                for name in ["Continue", "Cancel"] {
                    let (_, button) = ui.row().children_with_response(|ui| {
                        ui.text(name);
                    });
                    show(ui, &button, name, Font::ui(12.));
                }
            });
        }
    }
    let mut h = Harness::new(Buttons);
    h.settle();
    h.hover(Role::Label, "Continue");
    assert_eq!(h.all(Role::Label).len(), 2);
    h.advance(TOOLTIP_DELAY + Duration::from_millis(20));
    assert_eq!(h.all(Role::Label).len(), 3);
    assert!(active_tooltip_id().is_some());
    h.hover(Role::Label, "Cancel");
    assert_eq!(
        h.all(Role::Label)
            .iter()
            .filter(|e| e.name() == Some("Cancel"))
            .count(),
        2
    );
    h.key(Key::Escape);
    assert!(active_tooltip_id().is_none());
    h.advance(TOOLTIP_DELAY + Duration::from_millis(20));
    assert_eq!(h.all(Role::Label).len(), 2);
}
