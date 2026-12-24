//! Primary Side Bar and Bottom Panel shell containers extracted from `lib.rs`.

use cpui::{CursorIcon, Rect, Side, Sizing, Style, Ui};
use rscode_terminal::TerminalPalette;
use rscode_workspace::{CommandId, WorkspaceIndex};

use crate::debug::{self, DebugConsoleAction, DebugSidebarAction};
use crate::editor_groups::EditorGroup;
use crate::explorer::{self, ExplorerAction};
use crate::ext_ui;
use crate::extensions::{self, ExtensionsAction};
use crate::menus;
use crate::problems_panel::{self, ProblemJumpTarget};
use crate::refactor;
use crate::scm_view::ScmAction;
use crate::search_view::SearchViewAction;
use crate::terminal_panel::{
    self, TERMINAL_CANVAS_TAG, TerminalPaintSnapshot, TerminalPanelAction, TerminalSelection,
    hash_terminal_revision,
};
use crate::tooltip;
use crate::{
    ActivityView, PanelTab, ShellMetrics, WorkbenchApp, render_codicon, to_cpui_color, transparent,
};

impl WorkbenchApp {
    /// Returns the active copyable [`ShellMetrics`] geometry snapshot.
    #[must_use]
    pub fn shell_metrics(&self) -> ShellMetrics {
        self.shell_metrics
    }

