//! Floating Quick Input modal renderer with group headers, `Open to the Side` row icons,
//! and scrollable `hide_input` `Customize Layout...` mode (`DRS-320`, `DRS-325`).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/platform/quickinput/browser/media/quickInput.css` (`602px` outer /
//!   `600px` inner width, `y=6px`, `8px` Modern / `12px` Classic radius, `13px` list rows,
//!   `4px` Modern / `3px` Classic row radius, `22px` row height)
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css:10` (`92%`
//!   alpha `quickInput.background` in Modern UI)

use std::cell::Cell;

use cpui::{CursorIcon, Place, Side, Style, Ui};

use crate::focus_zone::list_focus_colors_for_theme;
use crate::quick_input::{
    QuickInputAction, QuickInputMode, customize_layout, highlight, mode_for_query,
    strip_mode_prefix,
};
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::VscPalette;
use crate::{WorkbenchApp, render_codicon, to_cpui_color, transparent};

thread_local! {
    static QUICK_INPUT_HOVERED_ROW: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Resets Quick Input hover tracking state (useful in deterministic tests).
#[allow(dead_code)]
pub(crate) fn reset_quick_input_hover() {
    QUICK_INPUT_HOVERED_ROW.with(|c| c.set(None));
}

/// Resolves the `QuickInput` group header color per upstream `quickInput.css` specificity:
/// `descriptionForeground` (not `pickerGroup.foreground`).
#[must_use]
pub fn quick_input_group_header_color(colors: &rscode_theme::WorkbenchColors) -> cpui::Color {
    let base = rscode_theme::Rgba8 {
        r: colors.editor_fg.r,
        g: colors.editor_fg.g,
        b: colors.editor_fg.b,
        a: 0xB3, // VS Code `descriptionForeground` default (`#CCCCCCB3` / 70% opacity of fg)
    };
    to_cpui_color(base.composite_over(colors.quick_input_bg))
}

impl WorkbenchApp {
    /// Returns the last rendered bounding rect of the Quick Input overlay (when open).
    #[must_use]
    pub fn quick_input_rect(&self) -> Option<cpui::Rect> {
        self.last_quick_input_rect
    }

