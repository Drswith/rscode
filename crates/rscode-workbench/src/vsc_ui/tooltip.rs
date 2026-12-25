//! Skinless VS Code `1.151.1` hover tooltip card primitive (`ADR-0006` Hard Lock 3).
//!
//! Renders `editorHoverWidget.background` + `1px` `editorHoverWidget.border` + subtle shadow
//! (`specs/vscode-1.151.1-live-dom.json`), replacing `cpui`'s borderless native `ui.tooltip`.

use cpui::{Color, Place, Rect, Response, Ui};

use super::{
    CORNER_RADIUS_LARGE, CORNER_RADIUS_SMALL, STROKE_THICKNESS, VscKeybindingLabel, VscPalette,
};

/// Locked skinless VS Code hover tooltip card.
pub struct VscHoverTooltip;

impl VscHoverTooltip {
    /// Outer corner radius (`8px` Modern per live Electron `1.151.1`, `4px` Classic).
    #[must_use]
    pub const fn corner_radius(modern_ui: bool) -> f32 {
        if modern_ui {
            CORNER_RADIUS_LARGE
        } else {
            CORNER_RADIUS_SMALL
        }
    }

    /// Renders a positioned hover tooltip card inside `ui.overlay`.
    pub fn show_at(
        ui: &mut Ui<'_>,
        pos: (f32, f32),
        content: impl FnOnce(&mut Ui<'_>),
    ) -> Rect {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let shadow_color = if pal.is_dark {
            Color::hex(0x000000).alpha(0.36)
        } else {
            Color::hex(0x000000).alpha(0.16)
        };
        let (_, resp) = ui
            .overlay(Place::At(pos.0, pos.1))
            .bg(pal.hover_widget_bg)
            .border(STROKE_THICKNESS, pal.hover_widget_border)
            .rounded(radius)
            .shadow(10, 2, shadow_color)
            .px(8.0)
            .py(4.0)
            .children_with_response(content);
        resp.rect()
    }

    /// Renders a compact single-line label + optional beveled keybinding badge card anchored
    /// relative to `anchor` when `visible` is `true` (zero allocations when hidden).
    pub fn show_label_near(
        ui: &mut Ui<'_>,
        anchor: &Response,
        visible: bool,
        label: &str,
        shortcut: Option<&str>,
    ) -> Option<Rect> {
        if !visible {
            return None;
        }
        let ar = anchor.rect();
        let (win_w, win_h) = ui.window_size();
        let x = ar.x.clamp(4.0, (win_w - 220.0).max(4.0));
        let below_y = ar.y + ar.h + 4.0;
        let y = if below_y + 32.0 <= win_h {
            below_y
        } else {
            (ar.y - 32.0).max(4.0)
        };
        let pal = VscPalette::current();
        let rect = Self::show_at(ui, (x, y), |ui| {
            ui.row().gap(8.0).items_center().children(|ui| {
                ui.text(label).text_size(12.0).text_color(pal.hover_widget_fg);
                if let Some(sc) = shortcut {
                    VscKeybindingLabel::show(ui, sc);
                }
            });
        });
        Some(rect)
    }
}
