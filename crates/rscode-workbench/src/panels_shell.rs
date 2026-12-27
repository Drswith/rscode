//! Primary Side Bar and Bottom Panel shell containers extracted from `lib.rs`
//! (`ADR-0005` Decision B, `DRS-323`).

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::menus;
use crate::tooltip;
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot, render_view_relocation_menu,
};
use crate::vsc_ui::{
    PANEL_HEADER_CLASSIC_HEIGHT, PANEL_HEADER_MODERN_HEIGHT,
    PANEL_TAB_CLASSIC_HEIGHT, PANEL_TAB_MODERN_HEIGHT,
};
use crate::{PanelTab, ShellMetrics, WorkbenchApp, render_codicon, to_cpui_color, transparent};

#[path = "panel_tab_bar.rs"]
mod panel_tab_bar;

use panel_tab_bar::{
    render_modern_connected_panel_tab, render_panel_action_divider,
    render_panel_tab_divider, render_problem_count_badge,
};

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
        let nls = self.nls_catalog.as_ref();
        let header = if nls.is_empty() {
            self.shell_metrics
                .header_label(active_id.title_upper(), active_id.title())
        } else {
            active_id.localized_title(nls)
        };
        let is_explorer = active_id == ViewContainerId::Explorer;
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let font_kinds = self.font_kinds;
        let when_ctx = self.when_context();
        let mut header_reloc = ViewRelocationAction::None;
        let mut more_btn_resp: Option<cpui::Response> = None;
        let mut scm_more_resp: Option<cpui::Response> = None;
        let mut ext_more_resp: Option<cpui::Response> = None;
        let mut search_hdr_action: Option<&'static str> = None;
        let mut scm_hdr_action: Option<&'static str> = None;
        let mut ext_hdr_action: Option<&'static str> = None;
        let is_search = active_id == ViewContainerId::Search;
        let is_scm = active_id == ViewContainerId::SourceControl;
        let is_debug = active_id == ViewContainerId::RunAndDebug;
        let is_ext = active_id == ViewContainerId::Extensions;
        let header = if is_debug && nls.is_empty() {
            if is_modern {
                "Run and Debug: Run"
            } else {
                "RUN AND DEBUG: RUN"
            }
        } else {
            header
        };
        let search_has_query = !self.search_view.query.is_empty();
        let search_has_results = self.search_view.results.total_files() > 0;
        let search_view_as_tree = self.search_view.view_as_tree;
        let is_dark = self.is_dark_theme;
        let side_bar_fg = to_cpui_color(self.colors.side_bar_fg);
        let side_bar_location = self.side_bar_location;
        let view_drag = &mut self.view_drag;
        let last_layout = &self.last_layout;
        let icons = if is_dark { &self.icon_theme_dark } else { &self.icon_theme_light };
        let keymap = &self.keymap;
        let explorer_panes = &mut self.explorer_panes;

        let border_on_left = !is_modern
            && matches!(side_bar_location, crate::layout::SideBarLocation::Right);
        ui.container(Style::row().w_fill().h(if is_modern { 32 } else { 35 }).bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            let (_, hdr_resp) = ui
                .container(
                    Style::row()
                        .fill()
                        .pl(if is_modern { 12 } else { 20 })
                        .pr(if is_modern { 4 } else { 12 })
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                    let hdr = ui.text(header).text_size(if is_modern { 12 } else { 11 });
                    if is_modern {
                        hdr.font_medium().text_color(side_bar_fg);
                    } else {
                        // Classic `sideBarTitle.foreground` (`#CCCCCC` in `dark_modern.json`).
                        hdr.font_semibold().text_color(side_bar_fg);
                    }
                    let classic_more_fg = cpui::Color::hex(0xACACAC);
                    if is_explorer {
                        let more_fg = if is_modern { muted.alpha(0.83) } else { classic_more_fg };
                        let (_, resp) = ui
                            .container(Style::row().size(22, 22).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 14.0, more_fg);
                            });
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        tooltip::workbench_tooltip(
                            ui,
                            &resp,
                            "Views and More Actions...",
                            None,
                            Side::Bottom,
                            keymap,
                            when_ctx,
                        );
                        more_btn_resp = Some(resp);
                    } else if is_search {
                        let tree_icon = if search_view_as_tree { "list-flat" } else { "list-tree" };
                        let tree_tip = if search_view_as_tree { "View as List" } else { "View as Tree" };
                        ui.row().gap(4).items_center().children(|ui| {
                            for (icon, fallback, tip, enabled) in [
                                ("refresh", "↻", "Refresh", search_has_query),
                                ("clear-all", "✕", "Clear Search Results", search_has_query || search_has_results),
                                ("new-file", "▤", "Open New Search Editor", true),
                                (tree_icon, "☰", tree_tip, search_has_results),
                                ("collapse-all", "⊟", "Collapse All", search_has_results),
                            ] {
                                let base_fg = if is_modern { muted } else { side_bar_fg };
                                let tint = if enabled { base_fg } else { base_fg.alpha(0.35) };
                                let (_, r) = ui
                                    .container(Style::row().size(22, 22).rounded(4).center())
                                    .hover(|s| if enabled { s.bg(hover_bg) } else { s })
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, icon, fallback, 13.0, tint,
                                        );
                                    });
                                if enabled && r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                tooltip::workbench_tooltip(
                                    ui, &r, tip, None, Side::Bottom, keymap, when_ctx,
                                );
                                if enabled && r.clicked() {
                                    search_hdr_action = Some(icon);
                                }
                            }
                        });
                    } else if is_scm || is_debug {
                        // Live Electron `08_02` (SCM) & `08_04` (Debug) title bars show `...` only.
                        let more_fg = if is_modern { muted.alpha(0.83) } else { classic_more_fg };
                        ui.row().gap(4).items_center().children(|ui| {
                            let (_, resp) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 14.0, more_fg);
                                });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            tooltip::workbench_tooltip(
                                ui,
                                &resp,
                                "Views and More Actions...",
                                None,
                                Side::Bottom,
                                keymap,
                                when_ctx,
                            );
                            if is_scm {
                                scm_more_resp = Some(resp);
                            }
                        });
                    } else if is_ext {
                        // Live Electron `08_03` title bar shows `refresh` + `...` only.
                        ui.row().gap(4).items_center().children(|ui| {
                            let ref_fg = if is_modern { muted } else { side_bar_fg };
                            let (_, ref_r) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "refresh", "↻", 13.0, ref_fg);
                                });
                            if ref_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            tooltip::workbench_tooltip(
                                ui, &ref_r, "Refresh", None, Side::Bottom, keymap, when_ctx,
                            );
                            if ref_r.clicked() {
                                ext_hdr_action = Some("refresh");
                            }

                            let more_fg = if is_modern { muted.alpha(0.83) } else { classic_more_fg };
                            let (_, resp) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 14.0, more_fg);
                                });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            tooltip::workbench_tooltip(
                                ui,
                                &resp,
                                "Views and More Actions...",
                                None,
                                Side::Bottom,
                                keymap,
                                when_ctx,
                            );
                            ext_more_resp = Some(resp);
                        });
                    }
                });
            if let Some(resp) = &more_btn_resp {
                crate::explorer::render_explorer_header_more_menu(
                    ui,
                    resp,
                    explorer_panes,
                );
            }
            if let Some(resp) = &scm_more_resp {
                let env = crate::menus::MenuWhenEnv::from_when_context(when_ctx);
                let mut routes: Vec<(usize, String)> = Vec::new();
                let mut id_commit = 0_usize;
                let mut id_refresh = 0_usize;
                let mut id_stage_all = 0_usize;
                let mut id_unstage_all = 0_usize;
                let chosen = crate::vsc_ui::vsc_dropdown_menu(ui, resp, |menu| {
                    let groups = crate::menus::loader::global_menu_registry()
                        .eval_menu_grouped_with_env(crate::menus::registry::MenuId::ScmTitle, &env);
                    for (gi, group) in groups.iter().enumerate() {
                        if gi > 0 {
                            menu.separator();
                        }
                        for entry in group {
                            if !entry.command_id.is_empty() {
                                let id = menu.item(entry.title_key.as_str()).id();
                                routes.push((id, entry.command_id.clone()));
                            }
                        }
                    }
                    if !groups.is_empty() {
                        menu.separator();
                    }
                    id_commit = menu.item("Commit").id();
                    id_stage_all = menu.item("Stage All Changes").id();
                    id_unstage_all = menu.item("Unstage All Changes").id();
                    menu.separator();
                    id_refresh = menu.item("Refresh").id();
                });
                if let Some(id) = chosen {
                    if id == id_commit {
                        scm_hdr_action = Some("commit");
                    } else if id == id_stage_all {
                        scm_hdr_action = Some("stage-all");
                    } else if id == id_unstage_all {
                        scm_hdr_action = Some("unstage-all");
                    } else if id == id_refresh {
                        scm_hdr_action = Some("refresh");
                    } else if let Some((_, cmd)) = routes.into_iter().find(|(rid, _)| *rid == id) {
                        if cmd == "workbench.scm.action.collapseAllRepositories" {
                            scm_hdr_action = Some("collapse-repos");
                        } else if cmd == "workbench.scm.action.expandAllRepositories" {
                            scm_hdr_action = Some("expand-repos");
                        }
                    }
                }
            }
            if let Some(resp) = &ext_more_resp {
                let mut id_refresh = 0_usize;
                let mut id_vsix = 0_usize;
                let mut id_installed = 0_usize;
                let mut id_enabled = 0_usize;
                let mut id_disabled = 0_usize;
                let mut id_builtin = 0_usize;
                let chosen = crate::vsc_ui::vsc_dropdown_menu(ui, resp, |menu| {
                    id_refresh = menu.item("Refresh").id();
                    id_vsix = menu.item("Install from VSIX...").id();
                    menu.separator();
                    id_installed = menu.item("Show Installed Extensions").id();
                    id_enabled = menu.item("Show Enabled Extensions").id();
                    id_disabled = menu.item("Show Disabled Extensions").id();
                    id_builtin = menu.item("Show Built-in Extensions").id();
                });
                if let Some(id) = chosen {
                    if id == id_refresh {
                        ext_hdr_action = Some("refresh");
                    } else if id == id_vsix {
                        ext_hdr_action = Some("install-vsix");
                    } else if id == id_installed {
                        ext_hdr_action = Some("@installed");
                    } else if id == id_enabled {
                        ext_hdr_action = Some("@enabled");
                    } else if id == id_disabled {
                        ext_hdr_action = Some("@disabled");
                    } else if id == id_builtin {
                        ext_hdr_action = Some("@builtin");
                    }
                }
            }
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
        if let Some(act) = search_hdr_action {
            match act {
                "clear-all" => {
                    self.search_view.query.clear();
                    self.search_view.replace_text.clear();
                    self.search_view.results.clear();
                }
                "refresh" if !self.search_view.query.is_empty() => {
                    self.start_project_search();
                }
                "list-tree" | "list-flat" => {
                    self.search_view.view_as_tree = !self.search_view.view_as_tree;
                }
                "collapse-all" => {
                    let expanded_paths: Vec<std::path::PathBuf> = self
                        .search_view
                        .results
                        .groups()
                        .iter()
                        .filter(|g| !g.collapsed)
                        .map(|g| g.rel_path.clone())
                        .collect();
                    for p in expanded_paths {
                        self.search_view.results.toggle_file_collapsed(&p);
                    }
                }
                _ => {}
            }
        }
        if let Some(act) = scm_hdr_action {
            match act {
                "toggle-tree" => self.scm_view.view_as_tree = !self.scm_view.view_as_tree,
                "refresh" => self.execute_command(CommandId::GIT_REFRESH),
                "commit" => self.execute_command(CommandId::GIT_COMMIT),
                "stage-all" => self.execute_command(CommandId::GIT_STAGE_ALL),
                "unstage-all" => self.execute_command(CommandId::GIT_UNSTAGE_ALL),
                "collapse-repos" => {
                    for entry in &mut self.scm_view.repo_entries {
                        entry.expanded = false;
                    }
                }
                "expand-repos" => {
                    for entry in &mut self.scm_view.repo_entries {
                        entry.expanded = true;
                    }
                }
                _ => {}
            }
        }
        if let Some(act) = ext_hdr_action {
            match act {
                "refresh" => self.refresh_installed_extensions(),
                "clear" => {
                    self.extensions.search_query.clear();
                    self.trigger_extensions_search("");
                }
                "install-vsix" => {
                    self.open_quick_input(crate::QuickInputMode::InstallVsixPath, String::new());
                }
                filter if filter.starts_with('@') => {
                    self.extensions.search_query = filter.to_owned();
                }
                _ => {}
            }
        }
        let classic_debug_focus = !is_modern
            && is_debug
            && self.debug.launch_configs.is_empty()
            && !self.debug.is_session_active();
        ui.container(Style::row().fill().bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            let body_style = if classic_debug_focus {
                let focus = to_cpui_color(self.colors.focus_border);
                Style::column().fill().border(1.0, focus)
            } else {
                Style::column().fill()
            };
            ui.container(body_style)
                .children(|ui| self.render_view_container_body(ui, &active_id, ViewSlot::PrimarySideBar));
            if !is_modern && !border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });

        self.apply_view_relocation_action(&active_id, header_reloc);
    }

    pub(crate) fn render_panel(&mut self, ui: &mut Ui<'_>) {
        let is_modern = self.shell_metrics.is_modern();
        let bg = to_cpui_color(self.colors.panel_bg);
        let active_fg = if is_modern && self.is_dark_theme {
            // Live Electron `1.151.1` `dark_2026_modern` active panel tab peak (`#EDEDED`, `08_06`).
            cpui::Color::hex(0xEDEDED)
        } else {
            to_cpui_color(self.colors.panel_title_active_fg)
        };
        let panel_hover_fg = to_cpui_color(self.colors.panel_title_active_fg);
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
        let mut clicked_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let mut tab_secondary_clicked = false;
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
        let problems_visibility = self.problems_visibility;
        let diag_counts = self.diagnostics.counts();
        let problems_total = diag_counts.errors + diag_counts.warnings;
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let panel_hover_pill_bg = to_cpui_color(
            self.colors
                .panel_bg
                .opaque()
                .mix(
                    self.colors.panel_title_active_fg.opaque(),
                    if self.is_dark_theme { 0.145 } else { 0.135 },
                )
                .opaque(),
        );
        let is_problems_panel = active_panel_id == ViewContainerId::Problems;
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

        let hdr_total_h = if is_modern {
            PANEL_HEADER_MODERN_HEIGHT + 1.0
        } else {
            PANEL_HEADER_CLASSIC_HEIGHT
        };
        let hdr_inner_h = if is_modern {
            PANEL_HEADER_MODERN_HEIGHT + 1.0
        } else {
            PANEL_HEADER_CLASSIC_HEIGHT - 1.0
        };
        let tab_h = if is_modern {
            PANEL_TAB_MODERN_HEIGHT + 1.0
        } else {
            PANEL_TAB_CLASSIC_HEIGHT - 1.0
        };

        ui.container(Style::column().w_fill().h(hdr_total_h).bg(if is_modern { rail_bg } else { bg })).children(|ui| {
            if !is_modern {
                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
            }
            let (_, panel_hdr_resp) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(hdr_inner_h)
                        .pl(if is_modern { 2 } else { 8 })
                        .pr(if is_modern { 5 } else { 8 })
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                    // Visible tab list index lookup so adjacent inactive tabs get `1px` `|` dividers
                    // and the active Modern tab gets bottom-open concave shoulders (`ADR-0009` Decision C).
                    let active_vis_pos = panel_ids
                        .iter()
                        .filter(|id| **id != ViewContainerId::Problems || problems_visibility)
                        .position(|id| *id == active_panel_id);
                    let visible_tab_count = panel_ids
                        .iter()
                        .filter(|id| **id != ViewContainerId::Problems || problems_visibility)
                        .count();

                    ui.row()
                        .h_fill()
                        .fill()
                        .gap(if is_modern { 0 } else { 14 })
                        .items_center()
                        .overflow_hidden()
                        .children(|ui| {
                            let mut vis_idx = 0usize;
                            for (idx, id) in panel_ids.iter().enumerate() {
                                if *id == ViewContainerId::Problems && !problems_visibility {
                                    continue;
                                }
                                let my_vis = vis_idx;
                                vis_idx += 1;
                                let label = if nls.is_empty() {
                                    shell_metrics.header_label(id.title_upper(), id.title())
                                } else {
                                    id.localized_title(nls.as_ref())
                                };
                                let active = *id == active_panel_id;
                                let prev_is_active = active_vis_pos.is_some_and(|a| my_vis > 0 && a + 1 == my_vis);
                                let next_is_active = active_vis_pos.is_some_and(|a| a == my_vis + 1);
                                let show_badge = *id == ViewContainerId::Problems && problems_total > 0;
                                let tab_key = 0x7a00_0000_u64 + idx as u64;
                                let (_, resp) = if is_modern {
                                    render_modern_connected_panel_tab(
                                        ui,
                                        tab_key,
                                        label,
                                        active,
                                        my_vis == 0,
                                        prev_is_active,
                                        next_is_active,
                                        tab_h,
                                        bg,
                                        rail_bg,
                                        card_border,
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
                                    let (u, resp) = ui.container(Style::column().h(tab_h).px(10).justify_between().items_center())
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().h(1)).children(|_| {});
                                            ui.row().gap(4).items_center().children(|ui| {
                                                ui.text(label)
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(if active || tab_hov { active_fg } else { inactive_fg });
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
                                if resp.clicked() {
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
                                    id.title(),
                                    keymap,
                                    when_ctx,
                                );
                                match pt_act {
                                    PanelTitleMenuAction::None => {}
                                    PanelTitleMenuAction::ConfigureKeybinding => open_keybindings = true,
                                    PanelTitleMenuAction::Relocate(reloc) => pending_reloc = Some((idx, reloc)),
                                    PanelTitleMenuAction::SelectTab(tab) => {
                                        chrome_action = menus::ChromeContextAction::SelectPanelTab(tab);
                                    }
                                    PanelTitleMenuAction::HidePanel => {
                                        close_clicked = true;
                                    }
                                }

                                // Crisp 1px x 12px `|` vertical divider centered between adjacent inactive Modern panel tabs.
                                if is_modern && !active && !next_is_active {
                                    render_panel_tab_divider(ui, tab_h, rail_bg, card_border, tab_divider);
                                }
                            }

                            // Built-in VS Code `Ports` tab (`07_01`, `08_06`, `ADR-0012`) rendered after
                            // Terminal so tab bar geometry, dividers, and concave shoulders match live Electron.
                            let ports_label = if nls.is_empty() {
                                shell_metrics.header_label("PORTS", "Ports")
                            } else {
                                "Ports"
                            };
                            let ports_prev_active =
                                active_vis_pos.is_some_and(|a| a + 1 == visible_tab_count);
                            let (_, ports_resp) = if is_modern {
                                render_modern_connected_panel_tab(
                                    ui,
                                    0x7a00_00ff_u64,
                                    ports_label,
                                    false,
                                    visible_tab_count == 0,
                                    ports_prev_active,
                                    false,
                                    tab_h,
                                    bg,
                                    rail_bg,
                                    card_border,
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
                                        .px(10)
                                        .justify_between()
                                        .items_center(),
                                )
                                .children_with_response(|ui| {
                                    ui.container(Style::row().h(1)).children(|_| {});
                                    ui.row().gap(4).items_center().children(|ui| {
                                        ui.text(ports_label)
                                            .text_size(11)
                                            .font_semibold()
                                            .text_color(inactive_fg);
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
                            .h(if is_modern { tab_h } else { hdr_inner_h })
                            .pt(0.0)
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
                        if active_panel_id == ViewContainerId::Terminal {
                            // terminalView.ts shows the session title inline when the tabs tree is hidden.
                            if let [session] = self.terminals.as_slice() {
                                ui.container(Style::row().h(22).max_w(160).gap(4).items_center())
                                    .children(|ui| {
                                        render_codicon(ui, icons, font_kinds, "terminal", ">_", 16.0, inactive_fg);
                                        ui.text(&session.title).text_size(12).truncate()
                                            .text_color(to_cpui_color(active_theme.colors.panel_title_active_fg));
                                    });
                            }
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
                            render_panel_action_divider(ui, tab_divider);
                        } else if is_problems_panel {
                            crate::problems_panel::render_problems_header_actions(
                                ui,
                                &mut self.diagnostics,
                                active_theme,
                                icons,
                                font_kinds,
                            );
                            render_panel_action_divider(ui, tab_divider);
                        }

                        // Global Maximize/Restore Panel Size button (`screen-full` / `screen-normal`).
                        let (max_icon, max_fallback, max_tip) = if panel_maximized {
                            ("screen-normal", "⤡", "Restore Panel Size")
                        } else {
                            ("screen-full", "⤢", "Maximize Panel Size")
                        };
                        let (_, max_resp) = ui
                            .container(Style::row().size(22, 22).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, max_icon, max_fallback, 16.0, panel_action_fg);
                            });
                        tooltip::workbench_tooltip(ui, &max_resp, max_tip, None, Side::Top, keymap, when_ctx);
                        if max_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if max_resp.clicked() {
                            maximize_clicked = true;
                        }

                        let (_, close_resp) = ui
                            .container(Style::row().size(22, 22).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "close", "×", 16.0, panel_action_fg);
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
            if !tab_secondary_clicked {
                let ca = menus::builders::render_chrome_visibility_menu(
                    ui,
                    &panel_hdr_resp,
                    sb_vis,
                    panel_vis,
                    status_vis,
                    panel_tab,
                    nls.as_ref(),
                );
                if ca != menus::ChromeContextAction::None {
                    chrome_action = ca;
                }
            }
        });

        let body = Style::column().fill().bg(bg);
        let body = if is_modern && is_problems_panel {
            body.pl(shell_metrics.spacing + 1.0).pr(1)
        } else {
            body
        };
        ui.container(body)
            .children(|ui| self.render_view_container_body(ui, &active_panel_id, ViewSlot::Panel));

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
    SelectTab(PanelTab),
    HidePanel,
}

fn render_panel_title_context_menu(
    ui: &mut Ui<'_>,
    resp: &cpui::Response,
    tab_label: &str,
    keymap: &rscode_workspace::KeychordMachine,
    ctx: rscode_workspace::WhenContext,
) -> PanelTitleMenuAction {
    let mut routes: Vec<(usize, PanelTitleMenuAction)> = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu(ui, resp, |menu| {
        routes.push((menu.item("Configure Keybinding").id(), PanelTitleMenuAction::ConfigureKeybinding));
        let mut hide_buf = [0u8; 64];
        let hide_label = fmt_hide_panel_tab(tab_label, &mut hide_buf);
        routes.push((menu.item(hide_label).id(), PanelTitleMenuAction::None));
        routes.push((menu.item("Hide Badge").id(), PanelTitleMenuAction::None));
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
        for (tab, label) in [
            (PanelTab::Problems, "Problems"),
            (PanelTab::Output, "Output"),
            (PanelTab::DebugConsole, "Debug Console"),
            (PanelTab::Terminal, "Terminal"),
        ] {
            routes.push((menu.item(label).checked(true).id(), PanelTitleMenuAction::SelectTab(tab)));
        }
        routes.push((menu.item("Ports").checked(true).id(), PanelTitleMenuAction::None));
        menu.separator();
        menu.submenu("Panel Position", |sub| {
            for label in ["Top", "Bottom", "Left", "Right"] {
                let _ = sub.item(label).checked(label == "Bottom");
            }
        });
        menu.submenu("Align Panel", |sub| {
            for label in ["Left", "Right", "Center", "Justify"] {
                let _ = sub.item(label).checked(label == "Center");
            }
        });
        let _ = menu.item("Show Icons");
        let id = menus::vsc_menu_item_for_cmd(menu, "Hide Panel", Some(CommandId::TOGGLE_PANEL), keymap, ctx, true);
        routes.push((id, PanelTitleMenuAction::HidePanel));
    });
    chosen
        .and_then(|id| routes.into_iter().find(|(rid, _)| *rid == id).map(|(_, a)| a))
        .unwrap_or(PanelTitleMenuAction::None)
}

fn fmt_hide_panel_tab<'a>(label: &str, buf: &'a mut [u8; 64]) -> &'a str {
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
