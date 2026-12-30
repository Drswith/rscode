//! Primary Side Bar and Bottom Panel shell containers extracted from `lib.rs`
//! (`ADR-0005` Decision B, `DRS-323`).

use cpui::{CursorIcon, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::tooltip;
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot,
};
use crate::{ShellMetrics, WorkbenchApp, render_codicon, to_cpui_color};

#[path = "layout/surfaces.rs"]
pub(crate) mod surfaces;
#[path = "layout/panel.rs"]
mod panel;
#[path = "panel_tab_bar.rs"]
mod panel_tab_bar;

impl WorkbenchApp {
    /// Returns the active copyable [`ShellMetrics`] geometry snapshot.
    #[must_use]
    pub fn shell_metrics(&self) -> ShellMetrics {
        self.shell_metrics
    }

    fn empty_view_slot(&self, ui: &mut Ui<'_>) {
        ui.container(Style::column().fill().center()).children(|ui| {
            ui.text("Drag a view here to display.").text_size(12)
                .text_color(to_cpui_color(self.colors.tab_inactive_fg));
        });
    }

    pub(crate) fn render_side_bar(&mut self, ui: &mut Ui<'_>) {
        let editor = self.editor_groups.active_group().and_then(|g| g.active_tab_ref());
        // scm.contribution.ts gates Graph on a provider, not just a status snapshot.
        self.scm_view.git_provider_active = self.git_scm_worker.is_some();
        self.scm_view.branch_has_upstream =
            self.git_scm_worker.as_ref().and_then(|worker| worker.branch_has_upstream());
        self.scm_view.reveal_editor(editor.map(|t| (t.id, t.rel_path.as_path())));
        let bg = to_cpui_color(self.colors.side_bar_bg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let is_modern = self.shell_metrics.is_modern();

        let Some(active_id) = self.view_containers.active_view(ViewSlot::PrimarySideBar).cloned() else {
            return self.empty_view_slot(ui);
        };
        let nls = self.nls_catalog.as_ref();
        let is_explorer = active_id == ViewContainerId::Explorer;
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let font_kinds = self.font_kinds;
        let when_ctx = self.when_context();
        let mut header_reloc = ViewRelocationAction::None;
        let mut header_response = None;
        let mut start_debug = false;
        let mut debug_more = None;
        let mut more_btn_resp: Option<cpui::Response> = None;
        let mut scm_more_resp: Option<cpui::Response> = None;
        let mut ext_more_resp: Option<cpui::Response> = None;
        let mut search_hdr_action: Option<&'static str> = None;
        let mut scm_hdr_action: Option<&'static str> = None;
        let mut ext_hdr_action: Option<&'static str> = None;
        let is_search = active_id == ViewContainerId::Search;
        let is_scm = active_id == ViewContainerId::SourceControl;
        if is_scm && !self.scm_view.sidebar_active {
            self.scm_view.enter_sidebar();
        }
        self.scm_view.sidebar_active = is_scm;
        let is_debug = active_id == ViewContainerId::RunAndDebug;
        let is_ext = active_id == ViewContainerId::Extensions;
        let (upper, title) = if is_debug && nls.is_empty() {
            ("RUN AND DEBUG: RUN", "Run and Debug: Run")
        } else {
            (active_id.title_upper(), active_id.localized_title(nls))
        };
        let header = if nls.is_empty() { self.shell_metrics.header_label(upper, title) } else { title };
        let mut refresh_timeline = false;
        let is_dark = self.is_dark_theme;
        let side_bar_fg = to_cpui_color(self.colors.side_bar_fg);
        let side_bar_location = self.side_bar_location;
        let has_folders = self.explorer_has_folders();
        let view_drag = &mut self.view_drag;
        let last_layout = &self.last_layout;
        let icons = if is_dark { &self.icon_theme_dark } else { &self.icon_theme_light };
        let keymap = &self.keymap;
        let explorer_panes = &mut self.explorer_panes;

        let inset = if self.shell_metrics.is_floating_cards() { crate::vsc_ui::STROKE_THICKNESS } else { 0.0 };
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
                        .pl(if is_modern { 12.0 + inset } else { 20.0 })
                        .pr(if is_modern { 4 } else { 12 })
                        .gap(if is_modern { 4 } else { 5 })
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                    // padding.css: H2 gets two thirds at most. The actions keep their intrinsic width.
                    let mut label = Style::row().h_fill().items_center();
                    if is_modern {
                        let share = ((ui.available_width() - 4.0).max(0.0) * 2.0 / 3.0).round();
                        label = label.w_fill().max_w(share).offset(0, inset);
                    }
                    let (_, heading) = ui.container(label).children_with_response(|ui| {
                        let hdr = ui.text(header).truncate().text_size(if is_modern { 12 } else { 11 });
                        if is_modern {
                            hdr.font_medium().text_color(side_bar_fg);
                        } else {
                            // Classic `sideBarTitle.foreground` (`#CCCCCC` in `dark_modern.json`).
                            hdr.font_semibold().text_color(side_bar_fg);
                        }
                    });
                    let hint = std::fmt::from_fn(|f| {
                        f.write_str(title)?;
                        if let Some(chord) = active_id.focus_command()
                            .and_then(|cmd| tooltip::resolve_command_chord(keymap, cmd, when_ctx))
                        {
                            write!(f, " ({})", tooltip::DisplayChord::new(chord, keymap.platform()))?;
                        }
                        Ok(())
                    });
                    crate::vsc_ui::VscHoverTooltip::show_mouse_label(ui, &heading, hint);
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
                        crate::vsc_ui::action::button(ui, &resp, "explorer.title", true);
                        more_btn_resp = Some(resp);
                    } else if is_search {
                        search_hdr_action = search_actions(ui, &self.search_view, &self.colors, icons, font_kinds, keymap, when_ctx);
                    } else if active_id == ViewContainerId::Timeline {
                        refresh_timeline = crate::timeline_view::render_timeline_toolbar(ui, &self.colors, icons, font_kinds);
                    } else if active_id == ViewContainerId::Outline {
                        crate::outline_view::render_outline_toolbar(ui, &mut self.outline_state, &self.colors, icons, font_kinds, keymap, when_ctx);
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
                            let group = if is_scm { "scm.title" } else { "debug.title" };
                            crate::vsc_ui::action::button(ui, &resp, group, true);
                            if is_scm {
                                scm_more_resp = Some(resp);
                            } else {
                                debug_more = Some(resp);
                            }
                        });
                    } else if is_ext {
                        // Live Electron `08_03` title bar shows `refresh` + `...` only.
                        ui.row().gap(4).items_center().children(|ui| {
                            let toolbar = crate::vsc_ui::action::Toolbar::new(
                                ui, "extensions.title", ["workbench.extensions.action.refreshExtension"],
                            ).with_titles(["Refresh"]).with_overflow();
                            if toolbar.visible(0) {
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
                                if toolbar.attach(ui, &ref_r, 0) {
                                    ext_hdr_action = Some("refresh");
                                }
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
                            toolbar.attach_overflow(ui, &resp);
                            ext_more_resp = Some(resp);
                        });
                    }
                });
            if let Some(resp) = &more_btn_resp {
                crate::explorer::render_explorer_header_more_menu(
                    ui,
                    resp,
                    explorer_panes,
                    &self.view_containers,
                    has_folders,
                );
            }
            if let Some(resp) = &scm_more_resp {
                let env = crate::menus::MenuWhenEnv::from_when_context(when_ctx).with_view("workbench.scm");
                let mut routes = Vec::new();
                let chosen = crate::vsc_ui::vsc_dropdown_menu(ui, resp, |menu| {
                    crate::menus::builders::append_commands(
                        menu, crate::menus::MenuId::ScmTitle, &env,
                        |cmd| Some((match cmd {
                            "git.commit" => "commit",
                            "git.stageAll" => "stage-all",
                            "git.unstageAll" => "unstage-all",
                            "workbench.scm.action.collapseAllRepositories" => "collapse-repos",
                            "workbench.scm.action.expandAllRepositories" => "expand-repos",
                            _ => return None,
                        }, true)),
                        &mut routes,
                    );
                    if !routes.is_empty() {
                        menu.separator();
                    }
                    routes.push((menu.item("Refresh").id(), "refresh"));
                });
                scm_hdr_action = routes.into_iter().find_map(|(id, action)| (Some(id) == chosen).then_some(action))
                    .or(scm_hdr_action);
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
            if let Some(trigger) = debug_more.as_ref() {
                start_debug = crate::vsc_ui::vsc_dropdown_menu_on_press(ui, trigger, |menu| {
                    let reg = crate::menus::global_menu_registry();
                    for entry in reg.entries_for(crate::menus::MenuId::ViewContainerTitle) {
                        if entry.command_id == CommandId::DEBUG_START_CONTINUE.0 {
                            menu.item(entry.title_key.as_str());
                        }
                    }
                }).is_some();
            }
            header_response = Some(hdr_resp);
            if !is_modern && !border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });
        if start_debug {
            self.debug_start_or_continue();
        }
        if let Some(header) = &header_response {
            self.sidebar_context(ui, header, Some(&active_id));
        }
        if let Some(act) = search_hdr_action {
            self.apply_search_header_action(act);
        }
        if refresh_timeline {
            self.refresh_timeline_history();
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
                "refresh" => self.refresh_extensions_view(),
                "clear" => self.search_extensions_view(String::new()),
                "install-vsix" => {
                    self.open_quick_input(crate::QuickInputMode::InstallVsixPath, String::new());
                }
                filter if filter.starts_with('@') => {
                    self.search_extensions_view(filter.to_owned());
                }
                _ => {}
            }
        }
        let classic_debug_focus = !is_modern
            && is_debug
            && self.debug.launch_configs.is_empty()
            && !self.debug.is_session_active();
        // Pane content already accounts for the card stroke. Clip it at the title boundary.
        ui.container(Style::row().fill().mt(inset).overflow_hidden().bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
            let body_style = if classic_debug_focus {
                let focus = to_cpui_color(self.colors.focus_border);
                Style::column().fill().border(1.0, focus)
            } else {
                Style::column().fill()
            };
            ui.container(body_style.mt(-inset))
                .children(|ui| self.render_view_container_body(ui, &active_id, ViewSlot::PrimarySideBar));
            if !is_modern && !border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
            }
        });

        self.apply_view_relocation_action(&active_id, header_reloc);
    }
}


