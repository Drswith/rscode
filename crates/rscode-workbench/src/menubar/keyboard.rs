//! Keyboard navigation for the cross-platform application menu bar (`ADR-0005` Decision D).
//!
//! Note: `cpui = "=0.4.3"` does not surface standalone bare-`Alt` `ModifiersChanged` events in
//! `cpui::Input`. In `toggle` mode, callers can reveal & focus menu item 0 via:
//! - [`super::MenubarState::trigger_alt_reveal`] (Alt tap hook / deterministic tests)
//! - Plain `F10` (standard Windows/Linux menu-bar focus key)
//! - `Alt+<mnemonic>` (`Alt+F`, `Alt+E`, `Alt+S`, `Alt+V`, `Alt+G`, `Alt+R`, `Alt+T`, `Alt+H`)

use cpui::{Key, KeyCode, Ui};

use crate::vsc_ui::VscMenuEntry;
use crate::WorkbenchApp;

use super::model::{MENUBAR_TOP_LEVEL_MENUS, TopLevelMenuId};
use super::render::{entry_enabled, first_enabled, pick_action};
use super::MenuBarVisibility;

impl WorkbenchApp {
    // Context menu focus and glass must follow layout even while an overlay owns the keys.
    pub(crate) fn snapshot_menu_context(&mut self, ui: &mut Ui<'_>) {
        crate::vsc_ui::floating_menu::dropdown::snapshot(self);
        crate::menus::builders::snapshot_manage_mode(self.shell_metrics.mode);
        if ui.input().secondary {
            self.snapshot_chrome_menu();
            self.snapshot_explorer_menu(ui.pointer());
            crate::vsc_ui::floating_menu::glass::capture(self, ui);
        } else {
            self.sync_explorer_menu_focus();
            crate::vsc_ui::floating_menu::glass::capture_pending_dropdown(self, ui);
        }
        crate::vsc_ui::floating_menu::glass::scm::begin_frame();
    }

    /// Polls menu-bar reveal and dropdown keyboard navigation before general editor shortcuts.
    ///
    /// Returns `true` when the menu bar consumed keyboard input this frame.
    pub(crate) fn poll_menubar_keys(&mut self, ui: &mut Ui<'_>) -> bool {
        if self.native_menubar_active || self.menu_bar_visibility == MenuBarVisibility::Hidden {
            return false;
        }
        // Zero-allocation fast path when closed in classic/compact mode.
        if !self.menubar_state.has_focus() {
            if self.menu_bar_visibility == MenuBarVisibility::Toggle {
                return self.poll_toggle_reveal_keys(ui);
            }
            return self.poll_alt_mnemonic_open(ui);
        }

        if self.menubar_state.compact_menu_open {
            return self.poll_compact_menu_keys(ui);
        }
        if let Some(open_idx) = self.menubar_state.open_menu_idx {
            return self.poll_open_dropdown_keys(ui, open_idx);
        }
        // Bar is focused (e.g. after `trigger_alt_reveal()` or `F10`) with no dropdown open yet.
        self.poll_focused_bar_keys(ui)
    }

    fn poll_toggle_reveal_keys(&mut self, ui: &mut Ui<'_>) -> bool {
        if ui.take_key(Key::F10) {
            self.menubar_state.trigger_alt_reveal();
            return true;
        }
        self.poll_alt_mnemonic_open(ui)
    }

    fn poll_alt_mnemonic_open(&mut self, ui: &mut Ui<'_>) -> bool {
        let mut matched_idx = None;
        for sc in &ui.input().shortcuts {
            if sc.mods.alt
                && !sc.mods.cmd
                && !sc.mods.ctrl
                && !sc.mods.shift
                && let KeyCode::Char(ch) = sc.key
                && let Some(idx) = TopLevelMenuId::index_from_mnemonic(ch)
            {
                matched_idx = Some(idx);
                break;
            }
        }
        if let Some(idx) = matched_idx {
            self.menubar_state.toggle_revealed = true;
            self.open_top_menu_idx(idx);
            return true;
        }
        false
    }

