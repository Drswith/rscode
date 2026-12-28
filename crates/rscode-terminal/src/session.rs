//! High-level terminal session lifecycle and keyboard VT sequence encoder.

#![forbid(unsafe_code)]

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;

use crate::TermCell;
use crate::ansi::TerminalPalette;
use crate::grid::{DEFAULT_SCROLLBACK_LIMIT, TermCursor, TerminalGrid};
use crate::pty::{PtyEvent, PtyHandle};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Configuration options for [`TerminalSession::spawn_with_options`].
pub struct TerminalSpawnOptions {
    /// Explicit numeric session identifier.
    pub id: u64,
    /// Optional explicit initial title (defaults to shell basename).
    pub title: Option<String>,
    /// Optional shell executable path or name (`None` picks platform default).
    pub shell: Option<String>,
    /// Command-line arguments passed to the shell.
    pub args: Vec<String>,
    /// Initial terminal width in columns (minimum 2).
    pub cols: u16,
    /// Initial terminal height in rows (minimum 1).
    pub rows: u16,
    /// Initial color palette.
    pub palette: TerminalPalette,
    /// Maximum scrollback history rows retained.
    pub scrollback_limit: usize,
    /// Callback invoked on the PTY reader thread whenever new output or exit events arrive.
    pub wake: Box<dyn Fn() + Send + Sync>,
}

/// Interactive or headless terminal session combining a [`TerminalGrid`], `vte::Parser`, and
/// optional platform PTY/ConPTY process handle.
pub struct TerminalSession {
    /// Unique numeric session identifier.
    pub id: u64,
    /// Process/shell display title (e.g. `"zsh"`), never overwritten by OSC `0`/`2` sequences.
    pub title: String,
    /// Latest dynamic title received via OSC `0` or OSC `2` escape sequences.
    sequence_title: String,
    /// Current terminal width in columns.
    pub cols: u16,
    /// Current terminal height in rows.
    pub rows: u16,
    grid: TerminalGrid,
    parser: vte::Parser,
    pty: Option<PtyHandle>,
    cached_exit_code: Option<i32>,
}

impl TerminalSession {
    /// Spawns a live PTY terminal session rooted in `cwd` using default options.
    ///
    /// # Errors
    ///
    /// Returns an error if PTY creation, argument encoding, or process spawning fails.
    pub fn spawn(
        cwd: &Path,
        shell: Option<&str>,
        cols: u16,
        rows: u16,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        let id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        Self::spawn_with_options(
            cwd,
            TerminalSpawnOptions {
                id,
                title: None,
                shell: shell.map(ToOwned::to_owned),
                args: Vec::new(),
                cols,
                rows,
                palette: TerminalPalette::default(),
                scrollback_limit: DEFAULT_SCROLLBACK_LIMIT,
                wake,
            },
        )
    }

    /// Spawns a live PTY terminal session with explicit id, arguments, palette, and scrollback limit.
    ///
    /// # Errors
    ///
    /// Returns an error if PTY creation, argument encoding, or process spawning fails.
    pub fn spawn_with_options(cwd: &Path, opts: TerminalSpawnOptions) -> Result<Self> {
        let cols = opts.cols.max(2);
        let rows = opts.rows.max(1);
        let program = opts.shell.unwrap_or_else(default_shell_program);
        let title = opts.title.unwrap_or_else(|| shell_basename(&program));

        let pty = PtyHandle::spawn(cwd, &program, &opts.args, cols, rows, opts.wake)?;
        let grid = TerminalGrid::new(cols, rows, opts.palette, opts.scrollback_limit);

        Ok(Self {
            id: opts.id,
            title,
            sequence_title: String::new(),
            cols,
            rows,
            grid,
            parser: vte::Parser::new(),
            pty: Some(pty),
            cached_exit_code: None,
        })
    }

