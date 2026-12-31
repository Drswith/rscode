//! Skinless VS Code `1.151.1` single-line/autogrow text input & inline option toggle primitives
//! (`ADR-0006` Hard Lock 3, `ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/base/browser/ui/inputbox/inputBox.css`
//! - `src/vs/base/browser/ui/findinput/findInput.css`
//! - `src/vs/base/browser/ui/toggle/toggle.css`
//!
//! Wraps `ui.text_input(value).unframed()` inside a single `1px`-bordered `ui.row()` container
//! (`26px` height per `specs/vscode-1.151.1-ref/ref-dom-boxes.json`, Modern `4px` / Classic `2px` radius).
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
    /// Fallback label used without a Codicon font.
    pub label: &'a str,
    /// Codicon name for search, replace or file pattern controls.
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
        // patternInputWidget.ts toggles, from base/common/codiconsLibrary.ts.
        match name {
            "book" => Some('\u{eaa4}'),
            "exclude" => Some('\u{eae5}'),
            _ => codicon_glyph(name),
        }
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
            crate::transparent()
        };
        let border = if opt.active {
            pal.input_opt_active_border
        } else {
            crate::transparent()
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
                    // Preserve the text label at the toggle center for accessibility.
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
        // toggle.ts uses the default (above) hover, keeping the next input row clear.
        if !opt.aria_label.is_empty() {
            super::VscHoverTooltip::show_attached(ui, &resp, opt.aria_label, None::<&str>, cpui::Side::Top);
        }
        resp.clicked()
    }
}

