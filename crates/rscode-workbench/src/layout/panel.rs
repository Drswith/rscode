//! Bottom Panel shell containers extracted from `lib.rs`
//! (`ADR-0005` Decision B, `DRS-323`).

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

#[path = "idle_panel.rs"]
mod idle_panel;

use crate::menus;
use crate::tooltip;
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot,
};
use crate::vsc_ui::{
    PANEL_HEADER_CLASSIC_HEIGHT, PANEL_HEADER_MODERN_HEIGHT,
    PANEL_TAB_CLASSIC_HEIGHT, PANEL_TAB_MODERN_HEIGHT,
};
use crate::{PanelTab, WorkbenchApp, render_codicon, to_cpui_color, transparent};

use super::panel_tab_bar::{
    render_modern_connected_panel_tab, render_panel_action_divider,
    render_problem_count_badge, panel_label,
};

impl WorkbenchApp {
    pub(crate) fn render_panel(&mut self, ui: &mut Ui<'_>) {
        let is_modern = self.shell_metrics.is_modern();
        let bg = to_cpui_color(self.colors.panel_bg);
        let active_fg = to_cpui_color(if is_modern {
            self.colors.modern_tab_active_fg
        } else {
            self.colors.panel_title_active_fg
        });
        let panel_hover_fg = to_cpui_color(self.colors.modern_tab_hover_fg);
        let panel_action_fg = if !is_modern && self.is_dark_theme {
            to_cpui_color(self.colors.panel_title_active_fg)
        } else {
            to_cpui_color(self.colors.panel_title_inactive_fg)
        };
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let border = to_cpui_color(self.colors.panel_border);
        let accent = to_cpui_color(self.colors.panel_title_active_border);
        let badge_bg = to_cpui_color(self.colors.badge_bg);
        let badge_fg = to_cpui_color(self.colors.badge_fg);
        let rail_bg = to_cpui_color(self.colors.connected_tabs_bg);
        let card_border = to_cpui_color(self.colors.card_border);
        let tab_divider = to_cpui_color(self.colors.tab_divider);

        let when_ctx = self.when_context();
        let active_panel_id = self
            .view_containers
            .active_view(ViewSlot::Panel)
            .cloned()
            .unwrap_or_else(|| ViewContainerId::from_panel_tab(self.panel_tab));
        if active_panel_id == ViewContainerId::Terminal {
            self.discover_terminal_profiles();
        }
        // terminalMenus.ts evaluates the title and the split/kill actions independently.
        let single = self.terminal_split.groups.len() <= 1;
        let [show_terminal_title, show_terminal_actions] =
            ui.local(("terminal-inline", self.settings_revision, single), || {
                ["terminal.integrated.tabs.showActiveTerminal", "terminal.integrated.tabs.showActions"]
                    .map(|key| match self.resolved_settings().effective_value(key, None).as_ref().and_then(|v| v.as_str()) {
                        Some("always") => true,
                        Some("never") => false,
                        _ => single,
                    })
            });
        let mut clicked_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let mut tab_secondary_clicked = false;
        let mut panel_filter = None;
        let mut open_keybindings = false;
        let mut chrome_action = menus::ChromeContextAction::None;
        let mut close_clicked = false;
        let mut maximize_clicked = false;
        let mut term_bar_action = crate::terminal_panel::TerminalPanelAction::None;
        let panel_maximized = self.terminal_panel_maximized;
        let nls = std::sync::Arc::clone(&self.nls_catalog);
        let active_theme = &self.active_theme;
        let panel_ids = &self.view_containers.panel;
        let view_drag = &mut self.view_drag;
        let last_layout = &self.last_layout;
        let keymap = &self.keymap;
        let shell_metrics = self.shell_metrics;
        let bar = self.view_containers.panel_bar;
        let mut toggle_badge = None;
        let visible = |id: &ViewContainerId| {
            (*id != ViewContainerId::Problems || self.problems_visibility)
                && (*id == active_panel_id || id.to_panel_tab().is_none_or(|t| !bar.unpinned[t as usize]))
        };
        let diag_counts = self.diagnostics.counts();
        let problems_total = diag_counts.errors + diag_counts.warnings;
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let panel_hover_pill_bg = to_cpui_color(self.colors.modern_tab_hover_bg);
        let idle_output = active_panel_id == ViewContainerId::Output && idle_panel::idle_tasks(&self.tasks_ui);
        let idle_debug = active_panel_id == ViewContainerId::DebugConsole && idle_panel::idle_console(&self.debug);
        let is_problems_panel = active_panel_id == ViewContainerId::Problems;
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let font_kinds = self.font_kinds;

        let hdr_total_h = if is_modern {
            PANEL_HEADER_MODERN_HEIGHT + 1.0
        } else {
            PANEL_HEADER_CLASSIC_HEIGHT
        };
        // panelpart.css:11-18: only a bottom panel adjacent to the editor has a top rule.
        let top_rule = !is_modern && self.panel_location == crate::PanelLocation::Bottom
            && last_layout.editor_rect.h > 0.0;
        let hdr_inner_h = if top_rule { hdr_total_h - 1.0 } else { hdr_total_h };
        let tab_h = if is_modern {
            PANEL_TAB_MODERN_HEIGHT + 1.0
        } else {
            PANEL_TAB_CLASSIC_HEIGHT - 1.0
        };

        ui.container(Style::column().w_fill().h(hdr_total_h).bg(if is_modern { rail_bg } else { bg })).children(|ui| {
            if top_rule {
                ui.container(Style::row().w_fill().h(1).bg(border));
            }
            let (_, panel_hdr_resp) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(hdr_inner_h)
                        // part.css and padding.css: include the card stroke or trailing action margin.
                        .pl(if is_modern { 2 } else { 8 })
                        .pr(if is_modern { 4 + 1 } else { 8 })
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                    // Visible tab list index lookup so adjacent inactive tabs get `1px` `|` dividers
                    // and the active Modern tab gets bottom-open concave shoulders (`ADR-0009` Decision C).
                    let active_vis_pos = panel_ids
                        .iter()
                        .filter(|id| visible(id))
                        .position(|id| *id == active_panel_id);
                    let visible_tab_count = panel_ids
                        .iter()
                        .filter(|id| visible(id))
                        .count();
                    let pointer = ui.input().pointer;
                    let rect_cache_key = 0x7a00_9900_u64;
                    let mut cached_rects = if is_modern {
                        ui.local_mut(
                            rect_cache_key,
                            || [cpui::Rect::new(0.0, 0.0, 0.0, 0.0); 12],
                            |arr| *arr,
                        )
                    } else {
                        [cpui::Rect::new(0.0, 0.0, 0.0, 0.0); 12]
                    };
                    let hovered_vis_pos = if is_modern {
                        let total = (visible_tab_count + usize::from(!bar.ports_hidden)).min(cached_rects.len());
                        pointer.and_then(|(px, py)| {
                            (0..total).find(|&v| {
                                let r = cached_rects[v];
                                r.w > 0.0 && r.contains(px, py)
                            })
                        })
                    } else {
                        None
                    };
                    let mut rects_dirty = false;

                    ui.row()
                        .h_fill()
                        .fill()
                        .gap(if is_modern { 0 } else { 4 })
                        .items_center()
                        .overflow_hidden()
                        .children(|ui| {
                            let mut vis_idx = 0usize;
                            for (idx, id) in panel_ids.iter().enumerate() {
                                if !visible(id) {
                                    continue;
                                }
                                let my_vis = vis_idx;
                                vis_idx += 1;
                                let label = if nls.is_empty() {
                                    shell_metrics.header_label(id.title_upper(), id.title())
                                } else {
                                    id.localized_title(nls.as_ref())
                                };
                                let icon = bar.icons.then(|| id.codicon());
                                let active = *id == active_panel_id;
                                let prev_is_active = active_vis_pos.is_some_and(|a| my_vis > 0 && a + 1 == my_vis);
                                let next_is_active = active_vis_pos.is_some_and(|a| a == my_vis + 1);
                                let tab_hovered = hovered_vis_pos == Some(my_vis);
                                let prev_is_hovered = hovered_vis_pos.is_some_and(|h| my_vis > 0 && h + 1 == my_vis);
                                let show_left_divider = my_vis > 0
                                    && !active
                                    && !prev_is_active
                                    && !tab_hovered
                                    && !prev_is_hovered;
                                let show_badge = *id == ViewContainerId::Problems && !bar.badge_hidden[PanelTab::Problems as usize] && problems_total > 0;
                                let tab_key = 0x7a00_0000_u64 + idx as u64;
                                let (_, resp) = if is_modern {
                                    if active && my_vis == 0 && shell_metrics.spacing > 2.0 {
                                        // Align the first cap with the card after the 2px header inset.
                                        ui.container(Style::row().w(shell_metrics.spacing - 2.0).h(tab_h).bg(bg));
                                    }
                                    render_modern_connected_panel_tab(
                                        ui,
                                        tab_key,
                                        my_vis == 0,
                                        label,
                                        icon,
                                        active,
                                        prev_is_active,
                                        next_is_active,
                                        show_left_divider,
                                        tab_h,
                                        bg,
                                        rail_bg,
                                        card_border,
                                        tab_divider,
                                        panel_hover_pill_bg,
                                        active_fg,
                                        panel_hover_fg,
                                        inactive_fg,
                                        show_badge,
                                        problems_total,
                                        badge_bg,
                                        badge_fg,
                                    )
                                } else {
                                    let last_r = ui.local_mut(tab_key ^ 0x4141_u64, || cpui::Rect::new(0.0, 0.0, 0.0, 0.0), |r| *r);
                                    let tab_hov = ui.input().pointer.is_some_and(|(px, py)| last_r.w > 0.0 && last_r.contains(px, py));
                                    let (u, resp) = ui.container(Style::column().h(tab_h).px(10).py(2).justify_between().items_center())
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().h(1)).children(|_| {});
                                            ui.row().gap(4).items_center().children(|ui| {
                                                let fg = if active || tab_hov { active_fg } else { inactive_fg };
                                                panel_label(ui, label, icon, fg, None);
                                                if show_badge {
                                                    render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
                                                }
                                            });
                                            ui.container(Style::row().w_fill().h(1).bg(if active {
                                                accent
                                            } else {
                                                transparent()
                                            }))
                                            .children(|_| {});
                                        });
                                    let nr = resp.rect();
                                    if nr.w > 0.0 && nr != last_r {
                                        ui.local_mut(tab_key ^ 0x4141_u64, || nr, |r| *r = nr);
                                    }
                                    (u, resp)
                                };
                                let tip_label = if nls.is_empty() {
                                    id.tooltip_label()
                                } else {
                                    id.localized_title(nls.as_ref())
                                };
                                if is_modern && my_vis < cached_rects.len() {
                                    let nr = resp.rect();
                                    if nr.w > 0.0 && nr != cached_rects[my_vis] {
                                        cached_rects[my_vis] = nr;
                                        rects_dirty = true;
                                    }
                                }
                                tooltip::workbench_tooltip(
                                    ui,
                                    &resp,
                                    tip_label,
                                    id.focus_command(),
                                    Side::Top,
                                    keymap,
                                    when_ctx,
                                );
                                if resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if crate::vsc_ui::action::button(ui, &resp, "panel.tabs", true) {
                                    clicked_idx = Some(idx);
                                }
                                if resp.secondary_clicked() {
                                    tab_secondary_clicked = true;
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
                                let pt_act = render_panel_title_context_menu(
                                    ui,
                                    &resp,
                                    id,
                                    nls.as_ref(),
                                    id.to_panel_tab().is_some_and(|t| bar.badge_hidden[t as usize]),
                                    panel_ids.iter().filter_map(ViewContainerId::to_panel_tab)
                                        .any(|t| Some(t) != id.to_panel_tab() && !bar.unpinned[t as usize]
                                            && (t != PanelTab::Problems || self.problems_visibility)),
                                );
                                match pt_act {
                                    PanelTitleMenuAction::None => {}
                                    PanelTitleMenuAction::ConfigureKeybinding => open_keybindings = true,
                                    PanelTitleMenuAction::Relocate(reloc) => pending_reloc = Some((idx, reloc)),
                                    PanelTitleMenuAction::Chrome(action) => chrome_action = action,
                                    PanelTitleMenuAction::ToggleBadge => toggle_badge = id.to_panel_tab(),
                                }
                            }

                            if !bar.ports_hidden {
                                // Built-in VS Code `Ports` tab (`07_01`, `08_06`, `ADR-0012`) rendered after
                                // Terminal so tab bar geometry, dividers, and concave shoulders match live Electron.
                                let ports_label = if nls.is_empty() {
                                    shell_metrics.header_label("PORTS", "Ports")
                                } else {
                                    "Ports"
                                };
                                let ports_prev_active =
                                    active_vis_pos.is_some_and(|a| a + 1 == visible_tab_count);
                                let ports_hovered = hovered_vis_pos == Some(visible_tab_count);
                                let ports_prev_hovered = hovered_vis_pos
                                    .is_some_and(|h| visible_tab_count > 0 && h + 1 == visible_tab_count);
                                let ports_left_divider = visible_tab_count > 0
                                    && !ports_prev_active
                                    && !ports_hovered
                                    && !ports_prev_hovered;
                                let (_, ports_resp) = if is_modern {
                                    render_modern_connected_panel_tab(
                                        ui,
                                        0x7a00_00ff_u64,
                                        visible_tab_count == 0,
                                        ports_label,
                                        bar.icons.then_some("plug"),
                                        false,
                                        ports_prev_active,
                                        false,
                                        ports_left_divider,
                                        tab_h,
                                        bg,
                                        rail_bg,
                                        card_border,
                                        tab_divider,
                                        panel_hover_pill_bg,
                                        active_fg,
                                        panel_hover_fg,
                                        inactive_fg,
                                        false,
                                        0,
                                        badge_bg,
                                        badge_fg,
                                    )
                                } else {
                                    ui.container(
                                        Style::column()
                                            .h(tab_h)
                                            .px(10).py(2)
                                            .justify_between()
                                            .items_center(),
                                    )
                                    .children_with_response(|ui| {
                                        ui.container(Style::row().h(1)).children(|_| {});
                                        ui.row().gap(4).items_center().children(|ui| {
                                            panel_label(ui, ports_label, bar.icons.then_some("plug"), inactive_fg, None);
                                        });
                                        ui.container(Style::row().w_fill().h(1).bg(transparent()))
                                            .children(|_| {});
                                    })
                                };
                                tooltip::workbench_tooltip(
                                    ui,
                                    &ports_resp,
                                    "Ports",
                                    None,
                                    Side::Top,
                                    keymap,
                                    when_ctx,
                                );
                                if is_modern && visible_tab_count < cached_rects.len() {
                                    let nr = ports_resp.rect();
                                    if nr.w > 0.0 && nr != cached_rects[visible_tab_count] {
                                        cached_rects[visible_tab_count] = nr;
                                        rects_dirty = true;
                                    }
                                }
                            }

                            // Trailing rail carrying bottom 1px border.
                            if is_modern {
                                ui.container(Style::row().w_fill().h(tab_h).bg(rail_bg))
                                    .children(|ui| {
                                        ui.container(
                                            Style::row()
                                                .absolute()
                                                .left(0.0)
                                                .right(0.0)
                                                .bottom(0.0)
                                                .h(1.0)
                                                .bg(card_border),
                                        );
                                    });
                            }
                        });

                    if is_modern && rects_dirty {
                        ui.local_mut(rect_cache_key, || cached_rects, |arr| *arr = cached_rects);
                    }

                    ui.container(
                        Style::row()
                            .h(if is_modern { tab_h } else { hdr_inner_h })
                            .pt(if is_modern { 0 } else { 1 })
                            .gap(4)
                            .items_center()
                            .bg(if is_modern { rail_bg } else { transparent() }),
                    )
                    .children(|ui| {
                        if is_modern {
                            ui.container(
                                Style::row()
                                    .absolute()
                                    .left(0.0)
                                    .right(0.0)
                                    .bottom(0.0)
                                    .h(1.0)
                                    .bg(card_border),
                            );
                        }
                        if active_panel_id == ViewContainerId::Terminal
                            && show_terminal_title
                            && let Some(session) = self.terminals.get(self.active_terminal_idx)
                        {
                            let title = crate::terminal_panel::cached_tab_title(ui, session, &self.terminal_settings);
                            let (_, title_resp) = ui
                                .container(Style::row().h(22).max_w(160).gap(4).pr(3).items_center().rounded(4).overflow_hidden())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "terminal", ">_", 16.0, panel_action_fg);
                                    ui.text(title.as_ref()).font(font_kinds.system).text_size(11).truncate()
                                        .text_color(to_cpui_color(active_theme.colors.panel_title_active_fg));
                                });
                            tooltip::workbench_tooltip_owned(ui, &title_resp,
                                if session.sequence_title().is_empty() { session.process_title() } else { session.sequence_title() },
                                None, Side::Bottom, keymap, when_ctx);
                            if title_resp.hovered() { ui.set_cursor(CursorIcon::Pointer); }
                            if crate::vsc_ui::action::button(ui, &title_resp, "terminal.title", true) { term_bar_action = crate::terminal_panel::TerminalPanelAction::SelectSession(self.active_terminal_idx); }
                            if let Some(cmd) = menus::builders::render_terminal_tab_menu(ui, &title_resp, keymap, when_ctx) {
                                term_bar_action = crate::terminal_panel::TerminalPanelAction::for_tab(&cmd, self.active_terminal_idx);
                            }
                        }
                        crate::vsc_ui::tooltip::with_hover_group(crate::vsc_ui::HoverGroup::PanelActions, || {
                            if active_panel_id == ViewContainerId::Terminal {
                                let ta = crate::terminal_panel::render_terminal_toolbar(
                                    ui,
                                    show_terminal_actions,
                                    self.terminal_split.profiles.as_deref().and_then(std::sync::OnceLock::get).map(Vec::as_slice).unwrap_or_default(),
                                    active_theme,
                                    icons,
                                    font_kinds,
                                    keymap,
                                    when_ctx,
                                );
                                if ta != crate::terminal_panel::TerminalPanelAction::None {
                                    term_bar_action = ta;
                                }
                                render_panel_action_divider(ui);
                            } else if idle_output || idle_debug {
                                panel_filter = Some(idle_panel::render_actions(
                                    ui, idle_output.then_some(&mut self.tasks_ui), &mut self.debug,
                                    active_theme, icons, font_kinds,
                                ));
                                render_panel_action_divider(ui);
                            } else if is_problems_panel {
                                crate::problems_panel::render_problems_header_actions(
                                    ui,
                                    &mut self.diagnostics,
                                    active_theme,
                                    icons,
                                    font_kinds,
                                );
                                render_panel_action_divider(ui);
                            }

                            // Global Maximize/Restore Panel Size button (`screen-full` / `screen-normal`).
                            let (max_icon, max_fallback, max_tip) = if panel_maximized {
                                ("screen-normal", "⤡", "Restore Panel Size")
                            } else {
                                ("screen-full", "⤢", "Maximize Panel Size")
                            };
                            // part.css: each Classic action owns its 4px trailing margin.
                            ui.row().gap(if is_modern { 4 } else { 0 }).children(|ui| {
                                let margin = if is_modern { 0 } else { 4 };
                                let global_button = Style::row().w(22 + margin).pr(margin).h(22).rounded(4).center();
                                let (_, max_resp) = ui
                                    .container(global_button)
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(ui, icons, font_kinds, max_icon, max_fallback, 16.0, panel_action_fg);
                                    });
                                crate::vsc_ui::action::bind(ui, &max_resp, "workbench.action.toggleMaximizedPanel", max_tip);
                                if max_resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if crate::vsc_ui::action::button(ui, &max_resp, "panel.actions", true) {
                                    maximize_clicked = true;
                                }

                                let (_, close_resp) = ui
                                    .container(global_button)
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(ui, icons, font_kinds, "close", "×", 16.0, panel_action_fg);
                                    });
                                tooltip::workbench_tooltip(
                                    ui,
                                    &close_resp,
                                    "Hide Panel",
                                    Some(CommandId::TOGGLE_PANEL),
                                    Side::Bottom,
                                    keymap,
                                    when_ctx,
                                );
                                crate::vsc_ui::action::context(ui, &close_resp, "workbench.action.closePanel");
                                if close_resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if crate::vsc_ui::action::button(ui, &close_resp, "panel.actions", true) {
                                    close_clicked = true;
                                }
                            });
                        });
                    });
                });
            if !tab_secondary_clicked {
                let ca = menus::builders::render_chrome_visibility_menu(
                    ui,
                    &panel_hdr_resp,
                    true,
                    nls.as_ref(),
                );
                if ca != menus::ChromeContextAction::None {
                    chrome_action = ca;
                }
            }
        });

        // viewPaneContainer.ts:646-650 reserves a bottom gap inside the card border
        // (paneCompositePart.ts:760-765). Its outer margin is independent of panel spacing.
        let mut body = Style::column().fill().bg(bg);
        if shell_metrics.is_floating_cards() && (is_problems_panel || idle_debug) {
            let margin = if self.panel_location == crate::PanelLocation::Top {
                0.0
            } else { crate::shell_metrics::DEFAULT_CARD_SPACING };
            body = body.pb(margin + 2.0 * crate::vsc_ui::STROKE_THICKNESS);
        }
        let body = if is_modern && is_problems_panel {
            body.pl(shell_metrics.spacing + 1.0).pr(1)
        } else {
            body
        };
        if idle_debug {
            ui.container(body).children(|ui| {
                if let Some(filter) = panel_filter {
                    idle_panel::render_prompt(ui, &mut self.debug, active_theme, icons, font_kinds, &filter);
                }
            });
        } else if idle_output {
            let (_, output) = ui.container(body).children_with_response(|_| {});
            if super::surfaces::output(ui, &output, &mut self.tasks_ui) {
                self.execute_command(CommandId::SHOW_COMMANDS);
            }
        } else {
            ui.container(body).children(|ui| {
                if is_modern && is_problems_panel {
                    // The floating frame sits outside the Problems focus border.
                    ui.container(Style::row().absolute().left(shell_metrics.spacing).top(0).bottom(0)
                        .w(crate::vsc_ui::STROKE_THICKNESS).bg(card_border));
                }
                self.render_view_container_body(ui, &active_panel_id, ViewSlot::Panel);
            });
        }

        if let Some(tab) = toggle_badge {
            self.view_containers.panel_bar.badge_hidden[tab as usize] = !bar.badge_hidden[tab as usize];
        }
        if open_keybindings {
            self.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
        }
        if maximize_clicked {
            self.terminal_panel_maximized = !self.terminal_panel_maximized;
        }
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
                if pt == PanelTab::DebugConsole {
                    self.debug.focus_console_pending = true;
                }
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

