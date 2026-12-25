//! Skinless VS Code `1.151.1` badge / chip primitive (`ADR-0008` Decision A).
//!
//! Replaces raw `cpui` `ui.badge(...)` calls with `VscPalette`-backed flat chips supporting
//! accent, warning, neutral, and closable variants with zero `cpui::Theme` leakage.

use cpui::{Color, CursorIcon, Response, Style, Ui};

use super::{
    CORNER_RADIUS_SMALL, STROKE_THICKNESS, VscPalette, active_codicon_font, codicon_glyph,
};

/// Semantic visual tone for [`VscBadge`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VscBadgeTone {
    /// Primary accent badge (`badge.background` / `badge.foreground`).
    #[default]
    Accent,
    /// Warning / caution chip (amber-tinted surface + foreground).
    Warning,
    /// Subtle neutral metadata chip.
    Neutral,
}

/// Locked skinless VS Code badge / chip primitive.
pub struct VscBadge<'a> {
    label: &'a str,
    tone: VscBadgeTone,
    closable: bool,
}

impl<'a> VscBadge<'a> {
    /// Creates a new accent-toned badge with `label`.
    #[must_use]
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            tone: VscBadgeTone::Accent,
            closable: false,
        }
    }

    /// Selects the semantic tone.
    #[must_use]
    pub const fn tone(mut self, tone: VscBadgeTone) -> Self {
        self.tone = tone;
        self
    }

    /// Convenience helper for [`VscBadgeTone::Warning`].
    #[must_use]
    pub const fn warning(mut self) -> Self {
        self.tone = VscBadgeTone::Warning;
        self
    }

    /// Enables a trailing close icon button (`codicon-close`) for removable filter chips.
    #[must_use]
    pub const fn closable(mut self) -> Self {
        self.closable = true;
        self
    }

    /// Renders the badge and returns `true` when its close button was clicked.
    pub fn show(self, ui: &mut Ui<'_>) -> bool {
        let (closed, _) = self.show_with_response(ui);
        closed
    }

    /// Renders the badge and returns `(closed, response)`.
    pub fn show_with_response(self, ui: &mut Ui<'_>) -> (bool, Response) {
        let pal = VscPalette::current();
        let (bg, border, fg) = match self.tone {
            VscBadgeTone::Accent => (pal.badge_bg, pal.badge_bg, pal.badge_fg),
            VscBadgeTone::Warning => {
                let warn = if pal.is_dark {
                    Color::hex(0xCCA700)
                } else {
                    Color::hex(0xBF8803)
                };
                (warn.alpha(0.18), warn.alpha(0.45), warn)
            }
            VscBadgeTone::Neutral => (pal.hover_bg, pal.surface_border, pal.fg),
        };
        let mut closed = false;
        let close_font = active_codicon_font();
        let close_glyph = codicon_glyph("close");
        let (_, resp) = ui
            .container(
                Style::row()
                    .h(18.0)
                    .px(6.0)
                    .gap(4.0)
                    .rounded(CORNER_RADIUS_SMALL)
                    .bg(bg)
                    .border(STROKE_THICKNESS, border)
                    .items_center(),
            )
            .children_with_response(|ui| {
                ui.text(self.label).text_size(11.0).text_color(fg);
                if self.closable {
                    let (_, close_r) = ui
                        .container(
                            Style::row()
                                .size(14.0, 14.0)
                                .rounded(2.0)
                                .center(),
                        )
                        .hover(|s| s.bg(fg.alpha(0.18)))
                        .children_with_response(|ui| {
                            if let Some(ch) = close_glyph
                                && close_font != cpui::FontKind::Ui
                            {
                                ui.text(ch)
                                    .font(close_font)
                                    .text_size(11.0)
                                    .text_color(fg);
                            } else {
                                ui.text("×").text_size(11.0).text_color(fg);
                            }
                        });
                    if close_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if close_r.clicked() {
                        closed = true;
                    }
                }
            });
        (closed, resp)
    }
}
