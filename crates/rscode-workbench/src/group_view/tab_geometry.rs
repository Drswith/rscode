//! Pure-CPU concave shoulder and convex top-corner geometry for Modern Connected editor tabs
//! extracted from `group_view/tabs.rs`.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/contrib/modernUI/browser/media/connectedEditorTabs.css`

use cpui::{Style, Ui};

use super::tabs::TabPalette;

pub(super) const SHOULDER_RADIUS: f32 = 6.0;

/// Paints a crisp `6x6` pure-CPU concave shoulder curve bridging the active tab's vertical
/// `1px` border into the inactive tab rail's horizontal bottom `1px` border (`02_01_connected_tabs_idle.png`).
pub(super) fn render_concave_shoulder(ui: &mut Ui<'_>, on_left_edge: bool, pal: &TabPalette) {
    let r = SHOULDER_RADIUS;
    let d = r * 2.0;
    let (box_style, circle_style) = if on_left_edge {
        // Right side of active tab: curve sweeps from top-left (0, 0) down-right to (r, r).
        (
            Style::row()
                .absolute()
                .left(-1.0)
                .bottom(0.0)
                .size(r + 1.0, r)
                .bg(pal.active_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(0.0)
                .top(-r)
                .size(d, d)
                .rounded(r)
                .bg(pal.inactive_bg)
                .border(1.0, pal.card_border),
        )
    } else {
        // Left side of active tab: curve sweeps from bottom-left (0, r) up-right to (r, 0).
        (
            Style::row()
                .absolute()
                .right(-1.0)
                .bottom(0.0)
                .size(r + 1.0, r)
                .bg(pal.active_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(-r + 1.0)
                .top(-r)
                .size(d, d)
                .rounded(r)
                .bg(pal.inactive_bg)
                .border(1.0, pal.card_border),
        )
    };
    ui.container(box_style).children(|ui| {
        ui.container(circle_style);
    });
}

/// Paints a crisp `6x6` convex top corner on the active Modern Connected tab.
pub(super) fn render_convex_top_corner(ui: &mut Ui<'_>, on_left: bool, pal: &TabPalette) {
    let r = SHOULDER_RADIUS;
    let d = r * 2.0;
    let (box_style, circle_style) = if on_left {
        (
            Style::row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(r, r)
                .bg(pal.inactive_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(d, d)
                .rounded(r)
                .bg(pal.active_bg)
                .border(1.0, pal.card_border),
        )
    } else {
        (
            Style::row()
                .absolute()
                .right(0.0)
                .top(0.0)
                .size(r, r)
                .bg(pal.inactive_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(-r)
                .top(0.0)
                .size(d, d)
                .rounded(r)
                .bg(pal.active_bg)
                .border(1.0, pal.card_border),
        )
    };
    ui.container(box_style).children(|ui| {
        ui.container(circle_style);
    });
}
