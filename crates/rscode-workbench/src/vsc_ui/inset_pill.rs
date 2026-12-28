//! Skinless VS Code `1.151.1` inset capsule tab pill (`ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/contrib/modernUI/browser/media/tabs.css` (`border-radius: var(--vscode-cornerRadius-small)`,
//!   `--editor-group-tab-height: 24px`)
//! - `src/vs/workbench/browser/parts/panel/media/panelpart.css`
//!
//! Renders an inset pill with uniform 4-corner `rounded(radius)` inside a fixed-height outer
//! slot so hover/active states cause `0px` neighbor shift — strictly zero `.rounded_t` and
//! zero concave shoulders.

use cpui::{Color, CursorIcon, Rect, Response, Style, Ui};

use super::CORNER_RADIUS_SMALL;

/// Visual configuration for [`VscInsetTabPill`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscInsetTabPillStyle {
    /// Fixed outer slot height (e.g. `32.0` editor tab bar or `32.0` panel tab bar).
    pub slot_height: f32,
    /// Vertical inset above and below the pill inside `slot_height` (e.g. `3.5` for `25px`
    /// editor pill or `5.0` for `22px` panel pill).
    pub inset_y: f32,
    /// Horizontal inner padding inside the pill.
    pub pad_x: f32,
    /// Uniform 4-corner radius (`4.0` default per `--vscode-cornerRadius-small`).
    pub radius: f32,
    /// Resting pill fill color (transparent for inactive pills).
    pub bg: Color,
    /// Pill fill color on pointer hover.
    pub hover_bg: Color,
    /// Resting foreground color.
    pub fg: Color,
    /// Foreground color on pointer hover.
    pub hover_fg: Color,
    /// Whether this tab pill is currently active.
    pub active: bool,
}

impl Default for VscInsetTabPillStyle {
    fn default() -> Self {
        Self {
            slot_height: 32.0,
            inset_y: 3.5,
            pad_x: 8.0,
            radius: CORNER_RADIUS_SMALL,
            bg: Color::hex(0x000000).alpha(0.0),
            hover_bg: Color::hex(0x202122),
            fg: Color::hex(0x8C8C8C),
            hover_fg: Color::hex(0xBFBFBF),
            active: false,
        }
    }
}

/// Uniform 4-corner inset tab pill primitive (zero `.rounded_t`, zero `concave_shoulder`).
pub struct VscInsetTabPill;

impl VscInsetTabPill {
    /// Renders an inset tab pill with caller-supplied label/icon content and returns its
    /// [`Response`]. The foreground color passed into `content` switches synchronously to
    /// `style.hover_fg` when hovered, with zero allocation and zero neighbor shift.
    pub fn show(
        ui: &mut Ui<'_>,
        id: u64,
        style: VscInsetTabPillStyle,
        content: impl FnOnce(&mut Ui<'_>, Color),
    ) -> Response {
        Self::render(ui, id, style, false, content)
    }

    /// The panel action item spans the rail. Only its inset surface is painted on hover.
    pub(crate) fn render(
        ui: &mut Ui<'_>,
        id: u64,
        style: VscInsetTabPillStyle,
        full_slot: bool,
        content: impl FnOnce(&mut Ui<'_>, Color),
    ) -> Response {
        let pill_h = (style.slot_height - style.inset_y * 2.0).max(1.0);
        let state_key = id ^ 0x51a7_7ab5_1d00_0001_u64;
        let last_rect = ui.local_mut(state_key, || Rect::new(0.0, 0.0, 0.0, 0.0), |r| *r);
        let pointer_in = ui
            .input()
            .pointer
            .is_some_and(|(px, py)| last_rect.w > 0.0 && super::pixel_bounds(last_rect).contains(px, py));
        let fg = if !style.active && pointer_in {
            style.hover_fg
        } else {
            style.fg
        };

        let pill_style = Style::row()
            .h(pill_h)
            .px(style.pad_x)
            .gap(6.0)
            .rounded(style.radius)
            .bg(if !style.active && pointer_in {
                style.hover_bg
            } else {
                style.bg
            })
            .items_center();

        let slot_style = Style::row()
            .h(style.slot_height)
            .py(style.inset_y)
            .items_center();

        let response = if full_slot {
            // Hover toggles the preceding divider, so positional IDs would orphan the tooltip.
            ui.key(id, |ui| {
                ui.container(slot_style).children_with_response(|ui| {
                    ui.container(pill_style).children(|ui| content(ui, fg));
                }).1
            })
        } else {
            ui.container(slot_style).children(|ui| {
                ui.container(pill_style)
                    .hover(|s| if style.active { s } else { s.bg(style.hover_bg) })
                    .children_with_response(|ui| content(ui, fg)).1
            })
        };
        let rect = response.rect();
        if rect.w > 0.0 && rect != last_rect {
            ui.local_mut(state_key, || rect, |r| *r = rect);
        }
        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        response
    }
}
