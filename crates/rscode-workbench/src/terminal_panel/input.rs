//! Extracted `WorkbenchApp` terminal lifecycle & input bridge methods (`lib.rs` ratchet).

use std::path::PathBuf;

use cpui::{CursorIcon, Key, KeyCode, Response, Ui};
use rscode_terminal::{TermKeyMods, TerminalPalette, TerminalSession};

use crate::{PanelTab, TerminalSize, WorkbenchApp};

use super::{
    TERMINAL_LINE_HEIGHT, TerminalSelection, compute_terminal_grid_size_with_line_height,
    encode_cpui_terminal_key, encode_ctrl_shortcut, hit_test_terminal_cell,
    seed_headless_terminal,
};

impl WorkbenchApp {
    /// Spawns a new terminal session (live OS PTY when `live_pty_enabled`, headless otherwise).
    pub fn new_terminal(&mut self) {
        self.spawn_terminal_internal(None);
    }

    /// Spawns a new terminal session linked as a split child of `parent_idx` (or active session).
    pub fn split_terminal(&mut self, parent_idx: Option<usize>) {
        let parent_id = parent_idx
            .or(Some(self.active_terminal_idx))
            .and_then(|idx| self.terminals.get(idx))
            .map(|s| s.id);
        self.spawn_terminal_internal(parent_id);
    }

    /// Toggles maximized height for the Bottom Panel.
    pub fn toggle_panel_maximized(&mut self) {
        self.terminal_panel_maximized = !self.terminal_panel_maximized;
    }

    /// Returns whether the Bottom Panel is currently maximized.
    #[must_use]
    pub fn is_panel_maximized(&self) -> bool {
        self.terminal_panel_maximized
    }

    /// Returns recorded `(parent_id, child_id)` split relationships among live terminals.
    #[must_use]
    pub fn terminal_split_pairs(&self) -> &[(u64, u64)] {
        &self.terminal_split_pairs
    }

    fn spawn_terminal_internal(&mut self, parent_id: Option<u64>) {
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        let palette = TerminalPalette::from_workbench_colors(&self.colors);
        let sess = if self.live_pty_enabled {
            let cwd = self
                .workspace_index
                .as_ref()
                .map(|i| i.root().to_path_buf())
                .or_else(|| self.workspace_paths.iter().find(|p| p.is_dir()).cloned())
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            let opts = rscode_terminal::TerminalSpawnOptions {
                id,
                title: None,
                shell: self.terminal_settings.shell_override.clone(),
                args: Vec::new(),
                cols: self.terminal_size.cols,
                rows: self.terminal_size.rows,
                palette,
                scrollback_limit: self.terminal_settings.scrollback,
                wake: self.make_wake_cb(),
            };
            match TerminalSession::spawn_with_options(&cwd, opts) {
                Ok(s) => s,
                Err(err) => {
                    self.last_settings_error = Some(format!("failed to spawn PTY: {err}"));
                    seed_headless_terminal(id, palette)
                }
            }
        } else {
            seed_headless_terminal(id, palette)
        };
        if let Some(pid) = parent_id {
            self.terminal_split_pairs.push((pid, id));
        }
        self.terminals.push(sess);
        self.active_terminal_idx = self.terminals.len() - 1;
        self.terminal_selection = None;
        self.panel_visible = true;
        self.panel_tab = PanelTab::Terminal;
        self.terminal_focused = true;
        self.focus_terminal_pending = true;
    }

    /// Kills and removes the currently active terminal session.
    pub fn kill_active_terminal(&mut self) {
        self.kill_terminal_at(self.active_terminal_idx);
    }

