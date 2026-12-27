//! Skinless VS Code `1.151.1` single-line/autogrow text input & inline option toggle primitives
//! (`ADR-0006` Hard Lock 3, `ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/base/browser/ui/inputbox/inputBox.css`
//! - `src/vs/base/browser/ui/findinput/findInput.css`
//! - `src/vs/base/browser/ui/toggle/toggle.css`
//!
//! Wraps `ui.text_input(value).unframed()` inside a single `1px`-bordered `ui.row()` container
//! (`26px` height per `specs/vscode-1.151.1-live-dom.json`, Modern `4px` / Classic `2px` radius).
//! Guarantees:
//! - Zero double border (inner `text_input` is strictly `.unframed()`)
//! - Zero `3px` outer glow halo (focus uses `.focus_within(|s| s.border(1.0, pal.focus_border))`)
//! - Optional trailing `20x20` [`VscInputOptionToggle`] buttons rendering `codicon.ttf` glyphs
//!   (`case-sensitive` U+EAB1, `whole-word` U+EB7E, `regex` U+EB38, `preserve-case` U+EB2E)

use cpui::{Color, CursorIcon, FontKind, Response, Style, Ui};

use super::{
    CORNER_RADIUS_SMALL, INPUT_BOX_HEIGHT, STROKE_THICKNESS, VscPalette, VscScrollArea,
    active_codicon_font, codicon_glyph,
};

/// Single-line input option toggle button (`case-sensitive`, `whole-word`, `regex`, `preserve-case`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VscInputOptionToggle<'a> {
    /// Short fallback label (`"Aa"`, `"ab"`, `".*"`, `"AB"`) used when Codicon font is absent.
    pub label: &'a str,
    /// Optional Codicon icon name from `codicon_mapping.json` (`"case-sensitive"`, `"whole-word"`,
    /// `"regex"`, `"preserve-case"`).
    pub codicon_name: Option<&'a str>,
    /// Accessible tooltip/label text.
    pub aria_label: &'a str,
    /// Current active state.
    pub active: bool,
}

/// Convenience alias matching `ADR-0012` terminology.
pub type VscInputToggle<'a> = VscInputOptionToggle<'a>;

impl<'a> VscInputOptionToggle<'a> {
    /// Constructs a new toggle descriptor, automatically resolving well-known labels
    /// (`"Aa"`, `"ab"`, `".*"`, `"AB"`) to their `codicon.ttf` glyph names.
    #[must_use]
    pub const fn new(label: &'a str, aria_label: &'a str, active: bool) -> Self {
        Self {
            label,
            codicon_name: None,
            aria_label,
            active,
        }
    }

    /// Constructs a toggle descriptor backed explicitly by a `codicon.ttf` glyph name.
    #[must_use]
    pub const fn codicon(
        codicon_name: &'a str,
        fallback_label: &'a str,
        aria_label: &'a str,
        active: bool,
    ) -> Self {
        Self {
            label: fallback_label,
            codicon_name: Some(codicon_name),
            aria_label,
            active,
        }
    }

    fn resolve_codicon(codicon_name: Option<&str>, label: &str) -> Option<char> {
        let name = codicon_name.or(match label {
            "Aa" => Some("case-sensitive"),
            "ab" => Some("whole-word"),
            ".*" => Some("regex"),
            "AB" => Some("preserve-case"),
            _ => None,
        })?;
        codicon_glyph(name)
    }

