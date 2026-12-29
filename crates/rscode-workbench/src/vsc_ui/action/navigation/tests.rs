use super::*;
use crate::{WorkbenchApp, vsc_ui::action};
use cpui::Shortcut;
use cpui_test::Harness;

#[derive(Default)]
struct Bars {
    app: WorkbenchApp,
    ids: [Option<Id>; 5],
    clicks: [usize; 5],
    modal: bool,
    dropdown: bool,
    hide_last: bool,
    first: Rect,
}

impl cpui::App for Bars {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        floating_menu::begin_frame(ui);
        action::begin_frame(ui);
        let consumed = if self.modal {
            navigate_in(ui, true, "modal")
        } else {
            navigate(ui, true)
        };
        if consumed {
            assert!(ui.input().keys.is_empty());
            assert!(ui.input().shortcuts.is_empty());
        }
        ui.row().children(|ui| {
            for index in 0..5 {
                if self.hide_last && index == 2 {
                    continue;
                }
                let (_, r) = ui.key(index, |ui| {
                    ui.container(Style::row().size(22, 22))
                        .children_with_response(|_| {})
                });
                if index == 0 {
                    self.first = r.rect();
                }
                self.ids[index] = Some(r.id());
                let hit = if index < 3 {
                    button(ui, &r, "title", index != 1)
                } else {
                    vertical_button(ui, &r, "modal", true)
                };
                self.clicks[index] += usize::from(hit);
                if self.dropdown && index == 0 {
                    floating_menu::vsc_dropdown_menu(ui, &r, |menu| {
                        menu.item("Open");
                    });
                }
            }
        });
        action::finish(ui, &mut self.app);
        floating_menu::finish_frame(ui);
    }
}

#[test]
fn one_stop_per_bar_skips_disabled_and_remembers_last_item() {
    let mut h = Harness::new(Bars::default());
    h.settle();
    let ids = h.app.ids;
    h.key(Key::Tab);
    assert_eq!(keyboard_focus(), ids[0]);
    h.key(Key::Right);
    assert_eq!(keyboard_focus(), ids[2]);
    h.key(Key::Space);
    h.key(Key::Tab);
    assert_eq!(keyboard_focus(), ids[3]);
    assert_eq!(focused_group(), Some("modal"));
    h.key(Key::Right);
    assert_eq!(keyboard_focus(), ids[3]);
    h.key(Key::Up);
    assert_eq!(keyboard_focus(), ids[4]);
    h.key(Key::Enter);
    h.shortcut(Shortcut::new(Key::Tab).shift());
    assert_eq!(keyboard_focus(), ids[2]);
    h.key(Key::Home);
    assert_eq!(keyboard_focus(), ids[0]);
    h.key(Key::End);
    assert_eq!(keyboard_focus(), ids[2]);
    h.key(Key::Escape);
    assert_eq!(keyboard_focus(), None);
    assert_eq!(h.app.clicks, [0, 0, 1, 0, 1]);
    h.app.hide_last = true;
    h.settle();
    h.key(Key::Tab);
    assert_eq!(keyboard_focus(), ids[0]);
    h.key(Key::Left);
    assert_eq!(keyboard_focus(), ids[0]);
    let r = h.app.first;
    h.click_at((r.x + 11., r.y + 11.));
    assert_eq!(keyboard_focus(), None);
    assert_eq!(h.app.clicks[0], 1);
}

#[test]
fn modal_drops_background_focus_and_returns_tab_to_native_widgets() {
    let mut h = Harness::new(Bars::default());
    h.settle();
    h.key(Key::Tab);
    h.app.modal = true;
    h.frame();
    assert_eq!(keyboard_focus(), None);
    h.key(Key::Tab);
    assert_eq!(keyboard_focus(), h.app.ids[3]);
    h.key(Key::Tab);
    assert_eq!(keyboard_focus(), None);
}

#[test]
fn menu_owns_escape_and_returns_to_the_visible_keyboard_ring() {
    let mut h = Harness::new(Bars {
        dropdown: true,
        ..Default::default()
    });
    h.settle();
    let r = h.app.first;
    let edge = r.y as usize * h.snapshot().width as usize + (r.x + 10.) as usize;
    let before = h.snapshot().pixels[edge];
    h.key(Key::Tab);
    assert_ne!(before, h.snapshot().pixels[edge]);
    h.key(Key::Enter);
    h.settle();
    assert!(floating_menu::active_menu_rect().is_some());
    h.key(Key::Escape);
    h.settle();
    assert!(floating_menu::active_menu_rect().is_none());
    assert_eq!(keyboard_focus(), h.app.ids[0]);
    assert_ne!(before, h.snapshot().pixels[edge]);
    h.key(Key::Escape);
    assert_eq!(keyboard_focus(), None);
    assert_eq!(before, h.snapshot().pixels[edge]);
}