    /// Kills and removes the terminal session at `index`.
    pub fn kill_terminal_at(&mut self, index: usize) {
        if index >= self.terminals.len() {
            return;
        }
        let mut removed = self.terminals.remove(index);
        let removed_id = removed.id;
        removed.shutdown();
        self.terminal_split_pairs
            .retain(|&(parent, child)| parent != removed_id && child != removed_id);
        self.terminal_selection = None;
        if self.terminals.is_empty() {
            self.active_terminal_idx = 0;
            self.terminal_focused = false;
        } else if self.active_terminal_idx >= self.terminals.len() {
            self.active_terminal_idx = self.terminals.len() - 1;
        } else if index < self.active_terminal_idx {
            self.active_terminal_idx -= 1;
        }
    }

    /// Clears the screen and scrollback history of the active terminal session.
    pub fn clear_active_terminal(&mut self) {
        if let Some(sess) = self.terminals.get_mut(self.active_terminal_idx) {
            sess.clear();
        }
        self.terminal_selection = None;
    }

    pub(crate) fn ensure_terminal_for_panel(&mut self) {
        if self.panel_visible && self.panel_tab == PanelTab::Terminal && self.terminals.is_empty() {
            self.new_terminal();
        }
    }

    pub(crate) fn handle_terminal_input(&mut self, ui: &mut Ui<'_>, resp: &Response) {
        let rect = resp.rect();
        if self.terminals.is_empty() {
            return;
        }
        let idx = self.active_terminal_idx.min(self.terminals.len() - 1);

        // Dynamic resize when live PTY is attached and canvas rect changed.
        if rect.w >= 16.0 && rect.h >= 16.0 && self.terminals[idx].child_pid().is_some() {
            let (cols, rows) = compute_terminal_grid_size_with_line_height(
                rect,
                self.terminal_cell_width,
                self.terminal_settings.line_height,
            );
            if cols != self.terminals[idx].cols || rows != self.terminals[idx].rows {
                let _ = self.terminals[idx].resize(cols, rows);
                self.terminal_size = TerminalSize { cols, rows };
            }
        }

        // Mouse wheel scrolls display history.
        if resp.hovered() && ui.input().scroll != 0.0 {
            let lines = (ui.input().scroll / TERMINAL_LINE_HEIGHT).round() as i32;
            let delta = if lines == 0 {
                if ui.input().scroll > 0.0 { -1 } else { 1 }
            } else {
                -lines
            };
            self.terminals[idx].scroll_display(delta);
        }

        // Mouse click/drag cell selection.
        if let Some((px, py)) = ui.pointer()
            && rect.contains(px, py)
        {
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Text);
            }
            let cell = hit_test_terminal_cell(
                &self.terminals[idx],
                px - rect.x,
                py - rect.y,
                self.terminal_cell_width,
            );
            if ui.input().pressed && resp.hovered() {
                self.terminal_focused = true;
                self.terminal_selection = Some(TerminalSelection {
                    start: cell,
                    end: cell,
                    dragging: true,
                });
            } else if ui.input().down
                && let Some(sel) = self.terminal_selection.as_mut()
                && sel.dragging
            {
                sel.end = cell;
            }
        }
        if ui.input().released
            && let Some(sel) = self.terminal_selection.as_mut()
        {
            sel.dragging = false;
            if !sel.is_non_empty() {
                self.terminal_selection = None;
            }
        }

        if self.focus_terminal_pending && !self.text_input_owns_focus() {
            ui.focus(resp);
            self.focus_terminal_pending = false;
        }

        if !(resp.focused() || self.terminal_focused)
            || self.text_input_owns_focus()
            || self.chord_consumed_text_this_frame
        {
            return;
        }

        let app_cursor = self.terminals[idx].application_cursor_keys();
        let bracketed = self.terminals[idx].bracketed_paste();

        // Handle Ctrl/Cmd+C (copy non-empty selection or SIGINT `\x03`) and paste.
        let mut copy_text: Option<String> = None;
        let mut paste_requested = false;
        let mut ctrl_bytes: Vec<u8> = Vec::new();
        for s in &ui.input().shortcuts {
            let is_cmd_or_ctrl = if cfg!(target_os = "macos") {
                s.mods.cmd
            } else {
                s.mods.ctrl
            };
            if is_cmd_or_ctrl && !s.mods.alt && !s.mods.shift {
                if s.key == KeyCode::Char('c') {
                    if let Some(sel) = self.terminal_selection
                        && sel.is_non_empty()
                    {
                        let (st, en) = sel.normalized();
                        copy_text = Some(self.terminals[idx].selection_text(st, en));
                        continue;
                    }
                    if !cfg!(target_os = "macos") {
                        ctrl_bytes.push(0x03);
                        continue;
                    }
                } else if s.key == KeyCode::Char('v') {
                    paste_requested = true;
                    continue;
                }
            }
            if s.mods.ctrl && !s.mods.cmd && !s.mods.alt {
                if let KeyCode::Char('c') = s.key
                    && !s.mods.shift
                {
                    if let Some(sel) = self.terminal_selection
                        && sel.is_non_empty()
                        && !cfg!(target_os = "macos")
                    {
                        let (st, en) = sel.normalized();
                        copy_text = Some(self.terminals[idx].selection_text(st, en));
                    } else {
                        ctrl_bytes.push(0x03);
                    }
                } else if let Some(bytes) =
                    encode_ctrl_shortcut(s.key, s.mods.shift, s.mods.alt, app_cursor)
                {
                    ctrl_bytes.extend_from_slice(&bytes);
                }
            }
        }
        if let Some(text) = copy_text {
            ui.copy_text(&text);
            self.clipboard_mirror = Some(text);
        }
        if !ctrl_bytes.is_empty() {
            self.cursor_blink.notify_activity();
            let _ = self.terminals[idx].write_input(&ctrl_bytes);
            self.terminals[idx].scroll_to_bottom();
        }

        // Committed IME/typed text & paste.
        if let Some(ime) = ui.ime_on(resp) {
            let committed = ime.text();
            if !self.chord_consumed_text_this_frame && !committed.is_empty() {
                self.cursor_blink.notify_activity();
                let _ = self.terminals[idx].write_input(committed.as_bytes());
                self.terminals[idx].scroll_to_bottom();
            } else if ime.pasted() {
                paste_requested = true;
            }
        }
        if paste_requested
            && let Some(clip) = ui
                .clipboard_text()
                .or_else(|| self.clipboard_mirror.clone())
            && !clip.is_empty()
        {
            self.cursor_blink.notify_activity();
            if bracketed {
                let _ = self.terminals[idx].write_input(b"\x1b[200~");
                let _ = self.terminals[idx].write_input(clip.as_bytes());
                let _ = self.terminals[idx].write_input(b"\x1b[201~");
            } else {
                let _ = self.terminals[idx].write_input(clip.as_bytes());
            }
            self.terminals[idx].scroll_to_bottom();
        }

        // Navigation, editing, and function keys via `encode_terminal_key`.
        let mods = TermKeyMods {
            shift: ui.input().shift,
            alt: ui.input().shortcuts.iter().any(|s| s.mods.alt),
            ctrl: ui.input().shortcuts.iter().any(|s| s.mods.ctrl),
        };
        for key in [
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Backspace,
            Key::Delete,
            Key::Enter,
            Key::Tab,
            Key::Escape,
            Key::F1,
            Key::F2,
            Key::F3,
            Key::F4,
            Key::F5,
            Key::F6,
            Key::F7,
            Key::F8,
            Key::F9,
            Key::F10,
            Key::F11,
            Key::F12,
        ] {
            if ui.key_pressed_on(resp, key)
                && let Some(bytes) = encode_cpui_terminal_key(key, mods, app_cursor)
            {
                self.cursor_blink.notify_activity();
                let _ = self.terminals[idx].write_input(&bytes);
                self.terminals[idx].scroll_to_bottom();
            }
        }
    }
}