    pub(crate) fn render_side_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.side_bar_bg);
        let _fg = to_cpui_color(self.colors.side_bar_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let active_path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.as_path());
        let when_ctx = self.when_context();

        let is_modern = self.shell_metrics.is_modern();
        let header = match self.activity_view {
            ActivityView::Explorer => self.shell_metrics.header_label("EXPLORER", "Explorer"),
            ActivityView::Search => self.shell_metrics.header_label("SEARCH", "Search"),
            ActivityView::SourceControl => {
                self.shell_metrics
                    .header_label("SOURCE CONTROL", "Source Control")
            }
            ActivityView::Debug => {
                self.shell_metrics
                    .header_label("RUN AND DEBUG", "Run and Debug")
            }
            ActivityView::Extensions => self.shell_metrics.header_label("EXTENSIONS", "Extensions"),
        };

        let mut explorer_action = ExplorerAction::None;
        let mut search_action = SearchViewAction::None;
        let mut scm_action = ScmAction::None;
        let mut debug_action = DebugSidebarAction::None;
        let mut extensions_action = ExtensionsAction::None;
        let mut ext_tree_cmd: Option<String> = None;

        let border_on_left = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
        ui.container(Style::row().fill().bg(bg)).children(|ui| {
            if border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border))
                    .children(|_| {});
            }
            ui.container(Style::column().fill().overflow_hidden())
                .children(|ui| {
                    ui.container(Style::row().w_fill().h(35).px(12).items_center())
                        .children(|ui| {
                            let hdr = ui.text(header).text_size(if is_modern { 12 } else { 11 });
                            if is_modern {
                                hdr.font_medium().text_color(to_cpui_color(self.colors.side_bar_fg));
                            } else {
                                hdr.font_semibold().text_color(muted);
                            }
                        });

                    match self.activity_view {
                        ActivityView::Explorer => {
                            let rows = self
                                .workspace_index
                                .as_ref()
                                .map(WorkspaceIndex::visible_tree_rows);
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            let diag_map = if self.problems_decorations_enabled {
                                self.diagnostics.explorer_severities()
                            } else {
                                &self.empty_diagnostics_map
                            };
                            explorer_action = explorer::render_explorer_tree(
                                ui,
                                rows,
                                &self.explorer_nodes,
                                active_path,
                                diag_map,
                                &mut self.explorer_inline,
                                &self.active_theme,
                                icons,
                                &self.icon_bitmaps,
                                self.font_kinds,
                                &self.keymap,
                                when_ctx,
                                Some(&self.extensions),
                            );
                        }
                        ActivityView::Search => {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            search_action = self.search_view.render(
                                ui,
                                &self.active_theme,
                                icons,
                                &self.icon_bitmaps,
                                self.font_kinds,
                            );
                        }
                        ActivityView::SourceControl => {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            scm_action = self.scm_view.render(
                                ui,
                                &self.active_theme,
                                icons,
                                &self.icon_bitmaps,
                                self.font_kinds,
                                &self.keymap,
                                when_ctx,
                                Some(&self.extensions),
                            );
                        }
                        ActivityView::Debug => {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            debug_action = debug::panel::render_debug_sidebar(
                                &mut self.debug,
                                ui,
                                &self.active_theme,
                                icons,
                                self.font_kinds,
                            );
                        }
                        ActivityView::Extensions => {
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
                            extensions_action = extensions::view::render_extensions_sidebar(
                                &mut self.extensions,
                                ui,
                                &self.active_theme,
                                icons,
                                self.font_kinds,
                            );
                            if !self.ext_ui.tree_views.is_empty()
                                && let Some(cmd) = ext_ui::render::render_extension_tree_views(
                                    &mut self.ext_ui,
                                    ui,
                                    &self.active_theme,
                                    icons,
                                    self.font_kinds,
                                )
                            {
                                ext_tree_cmd = Some(cmd);
                            }
                        }
                    }
                });

            if !is_modern && !border_on_left {
                ui.container(Style::row().w(1).h_fill().bg(border))
                    .children(|_| {});
            }
        });

        if explorer_action != ExplorerAction::None {
            self.apply_explorer_action(explorer_action, ui);
        }
        if scm_action != ScmAction::None {
            self.apply_scm_action(scm_action);
        }
        if debug_action != DebugSidebarAction::None {
            self.apply_debug_sidebar_action(debug_action);
        }
        if extensions_action != ExtensionsAction::None {
            self.apply_extensions_action(extensions_action);
        }
        if let Some(cmd) = ext_tree_cmd {
            self.invoke_extension_command(&cmd);
        }
        match search_action {
            SearchViewAction::None => {}
            SearchViewAction::QueryChanged => self.start_project_search(),
            SearchViewAction::ReplaceAll => {
                let _ = self.execute_project_replace_all();
            }
            SearchViewAction::ToggleFile { rel_path } => {
                self.search_view.results.toggle_file_collapsed(&rel_path);
            }
            SearchViewAction::DismissFile { rel_path } => {
                self.search_view.results.dismiss_file(&rel_path);
            }
            SearchViewAction::DismissMatch { rel_path, match_id } => {
                self.search_view.results.dismiss_match(&rel_path, match_id);
            }
            SearchViewAction::OpenMatch {
                rel_path,
                line,
                byte_col,
                ..
            } => {
                if self.open_file(&rel_path, false) {
                    let col_1 = self
                        .active_buffer_entry()
                        .map(|e| {
                            let line_str = e.buffer.line_cow_without_newline(line);
                            let safe = byte_col.min(line_str.len());
                            let prefix = line_str
                                .get(..safe)
                                .unwrap_or_else(|| line_str.as_ref());
                            prefix.chars().count() as u32 + 1
                        })
                        .unwrap_or(byte_col as u32 + 1);
                    self.goto_line_in_active_tab(line + 1, Some(col_1));
                }
            }
        }
    }

    pub(crate) fn render_panel(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.panel_bg);
        let active_fg = to_cpui_color(self.colors.panel_title_active_fg);
        let inactive_fg = to_cpui_color(self.colors.panel_title_inactive_fg);
        let border = to_cpui_color(self.colors.panel_border);
        let accent = to_cpui_color(self.colors.panel_title_active_border);

        let mut term_action = TerminalPanelAction::None;
        let mut term_canvas_resp: Option<cpui::Response> = None;
        let mut problem_jump: Option<ProblemJumpTarget> = None;
        let mut problem_ctx_action: Option<(usize, menus::ProblemContextAction)> = None;
        let mut debug_console_action = DebugConsoleAction::None;
        let mut chrome_action = menus::ChromeContextAction::None;
        let when_ctx = self.when_context();

        let is_modern = self.shell_metrics.is_modern();
        ui.container(Style::column().fill().bg(bg)).children(|ui| {
            if !is_modern {
                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
            }
            let (_, panel_hdr_resp) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(if is_modern { 35 } else { 34 })
                        .px(12)
                        .items_center()
                        .justify_between(),
                )
                .children_with_response(|ui| {
                ui.row().h_fill().gap(18).items_center().children(|ui| {
                    for (tab, upper, sentence) in [
                        (PanelTab::Problems, "PROBLEMS", "Problems"),
                        (PanelTab::Output, "OUTPUT", "Output"),
                        (PanelTab::DebugConsole, "DEBUG CONSOLE", "Debug Console"),
                        (PanelTab::Terminal, "TERMINAL", "Terminal"),
                    ] {
                        let label = self.shell_metrics.header_label(upper, sentence);
                        if tab == PanelTab::Problems && !self.problems_visibility {
                            continue;
                        }
                        let active = self.panel_tab == tab;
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
                        let (tip, cmd) = match tab {
                            PanelTab::Problems => ("Problems", Some(CommandId::VIEW_PROBLEMS)),
                            PanelTab::Output => ("Output", None),
                            PanelTab::DebugConsole => ("Debug Console", None),
                            PanelTab::Terminal => ("Terminal", Some(CommandId::TOGGLE_TERMINAL)),
                        };
                        tooltip::workbench_tooltip(ui, &resp, tip, cmd, Side::Top, &self.keymap, when_ctx);
                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            self.panel_tab = tab;
                            self.terminal_focused = tab == PanelTab::Terminal;
                            if tab == PanelTab::Terminal {
                                self.ensure_terminal_for_panel();
                                self.focus_terminal_pending = true;
                            }
                        }
                    }
                });

                let (_, close_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(to_cpui_color(self.colors.list_hover_bg)))
                    .children_with_response(|ui| {
                        render_codicon(
                            ui,
                            if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            },
                            self.font_kinds,
                            "close",
                            "×",
                            14.0,
                            inactive_fg,
                        );
                    });
                tooltip::workbench_tooltip(ui, &close_resp, "Close Panel", Some(CommandId::TOGGLE_PANEL), Side::Top, &self.keymap, when_ctx);
                if close_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if close_resp.clicked() {
                    self.panel_visible = false;
                    self.terminal_focused = false;
                }
            });
            chrome_action = menus::builders::render_chrome_visibility_menu(
                ui,
                &panel_hdr_resp,
                self.side_bar_visible,
                self.panel_visible,
                self.status_bar_visible,
                self.panel_tab,
            );

            match self.panel_tab {
                PanelTab::Terminal => {
                    let icons = if self.is_dark_theme {
                        &self.icon_theme_dark
                    } else {
                        &self.icon_theme_light
                    };
                    term_action = terminal_panel::render_terminal_header(
                        ui,
                        &self.terminals,
                        self.active_terminal_idx,
                        &self.active_theme,
                        icons,
                        self.font_kinds,
                        &self.keymap,
                        when_ctx,
                    );
                    if let Some(sess) = self.terminals.get(self.active_terminal_idx) {
                        let sel_norm = self
                            .terminal_selection
                            .filter(|s| s.is_non_empty())
                            .map(TerminalSelection::normalized);
                        let last_rect = self
                            .terminal_paint_snapshot
                            .map_or(Rect::default(), |s| s.last_rect);
                        let term_blink = self.cursor_blink.terminal_cursor_visible();
                        let rev = hash_terminal_revision(
                            sess,
                            self.terminal_focused,
                            term_blink,
                            sel_norm,
                            &self.active_theme_id,
                            self.settings_revision,
                            last_rect.w,
                            last_rect.h,
                        );
                        let resp = ui
                            .custom_area(TERMINAL_CANVAS_TAG, Sizing::FILL, Sizing::FILL)
                            .opaque()
                            .revision(rev)
                            .ime()
                            .track_pointer()
                            .response();
                        term_canvas_resp = Some(resp);
                    } else {
                        ui.container(Style::column().fill().center()).children(|ui| {
                            ui.text("No active terminal. Click + to open a shell.")
                                .text_sm()
                                .text_color(inactive_fg);
                        });
                    }
                }
                PanelTab::Problems => {
                    let icons = if self.is_dark_theme {
                        &self.icon_theme_dark
                    } else {
                        &self.icon_theme_light
                    };
                    let (pj, pca) = problems_panel::render_problems_panel(
                        ui,
                        &self.diagnostics,
                        &self.active_theme,
                        icons,
                        self.font_kinds,
                        &self.keymap,
                        when_ctx,
                    );
                    problem_jump = pj;
                    problem_ctx_action = pca;
                }
                PanelTab::Output => {
                    refactor::render_output_panel(
                        ui,
                        &mut self.tasks_ui,
                        &self.active_theme.label,
                        self.active_theme.syntax_table.len(),
                        &self.active_theme,
                    );
                }
                PanelTab::DebugConsole => {
                    let icons = if self.is_dark_theme {
                        &self.icon_theme_dark
                    } else {
                        &self.icon_theme_light
                    };
                    debug_console_action = debug::console::render_debug_console(
                        ui,
                        &self.debug.console_output,
                        &mut self.debug.console_input,
                        &mut self.debug.console_input_focused,
                        &mut self.debug.focus_console_pending,
                        &self.active_theme,
                        icons,
                        self.font_kinds,
                    );
                }
            }
        });

        match debug_console_action {
            DebugConsoleAction::None => {}
            DebugConsoleAction::Evaluate(expr) => self.debug_evaluate_console(expr),
            DebugConsoleAction::Clear => self.debug.console_output.clear(),
        }

        if let Some(target) = problem_jump {
            self.jump_to_location(&target.path, target.line_0, target.col_utf16, true);
        }
        if let Some((idx, act)) = problem_ctx_action
            && let Some(row) = self.diagnostics.rows().get(idx).cloned()
        {
            match act {
                menus::ProblemContextAction::None => {}
                menus::ProblemContextAction::Copy => {
                    let text = format!("{} [{}:{}]: {}", row.display_path, row.line_1, row.col_1, row.message);
                    ui.copy_text(&text);
                    self.clipboard_mirror = Some(text);
                }
                menus::ProblemContextAction::CopyMessage => {
                    ui.copy_text(&row.message);
                    self.clipboard_mirror = Some(row.message);
                }
                menus::ProblemContextAction::QuickFix => {
                    self.jump_to_location(&row.open_path, row.line_0, row.col_utf16, true);
                    self.execute_command(CommandId::QUICK_FIX);
                }
            }
        }
        self.apply_chrome_context_action(chrome_action);

        match term_action {
            TerminalPanelAction::None => {}
            TerminalPanelAction::SelectSession(idx) => {
                if idx < self.terminals.len() {
                    self.active_terminal_idx = idx;
                    self.terminal_selection = None;
                    self.terminal_focused = true;
                    self.focus_terminal_pending = true;
                }
            }
            TerminalPanelAction::NewTerminal => self.new_terminal(),
            TerminalPanelAction::ClearTerminal => self.clear_active_terminal(),
            TerminalPanelAction::KillActive => self.kill_active_terminal(),
        }

        if let Some(resp) = term_canvas_resp {
            self.handle_terminal_input(ui, &resp);
            let has_term_sel = self.terminal_selection.is_some_and(|s| s.is_non_empty());
            let term_ctx_act = menus::builders::render_terminal_context_menu(
                ui,
                &resp,
                has_term_sel,
                &self.keymap,
                when_ctx,
            );
            self.apply_terminal_context_action(ui, term_ctx_act);
            if !self.terminals.is_empty() {
                let idx = self.active_terminal_idx.min(self.terminals.len() - 1);
                let sel_norm = self
                    .terminal_selection
                    .filter(|s| s.is_non_empty())
                    .map(TerminalSelection::normalized);
                self.terminal_paint_snapshot = Some(TerminalPaintSnapshot {
                    session_index: idx,
                    palette: TerminalPalette::from_workbench_colors(&self.colors),
                    focused: self.terminal_focused && resp.focused(),
                    blink_visible: self.cursor_blink.terminal_cursor_visible(),
                    font_size: self.terminal_settings.font_size,
                    line_height: self.terminal_settings.line_height,
                    cursor_style: self.terminal_settings.cursor_style,
                    selection: sel_norm,
                    selection_bg: to_cpui_color(self.colors.editor_selection_bg),
                    last_rect: resp.rect(),
                });
            } else {
                self.terminal_paint_snapshot = None;
            }
        } else {
            self.terminal_paint_snapshot = None;
        }
    }
}
