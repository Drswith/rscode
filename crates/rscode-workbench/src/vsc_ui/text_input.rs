//! Skinless VS Code `1.151.1` single-line text input & inline option toggle primitives
//! (`ADR-0006` Hard Lock 3).
//!
//! Wraps `ui.text_input(value).unframed()` inside a single `1px`-bordered `ui.row()` container
//! (`26px` height per `specs/vscode-1.151.1-live-dom.json`, Modern `4px` / Classic `2px` radius).
//! Guarantees:
//! - Zero double border (inner `text_input` is strictly `.unframed()`)
//! - Zero `3px` outer glow halo (focus uses `.focus_within(|s| s.border(1.0, pal.focus_border))`)
//! - Optional trailing `20x20` [`VscInputOptionToggle`] buttons (`Aa`, `ab`, `.*`)

use cpui::{Color, CursorIcon, Response, Style, Ui};

use super::{
    CORNER_RADIUS_SMALL, INPUT_BOX_HEIGHT, STROKE_THICKNESS, VscPalette,
};

/// Single-line input option toggle button (`Aa` match case, `ab` whole word, `.*` regex).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VscInputOptionToggle<'a> {
    /// Short visible label (`"Aa"`, `"ab"`, `".*"`, or Codicon glyph).
    pub label: &'a str,
    /// Accessible tooltip/label text.
    pub aria_label: &'a str,
    /// Current active state.
    pub active: bool,
}

impl<'a> VscInputOptionToggle<'a> {
    /// Constructs a new toggle descriptor.
    #[must_use]
    pub const fn new(label: &'a str, aria_label: &'a str, active: bool) -> Self {
        Self {
            label,
            aria_label,
            active,
        }
    }

    /// Renders a `20x20` inline option toggle using `inputOption.*` tokens and returns `true`
    /// when clicked this frame.
    pub fn show(ui: &mut Ui<'_>, label: &str, active: bool) -> bool {
        let pal = VscPalette::current();
        let bg = if active {
            pal.input_opt_active_bg
        } else {
            Color::hex(0x000000).alpha(0.0)
        };
        let border = if active {
            pal.input_opt_active_border
        } else {
            Color::hex(0x000000).alpha(0.0)
        };
        let fg = if active {
            pal.input_opt_active_fg
        } else {
            pal.input_fg
        };
        let (_, resp) = ui
            .container(
                Style::row()
                    .size(20.0, 20.0)
                    .rounded(3.0)
                    .bg(bg)
                    .border(STROKE_THICKNESS, border)
                    .center(),
            )
            .hover(|s| {
                if active {
                    s
                } else {
                    s.bg(pal.input_opt_hover_bg)
                }
            })
            .children_with_response(|ui| {
                ui.text(label).text_size(11).text_color(fg);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp.clicked()
    }
}

/// Output returned by [`VscTextInput::show_with_options`].
#[derive(Clone, Debug)]
pub struct VscTextInputOutput {
    /// Response from the inner unframed text editing core.
    pub response: Response,
    /// Outer `1px`-bordered wrapper rect (for `focusBorder` & BBox visual audits).
    pub outer_rect: cpui::Rect,
    /// Index of the trailing option toggle clicked this frame, if any.
    pub toggled_option: Option<usize>,
}

/// Locked skinless VS Code single-line text input (`26px` height, single `1px` `focusBorder`).
pub struct VscTextInput;

impl VscTextInput {
    /// Effective corner radius (`4px` in Modern UI, `2px` in Classic).
    #[must_use]
    pub const fn corner_radius(modern_ui: bool) -> f32 {
        if modern_ui {
            CORNER_RADIUS_SMALL
        } else {
            2.0
        }
    }

    /// Renders a plain single-line text input without trailing option toggles.
    pub fn show(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        Self::show_with_options(ui, value, placeholder, width, autofocus, &[])
    }

    /// Renders a single-line text input with trailing `20x20` [`VscInputOptionToggle`] buttons.
    ///
    /// Note: pass `width <= 0.0` to fill the parent row width (`w_fill()`).
    pub fn show_with_options(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        autofocus: bool,
        options: &[VscInputOptionToggle<'_>],
    ) -> VscTextInputOutput {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let mut inner_resp = None;
        let mut toggled_option = None;

        let mut outer_style = Style::row()
            .h(INPUT_BOX_HEIGHT)
            .pl(6.0)
            .pr(if options.is_empty() { 6.0 } else { 3.0 })
            .gap(2.0)
            .rounded(radius)
            .bg(pal.input_bg)
            .border(STROKE_THICKNESS, pal.input_border)
            .items_center()
            .overflow_hidden();
        outer_style = if width > 0.0 {
            outer_style.w(width)
        } else {
            outer_style.w_fill()
        };

        let (_, outer_resp) = ui
            .container(outer_style)
            .focus_within(|s| s.border(STROKE_THICKNESS, pal.focus_border))
            .children_with_response(|ui| {
                // Single unframed editing core: zero inner border, zero background, zero focus ring.
                let mut input = ui
                    .text_input(value)
                    .unframed()
                    .placeholder(placeholder)
                    .w_fill()
                    .h(INPUT_BOX_HEIGHT - STROKE_THICKNESS * 2.0);
                if autofocus {
                    input = input.autofocus();
                }
                inner_resp = Some(input.response());

                if !options.is_empty() {
                    ui.row().gap(2.0).items_center().children(|ui| {
                        for (idx, opt) in options.iter().enumerate() {
                            if VscInputOptionToggle::show(ui, opt.label, opt.active) {
                                toggled_option = Some(idx);
                            }
                        }
                    });
                }
            });

        VscTextInputOutput {
            response: inner_resp.expect("VscTextInput inner text_input response"),
            outer_rect: outer_resp.rect(),
            toggled_option,
        }
    }
}
