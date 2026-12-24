//! Floating Quick Input modal renderer with group headers and `Open to the Side` row icons (`DRS-320`).

use cpui::{CursorIcon, Place, Side, Style, Ui};

use crate::quick_input::{QuickInputAction, QuickInputMode, mode_for_query, strip_mode_prefix};
use crate::tooltip::workbench_tooltip;
use crate::{WorkbenchApp, render_codicon, to_cpui_color, transparent};

impl WorkbenchApp {
    pub(crate) fn render_quick_input(&mut self, ui: &mut Ui<'_>) {
        if !self.quick_input_open {
            return;
        }
        let bg = to_cpui_color(self.colors.quick_input_bg);
        let fg = to_cpui_color(self.colors.quick_input_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.side_bar_border);
        let focus_bg = to_cpui_color(self.colors.quick_input_list_focus_bg);
        let focus_fg = to_cpui_color(self.colors.quick_input_list_focus_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let when_ctx = self.when_context();

        let (win_w, _) = ui.window_size();
        let modal_w = 600.0_f32.min((win_w - 40.0).max(320.0));
        let modal_x = ((win_w - modal_w) * 0.5).max(8.0);

        let items = self.quick_input_items();
        if self.quick_input_selected >= items.len() {
            self.quick_input_selected = 0;
        }

        let placeholder = match self.quick_input_mode {
            QuickInputMode::Files => {
                "Search files by name (type > commands, @ symbols, @: category, : line, ? help)"
            }
            QuickInputMode::Commands => "Type a command...",
            QuickInputMode::Symbols => "Search symbols in active file...",
            QuickInputMode::CategorizedSymbols => {
                "Categorized symbols (Up/Down peek scroll, Escape revert)..."
            }
            QuickInputMode::GotoLine => "Type line number (e.g. :15 or :15:8)",
            QuickInputMode::WorkspaceSymbols => "Search symbols in workspace (#)...",
            QuickInputMode::Help => "Select a Quick Open prefix...",
            QuickInputMode::Views => "Open a workbench view (view )...",
            QuickInputMode::Terminals => "Switch to or create a terminal (term )...",
            QuickInputMode::Tasks | QuickInputMode::TaskPicker => "Select a workspace task to run...",
            QuickInputMode::Extensions => "Filter installed extensions (ext )...",
            QuickInputMode::InstallVsixPath => "Enter path to local .vsix file...",
            QuickInputMode::ThemePicker => "Select Color Theme (Up/Down preview, Enter save)",
        };

        let mut group_header_count = 0usize;
        let mut prev_group: Option<&'static str> = None;
        for item in &items {
            if item.group.is_some() && item.group != prev_group {
                group_header_count += 1;
            }
            prev_group = item.group;
        }

        let mut clicked_action: Option<QuickInputAction> = None;
        let mut ws_symbol_query: Option<String> = None;
        let mut query_changed_to: Option<QuickInputMode> = None;

        let raw_h = items.len() as f32 * 28.0 + group_header_count as f32 * 20.0;
        let max_list_h = if group_header_count > 0 { 300.0 } else { 280.0 };
        let list_h = raw_h.clamp(28.0, max_list_h);
        let modal_h = list_h + 56.0;
        let overlay_top = self.last_layout.overlay_bounds().y;
        let is_dark = self.is_dark_theme;
        let font_kinds = self.font_kinds;

        ui.overlay(Place::At(modal_x, overlay_top))
            .size(modal_w, modal_h)
            .bg(bg)
            .border(1, border)
            .rounded(6)
            .shadow_lg()
            .p(8)
            .gap(6)
            .children(|ui| {
                self.poll_quick_input_keys(ui);
                if !self.quick_input_open {
                    return;
                }
                let input_resp = ui
                    .text_input(&mut self.quick_input_query)
                    .placeholder(placeholder)
                    .w_fill()
                    .autofocus()
                    .response();
                if input_resp.changed() {
                    let next_mode =
                        mode_for_query(self.quick_input_mode, &self.quick_input_query);
                    query_changed_to = Some(next_mode);
                    self.quick_input_mode = next_mode;
                    self.quick_input_selected = 0;
                    if !self.quick_input_query.trim().is_empty() {
                        self.quick_input_from_command_center = false;
                    }
                    if next_mode == QuickInputMode::WorkspaceSymbols {
                        ws_symbol_query =
                            Some(strip_mode_prefix(&self.quick_input_query).to_owned());
                    }
                }

                ui.scroll()
                    .w_fill()
                    .h(list_h)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            let mut last_group: Option<&'static str> = None;
                            for (idx, item) in items.iter().enumerate() {
                                if let Some(group_label) = item.group
                                    && item.group != last_group
                                {
                                    ui.container(Style::row().w_fill().h(18).px(8).items_center())
                                        .children(|ui| {
                                            ui.text(group_label)
                                                .text_size(10)
                                                .font_semibold()
                                                .text_color(muted);
                                        });
                                }
                                last_group = item.group;

                                let is_selected = idx == self.quick_input_selected;
                                let row_fg = if is_selected { focus_fg } else { fg };
                                let row_muted = if is_selected { focus_fg } else { muted };
                                let mut side_clicked = false;
                                let (_, resp) = ui.key(idx, |ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(26)
                                            .px(8)
                                            .gap(8)
                                            .rounded(4)
                                            .items_center()
                                            .justify_between()
                                            .overflow_hidden()
                                            .bg(if is_selected {
                                                focus_bg
                                            } else {
                                                transparent()
                                            }),
                                    )
                                    .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
                                    .children_with_response(|ui| {
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .gap(8)
                                                .items_center()
                                                .overflow_hidden(),
                                        )
                                        .children(|ui| {
                                            ui.text(&item.label)
                                                .text_sm()
                                                .truncate()
                                                .text_color(row_fg);
                                            if !item.detail.is_empty() {
                                                ui.text(&item.detail)
                                                    .text_size(11)
                                                    .truncate()
                                                    .w_fill()
                                                    .text_color(row_muted);
                                            }
                                        });
                                        ui.row().gap(6).items_center().children(|ui| {
                                            if !item.hint.is_empty() {
                                                ui.text(&item.hint)
                                                    .text_size(11)
                                                    .truncate()
                                                    .text_color(row_muted);
                                            }
                                            if item.supports_open_to_side {
                                                let (_, side_resp) = ui
                                                    .container(
                                                        Style::row().size(20, 20).rounded(3).center(),
                                                    )
                                                    .hover(|s| s.bg(hover_bg))
                                                    .children_with_response(|ui| {
                                                        let icons = if is_dark {
                                                            &self.icon_theme_dark
                                                        } else {
                                                            &self.icon_theme_light
                                                        };
                                                        render_codicon(
                                                            ui,
                                                            icons,
                                                            font_kinds,
                                                            "split-horizontal",
                                                            "◫",
                                                            13.0,
                                                            row_muted,
                                                        );
                                                    });
                                                if side_resp.hovered() {
                                                    ui.set_cursor(CursorIcon::Pointer);
                                                }
                                                workbench_tooltip(
                                                    ui,
                                                    &side_resp,
                                                    "Open to the Side",
                                                    None,
                                                    Side::Left,
                                                    &self.keymap,
                                                    when_ctx,
                                                );
                                                if side_resp.clicked() {
                                                    side_clicked = true;
                                                }
                                            }
                                        });
                                    })
                                });
                                if resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if side_clicked {
                                    clicked_action = Some(item.action.clone().into_open_to_side());
                                } else if resp.clicked() {
                                    clicked_action = Some(item.action.clone());
                                }
                            }
                        });
                    });
            });

        if let Some(next_mode) = query_changed_to {
            if next_mode == QuickInputMode::CategorizedSymbols {
                self.peek_selected_symbol();
            } else if self.quick_input_peek.is_some() {
                self.revert_symbol_peek();
            }
        }
        if let Some(q) = ws_symbol_query {
            self.request_workspace_symbols_live(&q);
        }
        if let Some(action) = clicked_action {
            self.apply_quick_input_action(action);
        }
    }
}
