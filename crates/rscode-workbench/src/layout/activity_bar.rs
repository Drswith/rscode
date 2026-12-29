//! Horizontal Activity Bar strip rendered inside the Primary Side Bar when
//! `workbench.activityBar.location` is `"top"` or `"bottom"` (`DRS-318`).

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

use super::types::ACTIVITY_BAR_ROW_HEIGHT;
use crate::menus::builders::render_manage_gear_menu;
use crate::tooltip::workbench_tooltip;
use crate::{ActivityView, WorkbenchApp, render_codicon, to_cpui_color, transparent};

impl WorkbenchApp {
    /// Horizontal Activity Bar strip rendered at the top or bottom row of the Primary Side Bar
    /// when `workbench.activityBar.location` is `"top"` or `"bottom"`.
    pub(crate) fn render_activity_bar_horizontal(&mut self, ui: &mut Ui<'_>, is_bottom: bool) {
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let active_fg = to_cpui_color(self.colors.activity_bar_fg);
        let inactive_fg = to_cpui_color(self.colors.activity_bar_inactive_fg);
        let active_border = to_cpui_color(self.colors.activity_bar_active_border);
        let active_chip_bg = to_cpui_color(self.colors.modern_activity_bar_active_bg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let bg = if is_modern {
            to_cpui_color(self.colors.side_bar_bg)
        } else {
            to_cpui_color(self.colors.activity_bar_bg)
        };
        let when_ctx = self.when_context();
        let tip_side = if is_bottom { Side::Top } else { Side::Bottom };
        let nls = std::sync::Arc::clone(&self.nls_catalog);
        let mut gear_action = crate::menus::ManageGearAction::None;

        ui.container(Style::column().w_fill().h(ACTIVITY_BAR_ROW_HEIGHT).bg(bg))
            .children(|ui| {
                if is_bottom {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(ACTIVITY_BAR_ROW_HEIGHT - 1.0)
                        .px(6)
                        .items_center()
                        .justify_between(),
                )
                .children(|ui| {
                    ui.row().gap(2).items_center().children(|ui| {
                        use crate::nls::keys as nk;
                        for (view, codicon_name, fallback, tip_key, cmd) in [
                            (ActivityView::Explorer, "files", "E", nk::VIEW_EXPLORER, CommandId::VIEW_EXPLORER),
                            (ActivityView::Search, "search", "S", nk::VIEW_SEARCH, CommandId::VIEW_SEARCH),
                            (ActivityView::SourceControl, "source-control", "G", nk::VIEW_SCM, CommandId::VIEW_SCM),
                            (ActivityView::Debug, "debug-alt", "D", nk::VIEW_DEBUG, CommandId::VIEW_DEBUG),
                            (ActivityView::Extensions, "extensions", "X", nk::VIEW_EXTENSIONS, CommandId::VIEW_EXTENSIONS),
                        ] {
                            let tip = nls.lookup_plain(tip_key);
                            let is_active = self.activity_view == view;
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            let icon_color = if is_active { active_fg } else { inactive_fg };
                            let (_, resp) = ui
                                .container(
                                    Style::row()
                                        .size(28, 26)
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
                                        codicon_name,
                                        fallback,
                                        16.0,
                                        icon_color,
                                    );
                                });
                            workbench_tooltip(ui, &resp, tip, Some(cmd), tip_side, &self.keymap, when_ctx);
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if crate::vsc_ui::action::button(ui, &resp, "activity", true) {
                                self.activity_view = view;
                                self.side_bar_visible = true;
                                if view == ActivityView::Search {
                                    self.search_view.focus_query_pending = true;
                                    self.terminal_focused = false;
                                } else if view == ActivityView::Extensions {
                                    self.focus_extensions_view();
                                } else if view == ActivityView::Debug
                                    && !self.debug.configs_loaded()
                                {
                                    self.load_debug_launch_configs();
                                }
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

        self.apply_manage_gear_action(gear_action);
    }
}
