//! Skinless VS Code `1.151.1` 3D beveled keybinding keycap primitive (`ADR-0006` Hard Lock 3).
//!
//! Renders `18px`-tall keycaps (`keybindingLabel.*`, `3px` radius, `1px` top/left/right `border`
//! and `1px` `bottomBorder` bevel) matching `specs/vscode-1.151.1-live-dom.json` with zero heap
//! allocations.

use cpui::{Response, Style, Ui};

use super::{
    KEYBINDING_LABEL_HEIGHT, KEYBINDING_LABEL_RADIUS, STROKE_THICKNESS, VscPalette,
};

/// Locked skinless VS Code keyboard shortcut keycap label (`18px` height, `3px` radius, bevel).
pub struct VscKeybindingLabel;

impl VscKeybindingLabel {
    /// Renders a shortcut chord string (splitting on `' '` for two-step chords and `'+'` for
    /// modifiers/keys) as crisp `18px` beveled keycaps with compact `+` joiners.
    pub fn show(ui: &mut Ui<'_>, chord: &str) -> Response {
        let pal = VscPalette::current();
        let (_, resp) = ui
            .container(Style::row().gap(4.0).items_center())
            .children_with_response(|ui| {
                for step in chord.split(' ').filter(|s| !s.is_empty()) {
                    ui.row().gap(2.0).items_center().children(|ui| {
                        let mut first = true;
                        for part in step.split('+').filter(|s| !s.is_empty()) {
                            if !first {
                                ui.text("+").text_size(11.0).text_color(pal.muted_fg);
                            }
                            first = false;
                            Self::show_keycap(ui, part);
                        }
                    });
                }
            });
        resp
    }

    /// Renders a single `18px`-tall beveled keycap with `1px` `border` and `1px` `bottomBorder`.
    pub fn show_keycap(ui: &mut Ui<'_>, key: &str) -> Response {
        let pal = VscPalette::current();
        // Outer column paints `1px` top/left/right `kbd_border`, with an explicit `1px` bottom
        // strip painted in `kbd_bottom_border` for an exact pixel-level 3D keycap bevel.
        let (_, resp) = ui
            .container(
                Style::column()
                    .h(KEYBINDING_LABEL_HEIGHT)
                    .min_w(18.0)
                    .rounded(KEYBINDING_LABEL_RADIUS)
                    .bg(pal.kbd_border)
                    .overflow_hidden()
                    .justify_between(),
            )
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(KEYBINDING_LABEL_HEIGHT - STROKE_THICKNESS)
                        .pt(STROKE_THICKNESS)
                        .px(STROKE_THICKNESS),
                )
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(KEYBINDING_LABEL_HEIGHT - STROKE_THICKNESS * 2.0)
                            .px(4.0)
                            .rounded(2.0)
                            .bg(pal.kbd_bg)
                            .center(),
                    )
                    .children(|ui| {
                        ui.text(key).text_size(11.0).text_color(pal.kbd_fg);
                    });
                });
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(STROKE_THICKNESS)
                        .bg(pal.kbd_bottom_border),
                );
            });
        resp
    }
}
