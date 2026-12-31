//! Pure-CPU Title Bar rendering for `classic`, `compact`, and revealed `toggle` menu bars.
//!
//! Uses exact DOM geometry from `specs/vscode-1.151.1-ref/ref-dom-boxes.json`:
//! - `menu_bar_classic`: height `22px`, `px(8)`, corner radius `4px`, font size `13px`
//! - `menu_bar_compact`: `22px × 22px`, corner radius `4px`, `codicon-menu` (`≡`)
//! - Zero heap allocations when closed or suppressed (`native_menubar_active` / `Hidden` / unrevealed `Toggle`).

use cpui::{CursorIcon, Style, Ui};

use crate::vsc_ui::{VscFloatingMenu, VscMenuEntry};
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

use super::{MenuBarVisibility, MenubarAction};

impl WorkbenchApp {
    /// Renders the custom horizontal or compact application menu bar inside the Title Bar.
    pub(crate) fn render_title_bar_menubar(&mut self, ui: &mut Ui<'_>) {
        if self.native_menubar_active {
            self.menubar_state.rendered_visible = false;
            self.menubar_state.rendered_mode = None;
            self.menubar_state.rendered_width = 0.0;
            return;
        }
        match self.menu_bar_visibility {
            MenuBarVisibility::Hidden => {
                self.menubar_state.rendered_visible = false;
                self.menubar_state.rendered_mode = None;
                self.menubar_state.rendered_width = 0.0;
            }
            MenuBarVisibility::Toggle if !self.menubar_state.toggle_revealed => {
                self.menubar_state.rendered_visible = false;
                self.menubar_state.rendered_mode = None;
                self.menubar_state.rendered_width = 0.0;
            }
            MenuBarVisibility::Compact => {
                self.menubar_state.rendered_visible = true;
                self.menubar_state.rendered_mode = Some(MenuBarVisibility::Compact);
                self.render_compact_menubar(ui);
            }
            MenuBarVisibility::Classic | MenuBarVisibility::Toggle => {
                self.menubar_state.rendered_visible = true;
                self.menubar_state.rendered_mode = Some(self.menu_bar_visibility);
                self.render_classic_menubar(ui);
            }
        }
    }

    fn render_classic_menubar(&mut self, ui: &mut Ui<'_>) {
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let open_bg = to_cpui_color(self.colors.quick_input_list_focus_bg);
        let open_fg = to_cpui_color(self.colors.quick_input_list_focus_fg);
        let was_open = self.menubar_state.open_menu_idx;
        let focused_top = self.menubar_state.focused_top_idx;
        let pointer = ui.pointer();
        let pointer_moved = pointer != self.menubar_state.last_pointer;
        self.menubar_state.last_pointer = pointer;

        let mut clicked_idx: Option<usize> = None;
        let mut hovered_idx: Option<usize> = None;
        let mut rects = [cpui::Rect::default(); 8];
        let mut count = 0;

        ui.row().items_center().gap(2).children(|ui| {
            for (idx, menu_id) in self.visible_menus().enumerate() {
                count += 1;
                let is_open = was_open == Some(idx);
                let is_focused = focused_top == Some(idx) && was_open.is_none();
                let base = Style::row()
                    .h(22)
                    .px(8)
                    .rounded(4)
                    .items_center()
                    .justify_center();
                let styled = if is_open || is_focused {
                    base.bg(open_bg)
                } else {
                    base
                };
                let label_fg = if is_open || is_focused { open_fg } else { fg };
                let (_, resp) = ui
                    .container(styled)
                    .hover(|s| if is_open { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        ui.text(self.nls_catalog.lookup_plain(menu_id.nls_key()))
                            .text_size(13)
                            .text_color(label_fg);
                    });
                let rect = resp.rect();
                rects[idx] = rect;
                let hovered =
                    resp.hovered() || pointer.is_some_and(|(px, py)| rect.contains(px, py));
                if hovered {
                    ui.set_cursor(CursorIcon::Pointer);
                    hovered_idx = Some(idx);
                }
                if resp.clicked() {
                    clicked_idx = Some(idx);
                }
            }
        });
        self.menubar_state.last_top_rects = rects;
        let first_x = rects[0].x;
        let last_r = rects[count - 1];
        self.menubar_state.rendered_width = (last_r.x + last_r.w - first_x).max(0.0);

        if let Some(idx) = clicked_idx {
            if was_open == Some(idx) {
                self.menubar_state.close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
            } else {
                self.open_top_menu_idx(idx);
            }
            return;
        }

        // Instant zero-click hover switch while any top-level dropdown is already open
        // (only when the pointer actually moved so Left/Right keyboard nav is not overridden).
        if pointer_moved
            && let Some(cur) = was_open
            && let Some(hov) = hovered_idx
            && hov != cur
        {
            self.open_top_menu_idx(hov);
        }

        if let Some(open_idx) = self.menubar_state.open_menu_idx {
            let model = self.build_menubar_model();
            let (entries, routes) = model.to_vsc_entries(open_idx);
            if entries.is_empty() {
                self.menubar_state.close_all(false);
                return;
            }
            // Click-outside dismissal (ignore clicks directly on top-level menu buttons).
            if clicked_idx.is_none() && ui.input().pressed {
                let inside = pointer.is_some_and(|(px, py)| {
                    self.menubar_state
                        .last_dropdown_rect
                        .is_some_and(|r| r.contains(px, py))
                        || self
                            .menubar_state
                            .last_submenu_rect
                            .is_some_and(|r| r.contains(px, py))
                        || rects[..count].iter().any(|r| r.contains(px, py))
                });
                if !inside {
                    self.menubar_state
                        .close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
                    return;
                }
            }
            let r = self.menubar_state.last_top_rects[open_idx];
            let anchor = (r.x, r.y + r.h + 2.0);
            let out = VscFloatingMenu::show_overlay(
                ui,
                anchor,
                &entries,
                self.menubar_state.dropdown_focused_idx,
                self.menubar_state.open_submenu_idx,
                self.menubar_state.submenu_focused_idx,
            );
            self.menubar_state.last_dropdown_rect = Some(out.menu_rect);
            self.menubar_state.last_submenu_rect = out.submenu_rect;

            if let Some(id) = out.activated_id {
                self.menubar_state
                    .close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
                if let Some(act) = pick_action(id, routes) {
                    self.execute_menubar_action(Some(ui), act);
                }
            } else if out.should_close {
                self.menubar_state
                    .close_all(self.menu_bar_visibility == MenuBarVisibility::Toggle);
            }
        }
    }