    /// Creates an in-memory headless terminal session without spawning a PTY process.
    #[must_use]
    pub fn headless(
        id: u64,
        title: impl Into<String>,
        cols: u16,
        rows: u16,
        palette: TerminalPalette,
    ) -> Self {
        let cols = cols.max(2);
        let rows = rows.max(1);
        Self {
            id,
            title: title.into(),
            sequence_title: String::new(),
            cols,
            rows,
            grid: TerminalGrid::new(cols, rows, palette, DEFAULT_SCROLLBACK_LIMIT),
            parser: vte::Parser::new(),
            pty: None,
            cached_exit_code: None,
        }
    }

    /// Process or shell basename title (e.g. `"zsh"`), corresponding to `${process}`.
    #[must_use]
    pub fn process_title(&self) -> &str {
        &self.title
    }

    /// Updates the process/shell title without affecting [`Self::sequence_title`].
    pub fn set_process_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    /// Latest dynamic title set by OSC `0` or OSC `2` sequences, corresponding to `${sequence}`.
    #[must_use]
    pub fn sequence_title(&self) -> &str {
        &self.sequence_title
    }

    /// Feeds raw VT/ANSI output bytes directly into the parser and cell grid.
    pub fn feed_output(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.parser.advance(&mut self.grid, bytes);
        let dynamic_title = self.grid.title();
        if !dynamic_title.is_empty() && self.sequence_title != dynamic_title {
            dynamic_title.clone_into(&mut self.sequence_title);
        }
    }

    /// Writes raw user input bytes to the child PTY stdin stream.
    ///
    /// # Errors
    ///
    /// Returns an error if no live PTY is attached or the write syscall fails.
    pub fn write_input(&self, bytes: &[u8]) -> Result<()> {
        match &self.pty {
            Some(pty) => pty.write_input(bytes),
            None => Ok(()),
        }
    }

