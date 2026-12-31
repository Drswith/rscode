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

use super::scrollbar::{self, List};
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

    // Response::rect() is empty on the opening frame. Use the incoming overlay bounds.
    pub(super) fn enter_picker_hover(&self, ui: &Ui<'_>, bounds: cpui::Rect) {
        if self.last_quick_input_rect.is_none() {
            crate::vsc_ui::VscHoverTooltip::enter_surface(ui, bounds);
        }
    }

    pub(super) fn quick_input_top(&self, window_h: f32, picker_h: f32) -> f32 {
        // quickInputController.ts snaps the top edge to 25% regardless of list length.
        if self.quick_input_centered {
            // Match cpui's Place::At inset so glass and hit testing use the drawn origin.
            (window_h * 0.25).round().clamp(4.0, (window_h - picker_h - 4.0).max(4.0))
        } else {
            6.0
        }
    }

    pub(crate) fn render_quick_input(&mut self, ui: &mut Ui<'_>) {
        self.dismiss_outside_picker(ui);
        if !self.quick_input_open {
            scrollbar::fade(ui, List::Closed);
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
        // Live Electron `1.151.1` places `.quick-input-widget` (`602px`) at `x=340, y=6`.
        let modal_x = ((win_w - inner_w) * 0.5).round();
        let controller = self.quick_input_mode;
        if let QuickInputMode::TerminalIcon(id) = controller {
            self.render_terminal_icon_picker(ui, id);
            return;
        }
        let is_customize_layout = controller == QuickInputMode::CustomizeLayout;

        let pointer = ui.pointer();
        let mut event = ui.local_mut("quick-input-key", super::keys::PickerKey::default, std::mem::take);
        let keyboard = event.key.is_some() || !ui.input().keys.is_empty() || !ui.input().text.is_empty();
        let (prev, enabled) = ui.local("quick-input-pointer", || (pointer, false));
        let mut edit_menu = false;
        let pointer_enabled = ui.window_focused() && self.picker_in_front(ui);
        let opened_by_mouse = self.last_quick_input_rect.is_none() && ui.input().released;
        let hover_enabled = !keyboard && pointer_enabled
            && (enabled || opened_by_mouse || crate::focus_zone::pointer_action(ui, prev));
        ui.local_mut("quick-input-pointer", || (pointer, false), |s| *s = (pointer, hover_enabled));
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
        // Input queued before the scan completed must not execute an unseen task.
        let new_tasks = matches!(items.first().map(|i| &i.action),
            Some(QuickInputAction::RunTask(_, generation))
                if ui.local_mut("shown-tasks", || None, |last| last.replace(*generation) != Some(*generation)));
        if new_tasks && event.key == Some(cpui::Key::Enter) {
            event.key = None;
        }

        let nls = std::sync::Arc::clone(&self.nls_catalog);
        let placeholder = highlight::placeholder(self.quick_input_mode, &nls);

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

        let (mut forget_command, mut hint, mut selection) = (None, None, None);
        // Two strokes with up to four modifiers and one key each.
        let mut caps = [cpui::Rect::default(); 10];
        let mut cap_count = 0;
        // quickInputController.ts updateLayout, quickInputList.ts layout: partial next row.
        let row_h = 22.0_f32;
        let group_h = 30.0; // QuickInputItemDelegate.getHeight for a full-row separator.
        let max_h = (win_h * 0.4 / 44.0).floor() * 44.0 + 6.0;
        let raw_h = items.len() as f32 * row_h + group_header_count as f32 * group_h;
        let list_h = raw_h.max(row_h).min(max_h);
        // quickInput.css: title line, vertical padding and Modern titlebar inset.
        let title_h = 13.0 * 1.4 + 6.0 + if modern_ui { 2.0 } else { 0.0 };
        let move_title_h = if controller == QuickInputMode::MoveViewDestination { title_h } else { 0.0 };
        let header_h = if is_customize_layout {
            // title line + padding + hidden-input margin + Modern titlebar inset + border
            title_h + 5.0
        } else {
            39.0 + move_title_h
        };
        let bottom = if is_customize_layout { 12.0 } else { 8.0 };
        let modal_h = header_h + list_h + bottom;
        let modal_y = self.quick_input_top(win_h, modal_h);
        self.enter_picker_hover(ui, cpui::Rect::new(modal_x, modal_y, modal_w, modal_h));

        // quickInput.css clips the partial last row at the outer edge of the list padding.
        let padding = 7.0;
        let viewport = (header_h + list_h + padding).round() - header_h;
        let list_rect = crate::vsc_ui::pixel_bounds(cpui::Rect::new(modal_x + 1.0, modal_y + header_h, inner_w, viewport));
        let list = if raw_h <= list_h {
            List::Fits
        } else if hover_enabled && pointer.is_some_and(|(x, y)| list_rect.contains(x, y)) {
            List::Hovered(raw_h)
        } else {
            List::Idle(raw_h)
        };
        let fade = scrollbar::fade(ui, list);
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
                self.poll_quick_input_keys(event, items, (list_h / row_h).max(1.) as usize);
                if !self.quick_input_open {
                    return;
                }

                let header_px = if is_customize_layout { 0.0 } else { 6.0 };
                if let Some(view) = &self.view_containers.moving_view {
                    ui.container(Style::row().absolute().top(1).left(1).right(1).h(title_h).center()
                        .rounded_t(modal_radius).bg(to_cpui_color(self.colors.quick_input_title_bg)))
                        .children(|ui| {
                            ui.text(format_args!("View: Move {}", Self::move_view_label(view, &nls)))
                                .text_size(13).text_color(fg);
                        });
                }
                ui.container(Style::column().w_fill().px(header_px).pt(header_px + 1.0 + move_title_h))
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
                                    crate::vsc_ui::VscHoverTooltip::show_mouse_label(ui, &reset_r, "Restore Defaults");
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
                                    crate::vsc_ui::VscHoverTooltip::show_mouse_label(ui, &close_r, "Close");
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
                    // cpui keeps composite focus while the menu owns the keys. Escape and
                    // edit actions return the text input to the keyboard.
                    if input_resp.secondary_clicked() {
                        ui.clear_focus();
                    }
                    edit_menu = input_resp.secondary_clicked()
                        || (input_resp.focused() && ui.ime_on(&input_resp).is_none());
                    // inputBox.ts keeps the placeholder as the mouse tooltip even with a value.
                    if hover_enabled && !input_resp.changed() {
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

                // layoutActions.ts:1531,1542 uses one normal space on either side of the label.
                let space = ui.font_system().measure(crate::vsc_ui::system_font::system_font(), " ");
                let stripped_query = strip_mode_prefix(&self.quick_input_query);
                let show_match_highlights = !is_customize_layout && controller != QuickInputMode::GotoLine
                    && !stripped_query.is_empty();
                // The old rows are still in this frame when typing or accepting replaces the list.
                let row_pointer = pointer_enabled && query_changed_to.is_none() && self.quick_input_mode == controller;
                let (_, list) = crate::vsc_ui::VscScrollArea::new()
                    .w_fill()
                    .settings_tree(false)
                    .list_padding_bottom(padding)
                    .resume_fade(fade)
                    .sticky_header(modern_ui || is_dark)
                    .max_h(viewport)
                    .h(viewport)
                    .px(6.0)
                    .overflow_hidden()
                    .children_with_response(ui, |ui| {
                        ui.column().w_fill().pb(padding).gap(0).children(|ui| {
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

                                let view_group = controller == QuickInputMode::MoveView && !item.hint.is_empty();
                                let inline_sep_label = if view_group { Some(item.hint.as_str()) } else {
                                    item.inline_group.filter(|_| item.inline_group != last_inline_group)
                                };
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
                                                        if let QuickInputAction::TerminalColor(_, Some(i)) = item.action {
                                                            to_cpui_color(self.colors.terminal_ansi[i])
                                                        } else if icon_name.starts_with("symbol-") {
                                                            to_cpui_color(self.colors.symbol_icon_fg(icon_name))
                                                        } else {
                                                            row_icon
                                                        },
                                                    );
                                                }
                                                if item.icon.is_some() {
                                                    ui.container(Style::row().w(if is_customize_layout { space } else { 6.0 }));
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
                                                    if is_customize_layout {
                                                        ui.container(Style::row().w(space));
                                                    }
                                                    render_codicon(ui, icons, font_kinds, "check", "✓", 16.0, row_icon);
                                                }
                                                if !item.detail.is_empty() {
                                                    // iconlabel.css: 90% description on the name baseline.
                                                    let gap = 12.0 * 0.5; // iconlabel.css: margin-left: 0.5em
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
                                                    crate::vsc_ui::VscKeybindingLabel::show_with_bounds(
                                                        ui, &item.hint, is_selected, is_hovered_row && !is_selected, |rect| {
                                                            if is_selected && cap_count < caps.len() {
                                                                caps[cap_count] = rect;
                                                                cap_count += 1;
                                                            }
                                                        },
                                                    );
                                                } else if !view_group && !item.hint.is_empty() {
                                                    ui.text(&item.hint)
                                                        .text_size(11.0)
                                                        .text_color(row_sep_fg);
                                                }
                                                if let Some(sep_label) = inline_sep_label {
                                                    let font = highlight::SEPARATOR_FONT;
                                                    let width = ui.font_system().measure(font, sep_label);
                                                    ui.text(sep_label).w(if show_keycaps { width.round() } else { width.ceil() })
                                                        .font(font.kind).text_size(font.size)
                                                        .text_color(row_sep_fg);
                                                }
                                                let mut action_button = |icon: &str, tip: &str| {
                                                    let (_, button) = ui.container(
                                                        Style::row().size(20, 20).rounded(3).center(),
                                                    ).hover(|s| s.bg(if pressed_now { toolbar_active_bg } else { hover_bg }))
                                                    .children_with_response(|ui| {
                                                        render_codicon(ui, icons, font_kinds, icon, "", 16.0, if is_customize_layout { crate::vsc_ui::codicon_ink(row_icon) } else { row_icon });
                                                    });
                                                    if row_pointer && button.hovered() {
                                                        ui.set_cursor(CursorIcon::Pointer);
                                                    }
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
                                if is_selected {
                                    selection = Some(resp.rect());
                                }
                                if let QuickInputAction::RunCommand(cmd_id) = item.action {
                                    let mut cfg_id = 0usize;
                                    let mut copy_id = 0usize;
                                    let chosen = crate::vsc_ui::vsc_context_menu(ui, &resp, |menu| {
                                        cfg_id = menu.item("Configure Keybinding").id();
                                        menu.separator();
                                        copy_id = menu.item("Copy Command ID").id();
                                    });
                                    if chosen == Some(cfg_id) {
                                        gear_clicked_cmd = Some(cmd_id);
                                    } else if chosen == Some(copy_id) {
                                        copy_cmd_id = Some(cmd_id);
                                    }
                                }
                                if is_selected && (self.last_quick_input_rect.is_none() || old_selection != idx || query_changed_to.is_some()) {
                                    ui.scroll_into_view(&resp);
                                }
                                let inside = pointer.is_none_or(|(x, y)| {
                                    crate::vsc_ui::hit::visible_bounds(resp.rect(), list_rect).contains(x, y)
                                });
                                // list.css assigns the cursor to the hit row independently of keyboard selection.
                                if row_pointer && inside && resp.hovered() {
                                    if hover_enabled {
                                        next_hovered_row = Some(idx);
                                    }
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if !inside && ui.input().released {
                                    continue;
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
                    let scene = selection.filter(|_| modern_ui).and_then(|row| {
                        Some(crate::vsc_ui::tooltip::InputBackdrop {
                            row, surface: bg, selection: focus_bg, caps: &caps[..cap_count], opacity: super::glass::opacity(self)?,
                        })
                    });
                    crate::vsc_ui::VscHoverTooltip::show_input_hint(ui, &input, rect, placeholder, scene);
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
        ui.local_mut("picker-edit-menu", || false, |open| *open = edit_menu);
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
            if next_mode == QuickInputMode::GotoLine
                && let Some(items) = self.cached_quick_input_items(ui)
            {
                self.preview_line_item(&items);
            } else if next_mode == QuickInputMode::CategorizedSymbols {
                self.peek_selected_line();
            } else {
                self.finish_peek(true);
            }
        }
        if let Some(q) = ws_symbol_query {
            self.request_workspace_symbols_live(&q);
        }
        if !new_tasks && let Some(action) = clicked_action {
            self.apply_quick_input_action(action);
        }
        // quickInputController.ts:742–787 clears the previous controller's rows.
        if self.quick_input_mode != controller && query_changed_to.is_none() {
            scrollbar::fade(ui, if self.quick_input_open { List::Fits } else { List::Closed });
        }
    }
}

#[test]
fn stationary_picker_cursor_tracks_visible_rows_without_keyboard_hover() {
    use cpui::Key;
    use cpui_test::{Harness, Role, Setup};

    let mut h = Harness::with(
        Setup::new().size(1024, 800).fonts(cpui_test::fonts()).motion(false),
        WorkbenchApp::new(Vec::new()),
    );
    h.app.open_quick_input(QuickInputMode::MoveView, String::new());
    h.settle();
    let rect = h.app.quick_input_rect().unwrap();
    let row = |label: &str| h.all(Role::Label).into_iter().find(|e| {
        let (x, y) = e.center();
        e.name() == Some(label) && rect.contains(x, y)
    }).unwrap().center();
    let first = row("Folders");
    h.move_to(row("Outline"));
    h.settle();
    assert_eq!(QUICK_INPUT_HOVERED_ROW.with(Cell::get), Some(1));
    h.key(Key::Down);
    h.settle();
    assert_eq!(h.frame().cursor, CursorIcon::Pointer);
    assert_eq!(QUICK_INPUT_HOVERED_ROW.with(Cell::get), None);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(h.app.quick_input_mode, QuickInputMode::MoveViewDestination);
    assert_eq!(h.frame().cursor, CursorIcon::Pointer);
    assert_eq!(h.app.quick_input_selected, 0);
    h.type_text("no matching destination");
    h.settle();
    assert!(h.app.quick_input_items().is_empty());
    assert_ne!(h.frame().cursor, CursorIcon::Pointer);

    // list.css applies the cursor to the list row even if its command cannot run.
    h.app.open_quick_input(QuickInputMode::Commands, ">Git: Open Changes".into());
    h.settle();
    let items = h.app.quick_input_items();
    let QuickInputAction::RunCommand(cmd) = items[0].action else { panic!("expected a command") };
    assert!(!h.app.command_enabled(cmd));
    h.move_to(first);
    h.settle();
    assert_eq!(QUICK_INPUT_HOVERED_ROW.with(Cell::get), Some(0));
    assert_eq!(h.frame().cursor, CursorIcon::Pointer);
    h.key(Key::Down);
    h.settle();
    assert_eq!(h.frame().cursor, CursorIcon::Pointer);
}