    fn render_compact_menubar(&mut self, ui: &mut Ui<'_>) {
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let open_bg = to_cpui_color(self.colors.quick_input_list_focus_bg);
        let is_open = self.menubar_state.compact_menu_open;
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let (_, resp) = ui
            .container(
                Style::row()
                    .size(22, 22)
                    .rounded(4)
                    .bg(if is_open { open_bg } else { crate::transparent() })
                    .center(),
            )
            .hover(|s| if is_open { s } else { s.bg(hover_bg) })
            .children_with_response(|ui| {
                render_codicon(
                    ui,
                    icons,
                    self.font_kinds,
                    "menu",
                    "≡",
                    14.0,
                    if is_open { to_cpui_color(self.colors.quick_input_list_focus_fg) } else { fg },
                );
            });
        let rect = resp.rect();
        self.menubar_state.last_compact_rect = Some(rect);
        self.menubar_state.rendered_width = rect.w.max(22.0);
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        let toggled = resp.clicked();
        if toggled {
            if is_open {
                self.menubar_state.close_all(false);
                return;
            }
            self.menubar_state.compact_menu_open = true;
            self.menubar_state.compact_focused_idx = 0;
            self.menubar_state.compact_open_submenu_idx = Some(0);
            self.menubar_state.compact_submenu_focused_idx = 0;
            self.menubar_state.compact_in_submenu = false;
        }
        if !self.menubar_state.compact_menu_open {
            return;
        }
        if !toggled && ui.input().pressed {
            let inside = ui.pointer().is_some_and(|(px, py)| {
                rect.contains(px, py)
                    || self
                        .menubar_state
                        .last_dropdown_rect
                        .is_some_and(|r| r.contains(px, py))
                    || self
                        .menubar_state
                        .last_submenu_rect
                        .is_some_and(|r| r.contains(px, py))
            });
            if !inside {
                self.menubar_state.close_all(false);
                return;
            }
        }
        let model = self.build_menubar_model();
        let (entries, routes) = model.to_compact_vsc_entries();
        let anchor = (rect.x, rect.y + rect.h + 2.0);
        let out = VscFloatingMenu::show_overlay(
            ui,
            anchor,
            &entries,
            self.menubar_state.compact_focused_idx,
            self.menubar_state.compact_open_submenu_idx,
            self.menubar_state.compact_submenu_focused_idx,
        );
        self.menubar_state.last_dropdown_rect = Some(out.menu_rect);
        self.menubar_state.last_submenu_rect = out.submenu_rect;

        if let Some(id) = out.activated_id {
            self.menubar_state.close_all(false);
            if let Some(act) = pick_action(id, routes) {
                self.execute_menubar_action(Some(ui), act);
            }
        } else if out.should_close {
            self.menubar_state.close_all(false);
        }
    }

    pub(crate) fn open_top_menu_idx(&mut self, idx: usize) {
        let model = self.build_menubar_model();
        let clamped = idx % model.menus.len();
        self.menubar_state.open_menu_idx = Some(clamped);
        self.menubar_state.focused_top_idx = Some(clamped);
        self.menubar_state.open_submenu_idx = None;
        self.menubar_state.submenu_focused_idx = 0;
        self.menubar_state.in_submenu = false;
        let (entries, _) = model.to_vsc_entries(clamped);
        self.menubar_state.dropdown_focused_idx = first_enabled(&entries).unwrap_or(0);
    }
}

pub(super) fn pick_action(id: usize, routes: Vec<(usize, MenubarAction)>) -> Option<MenubarAction> {
    routes.into_iter().find_map(|(k, v)| (k == id).then_some(v))
}

pub(super) fn first_enabled(entries: &[VscMenuEntry]) -> Option<usize> {
    entries.iter().position(entry_enabled)
}

pub(super) fn entry_enabled(entry: &VscMenuEntry) -> bool {
    match entry {
        VscMenuEntry::Separator => false,
        VscMenuEntry::Item { disabled, .. } | VscMenuEntry::Submenu { disabled, .. } => !disabled,
    }
}