    pub(crate) fn render_quick_input(&mut self, ui: &mut Ui<'_>) {
        if !self.quick_input_open {
            self.last_quick_input_rect = None;
            return;
        }
        let modern_ui = VscPalette::current().modern_ui;
        // Pure-CPU has no backdrop-filter blur; use opaque `quickInput.background` so crisp
        // editor glyphs do not bleed through vs Electron's blurred glass surface.
        let bg = to_cpui_color(self.colors.quick_input_bg);
        let fg = to_cpui_color(self.colors.quick_input_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.widget_surface.editor_widget_border);
        let focus_bg = to_cpui_color(self.colors.quick_input_list_focus_bg);
        let focus_fg = to_cpui_color(self.colors.quick_input_list_focus_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let list_colors = list_focus_colors_for_theme(&self.active_theme);
        let toolbar_active_bg = VscPalette::current().toolbar_active_bg;
        let sep_fg = quick_input_group_header_color(&self.colors);
        let sep_border_color = if self.is_dark_theme {
            cpui::Color::hex(0x3A3B3C).alpha(0.6)
        } else {
            cpui::Color::hex(0xE0E0E2)
        };
        let modal_radius = if modern_ui { 8.0 } else { 12.0 };
        let row_radius = if modern_ui { 4.0 } else { 3.0 };
        let row_right_pad = if modern_ui { 4.0 } else { 14.0 };
        let stripped_query = strip_mode_prefix(&self.quick_input_query).to_owned();
        let prev_hovered_row = QUICK_INPUT_HOVERED_ROW.with(Cell::get);
        let mut next_hovered_row: Option<usize> = None;
        let when_ctx = self.when_context();

        let (win_w, win_h) = ui.window_size();
        // `live-dom.json`: `.quick-input-widget` outer box is `602px` (`600px` inner + `2px` border).
        let modal_w = 602.0_f32.min((win_w - 40.0).max(300.0));
        // Live Electron `1.151.1` places `.quick-input-widget` (`602px`) at `x=340, y=6`.
        let modal_x = ((win_w - modal_w) * 0.5).max(8.0) + 1.0;
        let is_customize_layout = self.quick_input_mode == QuickInputMode::CustomizeLayout;
        let show_match_highlights = !is_customize_layout && !stripped_query.trim().is_empty();

        let items = self.quick_input_items();
        if self.quick_input_selected >= items.len() {
            self.quick_input_selected = 0;
        }

        let nls = std::sync::Arc::clone(&self.nls_catalog);
        let placeholder = match self.quick_input_mode {
            QuickInputMode::Files => {
                "Search files by name (append : to go to line or @ to go to symbol), or paste a link"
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
            QuickInputMode::ConfigureLocale => nls.lookup_plain(crate::nls::keys::LOCALE_PICKER_TITLE),
            QuickInputMode::LocalHistoryPicker => "Select Local History entry to restore",
            QuickInputMode::SettingsImport => {
                "Select editor & assets to import (Space toggle, Enter confirm)"
            }
            QuickInputMode::CustomizeLayout => "",
            QuickInputMode::RemotePicker => "Select a remote window action...",
            QuickInputMode::BranchPicker => "Select a branch to checkout or type a new name...",
            QuickInputMode::IndentationPicker => "Select Action",
            QuickInputMode::EncodingPicker => "Select encoding for active file...",
            QuickInputMode::EolPicker => "Select End of Line sequence...",
            QuickInputMode::LanguagePicker => "Select Language Mode...",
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
        let mut gear_clicked_cmd: Option<rscode_workspace::CommandId> = None;
        let mut copy_cmd_id: Option<rscode_workspace::CommandId> = None;
        let mut restore_defaults_clicked = false;
        let mut close_btn_clicked = false;
        let mut ws_symbol_query: Option<String> = None;
        let mut query_changed_to: Option<QuickInputMode> = None;

        let _overlay_top = self.last_layout.overlay_bounds().y;
        let header_h = if is_customize_layout { 30.0 } else { 32.0 };
        let row_h = 22.0_f32;
        let avail_list_h = (win_h - 6.0 - header_h - 15.0).clamp(96.0, 420.0);
        let raw_h = items.len() as f32 * row_h + group_header_count as f32 * 20.0;
        let max_list_h = if is_customize_layout {
            325.0_f32.min(avail_list_h)
        } else if group_header_count > 0 {
            310.0_f32.min(avail_list_h)
        } else {
            308.0_f32.min(avail_list_h)
        };
        let list_h = raw_h.clamp(row_h, max_list_h);
        let modal_h = (list_h + header_h + 15.0).min((win_h - 12.0).max(140.0));
        // Live Electron `1.151.1` anchors `.quick-input-widget` at `y = 6px` overlapping Title Bar.
        let modal_y = if self.quick_input_centered {
            ((win_h - modal_h) * 0.5).max(8.0)
        } else {
            6.0
        };

        let is_dark = self.is_dark_theme;
        let font_kinds = self.font_kinds;

        // No outer padding around `VscScrollArea` so the overlay scrollbar sits `0px` edge-flush
        // against the modal border (`ADR-0009` Decision E / `DRS-351`).
        // Exact `--vscode-shadow-xl: 0 0 20px rgba(0, 0, 0, 0.15)` (`quickInput.css:13`, `style.css:71`).
        // Keep `.overflow_hidden()` on the inner column so `cpui` does NOT clip the outer shadow!
        let inner_gap = if is_customize_layout { 0.0 } else { 6.0 };
        let (_, modal_resp) = ui
            .overlay(Place::At(modal_x, modal_y))
            .size(modal_w, modal_h)
            .bg(bg)
            .border(1, border)
            .rounded(modal_radius)
            .shadow(20, 0, cpui::Color::hex(0x000000).alpha(0.15))
            .children_with_response(|ui| {
                ui.container(
                    Style::column()
                        .w_fill()
                        .h_fill()
                        .gap(inner_gap)
                        .rounded(modal_radius)
                        .overflow_hidden(),
                )
                .children(|ui| {
                if !self.notifications_escape_blocked() && !self.notifications.center_open {
                    self.poll_quick_input_keys(ui);
                }
                if !self.quick_input_open {
                    return;
                }

                let header_pt = if is_customize_layout { 3.0 } else { 7.0 };
                let header_px = if is_customize_layout { 6.0 } else { 7.0 };
                ui.container(Style::column().w_fill().px(header_px).pt(header_pt))
                    .children(|ui| {
                if is_customize_layout {
                    // `hide_input = true` title bar (`quickInput.css:113`: centered title, right buttons).
                    ui.container(Style::stack().w_fill().h(27).items_center())
                        .children(|ui| {
                            ui.container(Style::row().w_fill().h(27).center())
                                .children(|ui| {
                                    ui.text(nls.lookup_plain(crate::nls::keys::CUSTOMIZE_LAYOUT_TITLE))
                                        .text_size(12)
                                        .font_semibold()
                                        .text_color(fg);
                                });
                            ui.container(Style::row().w_fill().h(27).pr(0.0).pb(3.0).gap(2).items_center().justify_end())
                                .children(|ui| {
                                    let icons = if is_dark {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    };
                                    let (_, reset_r) = ui
                                        .container(Style::row().size(22, 22).rounded(4).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, "discard", "↺", 15.0, muted);
                                        });
                                    if reset_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    workbench_tooltip(ui, &reset_r, "Restore Defaults", None, Side::Bottom, &self.keymap, when_ctx);
                                    if reset_r.clicked() {
                                        restore_defaults_clicked = true;
                                    }

                                    let (_, close_r) = ui
                                        .container(Style::row().size(22, 22).rounded(4).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, "close", "×", 15.0, muted);
                                        });
                                    if close_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    workbench_tooltip(ui, &close_r, "Close", None, Side::Bottom, &self.keymap, when_ctx);
                                    if close_r.clicked() {
                                        close_btn_clicked = true;
                                    }
                                });
                        });
                } else {
                    let input_out = crate::vsc_ui::VscTextInput::show(
                        ui,
                        &mut self.quick_input_query,
                        placeholder,
                        0.0,
                        true,
                    );
                    let input_resp = input_out.response;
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
                }
                    });

                crate::vsc_ui::VscScrollArea::new()
                    .w_fill()
                    .max_h(list_h)
                    .h(list_h)
                    .px(6.0)
                    .overflow_hidden()
                    .children(ui, |ui| {
                        ui.column().w_fill().pt(1).pb(7).gap(0).children(|ui| {
                            let mut last_group: Option<&'static str> = None;
                            let mut last_inline_group: Option<&'static str> = None;
                            for (idx, item) in items.iter().enumerate() {
                                if let Some(group_label) = item.group
                                    && item.group != last_group
                                {
                                    let group_fg = quick_input_group_header_color(&self.colors);
                                    ui.container(Style::row().w_fill().h(18).px(8).items_center())
                                        .children(|ui| {
                                            ui.text(group_label)
                                                .text_size(10)
                                                .font_semibold()
                                                .text_color(group_fg);
                                        });
                                }
                                last_group = item.group;

                                let show_inline_sep = item.inline_group.is_some()
                                    && item.inline_group != last_inline_group;
                                let inline_sep_label = if show_inline_sep {
                                    item.inline_group
                                } else {
                                    None
                                };
                                let show_sep_border = show_inline_sep && idx > 0;
                                if item.inline_group.is_some() {
                                    last_inline_group = item.inline_group;
                                }

                                let is_selected = idx == self.quick_input_selected;
                                let is_hovered_row = prev_hovered_row == Some(idx);
                                let row_fg = if is_selected { focus_fg } else { fg };
                                let row_muted = if is_selected { focus_fg } else { muted };
                                let row_sep_fg = if is_selected { focus_fg } else { sep_fg };
                                let row_highlight_fg = if is_selected {
                                    list_colors.focus_highlight_fg
                                } else {
                                    list_colors.highlight_fg
                                };
                                let is_similar_row = item.inline_group == Some("similar commands");
                                let match_mask = if show_match_highlights && !is_similar_row {
                                    highlight::compute_match_mask(&item.label, &stripped_query)
                                } else {
                                    highlight::MatchMask::EMPTY
                                };
                                let gear_cmd = match item.action {
                                    QuickInputAction::RunCommand(cmd_id)
                                        if is_selected || is_hovered_row =>
                                    {
                                        Some(cmd_id)
                                    }
                                    _ => None,
                                };
                                let mut side_clicked = false;
                                let mut row_gear_clicked = false;
                                let pressed_now = ui.input().pressed || ui.input().down;
                                let resp = ui.key(idx, |ui| {
                                    let icons = if is_dark {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    };
                                    let (_, r) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .h(row_h)
                                                .pl(6.0)
                                                .pr(row_right_pad)
                                                .gap(6.0)
                                                .rounded(row_radius)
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
                                            if show_sep_border && !is_selected {
                                                ui.container(
                                                    Style::row()
                                                        .absolute()
                                                        .left(0.0)
                                                        .right(0.0)
                                                        .top(0.0)
                                                        .h(1.0)
                                                        .bg(sep_border_color),
                                                );
                                            }
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .gap(6.0)
                                                    .items_center()
                                                    .overflow_hidden(),
                                            )
                                            .children(|ui| {
                                                if let Some((ref fpath, flang)) = item.file_icon {
                                                    let resolved = crate::file_icon_for_path(
                                                        icons,
                                                        fpath,
                                                        flang,
                                                    );
                                                    crate::render_resolved_icon(
                                                        ui,
                                                        resolved,
                                                        font_kinds,
                                                        &self.icon_bitmaps,
                                                        14.0,
                                                    );
                                                } else if let Some(icon_name) = item.icon {
                                                    render_codicon(
                                                        ui,
                                                        icons,
                                                        font_kinds,
                                                        icon_name,
                                                        "",
                                                        14.0,
                                                        row_muted,
                                                    );
                                                }
                                                highlight::render_highlighted_label(
                                                    ui,
                                                    &item.label,
                                                    match_mask,
                                                    row_fg,
                                                    row_highlight_fg,
                                                    13.0,
                                                );
                                                if item.checked {
                                                    render_codicon(
                                                        ui,
                                                        icons,
                                                        font_kinds,
                                                        "check",
                                                        "✓",
                                                        13.0,
                                                        row_muted,
                                                    );
                                                }
                                                if !item.detail.is_empty() {
                                                    ui.text(&item.detail)
                                                        .text_size(11)
                                                        .truncate()
                                                        .text_color(row_sep_fg);
                                                }
                                            });
                                            let show_keycaps =
                                                !item.hint.is_empty() && !item.hint_is_plain_text;
                                            let hint_caps: usize = if show_keycaps {
                                                item.hint
                                                    .split_whitespace()
                                                    .map(|step| {
                                                        step.split('+')
                                                            .filter(|p| !p.is_empty())
                                                            .map(|p| {
                                                                let is_mac_mods = p.chars().all(|c| {
                                                                    matches!(c, '⌃' | '⌥' | '⇧' | '⌘')
                                                                });
                                                                if is_mac_mods { p.chars().count() } else { 1 }
                                                            })
                                                            .sum::<usize>()
                                                    })
                                                    .sum()
                                            } else {
                                                0
                                            };
                                            let step_count = item.hint.split_whitespace().count();
                                            let gear_w = if gear_cmd.is_some() { 20.0 } else { 0.0 };
                                            let right_w = if !show_keycaps {
                                                gear_w
                                            } else {
                                                let intra_gaps = hint_caps.saturating_sub(step_count) as f32 * 4.0;
                                                let step_gaps = step_count.saturating_sub(1) as f32 * 10.0;
                                                let hint_w = (hint_caps as f32) * 24.0 + intra_gaps + step_gaps;
                                                hint_w + if gear_cmd.is_some() { 4.0 + 20.0 } else { 0.0 }
                                            };
                                            ui.container(Style::row().min_w(right_w).gap(4.0).items_center().justify_end()).children(|ui| {
                                                if show_keycaps {
                                                    crate::vsc_ui::VscKeybindingLabel::show_with_row_state(
                                                        ui,
                                                        &item.hint,
                                                        is_selected,
                                                        is_hovered_row && !is_selected,
                                                    );
                                                } else if !item.hint.is_empty() {
                                                    ui.text(&item.hint)
                                                        .text_size(11.0)
                                                        .text_color(row_sep_fg);
                                                }
                                                if let Some(sep_label) = inline_sep_label {
                                                    ui.text(sep_label)
                                                        .text_size(11.0)
                                                        .text_color(row_sep_fg);
                                                }
                                                if gear_cmd.is_some() {
                                                    let (_, gear_resp) = ui
                                                        .container(
                                                            Style::row()
                                                                .size(20, 20)
                                                                .rounded(3)
                                                                .center(),
                                                        )
                                                        .hover(|s| {
                                                            s.bg(if pressed_now {
                                                                toolbar_active_bg
                                                            } else {
                                                                hover_bg
                                                            })
                                                        })
                                                        .children_with_response(|ui| {
                                                            render_codicon(
                                                                ui,
                                                                icons,
                                                                font_kinds,
                                                                "settings-gear",
                                                                "⚙",
                                                                13.0,
                                                                row_muted,
                                                            );
                                                        });
                                                    if gear_resp.hovered() {
                                                        ui.set_cursor(CursorIcon::Pointer);
                                                    }
                                                    workbench_tooltip(
                                                        ui,
                                                        &gear_resp,
                                                        "Configure Keybinding",
                                                        None,
                                                        Side::Left,
                                                        &self.keymap,
                                                        when_ctx,
                                                    );
                                                    if gear_resp.clicked() {
                                                        row_gear_clicked = true;
                                                    }
                                                }
                                                if item.supports_open_to_side
                                                    && (is_selected || is_hovered_row)
                                                {
                                                    let (_, side_resp) = ui
                                                        .container(
                                                            Style::row().size(20, 20).rounded(3).center(),
                                                        )
                                                        .hover(|s| s.bg(hover_bg))
                                                        .children_with_response(|ui| {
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
                                        });
                                    r
                                });
                                if let QuickInputAction::RunCommand(cmd_id) = item.action {
                                    let mut cfg_id = 0usize;
                                    let mut copy_id = 0usize;
                                    let chosen = crate::vsc_ui::vsc_context_menu(ui, &resp, |menu| {
                                        cfg_id = menu.item("Configure Keybinding").id();
                                        menu.separator();
                                        copy_id = menu.item("Copy Command ID").id();
                                    });
                                    if chosen == Some(cfg_id) && cfg_id != 0 {
                                        gear_clicked_cmd = Some(cmd_id);
                                    } else if chosen == Some(copy_id) && copy_id != 0 {
                                        copy_cmd_id = Some(cmd_id);
                                    }
                                }
                                if is_selected && is_customize_layout {
                                    ui.scroll_into_view(&resp);
                                }
                                if resp.hovered() {
                                    next_hovered_row = Some(idx);
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if row_gear_clicked && let Some(cmd_id) = gear_cmd {
                                    gear_clicked_cmd = Some(cmd_id);
                                } else if side_clicked {
                                    clicked_action = Some(item.action.clone().into_open_to_side());
                                } else if resp.clicked() {
                                    clicked_action = Some(item.action.clone());
                                }
                            }
                        });
                    });
                });
            });

        if prev_hovered_row != next_hovered_row {
            QUICK_INPUT_HOVERED_ROW.with(|c| c.set(next_hovered_row));
            ui.request_repaint();
        }
        self.last_quick_input_rect = Some(modal_resp.rect());

        if let Some(cmd_id) = copy_cmd_id {
            self.clipboard_mirror = Some(cmd_id.0.to_owned());
            self.close_quick_input(false);
            return;
        }
        if let Some(cmd_id) = gear_clicked_cmd {
            self.close_quick_input(false);
            self.open_keybindings_editor();
            self.keybindings_editor.query = cmd_id.0.to_owned();
            self.keybindings_editor.mark_dirty();
            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
            return;
        }
        if restore_defaults_clicked {
            customize_layout::restore_default_layout(self);
        }
        if close_btn_clicked {
            self.close_quick_input(true);
            return;
        }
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
