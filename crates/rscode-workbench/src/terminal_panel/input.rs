//! Extracted `WorkbenchApp` terminal lifecycle & input bridge methods (`lib.rs` ratchet).

use std::path::PathBuf;

use cpui::{CursorIcon, Key, KeyCode, Response, Ui};
use rscode_terminal::{TermKeyMods, TerminalPalette, TerminalSession};

use crate::{PanelTab, TerminalSize, WorkbenchApp};

use super::{
    TerminalSelection, TerminalSplitGroup,
    compute_terminal_grid_size_with_line_height, encode_cpui_terminal_key, encode_ctrl_shortcut,
    seed_headless_terminal,
};

impl WorkbenchApp {
    /// Spawns a new terminal session (live OS PTY when `live_pty_enabled`, headless otherwise).
    pub fn new_terminal(&mut self) {
        self.spawn_terminal_internal(None, None);
    }

    /// Spawns a new terminal session linked as a split child of `parent_idx` (or active session).
    pub fn split_terminal(&mut self, parent_idx: Option<usize>) {
        let parent_id = parent_idx
            .or(Some(self.active_terminal_idx))
            .and_then(|idx| self.terminals.get(idx))
            .map(|s| s.id);
        self.spawn_terminal_internal(parent_id, None);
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

    /// Returns all side-by-side horizontal terminal split groups.
    #[must_use]
    pub fn terminal_split_groups(&self) -> &[TerminalSplitGroup] {
        &self.terminal_split.groups
    }

    /// Returns the split group hosting the active terminal session, if any.
    #[must_use]
    pub fn active_terminal_group(&self) -> Option<&TerminalSplitGroup> {
        let idx = self
            .terminal_split
            .active_group_index(&self.terminals, self.active_terminal_idx)?;
        self.terminal_split.groups.get(idx)
    }

    /// Adjusts the normalized width ratio of a sash between two side-by-side terminal panes.
    pub fn drag_terminal_split_sash(&mut self, group_idx: usize, sash_idx: usize, delta_ratio: f32) -> bool {
        self.terminal_split
            .groups
            .get_mut(group_idx)
            .is_some_and(|g| g.drag_sash(sash_idx, delta_ratio))
    }

    /// Resets all sibling pane widths in `group_idx` to equal ratios (`1 / n`).
    pub fn reset_terminal_split_ratios(&mut self, group_idx: usize) {
        if let Some(g) = self.terminal_split.groups.get_mut(group_idx) {
            g.reset_equal();
        }
    }

    /// Returns the number of side-by-side terminal canvases painted in the latest frame.
    #[must_use]
    pub fn last_terminal_pane_count(&self) -> usize {
        self.terminal_split.last_pane_count
    }

    /// Returns the latest captured paint snapshot for terminal canvas slot `slot`.
    #[must_use]
    pub fn terminal_pane_snapshot(&self, slot: usize) -> Option<super::TerminalPaintSnapshot> {
        let mut snap = self.terminal_split.pane_snapshots.get(slot).copied().flatten()?;
        snap.last_rect = super::paint::grid_rect(snap.last_rect, self, snap.line_height);
        Some(snap)
    }

    pub(super) fn spawn_terminal_internal(&mut self, parent_id: Option<u64>, profile: Option<super::profiles::Shell>) {
        self.spawn_terminal_at(parent_id, profile, None);
    }

    pub(crate) fn spawn_terminal_at(&mut self, parent_id: Option<u64>, profile: Option<super::profiles::Shell>, mut cwd: Option<PathBuf>) {
        self.terminal_split.sync_with_sessions(&self.terminals);
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        let palette = TerminalPalette::from_workbench_colors(&self.colors);
        let sess = if self.live_pty_enabled {
            let cwd = cwd.take().or_else(|| self.workspace_index.as_ref().map(|i| i.root().to_path_buf()))
                .or_else(|| self.workspace_paths.iter().find(|p| p.is_dir()).cloned())
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            let opts = rscode_terminal::TerminalSpawnOptions {
                id,
                title: None,
                shell: profile.as_ref().map(|p| p.path.clone()).or_else(|| self.terminal_settings.shell_override.clone()),
                args: profile.as_ref().map(|p| p.args.clone()).unwrap_or_default(),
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
                    let mut shell = seed_headless_terminal(id, palette);
                    shell.feed_output(b"$ ");
                    shell
                }
            }
        } else {
            // Use the same workspace prompt as the initial in-memory shell.
            TerminalSession::headless(
                id,
                "shell",
                self.terminal_size.cols,
                self.terminal_size.rows,
                palette,
            )
        };
        if let Some(pid) = parent_id {
            self.terminal_split_pairs.push((pid, id));
            self.terminal_split.record_split(pid, id);
        } else {
            self.terminal_split.record_new_standalone(id);
        }
        self.terminals.push(sess);
        self.active_terminal_idx = self.terminals.len() - 1;
        if !self.live_pty_enabled {
            self.write_shell_prompt(self.active_terminal_idx, cwd.as_deref());
            if let Some(p) = profile {
                self.terminals[self.active_terminal_idx].set_process_title(&p.name);
            }
        }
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
        self.terminal_split.remove_session(removed_id);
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

    fn write_shell_prompt(&mut self, index: usize, cwd: Option<&std::path::Path>) {
        let shell = &mut self.terminals[index];
        let Some(name) = cwd.or_else(|| self.workspace_index.as_ref().map(|index| index.root()))
            .and_then(|dir| dir.file_name()?.to_str()) else {
            shell.feed_output(b"$ ");
            return;
        };
        let program = self.terminal_settings.shell_override.clone().or_else(|| std::env::var("SHELL").ok());
        if let Some(title) = program.as_deref().and_then(|p| std::path::Path::new(p).file_name()?.to_str()) {
            shell.set_process_title(title);
        }
        let snapshot = self.scm_view.snapshot();
        let dirty = snapshot.is_some_and(|s| !s.staged.is_empty() || !s.working_tree.is_empty());
        write_prompt(shell, name, self.git_branch.as_deref(), dirty);
    }

    pub(crate) fn ensure_terminal_for_panel(&mut self) {
        if self.panel_visible && self.panel_tab == PanelTab::Terminal && self.terminals.is_empty() {
            // First reveal of a headless panel supplies its initial shell without
            // taking editor focus. Explicit New Terminal still creates a focused session.
            if !self.live_pty_enabled && self.next_terminal_id == 1 {
                let palette = TerminalPalette::from_workbench_colors(&self.colors);
                self.terminals.push(seed_headless_terminal(self.next_terminal_id, palette));
                self.next_terminal_id += 1;
            } else {
                self.new_terminal();
            }
        }
    }

    pub(crate) fn handle_terminal_pane_input(
        &mut self,
        ui: &mut Ui<'_>,
        resp: &Response,
        session_idx: usize,
        pane_slot: usize,
    ) {
        let line_height = self.terminal_settings.line_height;
        let rect = super::paint::grid_rect(resp.rect(), self, line_height);
        if session_idx >= self.terminals.len() {
            return;
        }
        let palette = TerminalPalette::from_workbench_colors(&self.colors);
        let resolved = super::paint::resolve_bright_ansi(palette);
        if resolved != palette {
            self.terminals[session_idx].set_palette(resolved);
        }
        if session_idx == 0 && !self.live_pty_enabled && !self.terminal_split.prompt_initialized {
            self.terminal_split.prompt_initialized = true;
            let shell = &self.terminals[session_idx];
            if shell.cursor_state().col == 0 && shell.cursor_state().row == 0
                && shell.scrollback_len() == 0 && !shell.is_alt_screen()
                && shell.visible_row(0).iter().all(|c| c.ch == ' ')
            {
                self.write_shell_prompt(session_idx, None);
                ui.request_repaint();
            }
        }
        let cell_w = self
            .terminal_split
            .cell_width_for_slot(pane_slot, self.terminal_cell_width);

        // Each side-by-side pane independently computes its own (cols, rows) and resizes its PTY
        // (and updates headless grid cols/rows when width changes meaningfully for layout parity).
        if rect.w >= 16.0 && rect.h >= 16.0 {
            let (cols, rows) = compute_terminal_grid_size_with_line_height(
                rect,
                cell_w,
                line_height,
            );
            if cols != self.terminals[session_idx].cols || rows != self.terminals[session_idx].rows
            {
                let _ = self.terminals[session_idx].resize(cols, rows);
                if session_idx == self.active_terminal_idx {
                    self.terminal_size = TerminalSize { cols, rows };
                }
            }
        }

        if self.terminal_split.initial_hint == Some(self.terminals[session_idx].id) {
            self.show_initial_hint(ui, session_idx, resp.rect(), cell_w);
        }

        // Keep resizing the PTY behind overlays without sending it their input.
        if self.preferences_modal_open() || self.pending_close_group.is_some() {
            self.terminal_focused = false;
            self.focus_terminal_pending = false;
            return;
        }
        // Mouse wheel scrolls display history of whichever pane is hovered.
        if resp.hovered() && ui.input().scroll != 0.0 {
            let lines = (ui.input().scroll / line_height).round() as i32;
            let delta = if lines == 0 {
                if ui.input().scroll > 0.0 { -1 } else { 1 }
            } else {
                -lines
            };
            self.terminals[session_idx].scroll_display(delta);
        }

        // Mouse click/drag cell selection & focus transfer to clicked split pane.
        let mut clicked_this_pane = false;
        if let Some((px, py)) = ui.pointer()
            && rect.contains(px, py)
        {
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Text);
            }
            let cell = super::hit_test_terminal_cell_with_line_height(
                &self.terminals[session_idx],
                px - rect.x,
                py - rect.y,
                cell_w,
                line_height,
            );
            if ui.input().pressed && resp.hovered() {
                clicked_this_pane = true;
                let switched = self.active_terminal_idx != session_idx;
                self.active_terminal_idx = session_idx;
                self.terminal_focused = true;
                ui.focus(resp);
                if switched {
                    self.terminal_selection = None;
                }
                self.terminal_selection = Some(TerminalSelection {
                    start: cell,
                    end: cell,
                    dragging: true,
                });
            } else if ui.input().down
                && session_idx == self.active_terminal_idx
                && let Some(sel) = self.terminal_selection.as_mut()
                && sel.dragging
            {
                sel.end = cell;
            }
        }
        if ui.input().released
            && session_idx == self.active_terminal_idx
            && let Some(sel) = self.terminal_selection.as_mut()
        {
            sel.dragging = false;
            if !sel.is_non_empty() {
                self.terminal_selection = None;
            }
        }

