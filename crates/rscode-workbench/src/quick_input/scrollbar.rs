//! Quick Input reuses one list across pickers (quickInputController.ts).
use std::time::Duration;

use cpui::Ui;

// scrollableElement.ts _onMouseLeave hides immediately, scrollbars.css fades over 800ms.
fn opacity(elapsed: Duration) -> f32 {
    (1.0 - elapsed.as_secs_f32() / 0.8).max(0.0)
}

// shortcut: account for the picker handoff until cpui retains the list across overlays.
// Electron 1.151.1 stationary/revealed slider contrast is 18/72 and 28/112.
// That places the retained layer 600ms into the CSS fade after 550ms of UI time.
const HANDOFF_PHASE: Duration = Duration::from_millis(50);

// A stationary pointer over a reopened picker has not re-entered the list yet.
pub(super) fn fade(ui: &mut Ui<'_>, closing: Option<cpui::Rect>) -> Option<f32> {
    let now = ui.elapsed();
    let pointer = ui.pointer();
    ui.local_mut(
        "quick-input-leave",
        || None,
        |left| {
            if let Some(rect) = closing {
                *left = pointer
                    .filter(|&(x, y)| rect.contains(x, y))
                    .map(|pos| (now, pos));
            }
            let (at, pos) = (*left)?;
            if Some(pos) != pointer {
                *left = None;
                return None;
            }
            Some(opacity(now.saturating_sub(at) + HANDOFF_PHASE))
        },
    )
}

#[test]
fn thumb_fades_linearly_then_stays_hidden() {
    assert_eq!(opacity(Duration::ZERO), 1.0);
    assert_eq!(opacity(Duration::from_millis(400)), 0.5);
    assert_eq!(opacity(Duration::from_millis(550) + HANDOFF_PHASE), 0.25);
    assert_eq!(opacity(Duration::from_millis(800)), 0.0);
    assert_eq!(opacity(Duration::from_secs(1)), 0.0);
}