    fn poll_focused_bar_keys(&mut self, ui: &mut Ui<'_>) -> bool {
        let cur = self.menubar_state.focused_top_idx.unwrap_or(0);
        let len = MENUBAR_TOP_LEVEL_MENUS.len();
        if ui.take_key(Key::Escape) {
            self.menubar_state
                .close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
            return true;
        }
        if ui.take_key(Key::Right) {
            self.menubar_state.focused_top_idx = Some((cur + 1) % len);
            return true;
        }
        if ui.take_key(Key::Left) {
            self.menubar_state.focused_top_idx = Some((cur + len - 1) % len);
            return true;
        }
        if ui.take_key(Key::Enter) || ui.take_key(Key::Down) || ui.take_key(Key::Space) {
            self.open_top_menu_idx(cur);
            return true;
        }
        false
    }

    fn poll_open_dropdown_keys(&mut self, ui: &mut Ui<'_>, open_idx: usize) -> bool {
        let model = self.build_menubar_model();
        let (entries, routes) = model.to_vsc_entries(open_idx);
        let len = MENUBAR_TOP_LEVEL_MENUS.len();

        if ui.take_key(Key::Escape) {
            if self.menubar_state.in_submenu {
                self.menubar_state.in_submenu = false;
                self.menubar_state.open_submenu_idx = None;
            } else {
                self.menubar_state
                    .close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
            }
            return true;
        }
        if ui.take_key(Key::Down) {
            move_focus(&entries, &mut self.menubar_state, 1);
            return true;
        }
        if ui.take_key(Key::Up) {
            move_focus(&entries, &mut self.menubar_state, -1);
            return true;
        }
        if ui.take_key(Key::Right) {
            if !self.menubar_state.in_submenu
                && let Some(VscMenuEntry::Submenu {
                    children,
                    disabled: false,
                    ..
                }) = entries.get(self.menubar_state.dropdown_focused_idx)
            {
                self.menubar_state.open_submenu_idx = Some(self.menubar_state.dropdown_focused_idx);
                self.menubar_state.submenu_focused_idx = first_enabled(children).unwrap_or(0);
                self.menubar_state.in_submenu = true;
            } else {
                self.open_top_menu_idx((open_idx + 1) % len);
            }
            return true;
        }
        if ui.take_key(Key::Left) {
            if self.menubar_state.in_submenu {
                self.menubar_state.in_submenu = false;
                self.menubar_state.open_submenu_idx = None;
            } else {
                self.open_top_menu_idx((open_idx + len - 1) % len);
            }
            return true;
        }
        if ui.take_key(Key::Enter) {
            if let Some(id) = activate_current(&entries, &mut self.menubar_state) {
                self.menubar_state
                    .close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
                if let Some(act) = pick_action(id, routes) {
                    self.execute_menubar_action(Some(ui), act);
                }
            }
            return true;
        }
        false
    }

