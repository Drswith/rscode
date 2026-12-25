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

const PANEL_SHOULDER_RADIUS: f32 = 6.0;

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
        let is_ext = active_id == ViewContainerId::Extensions;
        let search_has_query = !self.search_view.query.is_empty();
        let search_has_results = self.search_view.results.total_files() > 0;
        let search_view_as_tree = self.search_view.view_as_tree;
        let scm_view_as_tree = self.scm_view.view_as_tree;
        let ext_has_query = !self.extensions.search_query.is_empty();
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
        ui.container(Style::row().w_fill().h(35).bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            let (_, hdr_resp) = ui
                .container(Style::row().fill().px(12).items_center().justify_between())
                .children_with_response(|ui| {
                    let hdr = ui.text(header).text_size(if is_modern { 12 } else { 11 });
                    if is_modern {
                        hdr.font_medium().text_color(side_bar_fg);
                    } else {
                        hdr.font_semibold().text_color(muted);
                    }
                    if is_explorer {
                        let (_, resp) = ui
                            .container(Style::row().size(22, 22).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 14.0, muted);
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
                        ui.row().gap(2).items_center().children(|ui| {
                            for (icon, fallback, tip, enabled) in [
                                ("refresh", "↻", "Refresh", search_has_query),
                                ("clear-all", "✕", "Clear Search Results", search_has_query || search_has_results),
                                ("new-file", "▤", "Open New Search Editor", true),
                                (tree_icon, "☰", tree_tip, search_has_results),
                                ("collapse-all", "⊟", "Collapse All", search_has_results),
                            ] {
                                let tint = if enabled { muted } else { muted.alpha(0.35) };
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
                    } else if is_scm {
                        let tree_icon = if scm_view_as_tree { "list-flat" } else { "list-tree" };
                        let tree_tip = if scm_view_as_tree { "View as List" } else { "View as Tree" };
                        ui.row().gap(2).items_center().children(|ui| {
                            let (_, tree_r) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, tree_icon, "☰", 13.0, muted);
                                });
                            if tree_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            tooltip::workbench_tooltip(
                                ui, &tree_r, tree_tip, None, Side::Bottom, keymap, when_ctx,
                            );
                            if tree_r.clicked() {
                                scm_hdr_action = Some("toggle-tree");
                            }

                            let (_, ref_r) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "refresh", "↻", 13.0, muted);
                                });
                            if ref_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            tooltip::workbench_tooltip(
                                ui,
                                &ref_r,
                                "Refresh",
                                Some(CommandId::GIT_REFRESH),
                                Side::Bottom,
                                keymap,
                                when_ctx,
                            );
                            if ref_r.clicked() {
                                scm_hdr_action = Some("refresh");
                            }

                            let (_, resp) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 14.0, muted);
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
                            scm_more_resp = Some(resp);
                        });
                    } else if is_ext {
                        ui.row().gap(2).items_center().children(|ui| {
                            let (_, ref_r) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "refresh", "↻", 13.0, muted);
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

                            let clr_tint = if ext_has_query { muted } else { muted.alpha(0.35) };
                            let (_, clr_r) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| if ext_has_query { s.bg(hover_bg) } else { s })
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "clear-all", "✕", 13.0, clr_tint);
                                });
                            if ext_has_query && clr_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            tooltip::workbench_tooltip(
                                ui,
                                &clr_r,
                                "Clear Extensions Search Results",
                                None,
                                Side::Bottom,
                                keymap,
                                when_ctx,
                            );
                            if ext_has_query && clr_r.clicked() {
                                ext_hdr_action = Some("clear");
                            }

                            let (_, resp) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "ellipsis", "⋯", 14.0, muted);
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
        let badge_bg = to_cpui_color(self.colors.badge_bg);
        let badge_fg = to_cpui_color(self.colors.badge_fg);
        let rail_bg = to_cpui_color(self.colors.connected_tabs_bg);
        let card_border = to_cpui_color(self.colors.card_border);
        let tab_divider = to_cpui_color(self.colors.tab_divider);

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
            PANEL_HEADER_MODERN_HEIGHT
        } else {
            PANEL_HEADER_CLASSIC_HEIGHT
        };
        let hdr_inner_h = if is_modern {
            PANEL_HEADER_MODERN_HEIGHT
        } else {
            PANEL_HEADER_CLASSIC_HEIGHT - 1.0
        };
        let tab_h = if is_modern {
            PANEL_TAB_MODERN_HEIGHT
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
                        .pl(if is_modern { 0 } else { 8 })
                        .pr(if is_modern { 4 } else { 8 })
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
                                let (_, resp) = if is_modern {
                                    render_modern_connected_panel_tab(
                                        ui,
                                        label,
                                        active,
                                        my_vis == 0,
                                        prev_is_active,
                                        next_is_active,
                                        tab_h,
                                        bg,
                                        rail_bg,
                                        card_border,
                                        hover_bg,
                                        active_fg,
                                        inactive_fg,
                                        show_badge,
                                        problems_total,
                                        badge_bg,
                                        badge_fg,
                                    )
                                } else {
                                    ui.container(Style::column().h(tab_h).justify_between().items_center())
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().h(1)).children(|_| {});
                                            ui.row().gap(4).items_center().children(|ui| {
                                                ui.text(label)
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(if active { active_fg } else { inactive_fg });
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
                                        })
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

                                // Crisp 1px `|` vertical divider between adjacent inactive Modern panel tabs.
                                if is_modern && !active && !next_is_active && my_vis + 1 < visible_tab_count {
                                    ui.container(Style::row().w(1).h(tab_h).bg(rail_bg).center())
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
                                            ui.container(Style::row().w(1).h(14).bg(tab_divider))
                                                .children(|_| {});
                                        });
                                }
                            }

                            // Trailing rail carrying bottom 1px border (and concave shoulder if last tab is active).
                            if is_modern {
                                let last_is_active =
                                    active_vis_pos.is_some_and(|a| a + 1 == visible_tab_count);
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
                                        if last_is_active {
                                            render_panel_concave_shoulder(ui, true, bg, rail_bg, card_border);
                                        }
                                    });
                            }
                        });

                    ui.container(
                        Style::row()
                            .h(if is_modern { tab_h } else { hdr_inner_h })
                            .gap(2)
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
                                render_codicon(ui, icons, font_kinds, max_icon, max_fallback, 13.0, inactive_fg);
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
                nls.as_ref(),
            );
        });

        ui.container(Style::column().fill().bg(bg))
            .children(|ui| self.render_view_container_body(ui, &active_panel_id, ViewSlot::Panel));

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