        if self.focus_terminal_pending
            && session_idx == self.active_terminal_idx
            && !self.text_input_owns_focus()
        {
            ui.focus(resp);
            self.focus_terminal_pending = false;
        }

        // Keyboard shortcuts & text input go only to the active pane.
        if session_idx != self.active_terminal_idx && !clicked_this_pane {
            return;
        }
        if crate::vsc_ui::action::keyboard_focus().is_some()
            || !(resp.focused() || self.terminal_focused)
            || self.text_input_owns_focus()
            || self.chord_consumed_text_this_frame
        {
            return;
        }

        let idx = session_idx;
        let app_cursor = self.terminals[idx].application_cursor_keys();
        let bracketed = self.terminals[idx].bracketed_paste();

        // Handle Split Terminal (`Cmd+\` on macOS, `Ctrl+Shift+5` on Win/Linux),
        // Ctrl/Cmd+C (copy non-empty selection or SIGINT `\x03`), and paste.
        let mut split_requested = false;
        let mut copy_text: Option<String> = None;
        let mut paste_requested = false;
        let mut ctrl_bytes: Vec<u8> = Vec::new();
        for s in &ui.input().shortcuts {
            let is_cmd_or_ctrl = if cfg!(target_os = "macos") {
                s.mods.cmd
            } else {
                s.mods.ctrl
            };
            if (cfg!(target_os = "macos")
                && s.mods.cmd
                && !s.mods.ctrl
                && !s.mods.alt
                && !s.mods.shift
                && s.key == KeyCode::Char('\\'))
                || (!cfg!(target_os = "macos")
                    && s.mods.ctrl
                    && s.mods.shift
                    && !s.mods.alt
                    && matches!(s.key, KeyCode::Char('5') | KeyCode::Char('%')))
            {
                split_requested = true;
                continue;
            }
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
        if split_requested {
            self.split_terminal(Some(idx));
            return;
        }
        if let Some(text) = copy_text {
            ui.copy_text(&text);
            self.clipboard_mirror = Some(text);
        }
        if !ctrl_bytes.is_empty() {
            self.terminal_split.dismiss_hint(self.terminals[idx].id);
            self.cursor_blink.notify_activity();
            let _ = self.terminals[idx].write_input(&ctrl_bytes);
            self.terminals[idx].scroll_to_bottom();
        }

        // Committed IME/typed text & paste.
        if let Some(ime) = ui.ime_on(resp) {
            let committed = ime.text();
            if !self.chord_consumed_text_this_frame && !committed.is_empty() {
                self.terminal_split.dismiss_hint(self.terminals[idx].id);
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
            self.terminal_split.dismiss_hint(self.terminals[idx].id);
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
                self.terminal_split.dismiss_hint(self.terminals[idx].id);
                self.cursor_blink.notify_activity();
                let _ = self.terminals[idx].write_input(&bytes);
                self.terminals[idx].scroll_to_bottom();
            }
        }
    }
}

