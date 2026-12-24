//! Headless terminal screen cell types and PTY geometry contracts.
//!
//! Note: This is the only workspace crate permitted to encapsulate controlled OS PTY/ConPTY
//! FFI calls in M3 (`DRS-296`); in M0 all pure data models remain safe Rust.

use bitflags::bitflags;
use rscode_theme::Rgba8;

bitflags! {
    /// Per-cell visual attributes emitted by the VT parser.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct TermCellFlags: u8 {
        /// Bold text attribute.
        const BOLD        = 1 << 0;
        /// Italic text attribute.
        const ITALIC      = 1 << 1;
        /// Underlined text attribute.
        const UNDERLINE   = 1 << 2;
        /// Swapped foreground/background video attribute.
        const INVERSE     = 1 << 3;
        /// Leading cell of a double-width CJK/Emoji glyph.
        const WIDE_CHAR   = 1 << 4;
        /// Trailing spacer cell of a double-width glyph.
        const WIDE_SPACER = 1 << 5;
    }
}

/// One character cell inside the terminal grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermCell {
    /// Unicode scalar value (`' '` when blank).
    pub ch: char,
    /// Resolved foreground color.
    pub fg: Rgba8,
    /// Resolved background color.
    pub bg: Rgba8,
    /// Cell style flags.
    pub flags: TermCellFlags,
}

impl TermCell {
    /// Creates an empty space cell using the given default colors.
    #[must_use]
    pub const fn blank(fg: Rgba8, bg: Rgba8) -> Self {
        Self {
            ch: ' ',
            fg,
            bg,
            flags: TermCellFlags::empty(),
        }
    }
}

/// Terminal dimensions in character columns and rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalSize {
    /// Number of columns (minimum 2).
    pub cols: u16,
    /// Number of rows (minimum 1).
    pub rows: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self { cols: 80, rows: 24 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_default_blank_cell_and_size() {
        let cell = TermCell::blank(Rgba8::rgb(0xCCCCCC), Rgba8::rgb(0x181818));
        assert_eq!(cell.ch, ' ');
        assert_eq!(TerminalSize::default(), TerminalSize { cols: 80, rows: 24 });
    }
}
