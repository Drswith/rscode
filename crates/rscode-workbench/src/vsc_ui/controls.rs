//! Locked VS Code `1.151.1` form controls: `VscInputBox` (`1px` inset `focusBorder`),
//! `VscCheckbox`, `VscSelect`, and flat edge-docked scrollbar helper (`ADR-0005` Decision A).

use cpui::{CursorIcon, FontKind, Response, Scrollbar, Style, Ui};

pub use super::select::VscSelect;
use super::text_input::VscTextInput;
use super::{
    CHECKBOX_RADIUS, CHECKBOX_SIZE, STROKE_THICKNESS, VscPalette, active_codicon_font,
    codicon_glyph,
};

/// Returns the flat edge-docked scrollbar mode locked to VS Code `1.151.1` conventions.
#[inline]
#[must_use]
pub const fn vsc_scrollbar_mode(always_visible: bool) -> Scrollbar {
    if always_visible {
        Scrollbar::Auto
    } else {
        Scrollbar::Hover
    }
}

/// Locked VS Code input box (`26px` height, `4px` radius, `1px` inset `focusBorder`, zero `3px` ring).
///
/// Delegates to [`VscTextInput`] so only `vsc_ui/text_input.rs` hosts the unframed editing core
/// (eliminating the legacy double-bordered wrapper).
pub struct VscInputBox;

impl VscInputBox {
    /// Renders a single-line input box framed with a single `1px` border (no outer glow ring).
    pub fn show(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        focused: bool,
    ) -> Response {
        let out = VscTextInput::show_bordered(ui, value, placeholder, width, focused);
        out.response
    }
}

/// Locked VS Code checkbox (`18x18` square, `3px` radius, `1px` border) with clickable label.
pub struct VscCheckbox;

impl VscCheckbox {
    /// Renders a checkbox toggling `checked` and returns `true` when changed this frame.
    pub fn show(ui: &mut Ui<'_>, checked: &mut bool, label: &str) -> bool {
        let pal = VscPalette::current();
        // settingsEditor2.css:519–525,662–670 and settingsWidgets.css:27–29.
        let (_, resp) = ui
            .container(Style::row().gap(9.0).items_center())
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .size(CHECKBOX_SIZE, CHECKBOX_SIZE)
                        .rounded(CHECKBOX_RADIUS)
                        .bg(pal.checkbox_bg)
                        .border(STROKE_THICKNESS, pal.checkbox_border)
                        .center(),
                )
                .children(|ui| {
                    if *checked {
                        let codicon_font = active_codicon_font();
                        if let Some(ch) = codicon_glyph("check")
                            && codicon_font != FontKind::Ui
                        {
                            ui.text(ch)
                                .font(codicon_font)
                                .text_size(16.0)
                                .text_color(pal.checkbox_fg);
                        } else {
                            ui.text("✓").text_size(16.0).text_color(pal.checkbox_fg);
                        }
                    }
                });
                if !label.is_empty() {
                    ui.text(label).text_size(13).text_color(pal.description_fg.alpha(0.9));
                }
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if resp.clicked() {
            *checked = !*checked;
            return true;
        }
        false
    }
}
