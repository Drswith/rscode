//! Primary Side Bar and Bottom Panel shell containers extracted from `lib.rs`.

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::menus;
use crate::tooltip;
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot, render_view_relocation_menu,
};
use crate::{PanelTab, ShellMetrics, WorkbenchApp, render_codicon, to_cpui_color, transparent};

impl WorkbenchApp {
    /// Returns the active copyable [`ShellMetrics`] geometry snapshot.
    #[must_use]
    pub fn shell_metrics(&self) -> ShellMetrics {
        self.shell_metrics
    }

    pub(crate) fn render_side_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.side_bar_bg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let is_modern = self.shell_metrics.is_modern();

        let active_id = self
            .view_containers
            .active_view(ViewSlot::PrimarySideBar)
            .cloned()
            .unwrap_or_else(|| ViewContainerId::from_activity_view(self.activity_view));
        let header = self
            .shell_metrics
            .header_label(active_id.title_upper(), active_id.title());
        let mut header_reloc = ViewRelocationAction::None;
        let view_drag = &mut self.view_drag;
        let last_layout = &self.last_layout;

        let border_on_left = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
        // Header row rendered first so borrows on `self.view_containers` / `view_drag` end before body.
        ui.container(Style::row().w_fill().h(35).bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            let (_, hdr_resp) = ui
                .container(Style::row().fill().px(12).items_center())
                .children_with_response(|ui| {
                    let hdr = ui.text(header).text_size(if is_modern { 12 } else { 11 });
                    if is_modern {
                        hdr.font_medium().text_color(to_cpui_color(self.colors.side_bar_fg));
                    } else {
                        hdr.font_semibold().text_color(muted);
                    }
                });
            if let Some(target) = crate::view_host::track_view_drag_free(
                view_drag,
                last_layout,
                ui,
                &active_id,
                &hdr_resp,
                ViewSlot::PrimarySideBar,
            ) {
                header_reloc = ViewRelocationAction::MoveTo(target);
            }
            let menu_act = render_view_relocation_menu(ui, &hdr_resp, ViewSlot::PrimarySideBar);
            if menu_act != ViewRelocationAction::None {
                header_reloc = menu_act;
            }
            if !is_modern && !border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });
        ui.container(Style::row().fill().bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            ui.container(Style::column().fill())
                .children(|ui| self.render_view_container_body(ui, &active_id, ViewSlot::PrimarySideBar));
            if !is_modern && !border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });

        self.apply_view_relocation_action(&active_id, header_reloc);
    }

    pub(crate) fn render_panel(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.panel_bg);
        let active_fg = to_cpui_color(self.colors.panel_title_active_fg);
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let border = to_cpui_color(self.colors.panel_border);
        let accent = to_cpui_color(self.colors.panel_title_active_border);

        let when_ctx = self.when_context();
        let is_modern = self.shell_metrics.is_modern();
        let active_panel_id = self
            .view_containers
            .active_view(ViewSlot::Panel)
            .cloned()
            .unwrap_or_else(|| ViewContainerId::from_panel_tab(self.panel_tab));
        let mut clicked_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let mut chrome_action = menus::ChromeContextAction::None;
        let mut close_clicked = false;
        let mut term_bar_action = crate::terminal_panel::TerminalPanelAction::None;
        let panel_maximized = self.terminal_panel_maximized;
        let active_theme = &self.active_theme;
        let panel_ids = &self.view_containers.panel;
        let view_drag = &mut self.view_drag;
        let last_layout = &self.last_layout;
        let keymap = &self.keymap;
        let shell_metrics = self.shell_metrics;
        let problems_visibility = self.problems_visibility;
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let font_kinds = self.font_kinds;
        let sb_vis = self.side_bar_visible;
        let panel_vis = self.panel_visible;
        let status_vis = self.status_bar_visible;
        let panel_tab = self.panel_tab;

        let hdr_h = if is_modern { 35.0 } else { 34.0 };
        ui.container(Style::column().w_fill().h(35).bg(bg)).children(|ui| {
            if !is_modern {
                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
            }
            let (_, panel_hdr_resp) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(hdr_h)
                        .px(12)
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                    ui.row().h_fill().gap(18).items_center().children(|ui| {
                        for (idx, id) in panel_ids.iter().enumerate() {
                            if *id == ViewContainerId::Problems && !problems_visibility {
                                continue;
                            }
                            let label = shell_metrics.header_label(id.title_upper(), id.title());
                            let active = *id == active_panel_id;
                            let (_, resp) = ui
                                .container(Style::column().h_fill().justify_between().items_center())
                                .children_with_response(|ui| {
                                    ui.container(Style::row().h(1)).children(|_| {});
                                    ui.text(label)
                                        .text_size(11)
                                        .font_semibold()
                                        .text_color(if active { active_fg } else { inactive_fg });
                                    ui.container(Style::row().w(56).h(2).bg(if active {
                                        accent
                                    } else {
                                        transparent()
                                    }))
                                    .children(|_| {});
                                });
                            tooltip::workbench_tooltip(
                                ui,
                                &resp,
                                id.tooltip_label(),
                                id.focus_command(),
                                Side::Top,
                                keymap,
                                when_ctx,
                            );
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.clicked() {
                                clicked_idx = Some(idx);
                            }
                            if let Some(target) = crate::view_host::track_view_drag_free(
                                view_drag,
                                last_layout,
                                ui,
                                id,
                                &resp,
                                ViewSlot::Panel,
                            ) {
                                pending_reloc = Some((idx, ViewRelocationAction::MoveTo(target)));
                            }
                            let reloc = render_view_relocation_menu(ui, &resp, ViewSlot::Panel);
                            if reloc != ViewRelocationAction::None {
                                pending_reloc = Some((idx, reloc));
                            }
                        }
                    });

                    ui.row().gap(2).items_center().children(|ui| {
                        if active_panel_id == ViewContainerId::Terminal {
                            let ta = crate::terminal_panel::render_terminal_panel_actions(
                                ui,
                                panel_maximized,
                                active_theme,
                                icons,
                                font_kinds,
                                keymap,
                                when_ctx,
                            );
                            if ta != crate::terminal_panel::TerminalPanelAction::None {
                                term_bar_action = ta;
                            }
                        }

                        let (_, close_resp) = ui
                            .container(Style::row().size(22, 22).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "close", "×", 14.0, inactive_fg);
                            });
                        tooltip::workbench_tooltip(
                            ui,
                            &close_resp,
                            "Close Panel",
                            Some(CommandId::TOGGLE_PANEL),
                            Side::Top,
                            keymap,
                            when_ctx,
                        );
                        if close_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if close_resp.clicked() {
                            close_clicked = true;
                        }
                    });
                });
            chrome_action = menus::builders::render_chrome_visibility_menu(
                ui,
                &panel_hdr_resp,
                sb_vis,
                panel_vis,
                status_vis,
                panel_tab,
            );
        });

        ui.container(Style::column().fill().bg(bg))
            .children(|ui| self.render_view_container_body(ui, &active_panel_id, ViewSlot::Panel));

        if close_clicked {
            self.panel_visible = false;
            self.terminal_focused = false;
        }
        self.apply_terminal_panel_action(term_bar_action);

        if let Some(idx) = clicked_idx
            && let Some(id) = self.view_containers.panel.get(idx).cloned()
        {
            self.view_containers.set_active(&id);
            if let Some(pt) = id.to_panel_tab() {
                self.panel_tab = pt;
                self.terminal_focused = pt == PanelTab::Terminal;
                if pt == PanelTab::Terminal {
                    self.ensure_terminal_for_panel();
                    self.focus_terminal_pending = true;
                }
            } else {
                self.terminal_focused = false;
            }
        }
        if let Some((idx, reloc)) = pending_reloc
            && let Some(id) = self.view_containers.panel.get(idx).cloned()
        {
            self.apply_view_relocation_action(&id, reloc);
        }
        self.apply_chrome_context_action(chrome_action);
    }
}
