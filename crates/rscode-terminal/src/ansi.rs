//! ANSI 16-color, xterm 256-color, and 24-bit TrueColor palette resolution.

#![forbid(unsafe_code)]

use rscode_theme::{Rgba8, WorkbenchColors};

/// Resolved terminal color palette derived from workbench theme colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalPalette {
    /// Default foreground color (`SGR 39`).
    pub foreground: Rgba8,
    /// Default background color (`SGR 49`).
    pub background: Rgba8,
    /// Default cursor color.
    pub cursor: Rgba8,
    /// Standard ANSI 16-color table (`0..=7` normal, `8..=15` bright).
    pub ansi: [Rgba8; 16],
}

impl TerminalPalette {
    /// Builds a terminal palette from [`WorkbenchColors`].
    #[must_use]
    pub const fn from_workbench_colors(colors: &WorkbenchColors) -> Self {
        Self {
            foreground: colors.editor_fg,
            background: match colors.terminal_bg {
                Some(bg) => bg,
                None => colors.panel_bg,
            },
            cursor: colors.editor_cursor_fg,
            ansi: colors.terminal_ansi,
        }
    }

    /// Canonical VS Code Dark Modern terminal palette.
    #[must_use]
    pub const fn dark_modern() -> Self {
        let colors = WorkbenchColors::dark_modern();
        Self::from_workbench_colors(&colors)
    }

    /// Canonical VS Code Light Modern terminal palette.
    #[must_use]
    pub const fn light_modern() -> Self {
        let colors = WorkbenchColors::light_modern();
        Self::from_workbench_colors(&colors)
    }

    /// Resolves a semantic [`TermColor`] into a concrete [`Rgba8`] value using this palette.
    #[must_use]
    pub const fn resolve(&self, color: TermColor) -> Rgba8 {
        match color {
            TermColor::DefaultFg => self.foreground,
            TermColor::DefaultBg => self.background,
            TermColor::Ansi(idx) => self.ansi[(idx & 0x0f) as usize],
            TermColor::Indexed256(idx) => xterm_256_color(idx, &self.ansi),
            TermColor::TrueColor(rgba) => rgba,
        }
    }
}

impl Default for TerminalPalette {
    fn default() -> Self {
        Self::dark_modern()
    }
}

/// Semantic terminal color stored per cell so theme switches can re-resolve colors in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TermColor {
    /// Theme default foreground color.
    DefaultFg,
    /// Theme default background color.
    DefaultBg,
    /// Standard 16-color ANSI palette entry (`0..=15`).
    Ansi(u8),
    /// Extended xterm 256-color table entry (`0..=255`).
    Indexed256(u8),
    /// Explicit 24-bit TrueColor RGBA value.
    TrueColor(Rgba8),
}

impl TermColor {
    /// Returns `true` if this color depends on the active [`TerminalPalette`].
    ///
    /// Note: `Indexed256(0..16)` also resolves through `palette.ansi`.
    #[must_use]
    pub const fn is_palette_dependent(self) -> bool {
        match self {
            Self::DefaultFg | Self::DefaultBg | Self::Ansi(_) => true,
            Self::Indexed256(idx) => idx < 16,
            Self::TrueColor(_) => false,
        }
    }
}

/// Resolves an xterm 256-color index:
/// - `0..16`: pulled directly from `ansi16`
/// - `16..232`: 6x6x6 RGB cube (`[0, 95, 135, 175, 215, 255]`)
/// - `232..256`: 24-step grayscale ramp (`8 + (idx - 232) * 10`)
#[must_use]
pub const fn xterm_256_color(index: u8, ansi16: &[Rgba8; 16]) -> Rgba8 {
    if index < 16 {
        return ansi16[index as usize];
    }
    if index < 232 {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let cube = index - 16;
        let r = LEVELS[(cube / 36) as usize];
        let g = LEVELS[((cube % 36) / 6) as usize];
        let b = LEVELS[(cube % 6) as usize];
        return Rgba8 { r, g, b, a: 0xff };
    }
    let gray = 8 + (index - 232) * 10;
    Rgba8 {
        r: gray,
        g: gray,
        b: gray,
        a: 0xff,
    }
}
