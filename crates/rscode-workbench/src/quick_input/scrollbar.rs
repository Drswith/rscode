//! QuickInputController reuses the list, even when replacing its picker.
use std::time::Duration;

use cpui::{Rect, Ui};

use crate::vsc_ui::SCROLLBAR_HIDE_DELAY;

const REVEAL: Duration = Duration::from_millis(100);
const FADE: Duration = Duration::from_millis(800);

#[derive(Default)]
enum Visibility {
    #[default]
    Hidden,
    Layout(Duration),
    Hover,
    Leaving(Duration),
}

impl Visibility {
    // scrollableElement.ts:595–605,660–696 and scrollbars.css:12–28.
    // The scroll area owns wheel, drag and mouseover while mounted.
    fn update(&mut self, now: Duration, list: Option<bool>) -> Option<f32> {
        match list {
            Some(true) => *self = Self::Hover,
            Some(false) if matches!(self, Self::Hidden) => *self = Self::Layout(now),
            _ if matches!(self, Self::Hover) => *self = Self::Leaving(now),
            None if matches!(self, Self::Layout(_)) => *self = Self::Hidden,
            None if matches!(self, Self::Leaving(at) if now.saturating_sub(*at) >= FADE) => {
                *self = Self::Hidden
            }
            _ => {}
        }
        let elapsed = match *self {
            Self::Layout(at) => {
                let age = now.saturating_sub(at);
                if age < REVEAL {
                    return Some(age.div_duration_f32(REVEAL));
                }
                age.saturating_sub(SCROLLBAR_HIDE_DELAY)
            }
            Self::Leaving(at) => now.saturating_sub(at),
            Self::Hover | Self::Hidden => return None,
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

pub(super) fn fade(ui: &mut Ui<'_>, viewport: Option<Rect>, hover_enabled: bool) -> Option<f32> {
    let now = ui.elapsed();
    let list = viewport
        .map(|rect| hover_enabled && ui.pointer().is_some_and(|(x, y)| rect.contains(x, y)));
    let (opacity, wake) = ui.local_mut("quick-input-scrollbar", Visibility::default, |state| {
        let alpha = state.update(now, list);
        (alpha, state.wake(now))
    });
    if viewport.is_some()
        && let Some(delay) = wake
    {
        ui.request_repaint_after(delay);
    }
    opacity
}

#[test]
fn layout_reveals_then_fades_and_mouseleave_survives_reopening() {
    let mut state = Visibility::default();
    let ms = Duration::from_millis;
    assert_eq!(state.update(ms(0), Some(false)), Some(0.0));
    assert_eq!(state.update(ms(100), Some(false)), Some(1.0));
    assert_eq!(state.wake(ms(100)), Some(ms(400)));
    assert_eq!(state.update(ms(500), Some(false)), Some(1.0));
    assert_eq!(state.wake(ms(500)), Some(Duration::ZERO));
    assert_eq!(state.update(ms(900), Some(false)), Some(0.5));
    assert_eq!(state.update(ms(1300), Some(false)), None);
    assert_eq!(state.update(ms(1400), Some(true)), None);
    assert_eq!(state.update(ms(1800), None), Some(1.0));
    assert_eq!(state.update(ms(2200), Some(false)), Some(0.5));
    assert_eq!(state.update(ms(2600), Some(false)), None);
}