#[allow(clippy::too_many_arguments)]
fn render_modern_connected_panel_tab(
    ui: &mut Ui<'_>,
    label: &str,
    active: bool,
    is_first: bool,
    prev_is_active: bool,
    next_is_active: bool,
    slot_h: f32,
    active_bg: cpui::Color,
    inactive_bg: cpui::Color,
    card_border: cpui::Color,
    hover_bg: cpui::Color,
    active_fg: cpui::Color,
    inactive_fg: cpui::Color,
    show_badge: bool,
    problems_total: usize,
    badge_bg: cpui::Color,
    badge_fg: cpui::Color,
) -> ((), cpui::Response) {
    let r = PANEL_SHOULDER_RADIUS;
    if active {
        ui.container(Style::row().h(slot_h).bg(active_bg).items_center())
            .children_with_response(|ui| {
                if !is_first {
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .top(r)
                            .bottom(r)
                            .w(1.0)
                            .bg(card_border),
                    );
                    render_panel_convex_top_corner(ui, true, active_bg, inactive_bg, card_border);
                }
                ui.container(Style::row().h_fill().px(10).gap(4).items_center())
                    .children(|ui| {
                        ui.text(label)
                            .text_size(11)
                            .font_medium()
                            .text_color(active_fg);
                        if show_badge {
                            render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
                        }
                    });
                ui.container(
                    Style::row()
                        .absolute()
                        .right(0.0)
                        .top(r)
                        .bottom(r)
                        .w(1.0)
                        .bg(card_border),
                );
                render_panel_convex_top_corner(ui, false, active_bg, inactive_bg, card_border);
            })
    } else {
        ui.container(
            Style::row()
                .h(slot_h)
                .px(10)
                .gap(4)
                .bg(inactive_bg)
                .rounded_t(r)
                .items_center(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.container(
                Style::row()
                    .absolute()
                    .left(0.0)
                    .right(0.0)
                    .bottom(0.0)
                    .h(1.0)
                    .bg(card_border),
            );
            if prev_is_active {
                render_panel_concave_shoulder(ui, true, active_bg, inactive_bg, card_border);
            }
            if next_is_active {
                render_panel_concave_shoulder(ui, false, active_bg, inactive_bg, card_border);
            }
            ui.text(label)
                .text_size(11)
                .font_medium()
                .text_color(inactive_fg);
            if show_badge {
                render_problem_count_badge(ui, problems_total, badge_bg, badge_fg);
            }
        })
    }
}

