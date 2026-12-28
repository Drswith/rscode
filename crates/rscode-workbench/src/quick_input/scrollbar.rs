//! QuickInputController reuses the list, even when replacing its picker.
use std::time::Duration;

use cpui::Ui;

use crate::vsc_ui::SCROLLBAR_HIDE_DELAY;

const REVEAL: Duration = Duration::from_millis(100);
const FADE: Duration = Duration::from_millis(800);

pub(super) enum List {
    Closed,
    Fits,
    Idle(f32),
    Hovered(f32),
}

#[derive(Default)]
enum Visibility {
    #[default]
    Hidden,
    Fits,
    Layout(Duration),
    Hover,
    Leaving(Duration),
}

#[derive(Default)]
struct Scrollbar {
    visibility: Visibility,
    overflow_height: Option<f32>,
}

impl Scrollbar {
    // scrollableElement.ts:595–605,660–696 and scrollbars.css:12–28.
    // The scroll area owns wheel, drag and mouseover while mounted.
    fn update(&mut self, now: Duration, list: List) -> Option<f32> {
        match list {
            List::Fits => {
                self.overflow_height = None;
                self.visibility = Visibility::Fits;
            }
            List::Hovered(height) => {
                self.overflow_height = Some(height);
                self.visibility = Visibility::Hover;
            }
            List::Idle(height) => {
                // listView.ts updates scrollHeight on the reused ScrollableElement.
                // A dimension change starts a fresh reveal, even across hide/show.
                let changed = self
                    .overflow_height
                    .replace(height)
                    .is_some_and(|old| old != height);
                match self.visibility {
                    Visibility::Hover => self.visibility = Visibility::Leaving(now),
                    Visibility::Fits => self.visibility = Visibility::Layout(now),
                    _ if changed => self.visibility = Visibility::Layout(now),
                    _ => {}
                }
            }
            // quickInputController.ts:895–954. Keep dimensions, never a hover timer.
            List::Closed => self.visibility = Visibility::Hidden,
        }
        let elapsed = match self.visibility {
            Visibility::Layout(at) => {
                let age = now.saturating_sub(at);
                if age < REVEAL {
                    return Some(age.div_duration_f32(REVEAL));
                }
                age.saturating_sub(SCROLLBAR_HIDE_DELAY)
            }
            Visibility::Leaving(at) => now.saturating_sub(at),
            Visibility::Hover | Visibility::Hidden | Visibility::Fits => return None,
        };
        (elapsed < FADE).then(|| 1.0 - elapsed.div_duration_f32(FADE))
    }

    // VscScrollArea drives the intermediate frames, but holds at full opacity.
    fn wake(&self, now: Duration) -> Option<Duration> {
        match self.visibility {
            Visibility::Layout(at) | Visibility::Leaving(at) if at == now => Some(Duration::ZERO),
            Visibility::Layout(at) if now >= at + REVEAL => {
                (at + SCROLLBAR_HIDE_DELAY).checked_sub(now)
            }
            _ => None,
        }
    }
}

pub(super) fn fade(ui: &mut Ui<'_>, list: List) -> Option<f32> {
    let now = ui.elapsed();
    let (opacity, wake) = ui.local_mut("quick-input-scrollbar", Scrollbar::default, |state| {
        let alpha = state.update(now, list);
        (alpha, state.wake(now))
    });
    if let Some(delay) = wake {
        ui.request_repaint_after(delay);
    }
    opacity
}

#[test]
fn layout_and_mouseleave_fade_only_while_mounted() {
    let mut state = Scrollbar::default();
    let ms = Duration::from_millis;
    assert_eq!(state.update(ms(0), List::Fits), None);
    assert_eq!(state.update(ms(0), List::Idle(800.0)), Some(0.0));
    assert_eq!(state.update(ms(100), List::Idle(800.0)), Some(1.0));
    assert_eq!(state.wake(ms(100)), Some(ms(400)));
    assert_eq!(state.update(ms(500), List::Idle(800.0)), Some(1.0));
    assert_eq!(state.wake(ms(500)), Some(Duration::ZERO));
    assert_eq!(state.update(ms(900), List::Idle(800.0)), Some(0.5));
    assert_eq!(state.update(ms(1300), List::Idle(800.0)), None);
    assert_eq!(state.update(ms(1400), List::Hovered(800.0)), None);
    assert_eq!(state.update(ms(1400), List::Idle(800.0)), Some(1.0));
    assert_eq!(state.update(ms(1800), List::Idle(800.0)), Some(0.5));
    assert_eq!(state.update(ms(1800), List::Closed), None);
    assert_eq!(state.update(ms(2200), List::Idle(800.0)), None);
    assert_eq!(state.update(ms(2600), List::Idle(800.0)), None);
}