    fn poll_compact_menu_keys(&mut self, ui: &mut Ui<'_>) -> bool {
        let model = self.build_menubar_model();
        let (entries, routes) = model.to_compact_vsc_entries();

        if ui.take_key(Key::Escape) {
            if self.menubar_state.compact_in_submenu {
                self.menubar_state.compact_in_submenu = false;
                self.menubar_state.compact_open_submenu_idx = None;
            } else {
                self.menubar_state.close_all(false);
            }
            return true;
        }
        if ui.take_key(Key::Down) {
            if self.menubar_state.compact_in_submenu
                && let Some(sub_idx) = self.menubar_state.compact_open_submenu_idx
                && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
            {
                self.menubar_state.compact_submenu_focused_idx =
                    step_enabled(children, self.menubar_state.compact_submenu_focused_idx, 1);
            } else {
                let next = step_enabled(&entries, self.menubar_state.compact_focused_idx, 1);
                self.menubar_state.compact_focused_idx = next;
                self.menubar_state.compact_open_submenu_idx = Some(next);
                self.menubar_state.compact_submenu_focused_idx = 0;
            }
            return true;
        }
        if ui.take_key(Key::Up) {
            if self.menubar_state.compact_in_submenu
                && let Some(sub_idx) = self.menubar_state.compact_open_submenu_idx
                && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
            {
                self.menubar_state.compact_submenu_focused_idx =
                    step_enabled(children, self.menubar_state.compact_submenu_focused_idx, -1);
            } else {
                let next = step_enabled(&entries, self.menubar_state.compact_focused_idx, -1);
                self.menubar_state.compact_focused_idx = next;
                self.menubar_state.compact_open_submenu_idx = Some(next);
                self.menubar_state.compact_submenu_focused_idx = 0;
            }
            return true;
        }
        if ui.take_key(Key::Right)
            && !self.menubar_state.compact_in_submenu
            && let Some(VscMenuEntry::Submenu {
                children,
                disabled: false,
                ..
            }) = entries.get(self.menubar_state.compact_focused_idx)
        {
            self.menubar_state.compact_open_submenu_idx =
                Some(self.menubar_state.compact_focused_idx);
            self.menubar_state.compact_submenu_focused_idx = first_enabled(children).unwrap_or(0);
            self.menubar_state.compact_in_submenu = true;
            return true;
        }
        if ui.take_key(Key::Left) && self.menubar_state.compact_in_submenu {
            self.menubar_state.compact_in_submenu = false;
            return true;
        }
        if ui.take_key(Key::Enter) {
            if self.menubar_state.compact_in_submenu
                && let Some(sub_idx) = self.menubar_state.compact_open_submenu_idx
                && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
                && let Some(VscMenuEntry::Item {
                    id,
                    disabled: false,
                    ..
                }) = children.get(self.menubar_state.compact_submenu_focused_idx)
            {
                let picked = *id;
                self.menubar_state.close_all(false);
                if let Some(act) = pick_action(picked, routes) {
                    self.execute_menubar_action(Some(ui), act);
                }
            } else if !self.menubar_state.compact_in_submenu
                && let Some(VscMenuEntry::Submenu {
                    children,
                    disabled: false,
                    ..
                }) = entries.get(self.menubar_state.compact_focused_idx)
            {
                self.menubar_state.compact_open_submenu_idx =
                    Some(self.menubar_state.compact_focused_idx);
                self.menubar_state.compact_submenu_focused_idx =
                    first_enabled(children).unwrap_or(0);
                self.menubar_state.compact_in_submenu = true;
            }
            return true;
        }
        false
    }
}

fn move_focus(entries: &[VscMenuEntry], state: &mut super::MenubarState, dir: isize) {
    if state.in_submenu
        && let Some(sub_idx) = state.open_submenu_idx
        && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
    {
        state.submenu_focused_idx = step_enabled(children, state.submenu_focused_idx, dir);
    } else {
        state.dropdown_focused_idx = step_enabled(entries, state.dropdown_focused_idx, dir);
    }
}

fn activate_current(entries: &[VscMenuEntry], state: &mut super::MenubarState) -> Option<usize> {
    if state.in_submenu
        && let Some(sub_idx) = state.open_submenu_idx
        && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
        && let Some(VscMenuEntry::Item {
            id,
            disabled: false,
            ..
        }) = children.get(state.submenu_focused_idx)
    {
        return Some(*id);
    }
    match entries.get(state.dropdown_focused_idx) {
        Some(VscMenuEntry::Item {
            id,
            disabled: false,
            ..
        }) => Some(*id),
        Some(VscMenuEntry::Submenu {
            children,
            disabled: false,
            ..
        }) => {
            state.open_submenu_idx = Some(state.dropdown_focused_idx);
            state.submenu_focused_idx = first_enabled(children).unwrap_or(0);
            state.in_submenu = true;
            None
        }
        _ => None,
    }
}

fn step_enabled(entries: &[VscMenuEntry], cur: usize, dir: isize) -> usize {
    if entries.is_empty() {
        return 0;
    }
    let len = entries.len() as isize;
    let mut idx = cur as isize;
    for _ in 0..entries.len() {
        idx = (idx + dir).rem_euclid(len);
        if entry_enabled(&entries[idx as usize]) {
            return idx as usize;
        }
    }
    cur
}
