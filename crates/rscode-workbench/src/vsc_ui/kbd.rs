//! Skinless VS Code `1.151.1` 3D beveled keybinding keycap primitive (`ADR-0008` Decision A).
//!
//! Renders `18px`-tall keycaps (`keybindingLabel.*`, `3px` radius, `1px` top/left/right `border`
//! and `1px` `bottomBorder` bevel) matching `specs/vscode-1.151.1-live-dom.json` with zero heap
//! allocations. Consecutive macOS modifier symbols (`⌃`, `⌥`, `⇧`, `⌘`) are split into individual
//! single-key keycaps separated by `2px`, with `6px` gap between two-step chord strokes.

use std::fmt::{self, Display, Write as _};

use cpui::{Response, Style, Ui};

use super::{
    KEYBINDING_LABEL_HEIGHT, KEYBINDING_LABEL_RADIUS, STROKE_THICKNESS, VscPalette,
};

struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackBuf<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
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

    /// Renders a shortcut chord with optional focused-row high-contrast foreground (`#FFFFFF`).
    pub fn show_with_focused(ui: &mut Ui<'_>, chord: &str, focused: bool) -> Response {
        let mut first_outer = true;
        let (_, resp) = ui
            .container(Style::row().gap(10.0).items_center())
            .children_with_response(|ui| {
                let pal = VscPalette::current();
                for step in chord.split(' ').filter(|s| !s.is_empty()) {
                    let _ = first_outer;
                    first_outer = false;
                    ui.row().gap(4.0).items_center().children(|ui| {
                        let mut first = true;
                        for part in step.split('+').filter(|s| !s.is_empty()) {
                            if !first {
                                ui.text("+").text_size(11.0).text_color(pal.muted_fg);
                            }
                            first = false;
                            for_each_mac_or_plain_key(part, |cap| {
                                Self::show_keycap_styled(ui, cap, focused);
                            });
                        }
                    });
                }
            });
        resp
    }

    /// Renders a single `18px`-tall beveled keycap with `1px` `border` and `1px` `bottomBorder`.
    pub fn show_keycap(ui: &mut Ui<'_>, key: &str) -> Response {
        Self::show_keycap_styled(ui, key, false)
    }

    /// Renders a single `18px`-tall beveled keycap with optional focused-row white foreground.
    pub fn show_keycap_styled(ui: &mut Ui<'_>, key: &str, focused: bool) -> Response {
        let pal = VscPalette::current();
        let fg = if focused { cpui::Color::hex(0xFFFFFF) } else { pal.kbd_fg };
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
                            .px(5.0)
                            .rounded(2.0)
                            .bg(pal.kbd_bg)
                            .center(),
                    )
                    .children(|ui| {
                        ui.text(key).text_size(11.0).text_color(fg);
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
