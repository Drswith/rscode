//! Title Bar and Status Bar chrome extracted from `lib.rs` to keep the monolith shrinking.

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::editor_groups::EditorGroup;
use crate::menus::builders::{
    TitleBarContextAction, render_chrome_visibility_menu, render_manage_gear_menu,
    render_title_bar_context_menu,
};
use crate::menubar::MenuBarVisibility;
use crate::tooltip::workbench_tooltip;
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot, render_view_relocation_menu,
};
use crate::vsc_ui::{LAYOUT_CONTROL_RADIUS, LAYOUT_CONTROL_SIZE, TITLE_BAR_HEIGHT, VscCommandCenter};
use crate::{ActivityView, WorkbenchApp, render_codicon, to_cpui_color, transparent};

impl WorkbenchApp {
    /// Returns the dynamic zero-allocation Command Center capsule label:
    /// workspace folder name, or active tab filename, or `"rscode"` fallback.
    #[must_use]
    pub fn command_center_title(&self) -> &str {
        if let Some(name) = self
            .workspace_index
            .as_ref()
            .and_then(|idx| idx.root().file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            return name;
        }
        if let Some(name) = self
            .workspace_paths
            .first()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            return name;
        }
        if let Some(tab) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .filter(|t| !t.title.is_empty())
        {
            return tab.title.as_str();
        }
        "rscode"
    }

    pub(crate) fn render_title_bar(&mut self, ui: &mut Ui<'_>) {
        let metrics = self.shell_metrics;
        let hard_borders = metrics.has_hard_chrome_borders();
        let bg = to_cpui_color(self.colors.title_bar_bg);
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let border = to_cpui_color(self.colors.title_bar_border);
        let hover_bg = self.vsc_palette.toolbar_hover_bg;
        let active_bg = self.vsc_palette.toolbar_active_bg;
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let insets = ui.title_bar_insets();
        let left_pad = insets.left.max(12.0);
        let right_pad = insets.right.max(12.0);
        let (win_w, _) = ui.window_size();
        let row_h = if hard_borders {
            TITLE_BAR_HEIGHT - 1.0
        } else {
            TITLE_BAR_HEIGHT
        };

        let (_, state_anchor) = ui
            .container(Style::row().absolute().left(0.0).top(0.0).size(0.0, 0.0))
            .children_with_response(|_| {});
        let tb_state_id = state_anchor.id();
        let layout_controls_visible = ui.local_mut(tb_state_id, || true, |v| *v);

        let right_content_w = if layout_controls_visible {
            LAYOUT_CONTROL_SIZE * 4.0 + 4.0 * 3.0
        } else {
            0.0
        };
        let right_w = right_content_w + right_pad;
        let nav_group_w = 22.0 + 4.0 + 22.0 + 10.0;
        const CLASSIC_MENUBAR_EST_W: f32 = 400.0;
        let expected_menubar_w = if self.native_menubar_active {
            0.0
        } else {
            match self.menu_bar_visibility {
                MenuBarVisibility::Hidden => 0.0,
                MenuBarVisibility::Toggle if !self.menubar_state.toggle_revealed => 0.0,
                MenuBarVisibility::Compact => 22.0,
                MenuBarVisibility::Classic | MenuBarVisibility::Toggle => {
                    if self.menubar_state.rendered_width > 0.0 {
                        self.menubar_state.rendered_width
                    } else {
                        CLASSIC_MENUBAR_EST_W
                    }
                }
            }
        };
        let left_w = left_pad + expected_menubar_w;
        let desired_capsule_w = VscCommandCenter::desired_width(win_w);
        let side_clearance = (left_w + nav_group_w + 8.0).max(right_w + 8.0);
        let max_capsule_w = (win_w - side_clearance * 2.0).max(0.0);
        let capsule_w = desired_capsule_w.min(max_capsule_w);
        let left_spacer = (win_w * 0.5 - capsule_w * 0.5 - nav_group_w - left_w).max(0.0);
        let right_spacer = (win_w * 0.5 - capsule_w * 0.5 - right_w).max(0.0);

        let when_ctx = self.when_context();
        self.last_command_center_rect = None;
        let mut child_secondary_clicked = false;

        let (_, tb_resp) = ui
            .container(Style::column().w_fill().h(TITLE_BAR_HEIGHT).bg(bg))
            .children_with_response(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(row_h)
                        .pl(left_pad)
                        .pr(right_pad)
                        .items_center(),
                )
                .drag_window()
                .children(|ui| {
                    // Zone 1 (Left): custom menubar on Win/Linux or when enabled (zero fake brand on macOS).
                    self.render_title_bar_menubar(ui);

                    if self.window_command_center && capsule_w >= 80.0 {
                        if left_spacer > 0.0 {
                            ui.container(Style::row().w(left_spacer).h(row_h));
                        }

                        // Zone 2 (Center): `←`/`→` nav arrows flanking the window-centered VscCommandCenter.
                        let can_back = self.nav_history.can_go_back();
                        let can_fwd = self.nav_history.can_go_forward();
                        let title = self.command_center_title();
                        let icons = if self.is_dark_theme {
                            &self.icon_theme_dark
                        } else {
                            &self.icon_theme_light
                        };
                        let mut nav_cmd: Option<CommandId> = None;
                        let mut capsule_clicked = false;
                        let mut capsule_rect: Option<cpui::Rect> = None;
                        ui.row().items_center().children(|ui| {
                            ui.row().items_center().gap(4).pr(10).children(|ui| {
                                for (enabled, icon_name, fallback, tip, cmd) in [
                                    (
                                        can_back,
                                        "arrow-left",
                                        "←",
                                        "Go Back",
                                        CommandId::NAVIGATE_BACK,
                                    ),
                                    (
                                        can_fwd,
                                        "arrow-right",
                                        "→",
                                        "Go Forward",
                                        CommandId::NAVIGATE_FORWARD,
                                    ),
                                ] {
                                    let icon_color = if enabled { fg } else { muted };
                                    let mut nav_style =
                                        Style::row().size(22, 22).rounded(LAYOUT_CONTROL_RADIUS).center();
                                    if !enabled {
                                        nav_style = nav_style.opacity(0.45);
                                    }
                                    let (_, nav_resp) = ui
                                        .container(nav_style)
                                        .hover(|s| if enabled { s.bg(hover_bg) } else { s })
                                        .active(|s| if enabled { s.bg(active_bg) } else { s })
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui,
                                                icons,
                                                self.font_kinds,
                                                icon_name,
                                                fallback,
                                                14.0,
                                                icon_color,
                                            );
                                        });
                                    if enabled && nav_resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if nav_resp.secondary_clicked() {
                                        child_secondary_clicked = true;
                                    }
                                    workbench_tooltip(
                                        ui,
                                        &nav_resp,
                                        tip,
                                        Some(cmd),
                                        Side::Bottom,
                                        &self.keymap,
                                        when_ctx,
                                    );
                                    if enabled && nav_resp.clicked() {
                                        nav_cmd = Some(cmd);
                                    }
                                }
                            });

                            let capsule_resp = VscCommandCenter::show_palette(ui, title, capsule_w);
                            capsule_rect = Some(capsule_resp.rect());
                            if capsule_resp.secondary_clicked() {
                                child_secondary_clicked = true;
                            }
                            workbench_tooltip(
                                ui,
                                &capsule_resp,
                                "Search Files",
                                Some(CommandId::QUICK_OPEN),
                                Side::Bottom,
                                &self.keymap,
                                when_ctx,
                            );
                            if capsule_resp.clicked() {
                                capsule_clicked = true;
                            }
                        });

                        if right_spacer > 0.0 {
                            ui.container(Style::row().w(right_spacer).h(row_h));
                        }

                        self.last_command_center_rect = capsule_rect;

                        if let Some(cmd) = nav_cmd {
                            self.execute_command(cmd);
                        } else if capsule_clicked {
                            self.open_quick_input_from_command_center();
                        }
                    } else {
                        let fill_w = (win_w - left_w - right_w).max(0.0);
                        if fill_w > 0.0 {
                            ui.container(Style::row().w(fill_w).h(row_h));
                        }
                    }

                    // Zone 3 (Right): exact 4 `22x22` upstream `MenuId.LayoutControlMenu` items.
                    if layout_controls_visible {
                        ui.row().items_center().gap(4).children(|ui| {
                            let mut clicked_cmd = None;
                            let sb_right = matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
                            let (l_tip, l_cmd, r_tip, r_cmd) = if sb_right {
                                ("Toggle Secondary Side Bar", CommandId::TOGGLE_AUXILIARY_BAR, "Toggle Primary Side Bar", CommandId::TOGGLE_SIDEBAR)
                            } else {
                                ("Toggle Primary Side Bar", CommandId::TOGGLE_SIDEBAR, "Toggle Secondary Side Bar", CommandId::TOGGLE_AUXILIARY_BAR)
                            };
                            let (l_vis, r_vis) = if sb_right {
                                (self.auxiliary_bar_visible, self.side_bar_visible)
                            } else {
                                (self.side_bar_visible, self.auxiliary_bar_visible)
                            };
                            let l_icon = if l_vis { "layout-sidebar-left" } else { "layout-sidebar-left-off" };
                            let p_icon = if self.panel_visible { "layout-panel" } else { "layout-panel-off" };
                            let r_icon = if r_vis { "layout-sidebar-right" } else { "layout-sidebar-right-off" };
                            // Live Electron `1.151.1` `MenuId.LayoutControlMenu` order (`titlebar_layout_controls.png`):
                            // Customize Layout sits leftmost, followed by Primary Side Bar, Panel, Secondary Side Bar.
                            let layout_buttons = [
                                ("layout", "⊞", "Customize Layout", CommandId::CUSTOMIZE_LAYOUT),
                                (l_icon, "◧", l_tip, l_cmd),
                                (p_icon, "⬓", "Toggle Panel", CommandId::TOGGLE_PANEL),
                                (r_icon, "◨", r_tip, r_cmd),
                            ];
                            for (icon_name, fallback, tip, cmd) in layout_buttons {
                                let (_, r) = ui
                                    .container(
                                        Style::row()
                                            .size(LAYOUT_CONTROL_SIZE, LAYOUT_CONTROL_SIZE)
                                            .rounded(LAYOUT_CONTROL_RADIUS)
                                            .center(),
                                    )
                                    .hover(|s| s.bg(hover_bg))
                                    .active(|s| s.bg(active_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui,
                                            if self.is_dark_theme {
                                                &self.icon_theme_dark
                                            } else {
                                                &self.icon_theme_light
                                            },
                                            self.font_kinds,
                                            icon_name,
                                            fallback,
                                            15.0,
                                            fg,
                                        );
                                    });
                                if r.secondary_clicked() {
                                    child_secondary_clicked = true;
                                }
                                workbench_tooltip(
                                    ui,
                                    &r,
                                    tip,
                                    Some(cmd),
                                    Side::Bottom,
                                    &self.keymap,
                                    when_ctx,
                                );
                                if r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if r.clicked() {
                                    clicked_cmd = Some(cmd);
                                }
                            }
                            if let Some(cmd) = clicked_cmd {
                                self.execute_command(cmd);
                            }
                        });
                    }
                });

                if hard_borders {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
            });

        let menu_bar_visible = self.menu_bar_visibility != MenuBarVisibility::Hidden;
        let tb_secondary = child_secondary_clicked
            || (ui.input().secondary
                && ui.pointer().is_some_and(|(px, py)| tb_resp.rect().contains(px, py)));
        let tb_ctx_action = render_title_bar_context_menu(
            ui,
            &tb_resp,
            tb_secondary,
            self.window_command_center,
            layout_controls_visible,
            menu_bar_visible,
            self.nls_catalog.as_ref(),
        );
        match tb_ctx_action {
            TitleBarContextAction::None => {}
            TitleBarContextAction::ToggleCommandCenter => {
                self.window_command_center = !self.window_command_center;
            }
            TitleBarContextAction::ToggleLayoutControls => {
                ui.local_mut(tb_state_id, || true, |v| *v = !*v);
            }
            TitleBarContextAction::ToggleMenuBar => {
                self.menu_bar_visibility = if menu_bar_visible {
                    MenuBarVisibility::Hidden
                } else {
                    MenuBarVisibility::Classic
                };
            }
        }

        if (self.menubar_state.rendered_width - expected_menubar_w).abs() > 0.5 {
            ui.request_repaint();
        }
    }

    pub(crate) fn render_activity_bar(&mut self, ui: &mut Ui<'_>) {
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let is_compact = is_modern && metrics.activity_bar_compact;
        let bar_w = metrics.activity_bar_width();
        let inner_w = if metrics.is_floating_cards() {
            (bar_w - 2.0).max(0.0)
        } else if is_modern {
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
        let ab_pad_y = if is_modern && !is_compact && metrics.is_floating_cards() {
            3.0
        } else {
            4.0
        };
        let icon_size = if is_compact { 18.0 } else { 24.0 };
        let chip_size = if is_compact { 28.0 } else { 36.0 };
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
        let active_chip_bg = to_cpui_color(self.colors.modern_activity_bar_active_bg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let when_ctx = self.when_context();
        let mut gear_action = crate::menus::ManageGearAction::None;

        let border_on_left = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
        let mut clicked_view_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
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
                    let hover_bg = to_cpui_color(self.colors.list_hover_bg);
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
                                } else {
                                    active_fg
                                }
                            } else if slot_hovered {
                                active_fg
                            } else {
                                inactive_fg
                            };
                            let show_scm_badge = *id == ViewContainerId::SourceControl;
                            let (_, resp) = if is_modern {
                                ui.container(Style::row().w(inner_w).h(item_h).center())
                                    .children_with_response(|ui| {
                                        let chip_bg = if is_active {
                                            active_chip_bg
                                        } else if slot_hovered {
                                            hover_bg
                                        } else {
                                            transparent()
                                        };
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
                                                    ui.container(Style::row().size(chip_size, chip_size).items_end().justify_end()).children(|ui| {
                                                        ui.container(Style::row().min_w(14).h(14).px(3).rounded(7).bg(badge_bg).center()).children(|ui| {
                                                            ui.text(badge).text_size(9).font_semibold().text_color(badge_fg);
                                                        });
                                                    });
                                                });
                                            } else {
                                                render_codicon(ui, icons, self.font_kinds, id.codicon(), id.fallback_glyph(), icon_size, icon_color);
                                            }
                                        });
                                    })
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
                                                ui.stack().size(32, 32).children(|ui| {
                                                    ui.container(Style::row().size(32, 32).center()).children(|ui| {
                                                        render_codicon(ui, icons, self.font_kinds, id.codicon(), id.fallback_glyph(), 24.0, icon_color);
                                                    });
                                                    ui.container(Style::row().size(32, 32).items_end().justify_end()).children(|ui| {
                                                        ui.container(Style::row().min_w(15).h(15).px(3).rounded(8).bg(badge_bg).center()).children(|ui| {
                                                            ui.text(badge).text_size(9).font_semibold().text_color(badge_fg);
                                                        });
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
                            let reloc = render_view_relocation_menu(ui, &resp, ViewSlot::PrimarySideBar);
                            if reloc != ViewRelocationAction::None {
                                pending_reloc = Some((idx, reloc));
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

        let chrome_action = render_chrome_visibility_menu(
            ui,
            &ab_resp,
            self.side_bar_visible,
            self.panel_visible,
            self.status_bar_visible,
            self.panel_tab,
            self.nls_catalog.as_ref(),
        );
        self.apply_manage_gear_action(gear_action);
        self.apply_chrome_context_action(chrome_action);
    }
}