    /// Resizes both the grid (with soft-wrap reflow on primary screen) and the live PTY winsize.
    ///
    /// # Errors
    ///
    /// Returns an error if the OS PTY resize ioctl/API fails.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
        let cols = cols.max(2);
        let rows = rows.max(1);
        self.cols = cols;
        self.rows = rows;
        self.grid.resize(cols, rows);
        if let Some(pty) = &self.pty {
            pty.resize(cols, rows)?;
        }
        Ok(())
    }

    /// Drains all currently queued PTY output and exit events into the terminal grid.
    ///
    /// Returns `true` if any output or exit event was consumed.
    pub fn drain_pty_output(&mut self) -> bool {
        let Some(pty) = &self.pty else {
            return false;
        };
        let mut received_any = false;
        while let Some(event) = pty.try_recv() {
            received_any = true;
            match event {
                PtyEvent::Output(bytes) => {
                    self.parser.advance(&mut self.grid, &bytes);
                    let dynamic_title = self.grid.title();
                    if !dynamic_title.is_empty() && self.sequence_title != dynamic_title {
                        dynamic_title.clone_into(&mut self.sequence_title);
                    }
                }
                PtyEvent::Exited(code) => {
                    self.cached_exit_code = Some(code);
                }
            }
        }
        if self.cached_exit_code.is_none() {
            self.cached_exit_code = pty.exit_code();
        }
        received_any
    }

    /// Zero-alloc contiguous slice for live bottom screen row `row`.
    #[must_use]
    pub fn visible_row(&self, row: u16) -> &[TermCell] {
        self.grid.visible_row(row)
    }

    /// Zero-alloc contiguous slice for viewport row `row` shifted by `display_offset`.
    #[must_use]
    pub fn display_row(&self, row: u16) -> &[TermCell] {
        self.grid.display_row(row)
    }

    /// Scrolls the viewport by `delta_lines` (positive scrolls up into history).
    pub fn scroll_display(&mut self, delta_lines: i32) {
        self.grid.scroll_display(delta_lines);
    }

    /// Current viewport scroll offset above the live bottom screen (`0` = bottom).
    #[must_use]
    pub fn display_offset(&self) -> usize {
        self.grid.display_offset()
    }

    /// Resets the viewport scroll offset back to the live bottom screen.
    pub fn scroll_to_bottom(&mut self) {
        self.grid.scroll_to_bottom();
    }

    /// Number of rows currently retained in scrollback history.
    #[must_use]
    pub fn scrollback_len(&self) -> usize {
        self.grid.scrollback_len()
    }

    /// Clears the screen and scrollback history and homes the cursor.
    pub fn clear(&mut self) {
        self.grid.clear();
    }

    /// Extracts selected plain text using signed row indices (`< 0` for scrollback, `>= 0` for live screen).
    #[must_use]
    pub fn selection_text(&self, start: (i32, u16), end: (i32, u16)) -> String {
        self.grid.selection_text(start, end)
    }

    /// Current cursor state snapshot.
    #[must_use]
    pub fn cursor_state(&self) -> TermCursor {
        self.grid.cursor_state()
    }

    /// Replaces the active color palette and immediately re-resolves palette-dependent cells.
    pub fn set_palette(&mut self, palette: TerminalPalette) {
        self.grid.set_palette(palette);
    }

    /// Monotonic revision counter for change detection.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.grid.revision()
    }

    /// Returns and clears all dirty visible row indices in ascending order.
    pub fn take_dirty_rows(&mut self) -> Vec<u16> {
        self.grid.take_dirty_rows()
    }

    /// Whether the alternate screen buffer (`?1049h` / `?47h` / `?1047h`) is active.
    #[must_use]
    pub fn is_alt_screen(&self) -> bool {
        self.grid.is_alt_screen()
    }

    /// Whether DECCKM (`?1h`) application cursor key mode is enabled.
    #[must_use]
    pub fn application_cursor_keys(&self) -> bool {
        self.grid.application_cursor_keys()
    }

    /// Whether bracketed paste mode (`?2004h`) is enabled.
    #[must_use]
    pub fn bracketed_paste(&self) -> bool {
        self.grid.bracketed_paste()
    }

    /// Child process exit code once exited, or `None` while running or headless.
    #[must_use]
    pub fn exit_code(&self) -> Option<i32> {
        self.cached_exit_code
            .or_else(|| self.pty.as_ref().and_then(PtyHandle::exit_code))
    }

    /// Child process ID if a live PTY is attached.
    #[must_use]
    pub fn child_pid(&self) -> Option<u32> {
        self.pty.as_ref().map(PtyHandle::child_pid)
    }

    /// Gracefully shuts down the child PTY process tree and reaps all resources.
    pub fn shutdown(&mut self) {
        if let Some(mut pty) = self.pty.take() {
            pty.shutdown();
            if self.cached_exit_code.is_none() {
                self.cached_exit_code = pty.exit_code();
            }
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn default_shell_program() -> String {
    #[cfg(unix)]
    {
        if let Ok(shell) = std::env::var("SHELL")
            && !shell.trim().is_empty()
        {
            return shell;
        }
        "/bin/sh".to_owned()
    }
    #[cfg(windows)]
    {
        if let Ok(comspec) = std::env::var("COMSPEC")
            && !comspec.trim().is_empty()
        {
            return comspec;
        }
        "powershell.exe".to_owned()
    }
}

fn shell_basename(program: &str) -> String {
    Path::new(program)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("terminal")
        .to_owned()
}

/// Modifier flags accompanying a [`TerminalKey`] event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TermKeyMods {
    /// Shift modifier.
    pub shift: bool,
    /// Alt / Option modifier.
    pub alt: bool,
    /// Control modifier.
    pub ctrl: bool,
}

impl TermKeyMods {
    /// Returns the xterm CSI modifier parameter (`2..=8`), or `1` when no modifiers are pressed.
    #[must_use]
    pub const fn xterm_param(self) -> u8 {
        let mut code = 1u8;
        if self.shift {
            code += 1;
        }
        if self.alt {
            code += 2;
        }
        if self.ctrl {
            code += 4;
        }
        code
    }
}

/// Logical key identifiers mapped to VT/xterm escape sequences by [`encode_terminal_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKey {
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Right arrow key.
    Right,
    /// Left arrow key.
    Left,
    /// Home key.
    Home,
    /// End key.
    End,
    /// Page Up key.
    PageUp,
    /// Page Down key.
    PageDown,
    /// Backspace key.
    Backspace,
    /// Forward Delete key.
    Delete,
    /// Enter / Return key.
    Enter,
    /// Tab key.
    Tab,
    /// Escape key.
    Escape,
    /// Function keys `F1..=F12`.
    F(u8),
    /// Printable or control character key.
    Char(char),
}

