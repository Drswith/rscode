//! Intrinsic sizes from base/browser/ui/menu/menu.ts:1522,1673,1895–1956.
use cpui::Ui;

use super::VscMenuEntry;
use crate::vsc_ui::{
    FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_MAX_WIDTH, FLOATING_MENU_ROW_PAD_X,
    STROKE_THICKNESS,
};

pub(super) const FONT_SIZE: f32 = 13.0;
// menu.ts:1515 and workbench/browser/media/style.css (--vscode-shadow-lg).
pub(super) const SHADOW_BLUR: f32 = 12.0;
pub(super) const INDICATOR_SIZE: f32 = 16.0;
pub(super) const INDICATOR_PADDING: f32 = 1.8 * INDICATOR_SIZE;

pub(super) fn menu_width(ui: &Ui<'_>, entries: &[VscMenuEntry]) -> f32 {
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
                (label, INDICATOR_SIZE + 2.0 * INDICATOR_PADDING)
            }
            VscMenuEntry::Separator => continue,
        };
        width = width.max(chrome + text_width(ui, label) + suffix);
    }
    width.min(FLOATING_MENU_MAX_WIDTH)
}

pub(crate) fn text_width(ui: &Ui<'_>, text: &str) -> f32 {
    let font = crate::vsc_ui::system_font::system_font();
    // CoreText includes the final tracking interval.
    if text.is_empty() { 0.0 } else { ui.font_system().measure(font, text) + font.letter_spacing }
}

// compositeBarActions.ts:681–688 uses the action container's bottom center.
// connectedPaneTabs.css:147–149 removes the title inset. layout/panel.rs
// starts the strip two strokes in, one more than the floating card border.
pub(super) fn composite_anchor(r: cpui::Rect, modern: bool) -> (f32, f32) {
    let mut center = r.x + r.w * 0.5;
    if modern && r.w > r.h {
        center -= STROKE_THICKNESS;
    }
    (center.floor(), (r.y + r.h).round())
}

// contextview.ts:302–318 and layout.ts:67–84. Keep the cursor clear of
// the first/last row. Element-anchored dropdowns already supply the edge.
pub(super) fn menu_position(
    (x, y): (f32, f32),
    (width, height): (f32, f32),
    (win_w, win_h): (f32, f32),
    context_menu: bool,
) -> (f32, f32) {
    let gap = if context_menu { 2.0 } else { 0.0 };
    let below = if context_menu { y.floor() + gap } else { y };
    // layout.ts:67–84,116–135 uses the border box, excluding the painted shadow.
    let top = if below + height <= win_h {
        below
    } else if height <= y {
        y - height
    } else {
        (win_h - height).max(0.0)
    };
    // With no vertical clearance, avoid the cursor horizontally instead of aligning to it.
    let overlaps = top < below && top + height > y;
    let after = if overlaps { x + gap } else { x };
    let before = if overlaps { x } else { x + gap };
    let left = if after + width <= win_w {
        after
    } else if width <= before {
        before - width
    } else {
        (win_w - width).max(0.0)
    };
    (left.max(0.0), top.max(0.0))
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
    let x = if right + width <= win_w {
        right
    } else if left >= width {
        left - width
    } else {
        top += 10.0;
        row = 0.0;
        (left + 10.0).min(win_w - width).max(0.0)
    };
    if top + height > win_h {
        top = if top >= height {
            top - height + if top + row <= win_h { row } else { 0.0 }
        } else {
            (win_h - height).max(0.0)
        };
    }
    (x, top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_anchor_snaps_the_rail_and_keeps_activity_icons_centered() {
        let tab = cpui::Rect::new(10.0, 20.5, 81.0, 32.0);
        assert_eq!(composite_anchor(tab, true), (49.0, 53.0));
        assert_eq!(composite_anchor(tab, false), (50.0, 53.0));
        let icon = cpui::Rect::new(8.0, 39.0, 36.0, 36.0);
        assert_eq!(composite_anchor(icon, true), (26.0, 75.0));
    }

    #[test]
    fn menu_placement_flips_at_viewport_edges() {
        let screen = (640.0, 480.0);
        let size = (220.0, 120.0);
        assert_eq!(
            menu_position((40.0, 50.0), size, screen, true),
            (40.0, 52.0)
        );
        assert_eq!(
            menu_position((40.0, 50.0), size, screen, false),
            (40.0, 50.0)
        );
        assert_eq!(
            menu_position((40.0, 358.0), size, screen, true),
            (40.0, 360.0)
        );
        assert_eq!(
            menu_position((40.0, 359.0), size, screen, true),
            (40.0, 239.0)
        );
        assert_eq!(
            menu_position((600.0, 420.0), size, screen, true),
            (382.0, 300.0)
        );
        assert_eq!(
            submenu_position((600.0, 420.0), 380.0, size, screen),
            (160.0, 332.0)
        );
        let tall = (220.0, 300.0);
        assert_eq!(menu_position((40., 240.), tall, screen, true), (42., 180.));
        assert_eq!(
            menu_position((600., 240.), tall, screen, true),
            (380., 180.)
        );
        let edge = 300.75;
        assert_eq!(
            submenu_position((edge, 20.0), 80.0, size, screen),
            (edge, 20.0)
        );
    }
}
