//! Intrinsic sizes from base/browser/ui/menu/menu.ts:1522,1673,1895–1956.
use cpui::{Rect, Ui};

use super::VscMenuEntry;
use crate::vsc_ui::{FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_ROW_PAD_X, STROKE_THICKNESS};

pub(super) const FONT_SIZE: f32 = 13.0;
// menu.ts:1515 and workbench/browser/media/style.css (--vscode-shadow-lg).
pub(super) const SHADOW_BLUR: f32 = 12.0;
pub(super) const INDICATOR_SIZE: f32 = 16.0;
pub(super) const INDICATOR_PADDING: f32 = 1.8 * INDICATOR_SIZE;

pub(super) fn menu_width(ui: &Ui<'_>, entries: &[VscMenuEntry], dropdown: bool) -> f32 {
    // Both label and keybinding span (even empty) have 2em padding on each side.
    let chrome =
        2.0 * (STROKE_THICKNESS + FLOATING_MENU_ROW_PAD_X) + 4.0 * FLOATING_MENU_CHECK_GUTTER_WIDTH;
    let mut width = 160.0 + 2.0 * STROKE_THICKNESS;
    for entry in entries {
        let (label, suffix) = match entry {
            VscMenuEntry::Item {
                label, shortcut, ..
            } => (
                label,
                shortcut.as_deref().map_or(0.0, |s| text_width(ui, s)),
            ),
            VscMenuEntry::Submenu { label, .. } => {
                // The dropdown's measured 1.8em gutters absorb the glyph (menu.ts:1679).
                // Context menus reserve its advance too (03_03 and 03_09 DOM probes).
                let advance = if dropdown { 0. } else { INDICATOR_SIZE };
                (label, 2.0 * INDICATOR_PADDING + advance)
            }
            VscMenuEntry::Separator => continue,
        };
        width = width.max(chrome + text_width(ui, label) + suffix);
    }
    width
}

pub(crate) fn text_width(ui: &Ui<'_>, text: &str) -> f32 {
    let font = crate::vsc_ui::system_font::system_font();
    // CoreText includes the final tracking interval.
    if text.is_empty() {
        0.0
    } else {
        ui.font_system().measure(font, text) + font.letter_spacing
    }
}

// compositeBarActions.ts:681–688 uses the action container's bottom center.
pub(super) fn composite_anchor(r: cpui::Rect) -> (f32, f32) {
    ((r.x + r.w * 0.5).floor(), r.bottom().round())
}

// contextview.ts:302–318 reserves clearance only for mouse anchors.
pub(super) fn mouse_anchor((x, y): (f32, f32)) -> Rect {
    Rect::new(x, y.floor(), 2., 2.)
}

// layout.ts:67–84,116–155. Avoid the anchor on the primary axis, align
// on the other axis unless the first placement overlapped the anchor.
fn place(after: f32, before: f32, size: f32, viewport: f32) -> f32 {
    if after + size <= viewport {
        after.max(0.)
    } else if size <= before {
        (before - size).min((viewport - size).max(0.))
    } else {
        (viewport - size).max(0.)
    }
}

pub(super) fn menu_position(
    anchor: Rect,
    (width, height): (f32, f32),
    (win_w, win_h): (f32, f32),
    horizontal: bool,
) -> (f32, f32) {
    if horizontal {
        let x = place(anchor.right(), anchor.x, width, win_w);
        let y = if x < anchor.right() && x + width > anchor.x {
            place(anchor.bottom(), anchor.y, height, win_h)
        } else {
            place(anchor.y, anchor.bottom(), height, win_h)
        };
        (x, y)
    } else {
        let y = place(anchor.bottom(), anchor.y, height, win_h);
        let x = if y < anchor.bottom() && y + height > anchor.y {
            place(anchor.right(), anchor.x, width, win_w)
        } else {
            place(anchor.x, anchor.right(), width, win_w)
        };
        (x, y)
    }
}

