//! Skinless VS Code `1.151.1` single-line text input & inline option toggle primitives
//! (`ADR-0006` Hard Lock 3).
//!
//! Wraps `ui.text_input(value).unframed()` inside a single `1px`-bordered `ui.row()` container
//! (`26px` height per `specs/vscode-1.151.1-live-dom.json`, Modern `4px` / Classic `2px` radius).
//! Guarantees:
//! - Zero double border (inner `text_input` is strictly `.unframed()`)
//! - Zero `3px` outer glow halo (focus uses `.focus_within(|s| s.border(1.0, pal.focus_border))`)
//! - Optional trailing `20x20` [`VscInputOptionToggle`] buttons (`Aa`, `ab`, `.*`)

use cpui::{Color, CursorIcon, FontKind, Response, Style, Ui};

use super::{
    CORNER_RADIUS_SMALL, INPUT_BOX_HEIGHT, STROKE_THICKNESS, VscPalette, active_codicon_font,
    codicon_glyph,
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

    /// Renders a single-line text input with an explicit forced border highlight (no focus steal).
    pub fn show_bordered(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        force_focus_border: bool,
    ) -> VscTextInputOutput {
        Self::show_inner(
            ui,
            value,
            placeholder,
            width,
            INPUT_BOX_HEIGHT,
            false,
            force_focus_border,
            &[],
            |_, _| {},
        )
    }

    /// Renders a compact or custom-height single-line text input (e.g. `22px` inline tree rename).
    pub fn show_sized(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        height: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        Self::show_inner(ui, value, placeholder, width, height, autofocus, false, &[], |_, _| {})
    }

    /// Renders a single-line text input with an inline `20x20` clear (`codicon-close`) button
    /// shown whenever `value` is non-empty.
    pub fn show_clearable(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        Self::show_clearable_sized(ui, value, placeholder, width, INPUT_BOX_HEIGHT, autofocus)
    }

    /// Renders a custom-height single-line text input with an inline `20x20` clear button
    /// (e.g. `30px` Settings search bar per `settingsEditor2.css`).
    pub fn show_clearable_sized(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        height: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        let mut do_clear = false;
        let has_value = !value.is_empty();
        let out = Self::show_inner(
            ui,
            value,
            placeholder,
            width,
            height,
            autofocus,
            false,
            &[],
            |ui, pal| {
                if has_value {
                    let codicon_font = active_codicon_font();
                    let close_glyph = codicon_glyph("close");
                    let (_, clr_r) = ui
                        .container(Style::row().size(20.0, 20.0).rounded(3.0).center())
                        .hover(|s| s.bg(pal.input_opt_hover_bg))
                        .children_with_response(|ui| {
                            if let Some(ch) = close_glyph
                                && codicon_font != FontKind::Ui
                            {
                                ui.text(ch)
                                    .font(codicon_font)
                                    .text_size(12.0)
                                    .text_color(pal.muted_fg);
                            } else {
                                ui.text("×").text_size(12.0).text_color(pal.muted_fg);
                            }
                        });
                    if clr_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if clr_r.clicked() {
                        do_clear = true;
                    }
                }
            },
        );
        if do_clear {
            value.clear();
        }
        out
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
        Self::show_inner(
            ui,
            value,
            placeholder,
            width,
            INPUT_BOX_HEIGHT,
            autofocus,
            false,
            options,
            |_, _| {},
        )
    }

    /// Renders a single-line text input with custom trailing inline controls (e.g. clear + filter).
    pub fn show_with_trailing(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        autofocus: bool,
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        Self::show_with_trailing_sized(
            ui,
            value,
            placeholder,
            width,
            INPUT_BOX_HEIGHT,
            autofocus,
            trailing,
        )
    }

    /// Renders a custom-height single-line text input with custom trailing inline controls
    /// (e.g. `30px` Keyboard Shortcuts search bar per `keybindingsEditor.css`).
    pub fn show_with_trailing_sized(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        height: f32,
        autofocus: bool,
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        Self::show_inner(
            ui,
            value,
            placeholder,
            width,
            height,
            autofocus,
            false,
            &[],
            trailing,
        )
    }

    /// Renders a multi-line unframed text input inside a single `1px`-bordered container
    /// (e.g. Source Control commit message box).
    pub fn show_multiline(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        rows: u32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let mut inner_resp = None;
        let outer_style = Style::row()
            .w_fill()
            .px(6.0)
            .py(4.0)
            .rounded(radius)
            .bg(pal.input_bg)
            .border(STROKE_THICKNESS, pal.input_border)
            .overflow_hidden();

        let (_, outer_resp) = ui
            .container(outer_style)
            .focus_within(|s| s.border(STROKE_THICKNESS, pal.focus_border))
            .children_with_response(|ui| {
                inner_resp = Some(Self::render_core(
                    ui,
                    value,
                    placeholder,
                    0.0,
                    Some(rows),
                    autofocus,
                ));
            });

        VscTextInputOutput {
            response: inner_resp.expect("VscTextInput multiline response"),
            outer_rect: outer_resp.rect(),
            toggled_option: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn show_inner(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        height: f32,
        autofocus: bool,
        force_focus_border: bool,
        options: &[VscInputOptionToggle<'_>],
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let mut inner_resp = None;
        let mut toggled_option = None;
        let border = if force_focus_border {
            pal.focus_border
        } else {
            pal.input_border
        };

        let mut outer_style = Style::row()
            .h(height)
            .pl(6.0)
            .pr(3.0)
            .gap(2.0)
            .rounded(radius)
            .bg(pal.input_bg)
            .border(STROKE_THICKNESS, border)
            .items_center()
            .overflow_hidden();
        outer_style = if width > 0.0 {
            outer_style.w(width)
        } else {
            outer_style.w_fill()
        };

        let inner_h = (height - STROKE_THICKNESS * 2.0).max(16.0);
        let (_, outer_resp) = ui
            .container(outer_style)
            .focus_within(|s| s.border(STROKE_THICKNESS, pal.focus_border))
            .children_with_response(|ui| {
                inner_resp = Some(Self::render_core(
                    ui,
                    value,
                    placeholder,
                    inner_h,
                    None,
                    autofocus,
                ));

                if !options.is_empty() {
                    ui.row().gap(2.0).items_center().children(|ui| {
                        for (idx, opt) in options.iter().enumerate() {
                            if VscInputOptionToggle::show(ui, opt.label, opt.active) {
                                toggled_option = Some(idx);
                            }
                        }
                    });
                }
                trailing(ui, &pal);
            });

        VscTextInputOutput {
            response: inner_resp.expect("VscTextInput inner text_input response"),
            outer_rect: outer_resp.rect(),
            toggled_option,
        }
    }

    /// Single-point encapsulation of `cpui`'s unframed text editing core (`ADR-0006` Hard Lock 3B).
    fn render_core(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        height: f32,
        multiline_rows: Option<u32>,
        autofocus: bool,
    ) -> Response {
        let mut input = ui
            .text_input(value)
            .unframed()
            .placeholder(placeholder)
            .w_fill();
        if let Some(rows) = multiline_rows {
            input = input.multiline(rows);
        } else if height > 0.0 {
            input = input.h(height);
        }
        if autofocus {
            input = input.autofocus();
        }
        input.response()
    }
}