    /// Renders a `20x20` inline option toggle using `inputOption.*` tokens and returns `true`
    /// when clicked this frame.
    pub fn show(ui: &mut Ui<'_>, label: &str, active: bool) -> bool {
        Self::show_descriptor(ui, VscInputOptionToggle::<'_>::new(label, label, active))
    }

    /// Renders a `20x20` inline option toggle from a [`VscInputOptionToggle`] descriptor,
    /// preferring real `codicon.ttf` glyphs (`20x20` hit box, `3px` radius, `1px` active border).
    pub fn show_descriptor(ui: &mut Ui<'_>, opt: VscInputOptionToggle<'_>) -> bool {
        let pal = VscPalette::current();
        let bg = if opt.active {
            pal.input_opt_active_bg
        } else {
            Color::hex(0x000000).alpha(0.0)
        };
        let border = if opt.active {
            pal.input_opt_active_border
        } else {
            Color::hex(0x000000).alpha(0.0)
        };
        let fg = if opt.active {
            pal.input_opt_active_fg
        } else {
            pal.input_fg
        };
        let codicon_font = active_codicon_font();
        let glyph = Self::resolve_codicon(opt.codicon_name, opt.label);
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
                if opt.active {
                    s
                } else {
                    s.bg(pal.input_opt_hover_bg)
                }
            })
            .children_with_response(|ui| {
                if let Some(ch) = glyph
                    && codicon_font != FontKind::Ui
                {
                    ui.text(ch)
                        .font(codicon_font)
                        .text_size(14.0)
                        .text_color(fg);
                    // Expose zero-ink semantic label so accessibility trees and locked
                    // `cpui-test` gates resolve `"Aa"`/`"ab"`/`".*"`/`"AB"` at the toggle center.
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .size(20.0, 20.0)
                            .center()
                            .overflow_hidden(),
                    )
                    .children(|ui| {
                        ui.text(opt.label)
                            .text_size(11)
                            .text_color(fg.alpha(0.0));
                    });
                } else {
                    ui.text(opt.label).text_size(11).text_color(fg);
                }
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        resp.clicked()
    }
}