pub(crate) fn search_actions(
    ui: &mut Ui<'_>,
    search: &crate::search_view::SearchViewState,
    colors: &rscode_theme::WorkbenchColors,
    icons: &rscode_theme::VsCodeIconTheme,
    font_kinds: crate::WorkbenchFontKinds,
    keymap: &rscode_workspace::KeychordMachine,
    when_ctx: rscode_workspace::WhenContext,
) -> Option<&'static str> {
    let mut search_hdr_action = None;
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let search_has_query = !search.query.is_empty();
    let search_has_results = search.results.total_files() > 0;
    let search_view_as_tree = search.view_as_tree;
    let icon_fg = to_cpui_color(colors.icon_fg);
    // searchActionsTopBar.ts displays the current layout and names the next one.
    let tree_icon = if search_view_as_tree { "list-tree" } else { "list-flat" };
    let tree_tip = if search_view_as_tree { "View as List" } else { "View as Tree" };
    ui.row().gap(4).items_center().children(|ui| {
        let toolbar = crate::vsc_ui::action::Toolbar::new(ui, "search.title", [
            "search.action.refreshSearchResults", "search.action.clearSearchResults",
            "search.action.openNewEditorFromView",
            if search_view_as_tree { "search.action.viewAsList" } else { "search.action.viewAsTree" },
            "search.action.collapseSearchResults",
        ]);
        for (index, (icon, fallback, tip, enabled)) in [
            ("refresh", "↻", "Refresh", search_has_query),
            ("clear-all", "✕", "Clear Search Results", search_has_query || search_has_results),
            ("new-file", "▤", "Open New Search Editor", true),
            (tree_icon, "☰", tree_tip, search_has_results),
            ("collapse-all", "⊟", "Collapse All", search_has_results),
        ].into_iter().enumerate() {
            if !toolbar.visible(index) { continue; }
            let tint = if enabled { icon_fg } else { icon_fg.alpha(0.35) };
            let (_, r) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| if enabled { s.bg(hover_bg) } else { s })
                .children_with_response(|ui| {
                    render_codicon(
                        ui, icons, font_kinds, icon, fallback, 16.0, tint,
                    );
                });
            if enabled && r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            tooltip::workbench_tooltip(
                ui, &r, tip, None, Side::Bottom, keymap, when_ctx,
            );
            if toolbar.attach_enabled(ui, &r, index, enabled) {
                search_hdr_action = Some(icon);
            }
        }
    });
    search_hdr_action
}

