//! notificationsViewer.ts:544–559 and button.ts:385–388. Button titles share
//! a hover delegate and use the same system face as the action labels.
use std::time::Duration;

use cpui::{Font, Id, Key, Response, Side, Ui};

use crate::vsc_ui::{
    STROKE_THICKNESS, TOOLTIP_CARET_SIZE, TOOLTIP_DELAY, TOOLTIP_WARM_WINDOW, VscHoverTooltip,
    VscPalette,
};

#[derive(Default)]
struct ButtonHover {
    pending: Option<(Id, Duration)>,
    visible: Option<Id>,
    last_shown: Option<Duration>,
    locked: bool,
    dismissed: Option<Id>,
}

impl ButtonHover {
    fn update(
        &mut self,
        button: &Response,
        now: Duration,
        dismiss: bool,
        alt: bool,
    ) -> Option<Duration> {
        let id = button.id();
        if dismiss {
            self.visible = None;
            self.pending = None;
            self.locked = false;
            if button.hovered() {
                self.dismissed = Some(id);
            }
            return None;
        }
        self.locked |= alt && self.visible.is_some();
        if self.locked {
            return (self.visible == Some(id)).then_some(Duration::ZERO);
        }
        if !button.hovered() || crate::vsc_ui::is_tooltip_alt_locked() {
            if self.dismissed == Some(id) {
                self.dismissed = None;
            }
            if self.visible == Some(id) {
                self.visible = None;
                self.last_shown = Some(now);
            }
            if self.pending.is_some_and(|(key, _)| key == id) {
                self.pending = None;
            }
            return None;
        }
        if self.dismissed == Some(id) {
            return None;
        }
        if self.visible.is_none()
            && self
                .last_shown
                .is_none_or(|t| now.saturating_sub(t) >= TOOLTIP_WARM_WINDOW)
        {
            if self.pending.is_some_and(|(key, _)| key != id) {
                self.pending = None;
            }
            let (_, start) = *self.pending.get_or_insert((id, now));
            let wait = TOOLTIP_DELAY.saturating_sub(now.saturating_sub(start));
            if !wait.is_zero() {
                return Some(wait);
            }
        }
        self.pending = None;
        self.visible = Some(id);
        self.locked = alt;
        Some(Duration::ZERO)
    }
}

pub(super) fn show(ui: &mut Ui<'_>, button: &Response, label: &str, font: Font) {
    let now = ui.elapsed();
    let input = ui.input();
    let dismiss =
        button.clicked() || input.pressed || input.down || input.keys.contains(&Key::Escape);
    let alt = input.shortcuts.iter().any(|s| s.mods.alt);
    let wait = ui.local_mut("toast-button-hover", ButtonHover::default, |state| {
        state.update(button, now, dismiss, alt)
    });
    let Some(wait) = wait else { return };
    if !wait.is_zero() {
        ui.request_repaint_after(wait);
        return;
    }
    let anchor = button.rect();
    // hover.css:8–20,37–48. The 8px content padding is inside the border.
    // hoverWidget.ts:488–500 centers the integer clientWidth on the target.
    let (w, h) = ui.window_size();
    let natural = ui.font_system().measure(font, label);
    let available = (w - 2. * (8. + STROKE_THICKNESS + 2.)).clamp(1., 700.);
    let text_w = natural.min(available);
    let client = text_w + 16.;
    let x = (anchor.x + (anchor.w - client.round()) / 2.).floor();
    let x = if x < 0. { anchor.x + 2. } else { x };
    let x = x.min((w - client - 2. * STROKE_THICKNESS - 2.).max(0.));
    let below = anchor.y + anchor.h + TOOLTIP_CARET_SIZE;
    let height = 19. + 2. * (2. + STROKE_THICKNESS);
    let (y, side) = if below + height <= h {
        (below, Side::Bottom)
    } else {
        ((anchor.y - height - TOOLTIP_CARET_SIZE).max(0.), Side::Top)
    };
    VscHoverTooltip::show_at_with_caret(ui, (x, y), anchor, side, |ui| {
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
    });
}

#[test]
fn button_titles_wait_then_handoff_and_stay_dismissed_until_leave() {
    use cpui_test::{Harness, Role};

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
    h.hover(Role::Label, "Cancel");
    assert_eq!(
        h.all(Role::Label)
            .iter()
            .filter(|e| e.name() == Some("Cancel"))
            .count(),
        2
    );
    h.key(Key::Escape);
    h.advance(TOOLTIP_DELAY + Duration::from_millis(20));
    assert_eq!(h.all(Role::Label).len(), 2);
}