/// Encodes a [`TerminalKey`] and modifier state into exact VT/xterm byte sequences.
#[must_use]
pub fn encode_terminal_key(key: TerminalKey, mods: TermKeyMods, app_cursor: bool) -> Vec<u8> {
    let mod_param = mods.xterm_param();

    match key {
        TerminalKey::Up => encode_cursor_key(b'A', mod_param, app_cursor),
        TerminalKey::Down => encode_cursor_key(b'B', mod_param, app_cursor),
        TerminalKey::Right => encode_cursor_key(b'C', mod_param, app_cursor),
        TerminalKey::Left => encode_cursor_key(b'D', mod_param, app_cursor),
        TerminalKey::Home => encode_cursor_key(b'H', mod_param, app_cursor),
        TerminalKey::End => encode_cursor_key(b'F', mod_param, app_cursor),
        TerminalKey::PageUp => encode_tilde_key(5, mod_param),
        TerminalKey::PageDown => encode_tilde_key(6, mod_param),
        TerminalKey::Delete => encode_tilde_key(3, mod_param),
        TerminalKey::Backspace => {
            if mods.alt {
                vec![0x1b, 0x7f]
            } else if mods.ctrl {
                vec![0x08]
            } else {
                vec![0x7f]
            }
        }
        TerminalKey::Enter => {
            if mods.alt {
                vec![0x1b, b'\r']
            } else {
                vec![b'\r']
            }
        }
        TerminalKey::Tab => {
            if mods.shift {
                b"\x1b[Z".to_vec()
            } else if mods.alt {
                vec![0x1b, b'\t']
            } else {
                vec![b'\t']
            }
        }
        TerminalKey::Escape => vec![0x1b],
        TerminalKey::F(n) => encode_function_key(n, mod_param),
        TerminalKey::Char(ch) => {
            let mut out = Vec::with_capacity(5);
            if mods.alt {
                out.push(0x1b);
            }
            if mods.ctrl {
                if let Some(ctrl_byte) = encode_ctrl_char(ch) {
                    out.push(ctrl_byte);
                } else {
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
            } else {
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
            out
        }
    }
}

fn encode_cursor_key(final_byte: u8, mod_param: u8, app_cursor: bool) -> Vec<u8> {
    if mod_param > 1 {
        format!("\x1b[1;{mod_param}{}", final_byte as char).into_bytes()
    } else if app_cursor {
        vec![0x1b, b'O', final_byte]
    } else {
        vec![0x1b, b'[', final_byte]
    }
}

fn encode_tilde_key(code: u8, mod_param: u8) -> Vec<u8> {
    if mod_param > 1 {
        format!("\x1b[{code};{mod_param}~").into_bytes()
    } else {
        format!("\x1b[{code}~").into_bytes()
    }
}

fn encode_function_key(n: u8, mod_param: u8) -> Vec<u8> {
    match n {
        1..=4 => {
            let final_ch = (b'P' + (n - 1)) as char;
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}{final_ch}").into_bytes()
            } else {
                format!("\x1bO{final_ch}").into_bytes()
            }
        }
        5 => encode_tilde_key(15, mod_param),
        6 => encode_tilde_key(17, mod_param),
        7 => encode_tilde_key(18, mod_param),
        8 => encode_tilde_key(19, mod_param),
        9 => encode_tilde_key(20, mod_param),
        10 => encode_tilde_key(21, mod_param),
        11 => encode_tilde_key(23, mod_param),
        12 => encode_tilde_key(24, mod_param),
        _ => Vec::new(),
    }
}

fn encode_ctrl_char(ch: char) -> Option<u8> {
    match ch {
        '@' | ' ' => Some(0x00),
        'a'..='z' => Some((ch as u8) - b'a' + 1),
        'A'..='Z' => Some((ch as u8) - b'A' + 1),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '/' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}