// Feed the in-memory shell through the normal VT parser. Paths and ref names
// are data, never terminal escapes.
fn write_prompt(shell: &mut TerminalSession, name: &str, branch: Option<&str>, dirty: bool) {
    let clean = |ch: char| ch.is_control();
    let mut prompt = format!("\x1b[1;92m➜  \x1b[96m{}", name.replace(clean, ""));
    if let Some(branch) = branch {
        prompt.push_str(" \x1b[94mgit:(\x1b[91m");
        prompt.push_str(&branch.replace(clean, ""));
        prompt.push_str("\x1b[94m)");
        if dirty {
            prompt.push_str(" \x1b[93m✗");
        }
    }
    prompt.push_str("\x1b[0m ");
    shell.feed_output(prompt.as_bytes());
}

#[test]
fn workspace_prompt_preserves_the_shell_title_and_escapes_control_bytes() {
    let mut shell = TerminalSession::headless(1, "shell", 80, 24, TerminalPalette::default());
    write_prompt(&mut shell, "dir\x1b]2;unsafe\x07", Some("feature"), true);
    assert_eq!(shell.title, "shell");
    assert_eq!(shell.cursor_state().row, 0);
    assert!(shell.selection_text((0, 0), (0, 79)).contains("git:(feature) ✗"));
}
