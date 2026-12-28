//! QuickInputController reuses the list, even when replacing its picker.
use std::time::Duration;

use cpui::Ui;

use crate::vsc_ui::SCROLLBAR_HIDE_DELAY;

const REVEAL: Duration = Duration::from_millis(100);
const FADE: Duration = Duration::from_millis(800);

pub(super) enum List {
    Closed,
    Fits,
    Idle,
    Hovered,
}

#[derive(Default)]
enum Visibility {
    #[default]
    Hidden,
    Fits,
    Layout(Duration),
    Hover,
    Leaving(Duration),
    Closed(Duration),
}

impl Visibility {
    // scrollableElement.ts:595–605,660–696 and scrollbars.css:12–28.
    // The scroll area owns wheel, drag and mouseover while mounted.
    fn update(&mut self, now: Duration, list: List) -> Option<f32> {
        match list {
            // scrollbarVisibilityController.ts:75–95 starts hidden. Only an
            // overflow change on a mounted list is a layout reveal.
            List::Fits => *self = Self::Fits,
            List::Hovered => *self = Self::Hover,
            List::Idle => match *self {
                // No frames are due while closed. Expire the old fade on remount.
                Self::Closed(at) if now.saturating_sub(at) < FADE => *self = Self::Leaving(at),
                Self::Closed(_) => *self = Self::Hidden,
                Self::Fits => *self = Self::Layout(now),
                Self::Hover => *self = Self::Leaving(now),
                _ => {}
            },
            List::Closed => match *self {
                Self::Hover => *self = Self::Closed(now),
                Self::Leaving(at) => *self = Self::Closed(at),
                Self::Layout(_) | Self::Fits => *self = Self::Hidden,
                _ => {}
            },
        }
        let elapsed = match *self {
            Self::Layout(at) => {
                let age = now.saturating_sub(at);
                if age < REVEAL {
                    return Some(age.div_duration_f32(REVEAL));
                }
                age.saturating_sub(SCROLLBAR_HIDE_DELAY)
            }
            Self::Leaving(at) | Self::Closed(at) => now.saturating_sub(at),
            Self::Hover | Self::Hidden | Self::Fits => return None,
        };
        (elapsed < FADE).then(|| 1.0 - elapsed.div_duration_f32(FADE))
    }

    // VscScrollArea drives the intermediate frames, but holds at full opacity.
    fn wake(&self, now: Duration) -> Option<Duration> {
        match *self {
            Self::Layout(at) | Self::Leaving(at) if at == now => Some(Duration::ZERO),
            Self::Layout(at) if now >= at + REVEAL => (at + SCROLLBAR_HIDE_DELAY).checked_sub(now),
            _ => None,
        }
    }
}

pub(super) fn fade(ui: &mut Ui<'_>, list: List) -> Option<f32> {
    let now = ui.elapsed();
    let (opacity, wake) = ui.local_mut("quick-input-scrollbar", Visibility::default, |state| {
        let alpha = state.update(now, list);
        (alpha, state.wake(now))
    });
    if let Some(delay) = wake {
        ui.request_repaint_after(delay);
    }
    opacity
}

#[test]
fn layout_reveals_then_fades_and_mouseleave_survives_reopening() {
    let mut state = Visibility::default();
    let ms = Duration::from_millis;
    assert_eq!(state.update(ms(0), List::Fits), None);
    assert_eq!(state.update(ms(0), List::Idle), Some(0.0));
    assert_eq!(state.update(ms(100), List::Idle), Some(1.0));
    assert_eq!(state.wake(ms(100)), Some(ms(400)));
    assert_eq!(state.update(ms(500), List::Idle), Some(1.0));
    assert_eq!(state.wake(ms(500)), Some(Duration::ZERO));
    assert_eq!(state.update(ms(900), List::Idle), Some(0.5));
    assert_eq!(state.update(ms(1300), List::Idle), None);
    assert_eq!(state.update(ms(1400), List::Hovered), None);
    assert_eq!(state.update(ms(1800), List::Closed), Some(1.0));
    assert_eq!(state.update(ms(2200), List::Idle), Some(0.5));
    assert_eq!(state.update(ms(2600), List::Idle), None);
}

#[test]
fn stationary_open_and_expired_mouseleave_do_not_schedule_a_reveal() {
    let mut state = Visibility::default();
    for now in [Duration::ZERO, FADE + REVEAL] {
        assert_eq!(state.update(now, List::Idle), None);
        assert_eq!(state.wake(now), None);
        assert_eq!(state.update(now + REVEAL, List::Idle), None);
        assert_eq!(state.update(now + REVEAL, List::Hovered), None);
        assert_eq!(state.update(now + REVEAL, List::Closed), Some(1.0));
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
fn customize_layout_reveals_on_overflow_then_settles_until_pointer_entry() {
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
        let track = |h: &Harness<WorkbenchApp>| {
            let frame = h.snapshot();
            let x = (frame.width + crate::vsc_ui::QUICK_INPUT_WIDTH as u32) / 2 - 4;
            frame.pixels[(row.y as u32 * frame.width + x) as usize]
        };
        let shown = track(&h);
        h.advance(SCROLLBAR_HIDE_DELAY + FADE);
        let idle = track(&h);
        assert_ne!(shown, idle, "{theme}");
        h.advance(FADE);
        assert_eq!(track(&h), idle, "{theme}");
        h.move_to((row.x, row.y));
        h.advance(REVEAL);
        assert_eq!(track(&h), shown, "{theme}");
    }
}