/// Composites `focusBorder` over `input.border` matching CSS
/// `outline: 1px solid var(--vscode-focusBorder); outline-offset: -1px;` over
/// `border: 1px solid var(--vscode-input-border)` (`inputBox.css`).
#[inline]
pub(crate) fn focused_input_border(pal: &VscPalette) -> Color {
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

/// InputBox uses its placeholder as a title. A CodeEditor paints it as a decoration.
#[derive(Clone, Copy)]
pub enum InputHint<'a> {
    /// InputBox text and delayed hover (inputBox.ts:136,261).
    Placeholder(&'a str),
    /// Visible editor placeholder without a duplicate hover.
    EditorPlaceholder(&'a str),
    /// Accessible name for an input whose owner paints its own hint.
    Label(&'a str),
}

impl<'a> From<&'a str> for InputHint<'a> {
    fn from(text: &'a str) -> Self {
        Self::Placeholder(text)
    }
}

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
    pub fn show<'a>(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: impl Into<InputHint<'a>>,
        width: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        Self::show_inner(ui, value, placeholder, width, INPUT_BOX_HEIGHT, autofocus, None, &[], |_, _| {})
    }

    /// Renders a single-line text input with an explicit forced border highlight (no focus steal).
    pub fn show_bordered(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: &str,
        width: f32,
        force_focus_border: bool,
    ) -> VscTextInputOutput {
        let border = force_focus_border.then(|| focused_input_border(&VscPalette::current()));
        Self::show_inner(ui, value, placeholder, width, INPUT_BOX_HEIGHT, false, border, &[], |_, _| {})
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
                    super::action::bind(ui, &clr_r, "", "Clear");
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
        Self::show_with_options_sized(ui, value, placeholder, width, INPUT_BOX_HEIGHT, autofocus, options)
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
        Self::show_inner(ui, value, placeholder, width, height, autofocus, None, options, |_, _| {})
    }

    /// Renders a single-line text input with custom trailing inline controls (e.g. clear + filter).
    pub fn show_with_trailing<'a>(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: impl Into<InputHint<'a>>,
        width: f32,
        autofocus: bool,
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        Self::show_with_trailing_sized(ui, value, placeholder, width, INPUT_BOX_HEIGHT, autofocus, trailing)
    }

    /// Renders a custom-height single-line text input with custom trailing inline controls
    /// (e.g. `30px` Keyboard Shortcuts search bar per `keybindingsEditor.css`).
    pub fn show_with_trailing_sized<'a>(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: impl Into<InputHint<'a>>,
        width: f32,
        height: f32,
        autofocus: bool,
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        Self::show_inner(ui, value, placeholder, width, height, autofocus, None, &[], trailing)
    }

    /// Renders an auto-growing text input whose empty and single-line outer height is
    /// strictly `min_height_px` (`26.0px` default), growing with explicit newlines and
    /// estimated soft wraps up to `max_height_px` (`134.0px` default) before scrolling via
    /// [`VscScrollArea`] (zero steady-frame allocations).
    #[allow(clippy::too_many_arguments)]
    pub fn show_autogrow<'a>(
        ui: &mut Ui<'_>,
        id: &str,
        value: &mut String,
        placeholder: impl Into<InputHint<'a>>,
        min_height_px: f32,
        max_height_px: f32,
        autofocus: bool,
    ) -> VscTextInputOutput {
        const LINE_HEIGHT: f32 = 18.0;
        const PAD_Y: f32 = 3.0;
        const AVG_CHAR_W: f32 = 7.2;
        let placeholder = placeholder.into();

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

        let (response, outer_resp) = ui.key(scope_key, |ui| {
            let focus_border = focused_input_border(&pal);
            ui.container(outer_style)
                .focus_within(|s| s.border(STROKE_THICKNESS, focus_border))
                .children_with_response(|ui| {
                    let rows = use_multiline.then_some(line_count.clamp(2, 64) as u32);
                    if needs_scroll {
                        VscScrollArea::new().w_fill().h(inner_h).children(ui, |ui| {
                            Self::render_core(ui, value, placeholder, 0.0, rows, autofocus, pal.editor_placeholder_fg)
                        })
                    } else {
                        Self::render_core(ui, value, placeholder, inner_h, rows, autofocus, pal.editor_placeholder_fg)
                    }
                })
        });

        Self::show_hint(ui, &response, placeholder);
        let rect = outer_resp.rect();
        if rect.w > 0.0 {
            ui.local_mut(scope_key, || rect.w, |w| *w = rect.w);
        }

        VscTextInputOutput {
            response,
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
        let outer_style = Style::row()
            .w_fill()
            .px(6.0)
            .py(4.0)
            .rounded(radius)
            .bg(pal.input_bg)
            .border(STROKE_THICKNESS, pal.input_border)
            .overflow_hidden();

        let focus_border = focused_input_border(&pal);
        let (response, outer_resp) = ui
            .container(outer_style)
            .focus_within(|s| s.border(STROKE_THICKNESS, focus_border))
            .children_with_response(|ui| {
                Self::render_core(ui, value, placeholder, 0.0, Some(rows), autofocus, pal.input_placeholder_fg)
            });
        Self::show_hint(ui, &response, placeholder.into());

        VscTextInputOutput {
            response,
            outer_rect: outer_resp.rect(),
            toggled_option: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show_inner<'a>(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: impl Into<InputHint<'a>>,
        width: f32,
        height: f32,
        autofocus: bool,
        border: Option<Color>,
        options: &[VscInputOptionToggle<'_>],
        trailing: impl FnOnce(&mut Ui<'_>, &VscPalette),
    ) -> VscTextInputOutput {
        let pal = VscPalette::current();
        // inputBox.css:11, the find/replace controls sit inside a 4px input.
        let radius = if options.is_empty() { Self::corner_radius(pal.modern_ui) } else { CORNER_RADIUS_SMALL };
        let mut toggled_option = None;
        let focus_border = focused_input_border(&pal);
        let border = border.unwrap_or(pal.input_border);

        let mut outer_style = Style::row()
            .h(height)
            .pl(6.0)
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
        let placeholder = placeholder.into();
        let (response, outer_resp) = ui
            .container(outer_style)
            .focus_within(|s| s.border(STROKE_THICKNESS, focus_border))
            .children_with_response(|ui| {
                let input = Self::render_core(ui, value, placeholder, inner_h, None, autofocus, pal.input_placeholder_fg);
                if !options.is_empty() {
                    // findInput.css and searchview.css set right: 2px.
                    ui.row().pr(2).gap(2).items_center().children(|ui| {
                        for (idx, opt) in options.iter().enumerate() {
                            if VscInputOptionToggle::show_descriptor(ui, *opt) {
                                toggled_option = Some(idx);
                            }
                        }
                    });
                }
                trailing(ui, &pal);
                // Overlay actions must claim the pointer before the input underneath.
                Self::show_hint(ui, &input, placeholder);
                if toggled_option.is_some() {
                    ui.focus(&input);
                }
                input
            });

        VscTextInputOutput {
            response,
            outer_rect: outer_resp.rect(),
            toggled_option,
        }
    }

    /// Single-point encapsulation of `cpui`'s unframed text editing core (`ADR-0006` Hard Lock 3B).
    fn render_core<'a>(
        ui: &mut Ui<'_>,
        value: &mut String,
        placeholder: impl Into<InputHint<'a>>,
        height: f32,
        multiline_rows: Option<u32>,
        autofocus: bool,
        placeholder_fg: Color,
    ) -> Response {
        let mut theme = ui.theme();
        theme.muted_foreground = placeholder_fg;
        let hint = placeholder.into();
        let response = ui.with_theme(theme, |ui| {
            let input = ui.text_input(value).unframed().w_fill();
            let mut input = match hint {
                InputHint::Placeholder(text) | InputHint::EditorPlaceholder(text) => input.placeholder(text),
                InputHint::Label(text) => input.aria_label(text),
            };
            if let Some(rows) = multiline_rows {
                input = input.multiline(rows);
            } else if height > 0.0 {
                input = input.h(height);
            }
            if autofocus {
                input = input.autofocus();
            }
            input.response()
        });
        crate::focus_zone::remember_input(ui, &response);
        response
    }

    fn show_hint(ui: &mut Ui<'_>, response: &Response, hint: InputHint<'_>) {
        // inputBox.ts sets the placeholder as the hover on the editable part.
        // Quick Input owns its rich input backdrop and hover separately.
        if let InputHint::Placeholder(label) = hint
            && !label.is_empty()
            && super::tooltip::current_hover_group() != Some(super::HoverGroup::QuickInput)
        {
            super::VscHoverTooltip::show_input_hint(ui, response, response.rect(), label, None);
        }
    }
}

/// Counts explicit and soft-wrapped lines without heap allocation.
fn count_wrapped_lines(text: &str, max_cols: usize) -> usize {
    text.split('\n')
        .map(|line| line.chars().count().div_ceil(max_cols.max(1)).max(1))
        .sum()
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
