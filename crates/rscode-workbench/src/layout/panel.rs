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
    render_problem_count_badge, panel_label, panel_slot_width,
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
        let card_border = to_cpui_color(self.active_theme().workbench_card_border());
        let tab_divider = to_cpui_color(self.colors.tab_divider);

        let when_ctx = self.when_context();
        let Some(active_panel_id) = self.view_containers.active_view(ViewSlot::Panel).cloned() else {
            return self.empty_view_slot(ui);
        };
        if active_panel_id == ViewContainerId::Terminal {
            self.discover_terminal_profiles();
        }
        // terminalMenus.ts evaluates the title and the split/kill actions independently.
        let single = self.terminal_split.groups.len() <= 1;
        let panel_terminal = self.panel_terminal_idx();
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
        let mut refresh_timeline = false;
        let visible = |id: &ViewContainerId| {
            (*id != ViewContainerId::Problems || self.problems_visibility)
                && (*id == active_panel_id || id.to_panel_tab().is_none_or(|t| !bar.unpinned[t as usize]))
        };
        let diag_counts = self.diagnostics.counts();
        let problems_total = diag_counts.errors + diag_counts.warnings;
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let panel_hover_pill_bg = to_cpui_color(self.colors.modern_tab_hover_bg);
        let solo = !self.view_containers.has_children(&active_panel_id);
        let idle_output = solo && active_panel_id == ViewContainerId::Output && idle_panel::idle_tasks(&self.tasks_ui);
        let idle_debug = solo && active_panel_id == ViewContainerId::DebugConsole && idle_panel::idle_console(&self.debug);
        let is_problems_panel = solo && active_panel_id == ViewContainerId::Problems;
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
            PANEL_TAB_MODERN_HEIGHT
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
                        .pl(if is_modern { crate::vsc_ui::STROKE_THICKNESS } else { 8.0 })
                        .pr(if is_modern { 4 + 1 } else { 8 })
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                    let candidates = self.view_containers.panel_entries()
                        .filter(|item| item.is_none_or(|(_, id)| visible(id)));
                    let label_for = |idx: usize| {
                        let id = &panel_ids[idx];
                        if nls.is_empty() {
                            shell_metrics.header_label(id.title_upper(), id.title())
                        } else {
                            id.localized_title(nls.as_ref())
                        }
                    };
                    let badge = |id: &ViewContainerId| {
                        if *id == ViewContainerId::Problems && !bar.badge_hidden[PanelTab::Problems as usize] {
                            problems_total
                        } else { 0 }
                    };
                    let ports_label = if nls.is_empty() {
                        shell_metrics.header_label("PORTS", "Ports")
                    } else { "Ports" };
                    ui.row()
                        .h_fill()
                        .fill()
                        .pt(if is_modern { crate::vsc_ui::STROKE_THICKNESS } else { 0.0 })
                        .gap(if is_modern { 0 } else { 4 })
                        .items_center()
                        .overflow_hidden()
                        .children(|ui| {
                            // paneCompositePart.ts:770–803. The toolbar and CSS insets have
                            // already consumed their width. Account for the remaining padding.
                            let padding = if is_modern { 1. + 5. } else { 8. + 8. };
                            let available = (ui.available_width() + padding - 16. - 8.).max(50.);
                            let active = candidates.clone().position(|item| item.is_some_and(|(_, id)| *id == active_panel_id));
                            let widths = candidates.clone()
                                .map(|item| item.map_or((ports_label, 0), |(idx, id)| (label_for(idx), badge(id))))
                                .map(|(label, count)| panel_slot_width(ui, is_modern, bar.icons, label, count));
                            // panelPart.ts:152 reserves 44px even for the narrower overflow icon.
                            let slots = crate::vsc_ui::tabs::fitting_tabs(widths, active, available, 44.);
                            let active_vis_pos = active.and_then(|i| slots.position(i));
                            let total = candidates.clone().count();
                            let overflow = (0..total).any(|i| slots.position(i).is_none());
                            let mut carry = 0.0;
                            let mut prev_is_hovered = false;
                            for (pos, entry) in candidates.clone().enumerate() {
                                let Some(my_vis) = slots.position(pos) else { continue; };
                                let prev_is_active = active_vis_pos.is_some_and(|a| my_vis > 0 && a + 1 == my_vis);
                                let next_is_active = active_vis_pos.is_some_and(|a| a == my_vis + 1);
                                let Some((idx, id)) = entry else {
                                    let ports_key = 0x7a00_00ff_u64;
                                    let ports_hovered = crate::vsc_ui::hit::ink_hover(ui, ports_key, None);
                                    let ports_left_divider = my_vis > 0
                                        && !prev_is_active
                                        && !ports_hovered
                                        && !prev_is_hovered;
                                    let ports_resp = if is_modern {
                                        render_modern_connected_panel_tab(
                                            ui,
                                            ports_key,
                                            ports_hovered,
                                            &mut carry,
                                            ports_label,
                                            bar.icons.then_some("plug"),
                                            false,
                                            prev_is_active,
                                            next_is_active,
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
                                        ).1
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
                                        }).1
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
                                    crate::vsc_ui::hit::record_ink(ui, ports_key, &ports_resp);
                                    if ports_resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    prev_is_hovered = ports_hovered;
                                    continue;
                                };
                                let label = label_for(idx);
                                let icon = bar.icons.then(|| id.codicon());
                                let active = *id == active_panel_id;
                                let tab_key = 0x7a00_0000_u64 + idx as u64;
                                let tab_hovered = crate::vsc_ui::hit::ink_hover(ui, tab_key, None);
                                let show_left_divider = my_vis > 0
                                    && !active
                                    && !prev_is_active
                                    && !tab_hovered
                                    && !prev_is_hovered;
                                let show_badge = badge(id) > 0;
                                let (item, resp) = if is_modern {
                                    render_modern_connected_panel_tab(
                                        ui,
                                        tab_key,
                                        tab_hovered,
                                        &mut carry,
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
                                    let (_, resp) = ui.container(Style::column().h(tab_h).px(10).py(2).justify_between().items_center())
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().h(1)).children(|_| {});
                                            ui.row().gap(4).items_center().children(|ui| {
                                                let fg = if active || tab_hovered { active_fg } else { inactive_fg };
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
                                    (resp.rect(), resp)
                                };
                                prev_is_hovered = tab_hovered;
                                crate::vsc_ui::hit::record_ink(ui, tab_key, &resp);
                                let tip_label = if nls.is_empty() {
                                    id.tooltip_label()
                                } else {
                                    id.localized_title(nls.as_ref())
                                };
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
                                    item,
                                    id,
                                    nls.as_ref(),
                                    id.to_panel_tab().is_some_and(|t| bar.badge_hidden[t as usize]),
                                    self.view_containers.panel_entries().flatten().filter_map(|(_, v)| v.to_panel_tab())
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

                            if overflow {
                                // The icon owns its entire slot, including both fractional edges.
                                let (_, more) = ui.key("panel-overflow", |ui| {
                                    ui.container(Style::row().w(28. + carry.ceil()).h(tab_h).center())
                                        .hover(|s| s.bg(panel_hover_pill_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 16., inactive_fg);
                                        })
                                });
                                if more.hovered() { ui.set_cursor(CursorIcon::Pointer); }
                                tab_secondary_clicked |= more.secondary_clicked();
                                tooltip::workbench_tooltip(ui, &more, "Additional Views", None, Side::Top, keymap, when_ctx);
                                crate::vsc_ui::action::button(ui, &more, "panel.tabs", true);
                                let hidden = candidates.clone().enumerate().filter(|(pos, _)| slots.position(*pos).is_none());
                                let choice = crate::vsc_ui::vsc_dropdown_menu(ui, &more, |menu| {
                                    for (_, entry) in hidden.clone() {
                                        let Some((_, id)) = entry else {
                                            menu.item("Ports").disabled(true);
                                            continue;
                                        };
                                        let label = id.localized_title(nls.as_ref());
                                        let count = badge(id);
                                        let row = if count == 0 { menu.item(label) } else { menu.item(format!("{label} ({count})")) };
                                        row.checked(*id == active_panel_id);
                                    }
                                });
                                if let Some((_, Some((idx, _)))) = choice.and_then(|n| hidden.clone().nth(n)) {
                                    clicked_idx = Some(idx);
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

                    ui.container(
                        Style::row()
                            .h(hdr_inner_h)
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
                            && let Some(index) = panel_terminal
                            && let Some(session) = self.terminals.get(index)
                        {
                            let title = crate::terminal_panel::cached_tab_title(ui, session, &self.terminal_settings);
                            // actionbar.css:48 and terminal.css:504 share the padded label for all pointer events.
                            let (_, title_resp) = ui
                                .container(Style::row().h(25).max_w(160).gap(4).px(3).items_center().rounded(4).overflow_hidden())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    let glyph = self.terminal_split.terminal_icon(session.id).unwrap_or("terminal");
                                    let ink = self.terminal_split.terminal_color(session.id)
                                        .and_then(|i| active_theme.colors.terminal_ansi.get(i))
                                        .map_or(panel_action_fg, |&c| to_cpui_color(c));
                                    render_codicon(ui, icons, font_kinds, glyph, ">_", 16.0, ink);
                                    ui.text(title.as_ref()).font(font_kinds.system).text_size(11).truncate()
                                        .text_color(to_cpui_color(active_theme.colors.panel_title_active_fg));
                                });
                            tooltip::workbench_tooltip_owned(ui, &title_resp,
                                if session.sequence_title().is_empty() { session.process_title() } else { session.sequence_title() },
                                None, Side::Bottom, keymap, when_ctx);
                            if title_resp.hovered() { ui.set_cursor(CursorIcon::Pointer); }
                            if let Some(cmd) = menus::builders::render_terminal_tab_menu(ui, &title_resp, keymap, when_ctx) {
                                term_bar_action = crate::terminal_panel::TerminalPanelAction::for_tab(&cmd, index);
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
                            } else if solo && active_panel_id == ViewContainerId::Outline {
                                crate::outline_view::render_outline_toolbar(
                                    ui, &mut self.outline_state, &self.colors, icons, font_kinds, keymap, when_ctx,
                                );
                            } else if solo && active_panel_id == ViewContainerId::Timeline {
                                refresh_timeline = crate::timeline_view::render_timeline_toolbar(ui, &self.colors, icons, font_kinds);
                            } else if idle_output || idle_debug {
                                panel_filter = Some(idle_panel::render_actions(
                                    ui, idle_output.then_some(&mut self.tasks_ui), &mut self.debug,
                                    active_theme, icons, font_kinds,
                                ));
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
            // outputView.ts:260–264 reserves a non-text decoration gutter outside the editor menu.
            let output = ui.container(body.pl(20)).children(|ui| {
                ui.container(Style::column().fill()).children_with_response(|_| {}).1
            });
            if super::surfaces::output(ui, &output, &mut self.tasks_ui, Some(&self.keymap)) {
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

        if refresh_timeline {
            self.refresh_timeline_history();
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
            // Activating a tab leaves F6 navigation even though its widget ID stays stable.
            crate::vsc_ui::action::blur();
            self.view_containers.set_active(&id);
            if let Some(pt) = id.to_panel_tab() {
                self.panel_tab = pt;
                self.terminal_focused = pt == PanelTab::Terminal;
                if pt == PanelTab::DebugConsole {
                    self.debug.focus_console_pending = true;
                }
                if pt == PanelTab::Terminal {
                    self.ensure_terminal_for_panel();
                    self.focus_panel_terminal();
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
    item: cpui::Rect,
    id: &ViewContainerId,
    nls: &rscode_workspace::nls::NlsCatalog,
    badge_hidden: bool,
    can_hide: bool,
) -> PanelTitleMenuAction {
    let mut routes: Vec<(usize, PanelTitleMenuAction)> = Vec::new();
    let chosen = crate::vsc_ui::floating_menu::composite_item_menu(ui, resp, item, |menu| {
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