// menu.ts:1159–1184,1356–1364. The parent action's box includes the
// 4px vertical padding on both edges when aligning a flipped submenu.
pub(super) fn submenu_position(
    (right, mut top): (f32, f32),
    left: f32,
    (width, height): (f32, f32),
    (win_w, win_h): (f32, f32),
) -> (f32, f32) {
    let mut row = crate::vsc_ui::FLOATING_MENU_ROW_HEIGHT + 2.0 * 4.0;
    let mut x = place(right, left, width, win_w);
    if x >= left && x < right {
        if left + 10.0 + width <= win_w {
            x = left + 10.0;
        }
        top += 10.0;
        row = 0.0;
    }
    let mut y = place(top, top, height, win_h);
    if y + height == top && top + row <= win_h {
        y += row;
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pinned context_menu/tests.rs inputs. Use the renderer's actual anchor conversion.
    #[test]
    fn pointer_menu_flips_at_both_viewport_edges() {
        for (at, expected) in [
            ((93., 151.), (93., 153.)),
            ((93., 700.), (93., 347.)),
            ((900., 100.), (620., 102.)),
        ] {
            assert_eq!(
                menu_position(mouse_anchor(at), (282., 353.), (1000., 800.), false),
                expected
            );
        }
    }

    #[test]
    fn manage_menu_aligns_to_the_button_and_flips() {
        for (y, top) in [(700., 700.), (720., 656.)] {
            let button = Rect::new(4., y, 36., 36.);
            assert_eq!(
                menu_position(button, (200., 100.), (1000., 800.), true),
                (40., top)
            );
        }
    }

    #[test]
    fn submenu_flips_and_overlaps_when_neither_side_fits() {
        for (width, x, y, expected) in [
            (1000., 100., 50., (400., 50.)),
            (1000., 600., 50., (400., 50.)),
            (500., 100., 50., (110., 60.)),
            (1000., 100., 750., (400., 682.)),
        ] {
            assert_eq!(
                submenu_position((x + 300., y), x, (200., 100.), (width, 800.)),
                expected
            );
        }
    }

    #[test]
    fn composite_anchor_snaps_the_rail_and_keeps_activity_icons_centered() {
        let tab = cpui::Rect::new(10.0, 20.5, 81.0, 32.0);
        assert_eq!(composite_anchor(tab), (50.0, 53.0));
        let output = cpui::Rect::new(441.90674, 478.0, 74.12305, 32.0);
        assert_eq!(composite_anchor(output), (478.0, 510.0));
        let icon = cpui::Rect::new(8.0, 39.0, 36.0, 36.0);
        assert_eq!(composite_anchor(icon), (26.0, 75.0));
    }

    #[test]
    fn element_anchors_flip_around_the_whole_trigger() {
        let screen = (640., 480.);
        let size = (220., 120.);
        let trigger = Rect::new(600., 420., 22., 22.);
        assert_eq!(menu_position(trigger, size, screen, false), (402., 300.));
        assert_eq!(menu_position(trigger, size, screen, true), (380., 322.));
        let rail = Rect::new(8., 420., 36., 36.);
        assert_eq!(menu_position(rail, size, screen, true), (44., 336.));
    }

    #[test]
    fn menu_placement_flips_at_viewport_edges() {
        let screen = (640.0, 480.0);
        let size = (220.0, 120.0);
        assert_eq!(
            menu_position(mouse_anchor((40.0, 50.0)), size, screen, false),
            (40.0, 52.0)
        );
        assert_eq!(
            menu_position(Rect::new(40., 28., 22., 22.), size, screen, false),
            (40.0, 50.0)
        );
        assert_eq!(
            menu_position(mouse_anchor((40.0, 358.0)), size, screen, false),
            (40.0, 360.0)
        );
        assert_eq!(
            menu_position(mouse_anchor((40.0, 359.0)), size, screen, false),
            (40.0, 239.0)
        );
        assert_eq!(
            menu_position(mouse_anchor((600.0, 420.0)), size, screen, false),
            (382.0, 300.0)
        );
        assert_eq!(
            submenu_position((600.0, 420.0), 380.0, size, screen),
            (160.0, 332.0)
        );
        let tall = (220.0, 300.0);
        assert_eq!(
            menu_position(mouse_anchor((40., 240.)), tall, screen, false),
            (42., 180.)
        );
        assert_eq!(
            menu_position(mouse_anchor((600., 240.)), tall, screen, false),
            (380., 180.)
        );
        let edge = 300.75;
        assert_eq!(
            submenu_position((edge, 20.0), 80.0, size, screen),
            (edge, 20.0)
        );
    }
}
