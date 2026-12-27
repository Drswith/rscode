//! Activity Bar vertical icon strip extracted from `chrome.rs` (`ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/activitybar/media/activityaction.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/activityBar.css`

use cpui::{CursorIcon, Side, Style, Ui};

use crate::menus::builders::{render_chrome_visibility_menu, render_manage_gear_menu};
use crate::tooltip::workbench_tooltip;
use crate::view_containers::{ViewContainerId, ViewRelocationAction, ViewSlot};
use crate::{ActivityView, WorkbenchApp, render_codicon, to_cpui_color, transparent};

impl WorkbenchApp {
    pub(crate) fn render_activity_bar(&mut self, ui: &mut Ui<'_>) {
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let is_compact = is_modern && metrics.activity_bar_compact;
        let bar_w = metrics.activity_bar_width();
        let inner_w = if is_modern {
            bar_w
        } else {
            47.0
        };
        let item_h = if is_modern { 36.0 } else { 48.0 };
        let item_gap = if is_compact {
            2.0
        } else if is_modern {
            8.0
        } else {
            0.0
        };
        let ab_pad_y = if is_modern { 4.0 } else { 0.0 };
        let icon_size = if is_compact { 18.0 } else { 24.0 };
        // `activityBar.css:21,49`: `calc(36px - 4px) = 32px` normal, `calc(28px - 4px) = 24px` compact.
        let chip_size = if is_compact { 24.0 } else { 32.0 };
        let gear_h = if is_compact { 34.0 } else { 44.0 };
        let gear_icon_size = if is_compact { 18.0 } else { 22.0 };

        // Live Electron `1.151.1` keeps Activity Bar directly on `activityBar.background`
        // (`#191A1B` Dark 2026, `#FAFAFD` Light 2026, `#181818` Dark Modern) rather than `shell_bg`.
        let bg = to_cpui_color(self.colors.activity_bar_bg);
        let active_fg = to_cpui_color(self.colors.activity_bar_fg);
        let inactive_fg = to_cpui_color(self.colors.activity_bar_inactive_fg);
        let active_border = to_cpui_color(self.colors.activity_bar_active_border);
        let badge_bg = to_cpui_color(self.colors.button.background);
        let badge_fg = to_cpui_color(self.colors.button.foreground);
        let active_chip_bg = if is_modern && self.is_dark_theme {
            // Live Electron `1.151.1` `dark_2026_modern` `01_04` active chip (`#2A2B2C`).
            cpui::Color::hex(0x2A2B2C)
        } else {
            to_cpui_color(self.colors.modern_activity_bar_active_bg)
        };
        let border = to_cpui_color(self.colors.side_bar_border);
        let when_ctx = self.when_context();
        let mut gear_action = crate::menus::ManageGearAction::None;

        let border_on_left = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
        let mut clicked_view_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let mut icon_secondary_clicked = false;
        let mut toggle_side_bar_pos = false;
        let mut hide_activity_bar = false;
        let mut open_keybindings = false;
        let mut toggle_compact_ab = None;
        let active_primary_id = self.view_containers.active_view(ViewSlot::PrimarySideBar);
        let ab_inner_bg = if metrics.is_floating_cards() {
            transparent()
        } else {
            bg
        };
        let (_, ab_resp) = ui
            .container(Style::row().w_fill().h_fill().bg(ab_inner_bg))
            .children_with_response(|ui| {
                if border_on_left {
                    ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
                }
                ui.container(
                    Style::column()
                        .w(inner_w)
                        .h_fill()
                        .py(ab_pad_y)
                        .justify_between()
                        .items_center(),
                )
                .children(|ui| {
                    let hover_bg = if is_modern {
                        to_cpui_color(self.colors.modern_activity_bar_hover_bg)
                    } else {
                        to_cpui_color(self.colors.list_hover_bg)
                    };
                    let pointer = ui.pointer();
                    let ab_rect = self.last_layout.activity_bar_rect;
                    ui.column().w_fill().gap(item_gap).items_center().children(|ui| {
                        let icons = if self.is_dark_theme {
                            &self.icon_theme_dark
                        } else {
                            &self.icon_theme_light
                        };
                        let mut slot_ordinal = 0_usize;
                        for (idx, id) in self.view_containers.primary.iter().enumerate() {
                            if !id.show_in_activity_bar() {
                                continue;
                            }
                            let is_active = self.side_bar_visible && active_primary_id == Some(id);
                            let slot_hovered = ab_rect.is_some_and(|ab| {
                                let step_h = item_h + item_gap;
                                let sy = ab.y + ab_pad_y + (slot_ordinal as f32) * step_h;
                                pointer.is_some_and(|(px, py)| {
                                    px >= ab.x && px <= ab.x + ab.w && py >= sy && py < sy + item_h
                                })
                            });
                            slot_ordinal += 1;
                            let icon_color = if is_active {
                                if is_modern && self.is_dark_theme {
                                    to_cpui_color(rscode_theme::Rgba8::rgb(0xEDEDED))
                                } else if is_modern && !self.is_dark_theme {
                                    // Live Electron `1.151.1` `light_2026_modern` `01_04` active icon stroke (`#3B3B3B`).
                                    to_cpui_color(rscode_theme::Rgba8::rgb(0x3B3B3B))
                                } else {
                                    active_fg
                                }
                            } else if slot_hovered && is_modern {
                                to_cpui_color(self.colors.modern_activity_bar_hover_fg)
                            } else if slot_hovered {
                                active_fg
                            } else {
                                inactive_fg
                            };
                            let show_scm_badge = *id == ViewContainerId::SourceControl;
                            let (_, resp) = if is_modern {
                                let mut hit_resp = None;
                                ui.container(Style::row().w(inner_w).h(item_h).center())
                                    .children(|ui| {
                                        let chip_bg = if is_active {
                                            active_chip_bg
                                        } else if slot_hovered {
                                            hover_bg
                                        } else {
                                            transparent()
                                        };
                                        let hit_size = if is_compact { 28.0 } else { 36.0 };
                                        let (_, r) = ui
                                            .container(Style::row().size(hit_size, hit_size).center())
                                            .children_with_response(|ui| {
                                                ui.container(
                                                    Style::row()
                                                        .size(chip_size, chip_size)
                                                        .rounded(if is_compact { 5 } else { 6 })
                                                        .bg(chip_bg)
                                                        .center(),
                                                )
                                                .children(|ui| {
                                                    if show_scm_badge
                                                        && let Some(badge) = self.scm_view.uncommitted_badge_str()
                                                    {
                                                        ui.stack().size(chip_size, chip_size).children(|ui| {
                                                            ui.container(Style::row().size(chip_size, chip_size).center()).children(|ui| {
                                                                render_codicon(ui, icons, self.font_kinds, id.codicon(), id.fallback_glyph(), icon_size, icon_color);
                                                            });
                                                            // `modernUI/activityBar.css`: `top: 18px; right: 3px; height: 16px; min-width: 16px`.
                                                            ui.container(
                                                                Style::row()
                                                                    .absolute()
                                                                    .right(1.0)
                                                                    .top(if is_compact { 12.0 } else { 15.0 })
                                                                    .min_w(16.0)
                                                                    .h(16.0)
                                                                    .px(4.0)
                                                                    .rounded(8.0)
                                                                    .bg(badge_bg)
                                                                    .center(),
                                                            )
                                                            .children(|ui| {
                                                                ui.text(badge).text_size(9).font_semibold().text_color(if self.is_dark_theme { cpui::Color::hex(0xFFFFFF) } else { badge_fg });
                                                            });
                                                        });
                                                    } else {
                                                        render_codicon(ui, icons, self.font_kinds, id.codicon(), id.fallback_glyph(), icon_size, icon_color);
                                                    }
                                                });
                                            });
                                        hit_resp = Some(r);
                                    });
                                ((), hit_resp.expect("activity bar item response"))
                            } else {
                                ui.container(Style::row().w(47).h(48).items_center())
                                    .children_with_response(|ui| {
                                        ui.container(Style::row().w(2).h(48).bg(if is_active {
                                            active_border
                                        } else {
                                            transparent()
                                        }))
                                        .children(|_| {});
                                        ui.container(Style::row().w(45).h(48).center()).children(|ui| {
                                            if show_scm_badge
                                                && let Some(badge) = self.scm_view.uncommitted_badge_str()
                                            {
                                                ui.stack().size(36, 36).children(|ui| {
                                                    ui.container(Style::row().size(36, 36).center()).children(|ui| {
                                                        render_codicon(ui, icons, self.font_kinds, id.codicon(), id.fallback_glyph(), 24.0, icon_color);
                                                    });
                                                    // `activityaction.css`: `top: 24px; right: 8px; height: 16px`.
                                                    ui.container(
                                                        Style::row()
                                                            .absolute()
                                                            .right(3.0)
                                                            .top(18.0)
                                                            .min_w(16.0)
                                                            .h(16.0)
                                                            .px(4.0)
                                                            .rounded(8.0)
                                                            .bg(badge_bg)
                                                            .center(),
                                                    )
                                                    .children(|ui| {
                                                        ui.text(badge).text_size(10).font_semibold().text_color(if self.is_dark_theme { cpui::Color::hex(0xFFFFFF) } else { badge_fg });
                                                    });
                                                });
                                            } else {
                                                render_codicon(ui, icons, self.font_kinds, id.codicon(), id.fallback_glyph(), 24.0, icon_color);
                                            }
                                        });
                                    })
                            };
                            workbench_tooltip(ui, &resp, id.tooltip_label(), id.focus_command(), Side::Right, &self.keymap, when_ctx);
                            if resp.hovered() || slot_hovered {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.clicked() {
                                clicked_view_idx = Some(idx);
                            }
                            if resp.secondary_clicked() {
                                icon_secondary_clicked = true;
                            }
                            let ab_act = render_activity_bar_item_context_menu(
                                ui,
                                &resp,
                                id.title(),
                                &self.keymap,
                                when_ctx,
                                is_compact,
                                matches!(self.side_bar_location, crate::layout::SideBarLocation::Right),
                            );
                            match ab_act {
                                ActivityBarItemMenuAction::None => {}
                                ActivityBarItemMenuAction::ConfigureKeybinding => open_keybindings = true,
                                ActivityBarItemMenuAction::Relocate(reloc) => pending_reloc = Some((idx, reloc)),
                                ActivityBarItemMenuAction::FocusView(view_id) => {
                                    if let Some(target_idx) = self.view_containers.primary.iter().position(|v| v == &view_id) {
                                        clicked_view_idx = Some(target_idx);
                                    }
                                }
                                ActivityBarItemMenuAction::MoveSideBarOpposite => toggle_side_bar_pos = true,
                                ActivityBarItemMenuAction::HideActivityBar => hide_activity_bar = true,
                                ActivityBarItemMenuAction::SetCompact(compact) => toggle_compact_ab = Some(compact),
                            }
                        }
                    });

                    ui.column().w_fill().gap(2).items_center().children(|ui| {
                        let icons = if self.is_dark_theme {
                            &self.icon_theme_dark
                        } else {
                            &self.icon_theme_light
                        };
                        let acct_hovered = ab_rect.is_some_and(|ab| {
                            let ay = ab.y + ab.h - 4.0 - gear_h - 2.0 - gear_h;
                            pointer.is_some_and(|(px, py)| {
                                px >= ab.x && px <= ab.x + ab.w && py >= ay && py < ay + gear_h
                            })
                        });
                        let acct_fg = if acct_hovered { active_fg } else { inactive_fg };
                        let (_, acct_resp) = ui
                            .container(Style::row().w(inner_w).h(gear_h).center())
                            .children_with_response(|ui| {
                                ui.container(
                                    Style::row()
                                        .size(chip_size, chip_size)
                                        .rounded(if is_modern { if is_compact { 5 } else { 6 } } else { 0 })
                                        .bg(if is_modern && acct_hovered { hover_bg } else { transparent() })
                                        .center(),
                                )
                                .children(|ui| {
                                    render_codicon(ui, icons, self.font_kinds, "account", "☺", gear_icon_size, acct_fg);
                                });
                            });
                        if acct_resp.hovered() || acct_hovered {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(ui, &acct_resp, "Accounts", None, Side::Right, &self.keymap, when_ctx);

                        let gear_hovered = ab_rect.is_some_and(|ab| {
                            let gy = ab.y + ab.h - 4.0 - gear_h;
                            pointer.is_some_and(|(px, py)| {
                                px >= ab.x && px <= ab.x + ab.w && py >= gy && py <= gy + gear_h
                            })
                        });
                        let gear_fg = if gear_hovered { active_fg } else { inactive_fg };
                        let (_, gear_resp) = ui
                            .container(Style::row().w(inner_w).h(gear_h).center())
                            .children_with_response(|ui| {
                                ui.container(
                                    Style::row()
                                        .size(chip_size, chip_size)
                                        .rounded(if is_modern { if is_compact { 5 } else { 6 } } else { 0 })
                                        .bg(if is_modern && gear_hovered { hover_bg } else { transparent() })
                                        .center(),
                                )
                                .children(|ui| {
                                    render_codicon(ui, icons, self.font_kinds, "settings-gear", "⚙", gear_icon_size, gear_fg);
                                });
                            });
                        if gear_resp.hovered() || gear_hovered {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(ui, &gear_resp, self.nls_catalog.lookup_plain(crate::nls::keys::ACTIVITY_MANAGE), None, Side::Right, &self.keymap, when_ctx);
                        gear_action = render_manage_gear_menu(ui, &gear_resp, &self.keymap, when_ctx, self.nls_catalog.as_ref());
                    });
                });

                if !is_modern && !border_on_left {
                    ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
                }
            });

        if let Some(idx) = clicked_view_idx
            && let Some(id) = self.view_containers.primary.get(idx).cloned()
        {
            let already_active = self.view_containers.active_view(ViewSlot::PrimarySideBar) == Some(&id);
            if already_active {
                self.side_bar_visible = !self.side_bar_visible;
            } else {
                self.view_containers.set_active(&id);
                if let Some(av) = id.to_activity_view() {
                    self.activity_view = av;
                }
                self.side_bar_visible = true;
            }
            if self.side_bar_visible && self.activity_view == ActivityView::Search && id == ViewContainerId::Search {
                self.search_view.focus_query_pending = true;
                self.terminal_focused = false;
            } else if self.side_bar_visible && id == ViewContainerId::Extensions {
                self.focus_extensions_view();
            } else if self.side_bar_visible && id == ViewContainerId::RunAndDebug && !self.debug.configs_loaded() {
                self.load_debug_launch_configs();
            }
        }
        if let Some((idx, reloc)) = pending_reloc
            && let Some(id) = self.view_containers.primary.get(idx).cloned()
        {
            self.apply_view_relocation_action(&id, reloc);
        }

        if toggle_side_bar_pos {
            self.side_bar_location = match self.side_bar_location {
                crate::layout::SideBarLocation::Left => crate::layout::SideBarLocation::Right,
                crate::layout::SideBarLocation::Right => crate::layout::SideBarLocation::Left,
            };
        }
        if hide_activity_bar {
            self.activity_bar_location = crate::layout::ActivityBarLocation::Hidden;
        }
        if let Some(compact) = toggle_compact_ab {
            self.shell_metrics.activity_bar_compact = compact;
        }
        if open_keybindings {
            self.execute_command(rscode_workspace::CommandId::OPEN_GLOBAL_KEYBINDINGS);
        }

        let chrome_action = if !icon_secondary_clicked {
            render_chrome_visibility_menu(
                ui,
                &ab_resp,
                self.side_bar_visible,
                self.panel_visible,
                self.status_bar_visible,
                self.panel_tab,
                self.nls_catalog.as_ref(),
            )
        } else {
            crate::menus::ChromeContextAction::None
        };
        self.apply_manage_gear_action(gear_action);
        self.apply_chrome_context_action(chrome_action);
    }
}

enum ActivityBarItemMenuAction {
    None,
    ConfigureKeybinding,
    Relocate(ViewRelocationAction),
    FocusView(ViewContainerId),
    MoveSideBarOpposite,
    HideActivityBar,
    SetCompact(bool),
}

#[allow(clippy::too_many_arguments)]
fn render_activity_bar_item_context_menu(
    ui: &mut Ui<'_>,
    resp: &cpui::Response,
    view_label: &str,
    keymap: &rscode_workspace::KeychordMachine,
    ctx: rscode_workspace::WhenContext,
    is_compact: bool,
    sb_on_right: bool,
) -> ActivityBarItemMenuAction {
    use rscode_workspace::CommandId;

    let mut routes: Vec<(usize, ActivityBarItemMenuAction)> = Vec::new();
    let chosen = crate::vsc_ui::floating_menu::composite_item_menu(ui, resp, |menu| {
        routes.push((menu.item("Configure Keybinding").id(), ActivityBarItemMenuAction::ConfigureKeybinding));
        let mut hide_buf = [0u8; 64];
        let hide_label = fmt_hide_quoted(view_label, &mut hide_buf);
        routes.push((menu.item(hide_label).id(), ActivityBarItemMenuAction::None));
        routes.push((menu.item("Hide Badge").id(), ActivityBarItemMenuAction::None));
        menu.separator();
        menu.submenu("Move To", |sub| {
            for (target, label) in [
                (ViewSlot::PrimarySideBar, "Primary Side Bar"),
                (ViewSlot::SecondarySideBar, "Secondary Side Bar"),
                (ViewSlot::Panel, "Panel"),
            ] {
                let id = sub.item(label).disabled(target == ViewSlot::PrimarySideBar).id();
                routes.push((id, ActivityBarItemMenuAction::Relocate(ViewRelocationAction::MoveTo(target))));
            }
            sub.separator();
            routes.push((
                sub.item("Reset View Locations").id(),
                ActivityBarItemMenuAction::Relocate(ViewRelocationAction::ResetLocations),
            ));
        });
        menu.separator();
        for (vid, label, cmd) in [
            (ViewContainerId::Explorer, "Explorer", CommandId::VIEW_EXPLORER),
            (ViewContainerId::Search, "Search", CommandId::VIEW_SEARCH),
            (ViewContainerId::SourceControl, "Source Control", CommandId::VIEW_SCM),
            (ViewContainerId::RunAndDebug, "Run and Debug", CommandId::VIEW_DEBUG),
            (ViewContainerId::Extensions, "Extensions", CommandId::VIEW_EXTENSIONS),
        ] {
            let mut item = menu.item(label).checked(true);
            if let Some(chord) = crate::tooltip::resolve_command_chord(keymap, cmd, ctx) {
                item = item.shortcut(crate::tooltip::DisplayChord::new(chord, keymap.platform()).to_string());
            }
            routes.push((item.id(), ActivityBarItemMenuAction::FocusView(vid)));
        }
        menu.separator();
        routes.push((menu.item("Accounts").checked(true).id(), ActivityBarItemMenuAction::None));
        menu.separator();
        menu.submenu("Activity Bar Position", |sub| {
            routes.push((sub.item("Default").checked(true).id(), ActivityBarItemMenuAction::None));
            routes.push((sub.item("Top").id(), ActivityBarItemMenuAction::None));
            routes.push((sub.item("Bottom").id(), ActivityBarItemMenuAction::None));
            routes.push((sub.item("Hidden").id(), ActivityBarItemMenuAction::HideActivityBar));
        });
        menu.submenu("Activity Bar Size", |sub| {
            routes.push((sub.item("Default").checked(!is_compact).id(), ActivityBarItemMenuAction::SetCompact(false)));
            routes.push((sub.item("Compact").checked(is_compact).id(), ActivityBarItemMenuAction::SetCompact(true)));
        });
        let move_label = if sb_on_right {
            "Move Primary Side Bar Left"
        } else {
            "Move Primary Side Bar Right"
        };
        routes.push((menu.item(move_label).id(), ActivityBarItemMenuAction::MoveSideBarOpposite));
    });
    chosen
        .and_then(|id| routes.into_iter().find(|(rid, _)| *rid == id).map(|(_, a)| a))
        .unwrap_or(ActivityBarItemMenuAction::None)
}

fn fmt_hide_quoted<'a>(label: &str, buf: &'a mut [u8; 64]) -> &'a str {
    let prefix = b"Hide '";
    let suffix = b"'";
    let lb = label.as_bytes();
    let max_l = buf.len().saturating_sub(prefix.len() + suffix.len());
    let l = lb.len().min(max_l);
    buf[..prefix.len()].copy_from_slice(prefix);
    buf[prefix.len()..prefix.len() + l].copy_from_slice(&lb[..l]);
    buf[prefix.len() + l..prefix.len() + l + suffix.len()].copy_from_slice(suffix);
    std::str::from_utf8(&buf[..prefix.len() + l + suffix.len()]).unwrap_or("Hide")
}