enum PanelTitleMenuAction {
    None,
    ConfigureKeybinding,
    Relocate(ViewRelocationAction),
    Chrome(menus::ChromeContextAction),
    ToggleBadge,
}

fn render_panel_title_context_menu(
    ui: &mut Ui<'_>,
    resp: &cpui::Response,
    id: &ViewContainerId,
    nls: &rscode_workspace::nls::NlsCatalog,
    badge_hidden: bool,
    can_hide: bool,
) -> PanelTitleMenuAction {
    let mut routes: Vec<(usize, PanelTitleMenuAction)> = Vec::new();
    let chosen = crate::vsc_ui::floating_menu::composite_item_menu(ui, resp, |menu| {
        routes.push((menu.item("Configure Keybinding").id(), PanelTitleMenuAction::ConfigureKeybinding));
        if let Some(tab) = id.to_panel_tab() {
            let hide = menu.item(format!("Hide '{}'", id.localized_title(nls))).disabled(!can_hide);
            routes.push((hide.id(), PanelTitleMenuAction::Chrome(menus::ChromeContextAction::TogglePanelPin(tab))));
            let label = if badge_hidden { "Show Badge" } else { "Hide Badge" };
            routes.push((menu.item(label).id(), PanelTitleMenuAction::ToggleBadge));
        }
        menu.separator();
        menu.submenu("Move To", |sub| {
            for (target, label) in [
                (ViewSlot::PrimarySideBar, "Primary Side Bar"),
                (ViewSlot::SecondarySideBar, "Secondary Side Bar"),
                (ViewSlot::Panel, "Panel"),
            ] {
                let id = sub.item(label).disabled(target == ViewSlot::Panel).id();
                routes.push((id, PanelTitleMenuAction::Relocate(ViewRelocationAction::MoveTo(target))));
            }
            sub.separator();
            routes.push((
                sub.item("Reset View Locations").id(),
                PanelTitleMenuAction::Relocate(ViewRelocationAction::ResetLocations),
            ));
        });
        menu.separator();
        let mut common = Vec::new();
        menus::builders::panel_header_menu(menu, nls, &mut common);
        routes.extend(common.into_iter().map(|(id, action)| (id, PanelTitleMenuAction::Chrome(action))));
    });
    chosen
        .and_then(|id| routes.into_iter().find(|(rid, _)| *rid == id).map(|(_, a)| a))
        .unwrap_or(PanelTitleMenuAction::None)
}
