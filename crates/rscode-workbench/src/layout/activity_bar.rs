//! Horizontal Activity Bar strip rendered inside the Primary Side Bar when
//! `workbench.activityBar.location` is `"top"` or `"bottom"` (`DRS-318`).

use cpui::{CursorIcon, Side, Style, Ui};

use crate::menus::builders::render_manage_gear_menu;
use crate::tooltip::workbench_tooltip;
use crate::{EditorTabStyle, ViewSlot, WorkbenchApp, render_codicon, to_cpui_color, transparent};

impl WorkbenchApp {
    /// Horizontal Activity Bar strip rendered at the top or bottom row of the Primary Side Bar
    /// when `workbench.activityBar.location` is `"top"` or `"bottom"`.
    pub(crate) fn render_activity_bar_horizontal(&mut self, ui: &mut Ui<'_>, is_bottom: bool) {
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let active_fg = to_cpui_color(self.colors.activity_bar_fg);
        let inactive_fg = to_cpui_color(self.colors.activity_bar_inactive_fg);
        let active_border = to_cpui_color(self.colors.activity_bar_active_border);
        // paneCompositePart.css:55 and connectedPaneTabs.css:129,147,170.
        let connected = is_modern && metrics.tab_style == EditorTabStyle::Connected;
        let active_chip_bg = to_cpui_color(if connected {
            self.colors.side_bar_bg
        } else {
            self.colors.modern_activity_bar_active_bg
        });
        let border = to_cpui_color(self.colors.side_bar_border);
        let bg = if connected {
            to_cpui_color(self.colors.connected_tabs_bg)
        } else if is_modern {
            to_cpui_color(self.colors.side_bar_bg)
        } else {
            to_cpui_color(self.colors.activity_bar_bg)
        };
        let when_ctx = self.when_context();
        let tip_side = if is_bottom { Side::Top } else { Side::Bottom };
        let nls = std::sync::Arc::clone(&self.nls_catalog);
        let row = metrics.panel_header_height();
        let (width, height) = if connected { (36, row - 1.) } else { (28, 26.) };
        let active = self.view_containers.active_view(ViewSlot::PrimarySideBar);
        let mut clicked = None;
        let mut dropped = None;
        let mut gear_action = crate::menus::ManageGearAction::None;

        ui.container(Style::column().w_fill().h(row).bg(bg))
            .children(|ui| {
                if is_bottom {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(row - 1.0)
                        .pl(if connected { 0 } else { 4 })
                        .pr(4)
                        .items_center()
                        .justify_between(),
                )
                .children(|ui| {
                    ui.row().items_center().children(|ui| {
                        for (idx, id) in self.view_containers.primary.iter().enumerate() {
                            if !self.view_container_visible(id) || !self.view_containers.activity_icon(id) {
                                continue;
                            }
                            let tip = id.localized_title(&nls);
                            let is_active = active == Some(id);
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            let icon_color = if is_active { active_fg } else { inactive_fg };
                            let (_, resp) = ui
                                .container(
                                    Style::row()
                                        .size(width, height)
                                        .rounded(5)
                                        .bg(if is_active {
                                            if is_modern {
                                                active_chip_bg
                                            } else {
                                                active_border.alpha(0.22)
                                            }
                                        } else {
                                            transparent()
                                        })
                                        .center(),
                                )
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        self.font_kinds,
                                        id.codicon(),
                                        id.fallback_glyph(),
                                        16.0,
                                        icon_color,
                                    );
                                });
                            workbench_tooltip(ui, &resp, tip, id.focus_command(), tip_side, &self.keymap, when_ctx);
                            crate::view_host::drag::activity(ui, &resp, id, idx, None, &self.view_drag, &mut dropped);
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if crate::vsc_ui::action::button(ui, &resp, "activity", true) {
                                clicked = Some(idx);
                            }
                        }
                    });
                    let (_, gear_resp) = ui
                        .container(Style::row().size(26, 26).rounded(5).center())
                        .children_with_response(|ui| {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            render_codicon(
                                ui,
                                icons,
                                self.font_kinds,
                                "settings-gear",
                                "⚙",
                                16.0,
                                inactive_fg,
                            );
                        });
                    if gear_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    let manage_tip = nls.lookup_plain(crate::nls::keys::ACTIVITY_MANAGE);
                    workbench_tooltip(ui, &gear_resp, manage_tip, None, tip_side, &self.keymap, when_ctx);
                    crate::vsc_ui::action::button(ui, &gear_resp, "activity", true);
                    gear_action = render_manage_gear_menu(ui, &gear_resp, &self.keymap, when_ctx, nls.as_ref());
                });
                if !is_bottom {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
            });

        if let Some(drop) = dropped {
            self.insert_activity(drop, ViewSlot::PrimarySideBar);
        } else if let Some(idx) = clicked {
            self.activate_activity(idx, false);
        }
        self.apply_manage_gear_action(gear_action);
    }
}
