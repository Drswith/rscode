//! Pure-CPU `Frame::cell_*` integrated terminal panel, multi-instance vertical tree,
//! Panel top-right action bar, and input bridge (`DRS-322`, `ADR-0004` Decision G).

pub(crate) mod editor_canvas;
mod appearance;
mod input;
mod menu;
mod profiles;
mod hint;
mod paint;
mod split_group;
mod tree;

use cpui::{Key, KeyCode, Rect};
use rscode_terminal::{
    TermCursorShape, TermKeyMods, TerminalKey, TerminalPalette, TerminalSession,
    encode_terminal_key,
};

pub use paint::{
    hash_terminal_revision, paint_terminal_viewport, paint_terminal_viewport_with_metrics,
    seed_headless_terminal,
};
pub use split_group::{
    MAX_SPLIT_TERMINAL_PANES, MIN_SPLIT_PANE_RATIO, TERMINAL_CANVAS_TAG_BASE,
    TERMINAL_CANVAS_TAG_END, TERMINAL_SASH_HOVER_DELAY, TERMINAL_SPLIT_SASH_HIT_WIDTH,
    TerminalSashDrag, TerminalSplitGroup, TerminalSplitState, paint_terminal_tag,
};
pub(crate) use tree::{cached_tab_title, render_terminal_toolbar};
pub use tree::{
    DEFAULT_TERMINAL_TABS_WIDTH, MAX_TERMINAL_TABS_WIDTH, MIN_TERMINAL_TABS_WIDTH,
    format_terminal_tab_title, render_terminal_panel_actions, render_terminal_tabs_list,
};

/// Unique `custom_area` paint tag reserved for the primary integrated terminal canvas (slot 0).
pub const TERMINAL_CANVAS_TAG: u32 = TERMINAL_CANVAS_TAG_BASE;
/// Monospace font size used inside the pure-CPU terminal panel (logical pixels).
/// Matches `Code - OSS 1.151.1` `terminalConfiguration.ts:44` (`12px` macOS, `14px` Windows/Linux).
pub const TERMINAL_FONT_SIZE: f32 = rscode_workspace::DEFAULT_MONO_FONT_SIZE as f32;
/// Line height of every terminal row in logical pixels.
pub const TERMINAL_LINE_HEIGHT: f32 = if cfg!(target_os = "macos") { 14.0 } else { 17.0 };
/// Horizontal inner padding inside the terminal viewport (logical pixels).
pub const TERMINAL_PAD_X: f32 = 10.0;
/// Top inner padding inside the terminal viewport (logical pixels).
pub const TERMINAL_PAD_Y: f32 = 8.0;

/// Active text selection inside the terminal grid using signed rows (`< 0` = scrollback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalSelection {
    /// Anchor cell `(signed_row, col)`.
    pub start: (i32, u16),
    /// Moving end cell `(signed_row, col)`.
    pub end: (i32, u16),
    /// Whether the primary mouse button is currently dragging the selection.
    pub dragging: bool,
}

impl TerminalSelection {
    /// Returns normalized `((r0, c0), (r1, c1))` with `start <= end`.
    #[must_use]
    pub fn normalized(self) -> ((i32, u16), (i32, u16)) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }

    /// Returns `true` when the selection covers a non-empty range or moved off the anchor.
    #[must_use]
    pub fn is_non_empty(self) -> bool {
        self.start != self.end
    }
}

/// Snapshot captured in `App::ui()` for `App::paint(TERMINAL_CANVAS_TAG, ...)`.
#[derive(Clone, Copy, Debug)]
pub struct TerminalPaintSnapshot {
    /// Active session index in `WorkbenchApp::terminals`.
    pub session_index: usize,
    /// Resolved active terminal palette.
    pub palette: TerminalPalette,
    /// Whether the terminal canvas currently owns keyboard focus.
    pub focused: bool,
    /// Whether the 2 Hz cursor blink state machine currently shows the cursor.
    pub blink_visible: bool,
    /// Dynamic terminal font size (`terminal.integrated.fontSize`).
    pub font_size: f32,
    /// Dynamic terminal line height (`terminal.integrated.lineHeight`).
    pub line_height: f32,
    /// Dynamic cursor style override (`terminal.integrated.cursorStyle`).
    pub cursor_style: TermCursorShape,
    /// Active normalized selection range, if any.
    pub selection: Option<((i32, u16), (i32, u16))>,
    /// Selection highlight fill color.
    pub selection_bg: cpui::Color,
    /// Cached canvas rect from the previous layout pass.
    pub last_rect: Rect,
}

