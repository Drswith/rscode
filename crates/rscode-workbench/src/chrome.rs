//! Title Bar and Status Bar chrome extracted from `lib.rs` to keep the monolith shrinking.

use cpui::{Color, CursorIcon, Side, Style, Ui};
use rscode_core::LineEnding;
use rscode_workspace::CommandId;

use crate::editor_groups::EditorGroup;
use crate::ext_ui::render::render_extension_status_bar_items;
use crate::menus::builders::{render_chrome_visibility_menu, render_manage_gear_menu};
use crate::tooltip::workbench_tooltip;
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, ViewSlot, render_view_relocation_menu,
};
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
        let bg = if metrics.is_floating_cards() {
            to_cpui_color(self.colors.shell_bg)
        } else {
            to_cpui_color(self.colors.title_bar_bg)
        };
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let border = to_cpui_color(self.colors.title_bar_border);
        let capsule_border = if metrics.is_modern() {
            to_cpui_color(self.colors.card_border)
        } else {
            border
        };
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let capsule_bg = to_cpui_color(self.colors.editor_bg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let insets = ui.title_bar_insets();
        let left_pad = insets.left.max(12.0);
        let right_pad = insets.right.max(10.0);

        let when_ctx = self.when_context();

        ui.container(Style::column().w_fill().h(32).bg(bg))
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(if hard_borders { 31 } else { 32 })
                        .pl(left_pad)
                        .pr(right_pad)
                        .items_center()
                        .justify_between(),
                )
                .drag_window()
                .children(|ui| {
                    ui.row().items_center().gap(6).children(|ui| {
                        render_codicon(
                            ui,
                            if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            },
                            self.font_kinds,
                            "code",
                            "<>",
                            14.0,
                            to_cpui_color(self.colors.activity_bar_active_border),
                        );
                        ui.text("rscode").text_sm().font_semibold().text_color(fg);
                    });

                    if self.window_command_center {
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
                        ui.row().items_center().gap(4).children(|ui| {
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
                                let mut nav_style = Style::row().size(22, 22).rounded(4).center();
                                if !enabled {
                                    nav_style = nav_style.opacity(0.45);
                                }
                                let (_, nav_resp) = ui
                                    .container(nav_style)
                                    .hover(|s| if enabled { s.bg(hover_bg) } else { s })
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

                            let (_, capsule_resp) = ui
                                .container(
                                    Style::row()
                                        .w(380)
                                        .h(22)
                                        .px(10)
                                        .gap(6)
                                        .items_center()
                                        .justify_center()
                                        .bg(capsule_bg)
                                        .border(1, capsule_border)
                                        .rounded(if metrics.is_modern() { 6 } else { 5 }),
                                )
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    render_codicon(
                                        ui,
                                        icons,
                                        self.font_kinds,
                                        "search",
                                        "Q",
                                        12.0,
                                        muted,
                                    );
                                    ui.text(title).text_sm().truncate().text_color(muted);
                                });
                            if capsule_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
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
                        if let Some(cmd) = nav_cmd {
                            self.execute_command(cmd);
                        } else if capsule_clicked {
                            self.open_quick_input_from_command_center();
                        }
                    }

                    ui.row().items_center().gap(4).children(|ui| {
                        let mut clicked_cmd = None;
                        let sb_right = matches!(
                            self.side_bar_location,
                            crate::layout::SideBarLocation::Right
                        );
                        // Exact 4 upstream `MenuId.LayoutControlMenu` items (no Split Editor Right).
                        let layout_buttons = if sb_right {
                            [
                                (
                                    "layout-sidebar-left",
                                    "◧",
                                    "Toggle Secondary Side Bar",
                                    CommandId::TOGGLE_AUXILIARY_BAR,
                                ),
                                ("layout-panel", "⬓", "Toggle Panel", CommandId::TOGGLE_PANEL),
                                (
                                    "layout-sidebar-right",
                                    "◨",
                                    "Toggle Primary Side Bar",
                                    CommandId::TOGGLE_SIDEBAR,
                                ),
                                (
                                    "layout",
                                    "⊞",
                                    "Customize Layout",
                                    CommandId::CUSTOMIZE_LAYOUT,
                                ),
                            ]
                        } else {
                            [
                                (
                                    "layout-sidebar-left",
                                    "◧",
                                    "Toggle Primary Side Bar",
                                    CommandId::TOGGLE_SIDEBAR,
                                ),
                                ("layout-panel", "⬓", "Toggle Panel", CommandId::TOGGLE_PANEL),
                                (
                                    "layout-sidebar-right",
                                    "◨",
                                    "Toggle Secondary Side Bar",
                                    CommandId::TOGGLE_AUXILIARY_BAR,
                                ),
                                (
                                    "layout",
                                    "⊞",
                                    "Customize Layout",
                                    CommandId::CUSTOMIZE_LAYOUT,
                                ),
                            ]
                        };
                        for (icon_name, fallback, tip, cmd) in layout_buttons {
                            let (_, r) = ui
                                .container(Style::row().size(22, 22).rounded(4).center())
                                .hover(|s| s.bg(hover_bg))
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
                            if cmd == CommandId::CUSTOMIZE_LAYOUT {
                                self.layout_popover.anchor_rect = Some(r.rect());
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
                });

                if hard_borders {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
            });
    }

    pub(crate) fn render_status_bar(&mut self, ui: &mut Ui<'_>) {
        let metrics = self.shell_metrics;
        let hard_borders = metrics.has_hard_chrome_borders();
        let bg = if metrics.is_floating_cards() {
            to_cpui_color(self.colors.shell_bg)
        } else {
            to_cpui_color(self.colors.status_bar_bg)
        };
        let fg = to_cpui_color(self.colors.status_bar_fg);
        let border = to_cpui_color(self.colors.status_bar_border);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let (cursor_line, cursor_col, ending, lang) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map_or(
                (1, 1, self.active_line_ending, self.active_language),
                |tab| (tab.cursor_line, tab.cursor_col, tab.line_ending, tab.language),
            );
        let ending_str = match ending {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        };
        let sel_count = self
            .active_buffer_entry()
            .map_or(1, |e| e.buffer.selections().as_slice().len());
        let encoding_name = self
            .active_buffer_entry()
            .map_or("UTF-8", |e| e.buffer.encoding().name());
        let mut ext_cmd_clicked: Option<String> = None;
        let when_ctx = self.when_context();

        let (_, status_resp) = ui
            .container(Style::column().w_fill().h(22).bg(bg))
            .children_with_response(|ui| {
                if hard_borders {
                    ui.container(Style::row().w_fill().h(1).bg(border))
                        .children(|_| {});
                }
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(if hard_borders { 21 } else { 22 })
                        .px(10)
                        .items_center()
                        .justify_between(),
                )
                .children(|ui| {
                    ui.row().gap(12).items_center().children(|ui| {
                        // Remote SSH badge (invisible when local so M1–M5 snapshots stay exact).
                        if let Some(badge) = self.remote.status_badge() {
                            ui.row().gap(4).items_center().children(|ui| {
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "remote",
                                    "⇄",
                                    12.0,
                                    fg,
                                );
                                ui.text(badge).text_size(11).font_semibold().text_color(fg);
                            });
                        }

                        let branch_label = self
                            .scm_view
                            .status_branch_label()
                            .or_else(|| {
                                if self.workspace_index.is_some() {
                                    self.git_branch.as_deref()
                                } else {
                                    Some("main")
                                }
                            });
                        if let Some(branch) = branch_label {
                            ui.row().gap(4).items_center().children(|ui| {
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "git-branch",
                                    "⎇",
                                    12.0,
                                    fg,
                                );
                                ui.text(branch).text_size(11).text_color(fg);
                            });
                        }
                        let (_, diag_resp) = ui
                            .container(Style::row().gap(4).items_center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "error",
                                    "⊗",
                                    12.0,
                                    fg,
                                );
                                ui.text(self.diagnostics.error_count_str())
                                    .text_size(11)
                                    .text_color(fg);
                                render_codicon(
                                    ui,
                                    if self.is_dark_theme {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    },
                                    self.font_kinds,
                                    "warning",
                                    "△",
                                    12.0,
                                    fg,
                                );
                                ui.text(self.diagnostics.warning_count_str())
                                    .text_size(11)
                                    .text_color(fg);
                            });
                        if diag_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        workbench_tooltip(
                            ui,
                            &diag_resp,
                            "Show Problems",
                            Some(CommandId::VIEW_PROBLEMS),
                            Side::Top,
                            &self.keymap,
                            when_ctx,
                        );
                        if diag_resp.clicked() {
                            self.execute_command(CommandId::VIEW_PROBLEMS);
                        }
                        if let Some(banner) = &self.pending_chord_banner {
                            ui.text(banner.as_str()).text_size(11).text_color(fg);
                        } else if let Some(status) = &self.lsp_status_message {
                            ui.text(status.as_str()).text_size(11).text_color(fg);
                        } else if let Some(cmd) = self.last_command {
                            ui.text(format_args!("Ready · Last: {}", cmd.0))
                                .text_size(11)
                                .text_color(fg);
                        } else {
                            ui.text("Ready · Pure CPU").text_size(11).text_color(fg);
                        }

                        // Extension-contributed Status Bar items (hidden when empty).
                        if let Some(cmd) = render_extension_status_bar_items(
                            &self.ext_ui,
                            ui,
                            fg,
                            hover_bg,
                            &self.keymap,
                            when_ctx,
                        ) {
                            ext_cmd_clicked = Some(cmd);
                        }
                    });

                    ui.row().gap(12).items_center().children(|ui| {
                        let (_, cursor_resp) = ui
                            .container(Style::row().h(21).items_center())
                            .children_with_response(|ui| {
                                if sel_count > 1 {
                                    ui.text(format_args!(
                                        "Ln {cursor_line}, Col {cursor_col} ({sel_count} selected)"
                                    ))
                                    .text_size(11)
                                    .text_color(fg);
                                } else {
                                    ui.text(format_args!("Ln {cursor_line}, Col {cursor_col}"))
                                        .text_size(11)
                                        .text_color(fg);
                                }
                            });
                        workbench_tooltip(
                            ui,
                            &cursor_resp,
                            "Go to Line/Column",
                            Some(CommandId::GOTO_LINE),
                            Side::Top,
                            &self.keymap,
                            when_ctx,
                        );
                        for (label, tip) in [
                            ("Spaces: 4", "Select Indentation"),
                            (encoding_name, "Select Encoding"),
                            (ending_str, "Select End of Line Sequence"),
                            (lang.display_name(), "Select Language Mode"),
                        ] {
                            let (_, r) = ui
                                .container(Style::row().h(21).items_center())
                                .children_with_response(|ui| {
                                    ui.text(label).text_size(11).text_color(fg);
                                });
                            workbench_tooltip(ui, &r, tip, None, Side::Top, &self.keymap, when_ctx);
                        }
                    });
                });
            });

        let chrome_action = render_chrome_visibility_menu(
            ui,
            &status_resp,
            self.side_bar_visible,
            self.panel_visible,
            self.status_bar_visible,
            self.panel_tab,
        );
        self.apply_chrome_context_action(chrome_action);

        if let Some(cmd) = ext_cmd_clicked {
            self.invoke_extension_command(&cmd);
        }
    }

    pub(crate) fn render_activity_bar(&mut self, ui: &mut Ui<'_>) {
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let is_compact = is_modern && metrics.activity_bar_compact;
        let bar_w = metrics.activity_bar_width();
        let inner_w = if is_modern { bar_w } else { 47.0 };
        let item_h = if is_compact { 36.0 } else { 48.0 };
        let icon_size = if is_compact { 18.0 } else { 24.0 };
        let chip_size = if is_compact { 28.0 } else { 36.0 };
        let gear_h = if is_compact { 34.0 } else { 44.0 };
        let gear_icon_size = if is_compact { 18.0 } else { 22.0 };

        let bg = if metrics.is_floating_cards() {
            to_cpui_color(self.colors.shell_bg)
        } else {
            to_cpui_color(self.colors.activity_bar_bg)
        };
        let active_fg = to_cpui_color(self.colors.activity_bar_fg);
        let inactive_fg = to_cpui_color(self.colors.activity_bar_inactive_fg);
        let active_border = to_cpui_color(self.colors.activity_bar_active_border);
        let active_chip_bg = to_cpui_color(self.colors.modern_activity_bar_active_bg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let when_ctx = self.when_context();
        let mut gear_action = crate::menus::ManageGearAction::None;

        let border_on_left = !is_modern
            && matches!(self.side_bar_location, crate::layout::SideBarLocation::Right);
        let mut clicked_view_idx: Option<usize> = None;
        let mut pending_reloc: Option<(usize, ViewRelocationAction)> = None;
        let active_primary_id = self.view_containers.active_view(ViewSlot::PrimarySideBar);
        let (_, ab_resp) = ui
            .container(Style::row().w(bar_w).h_fill().bg(bg))
            .children_with_response(|ui| {
                if border_on_left {
                    ui.container(Style::row().w(1).h_fill().bg(border)).children(|_| {});
                }
                ui.container(
                    Style::column()
                        .w(inner_w)
                        .h_fill()
                        .py(4)
                        .justify_between()
                        .items_center(),
                )
                .children(|ui| {
                    let hover_bg = to_cpui_color(self.colors.list_hover_bg);
                    let pointer = ui.pointer();
                    let ab_rect = self.last_layout.activity_bar_rect;
                    ui.column().w_fill().gap(2).items_center().children(|ui| {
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
                                let step_h = item_h + if is_modern { 2.0 } else { 0.0 };
                                let sy = ab.y + 4.0 + (slot_ordinal as f32) * step_h;
                                pointer.is_some_and(|(px, py)| {
                                    px >= ab.x && px <= ab.x + ab.w && py >= sy && py < sy + item_h
                                })
                            });
                            slot_ordinal += 1;
                            let icon_color = if is_active || slot_hovered {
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
                                                        ui.container(Style::row().min_w(14).h(14).px(3).rounded(7).bg(active_border).center()).children(|ui| {
                                                            ui.text(badge).text_size(9).font_semibold().text_color(Color::hex(0xFFFFFF));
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
                                                        ui.container(Style::row().min_w(15).h(15).px(3).rounded(8).bg(active_border).center()).children(|ui| {
                                                            ui.text(badge).text_size(9).font_semibold().text_color(Color::hex(0xFFFFFF));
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
                            let icons = if self.is_dark_theme {
                                &self.icon_theme_dark
                            } else {
                                &self.icon_theme_light
                            };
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
                    workbench_tooltip(ui, &gear_resp, "Manage", None, Side::Right, &self.keymap, when_ctx);
                    gear_action = render_manage_gear_menu(ui, &gear_resp, &self.keymap, when_ctx);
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
        );
        self.apply_manage_gear_action(gear_action);
        self.apply_chrome_context_action(chrome_action);
    }
}
