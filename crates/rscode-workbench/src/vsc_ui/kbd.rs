//! Skinless VS Code `1.151.1` 3D beveled keybinding keycap primitive (`ADR-0008` Decision A).
//!
//! Renders `18px`-tall keycaps (`keybindingLabel.*`, `3px` radius, `1px` top/left/right `border`
//! and `1px` `bottomBorder` bevel) matching `specs/vscode-1.151.1-live-dom.json` with zero heap
//! allocations. Consecutive macOS modifier symbols (`⌃`, `⌥`, `⇧`, `⌘`) are split into individual
//! single-key keycaps separated by `4px`, with `10px` gap between two-step chord strokes.

use std::fmt::{self, Display, Write as _};

use cpui::{Response, Style, Ui};

use super::{KEYBINDING_LABEL_HEIGHT, KEYBINDING_LABEL_RADIUS, STROKE_THICKNESS, VscPalette};

pub(super) struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    pub(super) const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    pub(super) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> fmt::Write for StackBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        if bytes.len() > avail {
            return Err(fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

#[inline]
const fn is_mac_modifier_char(ch: char) -> bool {
    matches!(ch, '⌃' | '⌥' | '⇧' | '⌘')
}

/// Calls `f` for each individual keycap slice inside a single non-space chord step.
/// Splits consecutive leading macOS modifier symbols (`⌃`, `⌥`, `⇧`, `⌘`) into separate slices
/// (e.g. `"⇧⌘W"` -> `["⇧", "⌘", "W"]`, `"⌘↩"` -> `["⌘", "↩"]`) with zero heap allocations.
fn for_each_mac_or_plain_key<'a>(part: &'a str, mut f: impl FnMut(&'a str)) {
    let mut rest = part;
    while let Some(ch) = rest.chars().next() {
        if !is_mac_modifier_char(ch) {
            break;
        }
        let len = ch.len_utf8();
        f(&rest[..len]);
        rest = &rest[len..];
    }
    if !rest.is_empty() {
        f(rest);
    }
}

// frostedGlass.css blur(12px) over the focused Quick Input row.
// shortcut: project each cap's border and glyph area until cpui exposes the backdrop.
pub(super) fn blur_keycaps(ui: &mut Ui<'_>, chord: &str, edge: f32, center_y: f32) {
    if chord.is_empty() || chord.contains([' ', '+']) {
        return;
    }
    let font = cpui::Font::ui(11.0);
    let fonts = ui.font_system().clone();
    let pal = VscPalette::current();
    let fg = pal.list_focus_fg;
    let cap_width = |key: &str| 12.0 + fonts.measure(font, key).max(12.0);
    let mut left = edge;
    for_each_mac_or_plain_key(chord, |key| left -= cap_width(key) + 4.0);
    ui.container(Style::row().absolute().inset(1).overflow_hidden())
        .children(|ui| {
            for_each_mac_or_plain_key(chord, |key| {
                let width = cap_width(key);
                let border = 2.0 * (width + KEYBINDING_LABEL_HEIGHT - 2.0) * 0.30;
                let glyph = fonts.measure(font, key) * fonts.metrics(font).x_height * 0.5;
                let sigma = 12.0;
                let peak = (border + glyph) / (std::f32::consts::TAU * sigma * sigma);
                let tint = pal.hover_widget_bg.mix(fg, 1.0 - 0.80).alpha(peak * fg.a);
                let r = 3.0 * sigma / std::f32::consts::SQRT_2;
                let blur = cpui::Gradient::radial(tint, tint.alpha(0.0))
                    .via(tint.alpha(tint.a * (-0.5_f32).exp()))
                    .via_at(1.0 / 3.0);
                ui.container(
                    Style::row()
                        .absolute()
                        .size(2.0 * r, 2.0 * r)
                        .left(left + width * 0.5 - r - 1.0)
                        .top(center_y - r - 1.0)
                        .bg_gradient(blur),
                );
                left += width + 4.0;
            });
        });
}

/// Locked skinless VS Code keyboard shortcut keycap label (`18px` height, `3px` radius, bevel).
pub struct VscKeybindingLabel;

impl VscKeybindingLabel {
    /// Zero-allocation helper formatting any [`Display`] chord (such as `DisplayChord`) into
    /// beveled keycaps via a fixed stack buffer.
    pub fn show_formatted(ui: &mut Ui<'_>, display: impl Display) -> Response {
        let mut buf = StackBuf::<64>::new();
        let _ = write!(&mut buf, "{display}");
        Self::show(ui, buf.as_str())
    }

    /// Renders a shortcut chord string as crisp `18px` beveled keycaps:
    /// - Two-step chords separated by `' '` use a `10px` step gap (`keybindingLabel.css`: `6px + 2px + 2px`).
    /// - Consecutive macOS modifiers (`⌃`, `⌥`, `⇧`, `⌘`) split into individual `4px`-gapped caps (`margin: 0 2px`).
    /// - `'+'`-joined Windows/Linux chords render compact `+` joiners between keycaps.
    pub fn show(ui: &mut Ui<'_>, chord: &str) -> Response {
        Self::show_with_focused(ui, chord, false)
    }

    /// Renders a shortcut chord with optional focused-row foreground.
    pub fn show_with_focused(ui: &mut Ui<'_>, chord: &str, focused: bool) -> Response {
        Self::show_with_row_state(ui, chord, focused, false)
    }

    /// Renders a shortcut chord honoring `quickInput.css` row states:
    /// - `focused`: transparent bg, inherited fg, 30% fg border and widget shadow
    /// - `hovered`: transparent bg, normal fg, `30%` fg border
    pub fn show_with_row_state(
        ui: &mut Ui<'_>,
        chord: &str,
        focused: bool,
        hovered: bool,
    ) -> Response {
        let (_, resp) = ui
            .container(Style::row().gap(10.0).items_center())
            .children_with_response(|ui| {
                let pal = VscPalette::current();
                for step in chord.split(' ').filter(|s| !s.is_empty()) {
                    ui.row().gap(4.0).items_center().children(|ui| {
                        let mut first = true;
                        for part in step.split('+').filter(|s| !s.is_empty()) {
                            if !first {
                                ui.text("+").text_size(11.0).text_color(pal.muted_fg);
                            }
                            first = false;
                            for_each_mac_or_plain_key(part, |cap| {
                                Self::show_keycap_row_state(ui, cap, focused, hovered);
                            });
                        }
                    });
                }
            });
        resp
    }

    /// Renders a single `18px`-tall beveled keycap with `1px` `border` and `1px` `bottomBorder`.
    pub fn show_keycap(ui: &mut Ui<'_>, key: &str) -> Response {
        Self::show_keycap_row_state(ui, key, false, false)
    }

    /// Renders a single `18px`-tall beveled keycap with optional focused-row foreground.
    pub fn show_keycap_styled(ui: &mut Ui<'_>, key: &str, focused: bool) -> Response {
        Self::show_keycap_row_state(ui, key, focused, false)
    }

    /// Renders a single `24x18` (min-width `24px`, height `18px`) beveled keycap matching
    /// `keybindingLabel.css` (`content-box`: `min-width: 12px; padding: 3px 5px; border: 1px`)
    /// and `quickInput.css` focused/hover overrides (no double-composited border/bg).
    pub fn show_keycap_row_state(
        ui: &mut Ui<'_>,
        key: &str,
        focused: bool,
        hovered: bool,
    ) -> Response {
        let pal = VscPalette::current();
        let transparent = crate::transparent();
        let (bg, fg, border, bottom_border) = if focused || hovered {
            let fg = if focused {
                pal.list_focus_fg
            } else {
                pal.kbd_fg
            };
            (transparent, fg, fg.alpha(0.30), fg.alpha(0.30))
        } else {
            (
                pal.kbd_bg,
                pal.kbd_fg,
                pal.kbd_border,
                pal.kbd_bottom_border,
            )
        };
        let bevel = bottom_border != border;
        let mut cap = Style::stack()
            .h(KEYBINDING_LABEL_HEIGHT)
            .min_w(24.0)
            .rounded(KEYBINDING_LABEL_RADIUS)
            .bg(bg)
            .overflow_hidden();
        if !bevel {
            cap = cap.border(STROKE_THICKNESS, border);
        }
        let (_, resp) = ui.container(cap).children_with_response(|ui| {
            // Keep the translucent bottom border from compositing twice.
            if bevel {
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0)
                        .right(0)
                        .top(0)
                        .bottom(STROKE_THICKNESS)
                        .overflow_hidden(),
                )
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .absolute()
                            .top(0)
                            .left(0)
                            .right(0)
                            .h(KEYBINDING_LABEL_HEIGHT)
                            .rounded(KEYBINDING_LABEL_RADIUS)
                            .border(STROKE_THICKNESS, border),
                    );
                });
            }
            let padding = if bevel { 5.0 + STROKE_THICKNESS } else { 5.0 };
            ui.container(Style::row().w_fill().h_fill().px(padding).center())
                .children(|ui| {
                    // shortcut: approximate macOS 1x smoothing with a luma-weighted
                    // coverage pass until cpui supports subpixel AA (style.css).
                    let font = cpui::Font::ui(11.0);
                    if cfg!(target_os = "macos") && ui.scale_factor() == 1.0 && fg.a == 1.0 {
                        let luma = 0.2126 * fg.r + 0.7152 * fg.g + 0.0722 * fg.b;
                        // Modern's fractional inline boxes need the regular advance before
                        // stem darkening. Keep the Classic raster path unchanged.
                        if pal.modern_ui {
                            let width = ui.font_system().measure(font, key);
                            let label = ui.text(key).text_size(11).line_height(10);
                            if key.chars().count() != 1 {
                                label.text_color(fg);
                            } else if luma >= 0.5 {
                                label.w(width).font_semibold().text_color(fg);
                            } else {
                                // Use cpui-render's dark-ink contrast factor in one pass.
                                let gamma = super::glyph_gamma(fg);
                                let ink = cpui::Color {
                                    r: fg.r / gamma,
                                    g: fg.g / gamma,
                                    b: fg.b / gamma,
                                    ..fg
                                };
                                let w = if key.chars().all(char::is_alphanumeric) {
                                    width
                                } else {
                                    width.ceil()
                                };
                                label.w(w).text_color(ink);
                            }
                            return;
                        }
                        let ink = fg.alpha(luma * luma * (3.0 - 2.0 * luma));
                        let metrics = ui.font_system().metrics(font);
                        let h = metrics.ascent + metrics.descent;
                        let w = ui.font_system().measure(font, key).ceil();
                        ui.container(Style::row().absolute().inset(0).center())
                            .children(|ui| {
                                ui.canvas(w, h).paint(|p| p.text(font, (0., 0.), key, ink));
                            });
                    }
                    ui.text(key).text_size(11).line_height(10).text_color(fg);
                });
            // keybindingLabel.ts paints the inset shadow one row above border-bottom.
            let edge = Style::row()
                .absolute()
                .left(STROKE_THICKNESS)
                .right(STROKE_THICKNESS)
                .h(STROKE_THICKNESS);
            ui.container(edge.bottom(STROKE_THICKNESS).bg(pal.widget_shadow));
            if bevel {
                ui.container(edge.bottom(0).bg(bottom_border));
            }
        });
        resp
    }
}
