//! Skinless VS Code `1.151.1` button and icon-action primitives (`ADR-0006` Hard Lock 3).
//!
//! Replaces opinionated `cpui` `ui.button(...).primary() / .ghost().small() / .danger()` calls
//! with direct `ButtonAndToolbarTokens` rendering (`button.*`, `toolbar.*`).

use cpui::{Color, CursorIcon, Response, Style, Ui};

use super::{CORNER_RADIUS_SMALL, LAYOUT_CONTROL_SIZE, STROKE_THICKNESS, VscPalette};

/// Visual button variant aligned to `Code - OSS 1.151.1` button & toolbar tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VscButtonKind {
    /// Filled accent action (`button.background`, `button.foreground`, `button.hoverBackground`).
    #[default]
    Primary,
    /// Subtle bordered secondary action (`button.secondaryBackground`, `button.secondaryForeground`).
    Secondary,
    /// Destructive action tinted with error foreground.
    Danger,
    /// `22x22` toolbar icon button (`4px` radius, `toolbar.hoverBackground` / `toolbar.activeBackground`).
    IconAction,
}

/// Per-button `Copy` pointer press tracking state (zero steady-frame allocations).
#[derive(Clone, Copy, Debug, Default)]
struct VscButtonPressState {
    pressed_inside: bool,
}

/// Pure activation guard ensuring a pointer click both began and ended inside bounds without
/// cancellation (`ADR-0009` Decision A).
#[inline]
#[must_use]
pub const fn evaluate_click_inside(
    enabled: bool,
    cancel: bool,
    pressed_inside: bool,
    released_inside: bool,
) -> bool {
    enabled && !cancel && pressed_inside && released_inside
}

/// Locked skinless VS Code button primitive.
pub struct VscButton;

impl VscButton {
    /// Standard text button height (`26px`, matching live Electron notification/dialog buttons).
    pub const HEIGHT: f32 = 26.0;

    /// Unified drag-out cancel guard verifying `MouseDown in-bounds && MouseUp in-bounds`
    /// (pressing inside and dragging out before release cancels activation; pressing outside
    /// and dragging in also cancels activation).
    pub fn clicked_inside(ui: &mut Ui<'_>, resp: &Response, enabled: bool) -> bool {
        let rect = resp.rect();
        let inp = ui.input();
        let ptr_in = inp.pointer.is_some_and(|(px, py)| super::pixel_bounds(rect).contains(px, py));
        let pressed = inp.pressed;
        let released = inp.released;
        let down = inp.down;
        let cancel = inp.cancel;
        let has_ptr = inp.pointer.is_some();

        ui.local_mut(resp.id(), VscButtonPressState::default, |state| {
            if cancel {
                state.pressed_inside = false;
                return false;
            }
            if pressed {
                state.pressed_inside = enabled && ptr_in;
                if !released {
                    return false;
                }
            }
            if released {
                let fired = evaluate_click_inside(enabled, false, state.pressed_inside, ptr_in)
                    && resp.clicked();
                state.pressed_inside = false;
                return fired;
            }
            if !down {
                state.pressed_inside = false;
            }
            // Preserve keyboard / accessibility activation when no pointer is involved.
            enabled && !has_ptr && resp.clicked()
        })
    }

    /// Renders a text button and returns `(response, clicked)` protected by [`Self::clicked_inside`].
    pub fn show_clicked(
        ui: &mut Ui<'_>,
        label: &str,
        kind: VscButtonKind,
        enabled: bool,
    ) -> (Response, bool) {
        let resp = Self::show(ui, label, kind, enabled);
        let clicked = Self::clicked_inside(ui, &resp, enabled);
        (resp, clicked)
    }