fn render_panel_concave_shoulder(
    ui: &mut Ui<'_>,
    on_left_edge: bool,
    active_bg: cpui::Color,
    inactive_bg: cpui::Color,
    card_border: cpui::Color,
) {
    let r = PANEL_SHOULDER_RADIUS;
    let d = r * 2.0;
    let (box_style, circle_style) = if on_left_edge {
        (
            Style::row()
                .absolute()
                .left(-1.0)
                .bottom(0.0)
                .size(r + 1.0, r)
                .bg(active_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(0.0)
                .top(-r)
                .size(d, d)
                .rounded(r)
                .bg(inactive_bg)
                .border(1.0, card_border),
        )
    } else {
        (
            Style::row()
                .absolute()
                .right(-1.0)
                .bottom(0.0)
                .size(r + 1.0, r)
                .bg(active_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(-r + 1.0)
                .top(-r)
                .size(d, d)
                .rounded(r)
                .bg(inactive_bg)
                .border(1.0, card_border),
        )
    };
    ui.container(box_style).children(|ui| {
        ui.container(circle_style);
    });
}

fn render_panel_convex_top_corner(
    ui: &mut Ui<'_>,
    on_left: bool,
    active_bg: cpui::Color,
    inactive_bg: cpui::Color,
    card_border: cpui::Color,
) {
    let r = PANEL_SHOULDER_RADIUS;
    let d = r * 2.0;
    let (box_style, circle_style) = if on_left {
        (
            Style::row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(r, r)
                .bg(inactive_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(0.0)
                .top(0.0)
                .size(d, d)
                .rounded(r)
                .bg(active_bg)
                .border(1.0, card_border),
        )
    } else {
        (
            Style::row()
                .absolute()
                .right(0.0)
                .top(0.0)
                .size(r, r)
                .bg(inactive_bg)
                .overflow_hidden(),
            Style::row()
                .absolute()
                .left(-r)
                .top(0.0)
                .size(d, d)
                .rounded(r)
                .bg(active_bg)
                .border(1.0, card_border),
        )
    };
    ui.container(box_style).children(|ui| {
        ui.container(circle_style);
    });
}

fn render_problem_count_badge(
    ui: &mut Ui<'_>,
    count: usize,
    bg: cpui::Color,
    fg: cpui::Color,
) {
    let mut buf = [0u8; 20];
    let text = format_usize_stack(count, &mut buf);
    ui.container(
        Style::row()
            .h(16)
            .min_w(16)
            .px(4)
            .rounded(8)
            .bg(bg)
            .center(),
    )
    .children(|ui| {
        ui.text(text).text_size(10).font_medium().text_color(fg);
    });
}

fn format_usize_stack(mut val: usize, buf: &mut [u8; 20]) -> &str {
    if val == 0 {
        return "0";
    }
    let mut i = buf.len();
    while val > 0 {
        i -= 1;
        buf[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}
