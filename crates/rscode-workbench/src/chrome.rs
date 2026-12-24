//! Title Bar and Status Bar chrome extracted from `lib.rs` to keep the monolith shrinking.

use cpui::{CursorIcon, Style, Ui};
use rscode_core::LineEnding;
use rscode_workspace::CommandId;

use crate::editor_groups::EditorGroup;
use crate::ext_ui::render::render_extension_status_bar_items;
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

impl WorkbenchApp {
    pub(crate) fn render_title_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.title_bar_bg);
        let fg = to_cpui_color(self.colors.title_bar_fg);
        let border = to_cpui_color(self.colors.title_bar_border);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let capsule_bg = to_cpui_color(self.colors.editor_bg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let insets = ui.title_bar_insets();
        let left_pad = insets.left.max(12.0);
        let right_pad = insets.right.max(10.0);

        ui.container(Style::column().w_fill().h(32).bg(bg))
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(31)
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
                                .border(1, border)
                                .rounded(5),
                        )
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
                                "search",
                                "Q",
                                12.0,
                                muted,
                            );
                            ui.text("Search rscode  (Cmd+P)")
                                .text_sm()
                                .text_color(muted);
                        });
                    if capsule_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if capsule_resp.clicked() {
                        self.execute_command(CommandId::QUICK_OPEN);
                    }

                    ui.row().items_center().gap(6).children(|ui| {
                        let mut clicked_cmd = None;
                        for (icon_name, fallback, tip, cmd) in [
                            (
                                "layout-sidebar-left",
                                "◧",
                                "Toggle Side Bar",
                                CommandId::TOGGLE_SIDEBAR,
                            ),
                            (
                                "split-horizontal",
                                "◫",
                                "Split Editor Right",
                                CommandId::SPLIT_EDITOR,
                            ),
                            ("layout-panel", "⬓", "Toggle Panel", CommandId::TOGGLE_PANEL),
                        ] {
                            let (_, r) = ui
                                .container(Style::row().size(24, 22).rounded(4).center())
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
                                    let _ = tip;
                                });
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

                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
            });
    }

    pub(crate) fn render_status_bar(&mut self, ui: &mut Ui<'_>) {
        let bg = to_cpui_color(self.colors.status_bar_bg);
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

        ui.container(Style::column().w_fill().h(22).bg(bg))
            .children(|ui| {
                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(21)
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
                        if let Some(cmd) =
                            render_extension_status_bar_items(&self.ext_ui, ui, fg, hover_bg)
                        {
                            ext_cmd_clicked = Some(cmd);
                        }
                    });

                    ui.row().gap(12).items_center().children(|ui| {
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
                        ui.text("Spaces: 4").text_size(11).text_color(fg);
                        ui.text(encoding_name).text_size(11).text_color(fg);
                        ui.text(ending_str).text_size(11).text_color(fg);
                        ui.text(lang.display_name()).text_size(11).text_color(fg);
                    });
                });
            });

        if let Some(cmd) = ext_cmd_clicked {
            self.invoke_extension_command(&cmd);
        }
    }
}