impl WorkbenchApp {
    pub(crate) fn apply_search_header_action(&mut self, act: &str) {
        match act {
            "clear-all" => {
                self.search_view.query.clear();
                self.search_view.replace_text.clear();
                self.start_project_search();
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
}

#[test]
fn sidebar_heading_hover_stops_at_the_action_lane() {
    use cpui_test::{Harness, Role, Setup};
    use rscode_workspace::Platform;
    use std::time::Duration;

    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.native_menubar_active = true;
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    for (command, label, end) in [
        (CommandId::VIEW_EXPLORER, "Explorer (⇧⌘E)", 246.),
        (CommandId::VIEW_SEARCH, "Search (⇧⌘F)", 213.),
    ] {
        h.app.execute_command(command);
        h.settle();
        for (x, y, inside) in [
            (60., 52., false), (61., 52., true), (end - 1., 52., true), (end, 52., false),
            (135., 35., false), (135., 36., true), (135., 67., true), (135., 68., false),
        ] {
            h.move_to((x, y));
            h.frame();
            h.advance(Duration::from_millis(1550));
            h.frame();
            assert_eq!(h.find(Role::Label, label).is_some(), inside, "{label} at ({x}, {y})");
        }
    }
    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.app.settings_editor.modal_maximized = true;
    h.settle();
    h.move_to((135., 52.));
    h.frame();
    h.advance(Duration::from_millis(1550));
    h.frame();
    assert!(h.find(Role::Label, "Search (⇧⌘F)").is_none());
}