    /// Renders a `22x22` icon action button and returns `(response, clicked)` protected by
    /// [`Self::clicked_inside`].
    pub fn icon_action_clicked(
        ui: &mut Ui<'_>,
        active: bool,
        enabled: bool,
        content: impl FnOnce(&mut Ui<'_>, Color),
    ) -> (Response, bool) {
        let resp = Self::icon_action(ui, active, enabled, content);
        let clicked = Self::clicked_inside(ui, &resp, enabled);
        (resp, clicked)
    }

    /// Renders a text button (`Primary`, `Secondary`, or `Danger`).
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        kind: VscButtonKind,
        enabled: bool,
    ) -> Response {
        let pal = VscPalette::current();
        let (bg, fg, border, hover_bg) = match kind {
            VscButtonKind::Primary => (pal.btn_bg, pal.btn_fg, pal.btn_border, pal.btn_hover_bg),
            VscButtonKind::Secondary => (
                pal.btn_secondary_bg,
                pal.btn_secondary_fg,
                pal.input_border,
                pal.btn_secondary_hover_bg,
            ),
            VscButtonKind::Danger => (
                pal.danger_fg.alpha(if pal.is_dark { 0.22 } else { 0.14 }),
                pal.danger_fg,
                pal.danger_fg.alpha(0.55),
                pal.danger_fg.alpha(if pal.is_dark { 0.34 } else { 0.22 }),
            ),
            VscButtonKind::IconAction => (
                Color::hex(0x000000).alpha(0.0),
                pal.fg,
                Color::hex(0x000000).alpha(0.0),
                pal.toolbar_hover_bg,
            ),
        };

        let mut style = Style::row()
            .h(if matches!(kind, VscButtonKind::IconAction) {
                LAYOUT_CONTROL_SIZE
            } else {
                Self::HEIGHT
            })
            .px(if matches!(kind, VscButtonKind::IconAction) {
                4.0
            } else {
                12.0
            })
            .gap(4.0)
            .rounded(CORNER_RADIUS_SMALL)
            .bg(bg)
            .border(STROKE_THICKNESS, border)
            .center();
        if !enabled {
            style = style.opacity(0.45);
        }

        let active_bg = match kind {
            VscButtonKind::Primary => pal.btn_hover_bg,
            VscButtonKind::Secondary => pal.toolbar_active_bg,
            VscButtonKind::Danger => pal.danger_fg.alpha(if pal.is_dark { 0.42 } else { 0.30 }),
            VscButtonKind::IconAction => pal.toolbar_active_bg,
        };
        let (_, resp) = ui
            .container(style)
            .hover(|s| if enabled { s.bg(hover_bg) } else { s })
            .active(|s| if enabled { s.bg(active_bg) } else { s })
            .children_with_response(|ui| {
                ui.text(label).text_size(12).text_color(fg);
            });
        if enabled && resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp
    }

    /// Renders a `22x22` square toolbar icon action button (`4px` radius).
    ///
    /// Uses `toolbar.activeBackground` when `active` is `true` and `toolbar.hoverBackground`
    /// on pointer hover.
    pub fn icon_action(
        ui: &mut Ui<'_>,
        active: bool,
        enabled: bool,
        content: impl FnOnce(&mut Ui<'_>, Color),
    ) -> Response {
        let pal = VscPalette::current();
        let bg = if active {
            pal.toolbar_active_bg
        } else {
            Color::hex(0x000000).alpha(0.0)
        };
        let fg = if active { pal.fg } else { pal.muted_fg };
        let mut style = Style::row()
            .size(LAYOUT_CONTROL_SIZE, LAYOUT_CONTROL_SIZE)
            .rounded(CORNER_RADIUS_SMALL)
            .bg(bg)
            .center();
        if !enabled {
            style = style.opacity(0.4);
        }
        let (_, resp) = ui
            .container(style)
            .hover(|s| {
                if !enabled {
                    s
                } else if active {
                    s.bg(pal.toolbar_active_bg)
                } else {
                    s.bg(pal.toolbar_hover_bg)
                }
            })
            .active(|s| if enabled { s.bg(pal.toolbar_active_bg) } else { s })
            .children_with_response(|ui| {
                content(ui, fg);
            });
        if enabled && resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp
    }
}
