//! Headless terminal screen cell grid, VT parser, binary IPC framing, and PTY/ConPTY sessions.
//!
//! `rscode-terminal` is the sole workspace library crate permitted controlled OS PTY/ConPTY FFI
//! `unsafe` calls (isolated strictly inside `pty/unix.rs` and `pty/windows.rs`). All VT parsing,
//! cell grid storage, palette resolution, binary IPC framing, and session orchestration modules
//! declare `#![forbid(unsafe_code)]`.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod ansi;
pub mod grid;
pub mod ipc;
mod pty;
mod session;

use bitflags::bitflags;
use rscode_theme::Rgba8;

pub use ansi::{TermColor, TerminalPalette, xterm_256_color};
pub use grid::{DEFAULT_SCROLLBACK_LIMIT, DirtyRows, TermCursor, TermCursorShape, TerminalGrid};
pub use ipc::{FrameDecoder, IpcError, MAX_FRAME_PAYLOAD_LEN, PtyFrame};
pub use session::{
    TermKeyMods, TerminalKey, TerminalSession, TerminalSpawnOptions, encode_terminal_key,
};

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
