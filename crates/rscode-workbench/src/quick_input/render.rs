//! Floating Quick Input modal renderer with group headers, `Open to the Side` row icons,
//! and scrollable `hide_input` `Customize Layout...` mode (`DRS-320`, `DRS-325`).
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/platform/quickinput/browser/media/quickInput.css` (`602px` outer /
//!   `600px` inner width, `y=6px`, `8px` Modern / `12px` Classic radius, `13px` list rows,
//!   `4px` Modern / `3px` Classic row radius, `22px` row height)
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css:10` (`92%`
//!   fallback, Electron sets 80% via layoutService.ts)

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
        a: (0.7_f32 * 255.0).round() as u8,
        ..colors.quick_input_fg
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
            super::scrollbar::fade(ui, None, false);
            self.last_quick_input_rect = None;
            return;
        }
        let pal = VscPalette::current();
        let modern_ui = pal.modern_ui;
        let bg = to_cpui_color(self.colors.quick_input_bg);
        let shadow = pal.widget_shadow.alpha(0.15);
        let fg = to_cpui_color(self.colors.quick_input_fg);
        let icon_fg = to_cpui_color(self.colors.icon_fg);
        let border = to_cpui_color(self.colors.widget_border);
        let focus_bg = to_cpui_color(self.colors.quick_input_list_focus_bg);
        let focus_fg = to_cpui_color(self.colors.quick_input_list_focus_fg);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let list_colors = list_focus_colors_for_theme(&self.active_theme);
        let toolbar_active_bg = pal.toolbar_active_bg;
        let sep_fg = quick_input_group_header_color(&self.colors);
        let sep_border_color = to_cpui_color(self.colors.picker_group_border);
        let modal_radius: f32 = if modern_ui { 8.0 } else { 12.0 };
        let row_radius = if modern_ui { 4.0 } else { 3.0 };
        // quickInput.css and modernUI/padding.css: entry padding + label margin.
        let entry_pad = if modern_ui { 4.0 } else { 6.0 };
        let prev_hovered_row = QUICK_INPUT_HOVERED_ROW.with(Cell::get);
        let mut next_hovered_row: Option<usize> = None;
        let when_ctx = self.when_context();

        let (win_w, win_h) = ui.window_size();
        // `live-dom.json`: `.quick-input-widget` outer box is `602px` (`600px` inner + `2px` border).
        let inner_w = (win_w * 0.62).min(600.0);
        let modal_w = inner_w + 2.0;
        let modal_x = ((win_w - inner_w) * 0.5).round();
        let is_customize_layout = self.quick_input_mode == QuickInputMode::CustomizeLayout;

        let pointer = ui.pointer();
        let pointer_action = ui.input().pressed || ui.input().scroll != 0.0;
        let hover_enabled = ui.local_mut("quick-input-pointer", || pointer, |start| {
            if pointer_action || *start != pointer {
                *start = None;
            }
            start.is_none()
        });
        let cached = self.cached_quick_input_items(ui);
        let picks;
        let items = if let Some(items) = &cached {
            items.as_slice()
        } else {
            picks = self.quick_input_items();
            picks.as_slice()
        };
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

        let group_header_count = items.iter().enumerate().filter(|(idx, item)| {
            item.group.is_some() && (*idx == 0 || items[*idx - 1].group != item.group)
        }).count();

        let mut clicked_action: Option<QuickInputAction> = None;
        let mut gear_clicked_cmd: Option<rscode_workspace::CommandId> = None;
        let mut copy_cmd_id: Option<rscode_workspace::CommandId> = None;
        let mut restore_defaults_clicked = false;
        let mut close_btn_clicked = false;
        let mut ws_symbol_query: Option<String> = None;
        let mut query_changed_to: Option<QuickInputMode> = None;

        let (mut forget_command, mut hint, mut caps) = (None, None, None);
        // quickInputController.ts updateLayout, quickInputList.ts layout: partial next row.
        let row_h = 22.0_f32;
        let group_h = 30.0; // QuickInputItemDelegate.getHeight for a full-row separator.
        let max_h = (win_h * 0.4 / 44.0).floor() * 44.0 + 6.0;
        let raw_h = items.len() as f32 * row_h + group_header_count as f32 * group_h;
        let list_h = raw_h.max(row_h).min(max_h);
        let header_h = if is_customize_layout {
            // title line + padding + hidden-input margin + Modern titlebar inset + border
            13.0 * 1.4 + 6.0 + 4.0 + if modern_ui { 3.0 } else { 1.0 }
        } else {
            39.0
        };
        let bottom = if is_customize_layout { 12.0 } else { 8.0 };
        let modal_h = header_h + list_h + bottom;
        // Live Electron `1.151.1` anchors `.quick-input-widget` at `y = 6px` overlapping Title Bar.
        let modal_y = if self.quick_input_centered {
            ((win_h - modal_h) * 0.5).max(8.0)
        } else {
            6.0
        };

        let list_rect = cpui::Rect::new(modal_x + 1.0, modal_y + header_h, inner_w, list_h);
        let fade = super::scrollbar::fade(ui, (raw_h > list_h).then_some(list_rect), hover_enabled);
        let is_dark = self.is_dark_theme;
        let font_kinds = self.font_kinds;

        let inner_gap = if is_customize_layout { 4.0 } else { 6.0 };
        let (_, modal_resp) = ui
            .overlay(Place::At(modal_x, modal_y))
            .size(modal_w, modal_h)
            // style.css shadow-xl, same Gaussian corner approximation as floating_menu.
            .rounded((modal_radius.powi(2) + 2.0 * (20.0_f32 / 2.0).powi(2)).sqrt())
            .shadow(20, 0, shadow)
            .children_with_response(|ui| {
                ui.container(Style::row().absolute().inset(0).bg(bg).border(1, border).rounded(modal_radius));
                ui.container(
                    Style::column()
                        .w_fill()
                        .h_fill()
                        .px(1) // keep the scroll track inside widget.border
                        .gap(inner_gap)
                        .rounded(modal_radius)
                        .overflow_hidden(),
                )
                .children(|ui| {
                if modern_ui {
                    super::glass::paint(self, ui, cpui::Rect::new(modal_x + 1.0, modal_y + 1.0, inner_w, modal_h - 2.0));
                }
                let old_selection = self.quick_input_selected;
                if !self.notifications_escape_blocked() && !self.notifications.center_open {
                    self.poll_quick_input_keys(ui, items);
                }
                if !self.quick_input_open {
                    return;
                }

                let header_px = if is_customize_layout { 0.0 } else { 6.0 };
                ui.container(Style::column().w_fill().px(header_px).pt(header_px + 1.0))
                    .children(|ui| {
                if is_customize_layout {
                    // `hide_input = true` title bar (`quickInput.css:113`: centered title, right buttons).
                    ui.container(Style::stack().w_fill().h(header_h - 5.0).rounded_t(modal_radius).pt(if modern_ui { 2 } else { 0 }).px(4).bg(to_cpui_color(self.colors.quick_input_title_bg)).items_center())
                        .children(|ui| {
                            ui.container(Style::row().w_fill().h_fill().pr(48).center())
                                .children(|ui| {
                                    ui.text(nls.lookup_plain(crate::nls::keys::CUSTOMIZE_LAYOUT_TITLE))
                                        .text_size(13)
                                        .text_color(fg);
                                });
                            ui.container(Style::row().w_fill().h_fill().gap(4).items_center().justify_end())
                                .children(|ui| {
                                    let icons = if is_dark {
                                        &self.icon_theme_dark
                                    } else {
                                        &self.icon_theme_light
                                    };
                                    let (_, reset_r) = ui
                                        .container(Style::row().size(20, 20).rounded(4).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, "discard", "↺", 16.0, icon_fg);
                                        });
                                    if reset_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    workbench_tooltip(ui, &reset_r, "Restore Defaults", None, Side::Bottom, &self.keymap, when_ctx);
                                    if reset_r.clicked() {
                                        restore_defaults_clicked = true;
                                    }

                                    let (_, close_r) = ui
                                        .container(Style::row().size(20, 20).rounded(4).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, "close", "×", 16.0, icon_fg);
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
                    let input_out = ui.stack().w_fill().children(|ui| {
                        highlight::filter_input(ui, &mut self.quick_input_query, placeholder)
                    });
                    let input_resp = input_out.response;
                    if self.quick_input_query.is_empty() {
                        hint = Some((input_resp, input_out.outer_rect));
                    }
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

                // layoutActions.ts inserts a normal space in the inline icon label.
                let space = crate::vsc_ui::floating_menu::text_width(ui, " ");
                let stripped_query = strip_mode_prefix(&self.quick_input_query);
                let show_match_highlights = !is_customize_layout && !stripped_query.is_empty();
                // quickInput.css: the list clips at the padding edge, below its 7px bottom padding.
                let viewport = (header_h + list_h + 7.0).round() - header_h;
                let (_, list) = crate::vsc_ui::VscScrollArea::new()
                    .w_fill()
                    .settings_tree(false)
                    .resume_fade(fade)
                    .sticky_header(modern_ui || is_dark)
                    .max_h(viewport).h(viewport)
                    .px(6.0)
                    .overflow_hidden()
                    .children_with_response(ui, |ui| {
                        ui.column().w_fill().pb(7).gap(0).children(|ui| {
                            let mut last_group: Option<&'static str> = None;
                            let mut last_inline_group: Option<&'static str> = None;
                            for (idx, item) in items.iter().enumerate() {
                                if let Some(group_label) = item.group
                                    && item.group != last_group
                                {
                                    let group_fg = quick_input_group_header_color(&self.colors);
                                    ui.container(Style::row().w_fill().h(group_h).px(6).items_center())
                                        .children(|ui| {
                                            ui.text(group_label)
                                                .text_size(12)
                                                .font_semibold()
                                                .text_color(group_fg);
                                        });
                                }
                                last_group = item.group;

                                let inline_sep_label = item.inline_group.filter(|_| item.inline_group != last_inline_group);
                                let show_sep_border = inline_sep_label.is_some() && idx > 0;
                                if item.inline_group.is_some() {
                                    last_inline_group = item.inline_group;
                                }

                                let is_selected = idx == self.quick_input_selected;
                                let is_hovered_row = hover_enabled && prev_hovered_row == Some(idx);
                                let row_fg = if is_selected { focus_fg } else { fg };
                                let row_icon = if is_selected {
                                    to_cpui_color(self.colors.quick_input_focus_icon_fg
                                        .or(self.colors.list_active_icon_fg).unwrap_or(self.colors.quick_input_list_focus_fg))
                                } else {
                                    icon_fg
                                };
                                let row_sep_fg = if is_selected { focus_fg } else { sep_fg };
                                let row_highlight_fg = if is_selected {
                                    list_colors.focus_highlight_fg
                                } else {
                                    list_colors.highlight_fg
                                };
                                let is_similar_row = item.inline_group == Some("similar commands");
                                let match_mask = if show_match_highlights && !is_similar_row {
                                    highlight::compute_match_mask(&item.label, stripped_query)
                                } else {
                                    highlight::MatchMask::EMPTY
                                };
                                let gear_cmd = match item.action {
                                    QuickInputAction::RunCommand(cmd_id)
                                        if self.quick_input_mode == QuickInputMode::Commands && (is_selected || is_hovered_row) =>
                                    {
                                        Some(cmd_id)
                                    }
                                    _ => None,
                                };
                                // quickInput.css: action bar margin plus the last button,
                                // separator or keybinding margin. Modern removes both margins.
                                let trailing = if modern_ui { 0.0 } else if gear_cmd.is_some() || inline_sep_label.is_some() {
                                    4.0 + 4.0
                                } else { 4.0 + 8.0 };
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
                                                .pl(entry_pad + 5.0)
                                                .pr(entry_pad + trailing)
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
                                        .hover(|s| if is_selected || !hover_enabled { s } else { s.bg(hover_bg) })
                                        .children_with_response(|ui| {
                                            if is_customize_layout && is_selected {
                                                ui.container(Style::row().absolute().left(0).right(0).top(0).bottom(0)
                                                    .rounded(row_radius).border(1, list_colors.focus_border));
                                            }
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
                                                    .pt(if show_sep_border { 1 } else { 0 })
                                                    .gap(0)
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
                                                    // quickInput.css: 16px file icon and 6px trailing space.
                                                    ui.row().w(22).children(|ui| {
                                                        crate::render_resolved_icon(ui, resolved, font_kinds, &self.icon_bitmaps, 16.0);
                                                    });
                                                } else if let Some(icon_name) = item.icon {
                                                    render_codicon(
                                                        ui,
                                                        icons,
                                                        font_kinds,
                                                        icon_name,
                                                        "",
                                                        16.0,
                                                        if icon_name.starts_with("symbol-") {
                                                            to_cpui_color(self.colors.symbol_icon_fg(icon_name))
                                                        } else {
                                                            row_icon
                                                        },
                                                    );
                                                }
                                                if item.icon.is_some() {
                                                    ui.container(Style::row().w(if is_customize_layout { space.round() } else { 6.0 }));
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
                                                    // Snap the leading space only. Keep both spaces' combined advance.
                                                    if is_customize_layout {
                                                        ui.container(Style::row().w(2.0 * space - space.round()));
                                                    }
                                                    render_codicon(ui, icons, font_kinds, "check", "✓", 16.0, row_icon);
                                                }
                                                if !item.detail.is_empty() {
                                                    // iconlabel.css: 90% description on the name baseline.
                                                    let gap = highlight::description_gap(ui, &item.label, !match_mask.is_empty());
                                                    ui.row().pl(gap).pt(2).children(|ui| {
                                                        let opacity = if is_selected { 1.0 } else if is_dark { 0.7 } else { 0.95 };
                                                        let align = if item.file_icon.is_some() { cpui::Align::Start } else { cpui::Align::Center };
                                                        ui.text(&item.detail).text_size(12).text_align(align).truncate().text_color(row_fg.alpha(row_fg.a * opacity));
                                                    });
                                                }
                                            });
                                            let show_keycaps = !item.hint.is_empty() && !item.hint_is_plain_text;
                                            let gap = if modern_ui || !show_keycaps { 4.0 } else { 8.0 };
                                            // quickInput.css: only the action bar has margin-top. A separator adds its own border.
                                            let inset = !is_customize_layout || show_sep_border || is_selected || is_hovered_row;
                                            ui.container(Style::row().gap(gap).pt(if inset { 1 } else { 0 }).items_center().justify_end()).children(|ui| {
                                                if show_keycaps {
                                                    let keys = crate::vsc_ui::VscKeybindingLabel::show_with_row_state(
                                                        ui, &item.hint, is_selected, is_hovered_row && !is_selected,
                                                    );
                                                    if idx == 0 { caps = Some(keys.rect()); }
                                                } else if !item.hint.is_empty() {
                                                    ui.text(&item.hint)
                                                        .text_size(11.0)
                                                        .text_color(row_sep_fg);
                                                }
                                                if let Some(sep_label) = inline_sep_label {
                                                    let width = ui.font_system().measure(cpui::Font::ui(11.0), sep_label);
                                                    ui.text(sep_label).w(if show_keycaps { width.round() } else { width.ceil() })
                                                        .text_size(11.0)
                                                        .text_color(row_sep_fg);
                                                }
                                                let mut action_button = |icon: &str, tip: &str| {
                                                    let (_, button) = ui.container(
                                                        Style::row().size(20, 20).rounded(3).center(),
                                                    ).hover(|s| s.bg(if pressed_now { toolbar_active_bg } else { hover_bg }))
                                                    .children_with_response(|ui| {
                                                        render_codicon(ui, icons, font_kinds, icon, "", 16.0, if is_customize_layout { crate::vsc_ui::codicon_ink(row_icon) } else { row_icon });
                                                    });
                                                    workbench_tooltip(ui, &button, tip, None, Side::Left, &self.keymap, when_ctx);
                                                    button.clicked()
                                                };
                                                if let Some(id) = gear_cmd {
                                                    row_gear_clicked = action_button("gear", "Configure Keybinding");
                                                    if item.inline_group == Some("recently used")
                                                        && action_button("close", "Remove from Recently Used") {
                                                        forget_command = Some(id);
                                                    }
                                                } else if is_selected || is_hovered_row {
                                                    if item.supports_open_to_side {
                                                        side_clicked = action_button("split-horizontal", "Open to the Side");
                                                    } else if let QuickInputAction::CustomizeLayout(action) = item.action
                                                        && let Some(icon) = customize_layout::visibility_icon(self, action)
                                                        && action_button(icon, &item.label) {
                                                        clicked_action = Some(item.action.clone());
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
                                if is_selected && (self.last_quick_input_rect.is_none() || old_selection != idx || query_changed_to.is_some()) {
                                    ui.scroll_into_view(&resp);
                                }
                                if hover_enabled && resp.hovered() {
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
                if let Some((input, rect)) = hint {
                    let first = items.first().filter(|item| self.quick_input_selected == 0 && item.group.is_none()).map(|_| focus_bg);
                    crate::vsc_ui::VscHoverTooltip::show_input_hint(ui, &input, rect, placeholder, first, |ui, card| {
                        if let Some(keys) = caps { super::glass::hint_keys(ui, keys, card, pal); }
                    });
                }
                if !modern_ui && is_dark && ui.scroll_metrics(&list).is_some_and(|m| m.offset > 0.0) {
                    crate::vsc_ui::scroll_area::scroll_shadow(ui, header_h, 1.0, pal.scrollbar_shadow);
                }
                });
            });

        if prev_hovered_row != next_hovered_row {
            QUICK_INPUT_HOVERED_ROW.with(|c| c.set(next_hovered_row));
            ui.request_repaint();
        }
        self.last_quick_input_rect = Some(modal_resp.rect());

        if let Some(id) = forget_command {
            super::commands::forget(id);
            ui.request_repaint();
            return;
        }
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