#[test]
fn changed_scroll_height_after_hide_starts_a_new_layout_reveal() {
    let mut state = Scrollbar::default();
    let ms = Duration::from_millis;
    state.update(ms(0), List::Hovered(800.0));
    state.update(ms(20), List::Closed);
    assert_eq!(state.update(ms(30), List::Idle(600.0)), Some(0.0));
    assert_eq!(state.update(ms(130), List::Idle(600.0)), Some(1.0));
    assert_eq!(state.update(ms(1330), List::Idle(600.0)), None);
}

#[test]
fn stationary_open_and_closed_hover_do_not_schedule_a_reveal() {
    let mut state = Scrollbar::default();
    for now in [Duration::ZERO, FADE + REVEAL] {
        assert_eq!(state.update(now, List::Idle(800.0)), None);
        assert_eq!(state.wake(now), None);
        assert_eq!(state.update(now + REVEAL, List::Idle(800.0)), None);
        assert_eq!(state.update(now + REVEAL, List::Hovered(800.0)), None);
        assert_eq!(state.update(now + REVEAL, List::Closed), None);
    }
}

#[test]
fn opening_under_a_stationary_pointer_keeps_the_track_clear_until_scrolling() {
    use crate::WorkbenchApp;
    use cpui::Shortcut;
    use cpui_test::{Harness, Setup};

    let mut h = Harness::with(
        Setup::new()
            .size(1024, 800)
            .fonts(cpui_test::fonts())
            .motion(false),
        WorkbenchApp::new(Vec::new()),
    );
    let pointer = (512.0, 100.0);
    h.move_to(pointer);
    h.shortcut(Shortcut::command('p').shift());
    h.settle();
    let rect = h.app.quick_input_rect().unwrap();
    let track = |h: &Harness<WorkbenchApp>| {
        let frame = h.snapshot();
        let x = (rect.right() - 4.0) as u32;
        (rect.y as u32..rect.bottom() as u32)
            .map(|y| frame.pixels[(y * frame.width + x) as usize])
            .collect::<Vec<_>>()
    };
    let idle = track(&h);
    h.advance(REVEAL);
    assert_eq!(track(&h), idle);
    h.advance(SCROLLBAR_HIDE_DELAY + FADE);
    assert_eq!(track(&h), idle);
    // No intervening closed frame: Escape must end hover before the next shortcut.
    h.move_to((pointer.0, pointer.1 + 1.0));
    h.advance(REVEAL);
    assert_ne!(track(&h), idle);
    h.key(cpui::Key::Escape);
    h.shortcut(Shortcut::command('p').shift());
    h.advance(FADE + REVEAL);
    assert_eq!(track(&h), idle);
    h.scroll_at(pointer, 0.0, 50.0);
    h.settle();
    assert_ne!(track(&h), idle);
}

#[test]
fn replacing_a_filtered_picker_reveals_then_fades_the_new_scrollbar() {
    use crate::WorkbenchApp;
    use cpui::{Key, Shortcut};
    use cpui_test::{Harness, Role, Setup};

    for (theme, modern) in [
        ("Dark 2026", true),
        ("Light 2026", true),
        ("Default Dark Modern", false),
    ] {
        let mut app = WorkbenchApp::new(Vec::new());
        let settings = format!(
            r#"{{"workbench.colorTheme":"{theme}","workbench.experimental.modernUI":{modern}}}"#
        );
        app.apply_settings_jsonc(Some(&settings), None).unwrap();
        let mut h = Harness::with(
            Setup::new()
                .size(1024, 800)
                .fonts(cpui_test::fonts())
                .motion(false),
            app,
        );
        h.shortcut(Shortcut::command('p').shift());
        h.type_text("View: Customize Layout");
        h.settle();
        h.key(Key::Enter);
        h.frame();
        h.advance(REVEAL);
        let row = h.find(Role::Label, "Primary Side Bar").unwrap().rect();
        let x = (h.app.quick_input_rect().unwrap().right() - 4.0) as u32;
        let track = |h: &Harness<WorkbenchApp>| {
            let frame = h.snapshot();
            frame.pixels[(row.y as u32 * frame.width + x) as usize]
        };
        let initial = track(&h);
        h.advance(SCROLLBAR_HIDE_DELAY + FADE);
        let idle = track(&h);
        assert_ne!(initial, idle, "{theme}");
        h.advance(FADE);
        assert_eq!(track(&h), idle, "{theme}");
        h.move_to((row.x, row.y));
        h.advance(REVEAL);
        assert_eq!(track(&h), initial, "{theme}");
        h.move_to((x as f32, row.y));
        h.advance(REVEAL);
        let hover = h.app.active_theme().colors.widget_surface.scrollbar_slider_hover_background;
        let expected = hover.blend_over(rscode_theme::Rgba8::rgb(idle));
        assert_eq!(track(&h), 0xff00_0000 | expected.to_rgb_u32(), "{theme}");
    }
}