/// User actions emitted from the terminal Panel top-right action bar or vertical instance tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalPanelAction {
    /// No action this frame.
    None,
    /// Move this running session to an editor tab.
    MoveToEditor(usize),
    /// Pick this session's tab icon.
    ChangeIcon(usize),
    /// Pick this session's tab color.
    ChangeColor(usize),
    /// Edit the chosen terminal title.
    Rename(usize),
    /// Explain a terminal feature unavailable in this build.
    Unavailable(&'static str),
    /// Toggle the chosen terminal's content width.
    SizeToContentWidth,
    /// Switch active terminal session to `index`.
    SelectSession(usize),
    /// Spawn a new terminal session (`+`).
    NewTerminal,
    /// Move the terminal instance tree to the opposite side.
    MoveTabs,
    /// Hide the terminal instance tree without closing any sessions.
    HideTabs,
    /// Open the shell settings for selecting the default profile.
    SelectProfile,
    /// Launch one of the current user's installed profiles.
    LaunchProfile {
        /// Index into this window's immutable discovered profile snapshot.
        index: usize,
        /// Whether to split the active terminal group.
        split: bool,
    },
    /// Configure terminal behavior.
    ProfileSettings,
    /// Start a task from the task picker.
    RunTask,
    /// Edit workspace tasks.
    ConfigureTasks,
    /// Split a new terminal linked to session `index` (or active session when `None`).
    SplitTerminal(Option<usize>),
    /// Clear the active terminal screen and scrollback.
    ClearTerminal,
    /// Detach a split pane into its own terminal group.
    Unsplit(usize),
    /// Kill and close the active terminal session (`trash`).
    KillActive,
    /// Kill and close terminal session at `index` from the vertical instance list.
    KillSession(usize),
    /// Toggle maximized Bottom Panel height.
    ToggleMaximize,
}

/// Computes `(cols, rows)` fitting inside `rect` given the measured monospace `cell_w`.
#[must_use]
pub fn compute_terminal_grid_size(rect: Rect, cell_w: f32) -> (u16, u16) {
    compute_terminal_grid_size_with_line_height(rect, cell_w, TERMINAL_LINE_HEIGHT)
}

/// Live-line-height variant of [`compute_terminal_grid_size`].
#[must_use]
pub fn compute_terminal_grid_size_with_line_height(
    rect: Rect,
    cell_w: f32,
    line_height: f32,
) -> (u16, u16) {
    let cw = cell_w.max(4.0);
    let lh = line_height.max(8.0);
    let inner_w = (rect.w - TERMINAL_PAD_X * 2.0).max(cw * 2.0);
    let inner_h = (rect.h - TERMINAL_PAD_Y).max(lh);
    let cols = (inner_w / cw).floor().clamp(2.0, 500.0) as u16;
    let rows = (inner_h / lh).floor().clamp(1.0, 300.0) as u16;
    (cols, rows)
}

/// Maps local canvas coordinates `(local_x, local_y)` to a signed terminal cell `(row, col)`
/// matching `TerminalSession::selection_text` (`< 0` = scrollback history).
#[must_use]
pub fn hit_test_terminal_cell(
    session: &TerminalSession,
    local_x: f32,
    local_y: f32,
    cell_w: f32,
) -> (i32, u16) {
    hit_test_terminal_cell_with_line_height(session, local_x, local_y, cell_w, TERMINAL_LINE_HEIGHT)
}

fn hit_test_terminal_cell_with_line_height(
    session: &TerminalSession,
    local_x: f32,
    local_y: f32,
    cell_w: f32,
    line_height: f32,
) -> (i32, u16) {
    let cw = cell_w.max(4.0);
    let col_raw = ((local_x - TERMINAL_PAD_X).max(0.0) / cw).floor() as u16;
    let row_raw = ((local_y - TERMINAL_PAD_Y).max(0.0) / line_height).floor() as i32;
    let col = col_raw.min(session.cols.saturating_sub(1));
    let vis_row = row_raw.clamp(0, i32::from(session.rows.saturating_sub(1)));
    let signed_row = vis_row - session.display_offset() as i32;
    (signed_row, col)
}

/// Encodes a pressed `cpui::Key` (non-printable navigation/control key) into VT bytes.
#[must_use]
pub fn encode_cpui_terminal_key(
    key: Key,
    mods: TermKeyMods,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    let tk = match key {
        Key::Up => TerminalKey::Up,
        Key::Down => TerminalKey::Down,
        Key::Left => TerminalKey::Left,
        Key::Right => TerminalKey::Right,
        Key::Home => TerminalKey::Home,
        Key::End => TerminalKey::End,
        Key::PageUp => TerminalKey::PageUp,
        Key::PageDown => TerminalKey::PageDown,
        Key::Backspace => TerminalKey::Backspace,
        Key::Delete => TerminalKey::Delete,
        Key::Enter => TerminalKey::Enter,
        Key::Tab => TerminalKey::Tab,
        Key::Escape => TerminalKey::Escape,
        Key::F1 => TerminalKey::F(1),
        Key::F2 => TerminalKey::F(2),
        Key::F3 => TerminalKey::F(3),
        Key::F4 => TerminalKey::F(4),
        Key::F5 => TerminalKey::F(5),
        Key::F6 => TerminalKey::F(6),
        Key::F7 => TerminalKey::F(7),
        Key::F8 => TerminalKey::F(8),
        Key::F9 => TerminalKey::F(9),
        Key::F10 => TerminalKey::F(10),
        Key::F11 => TerminalKey::F(11),
        Key::F12 => TerminalKey::F(12),
        _ => return None,
    };
    Some(encode_terminal_key(tk, mods, app_cursor))
}

/// Encodes a `Ctrl+<key>` shortcut into raw terminal control bytes.
#[must_use]
pub fn encode_ctrl_shortcut(
    key_code: KeyCode,
    shift: bool,
    alt: bool,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    let KeyCode::Char(ch) = key_code else {
        return None;
    };
    let mods = TermKeyMods {
        shift,
        alt,
        ctrl: true,
    };
    Some(encode_terminal_key(TerminalKey::Char(ch), mods, app_cursor))
}
