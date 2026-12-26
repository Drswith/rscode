//! Locked VS Code `1.151.1` form controls: `VscInputBox` (`1px` inset `focusBorder`),
//! `VscCheckbox`, `VscSelect`, and flat edge-docked scrollbar helper (`ADR-0005` Decision A).

use cpui::{Color, CursorIcon, FontKind, Response, Scrollbar, Style, Ui};

use super::floating_menu::vsc_select_dropdown_menu;
use super::text_input::VscTextInput;
use super::{
    CHECKBOX_RADIUS, CHECKBOX_SIZE, SELECT_BOX_HEIGHT, SELECT_BOX_RADIUS, STROKE_THICKNESS,
    VscPalette, active_codicon_font, codicon_glyph,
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
        let box_bg = if *checked {
            pal.input_bg
        } else {
            Color::hex(0x000000).alpha(0.0)
        };
        let border = if *checked {
            pal.focus_border
        } else {
            pal.input_border
        };
        let (_, resp) = ui
            .container(Style::row().gap(6.0).items_center())
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .size(CHECKBOX_SIZE, CHECKBOX_SIZE)
                        .rounded(CHECKBOX_RADIUS)
                        .bg(box_bg)
                        .border(STROKE_THICKNESS, border)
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
                                .text_size(12.0)
                                .text_color(pal.fg);
                        } else {
                            ui.text("x").text_size(12.0).text_color(pal.fg);
                        }
                    }
                });
                if !label.is_empty() {
                    ui.text(label).text_size(13).text_color(pal.fg);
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

/// Locked VS Code select dropdown (`26px` height, `4px` radius, `1px` border) backed by
/// [`vsc_select_dropdown_menu`] so its open list uses the exact left `20px` check gutter.
pub struct VscSelect;

impl VscSelect {
    /// Renders a dropdown select returning `true` when `selected` changes.
    pub fn show<T: Copy + Eq>(
        ui: &mut Ui<'_>,
        selected: &mut usize,
        options: &[(T, &str)],
        width: f32,
    ) -> bool {
        let pal = VscPalette::current();
        let current_label = options
            .get(*selected)
            .map_or("", |&(_, label)| label);
        let (_, trigger) = ui
            .container(
                Style::row()
                    .w(width.max(100.0))
                    .h(SELECT_BOX_HEIGHT)
                    .px(8.0)
                    .gap(4.0)
                    .rounded(SELECT_BOX_RADIUS)
                    .bg(pal.input_bg)
                    .border(STROKE_THICKNESS, pal.input_border)
                    .items_center()
                    .justify_between(),
            )
            .hover(|s| s.border(STROKE_THICKNESS, pal.focus_border))
            .children_with_response(|ui| {
                ui.text(current_label)
                    .text_size(13)
                    .truncate()
                    .text_color(pal.input_fg);
                let codicon_font = active_codicon_font();
                if let Some(ch) = codicon_glyph("chevron-down")
                    && codicon_font != FontKind::Ui
                {
                    ui.text(ch)
                        .font(codicon_font)
                        .text_size(12.0)
                        .text_color(pal.muted_fg);
                } else {
                    ui.text("v").text_size(11.0).text_color(pal.muted_fg);
                }
            });
        if trigger.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        let chosen = vsc_select_dropdown_menu(ui, &trigger, |menu| {
            for (idx, &(_, label)) in options.iter().enumerate() {
                menu.item(label).checked(idx == *selected);
            }
        });
        if let Some(new_idx) = chosen
            && new_idx < options.len()
            && new_idx != *selected
        {
            *selected = new_idx;
            return true;
        }
        false
    }
}