/// Composites `focusBorder` over `input.border` matching CSS
/// `outline: 1px solid var(--vscode-focusBorder); outline-offset: -1px;` over
/// `border: 1px solid var(--vscode-input-border)` (`inputBox.css`).
#[inline]
fn focused_input_border(pal: &VscPalette) -> Color {
    let fg = pal.focus_border;
    let a = fg.a.clamp(0.0, 1.0);
    if a >= 0.999 {
        return fg;
    }
    pal.input_border.mix(fg.alpha(1.0), a)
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
            force_focus_border.then(|| focused_input_border(&VscPalette::current())),
            &[],
            |_, _| {},
        )
    }

    /// Panel input borders override input.border (panelpart.css).
    pub(crate) fn show_panel_filter(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        height: f32,
        border: Color,
    ) -> VscTextInputOutput {
        Self::show_inner(ui, value, placeholder, 0.0, height, false, Some(border), &[], |_, _| {})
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
        Self::show_inner(ui, value, placeholder, width, height, autofocus, None, &[], |_, _| {})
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
            None,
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
        Self::show_with_options_sized(
            ui,
            value,
            placeholder,
            width,
            INPUT_BOX_HEIGHT,
            autofocus,
            options,
        )
    }

    /// Renders a custom-height single-line text input with trailing `20x20`
    /// [`VscInputOptionToggle`] buttons (e.g. `25px` Find widget per `findWidget.css`).
    pub fn show_with_options_sized(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        height: f32,
        autofocus: bool,
        options: &[VscInputOptionToggle<'_>],
    ) -> VscTextInputOutput {
        Self::show_inner(
            ui,
            value,
            placeholder,
            width,
            height,
            autofocus,
            None,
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
            None,
            &[],
            trailing,
        )
    }

    /// Renders an auto-growing text input whose empty and single-line outer height is
    /// strictly `min_height_px` (`26.0px` default), growing with explicit newlines and
    /// estimated soft wraps up to `max_height_px` (`134.0px` default) before scrolling via
    /// [`VscScrollArea`] (zero steady-frame allocations).
    #[allow(clippy::too_many_arguments)]
    pub fn show_autogrow(
        ui: &mut Ui<'_>,
        id: &str,
        value: &mut String,
        placeholder: &str,
        min_height_px: f32,
        max_height_px: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        const LINE_HEIGHT: f32 = 18.0;
        const PAD_Y: f32 = 3.0;
        const AVG_CHAR_W: f32 = 7.2;

        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let min_h = min_height_px.max(INPUT_BOX_HEIGHT);
        let max_h = max_height_px.max(min_h);
        let scope_key = autogrow_hash(id);

        let last_width = ui.local_mut(scope_key, || 240.0_f32, |w| *w);
        let inner_w = (last_width - 12.0 - STROKE_THICKNESS * 2.0).max(40.0);
        let max_cols = (inner_w / AVG_CHAR_W).floor().max(8.0) as usize;
        let line_count = count_wrapped_lines(value, max_cols);
        let unclamped_h = if line_count <= 1 {
            min_h
        } else {
            (line_count as f32 * LINE_HEIGHT + (PAD_Y + STROKE_THICKNESS) * 2.0).max(min_h)
        };
        let outer_h = unclamped_h.min(max_h);
        let inner_h = (outer_h - STROKE_THICKNESS * 2.0).max(16.0);
        let use_multiline = value.contains('\n') || line_count > 1;
        let needs_scroll = unclamped_h > max_h + 0.5;

        let mut inner_resp = None;
        let outer_style = Style::row()
            .w_fill()
            .h(outer_h)
            .pl(6.0)
            .pr(6.0)
            .rounded(radius)
            .bg(pal.input_bg)
            .border(STROKE_THICKNESS, pal.input_border)
            .items_center()
            .overflow_hidden();

        let (_, outer_resp) = ui.key(scope_key, |ui| {
            let focus_border = focused_input_border(&pal);
            ui.container(outer_style)
                .focus_within(|s| s.border(STROKE_THICKNESS, focus_border))
                .children_with_response(|ui| {
                    if needs_scroll {
                        let visible_rows = line_count.clamp(2, 64) as u32;
                        VscScrollArea::new().w_fill().h(inner_h).children(ui, |ui| {
                            inner_resp = Some(Self::render_core(
                                ui,
                                value,
                                placeholder,
                                0.0,
                                Some(visible_rows),
                                autofocus,
                            ));
                        });
                    } else if use_multiline {
                        let rows = line_count.clamp(2, 64) as u32;
                        inner_resp = Some(Self::render_core(
                            ui,
                            value,
                            placeholder,
                            inner_h,
                            Some(rows),
                            autofocus,
                        ));
                    } else {
                        inner_resp = Some(Self::render_core(
                            ui,
                            value,
                            placeholder,
                            inner_h,
                            None,
                            autofocus,
                        ));
                    }
                })
        });

        let rect = outer_resp.rect();
        if rect.w > 0.0 {
            ui.local_mut(scope_key, || rect.w, |w| *w = rect.w);
        }

        VscTextInputOutput {
            response: inner_resp.expect("VscTextInput autogrow response"),
            outer_rect: rect,
            toggled_option: None,
        }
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

        let focus_border = focused_input_border(&pal);
        let (_, outer_resp) = ui
            .container(outer_style)
            .focus_within(|s| s.border(STROKE_THICKNESS, focus_border))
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
        border: Option<Color>,
        options: &[VscInputOptionToggle<'_>],
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        let pal = VscPalette::current();
        let radius = Self::corner_radius(pal.modern_ui);
        let mut inner_resp = None;
        let mut toggled_option = None;
        let focus_border = focused_input_border(&pal);
        let border = border.unwrap_or(pal.input_border);

        let mut outer_style = Style::row()
            .h(height)
            .pl(6.0)
            .pr(0.0)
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
            .focus_within(|s| s.border(STROKE_THICKNESS, focus_border))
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
                            if VscInputOptionToggle::show_descriptor(ui, *opt) {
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
        let mut theme = ui.theme();
        theme.muted_foreground = VscPalette::current().input_placeholder_fg;
        ui.with_theme(theme, |ui| {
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
        })
    }
}

/// Counts explicit and soft-wrapped lines without heap allocation.
fn count_wrapped_lines(text: &str, max_cols: usize) -> usize {
    if text.is_empty() {
        return 1;
    }
    let cols = max_cols.max(1);
    let mut total = 0usize;
    for line in text.split('\n') {
        let len = line.chars().count();
        if len == 0 {
            total += 1;
        } else {
            total += len.div_ceil(cols);
        }
    }
    total.max(1)
}

/// Stable FNV-1a 64-bit hash for `show_autogrow` per-instance local state.
const fn autogrow_hash(id: &str) -> u64 {
    let bytes = id.as_bytes();
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0100_0000_01b3_u64);
        i += 1;
    }
    h
}
