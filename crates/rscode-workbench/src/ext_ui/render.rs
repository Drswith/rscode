//! Pure-CPU rendering for extension UI primitives (`zero WebView`, zero steady allocs).

use std::collections::HashMap;

use cpui::{CursorIcon, Key, Place, Side, Style, Ui};
use cpui_render::{Font, Frame};
use rscode_core::TextBuffer;
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{KeychordMachine, WhenContext};

use crate::editor_canvas::{EDITOR_FONT_SIZE, EDITOR_TAB_WIDTH, EditorLayout, string_cell_width};
use crate::ext_ui::ExtensionUiState;
use crate::preview::markdown::render_markdown_preview;
use crate::tooltip::workbench_tooltip_owned;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Renders extension-contributed Status Bar badge items.
///
/// Completely skipped when `state.status_bar_items` is empty so M1–M5 snapshots
/// remain pixel-identical.
pub fn render_extension_status_bar_items(
    state: &ExtensionUiState,
    ui: &mut Ui<'_>,
    fg: cpui::Color,
    hover_fg: cpui::Color,
    hover_bg: cpui::Color,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
) -> Option<String> {
    if state.status_bar_items.is_empty() {
        return None;
    }
    let mut clicked_cmd = None;
    for (idx, item) in state.status_bar_items.iter().enumerate() {
        let key = 0x5b00_1000_u64 + idx as u64;
        let last_rect = ui.local_mut(key, || cpui::Rect::new(0.0, 0.0, 0.0, 0.0), |r| *r);
        let hovered = ui
            .input()
            .pointer
            .is_some_and(|(px, py)| last_rect.w > 0.0 && last_rect.contains(px, py));
        let item_fg = if hovered { hover_fg } else { fg };
        let (_, resp) = ui
            .container(Style::row().px(4).h(21).items_center())
            .hover(|s| s.bg(hover_bg))
            .active(|s| if item.command.is_some() { crate::status_bar::pressed_item(s) } else { s })
            .children_with_response(|ui| {
                ui.text(item.text.as_str()).text_size(11).text_color(item_fg);
            });
        let rect = resp.rect();
        if rect.w > 0.0 && rect != last_rect {
            ui.local_mut(key, || rect, |r| *r = rect);
        }
        if let Some(tip) = item.tooltip.as_deref() {
            workbench_tooltip_owned(ui, &resp, tip, None, Side::Top, keymap, when_ctx);
        }
        if resp.hovered() && item.command.is_some() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if crate::vsc_ui::action::button(ui, &resp, "status", item.command.is_some())
            && let Some(cmd) = &item.command
        {
            clicked_cmd = Some(cmd.clone());
        }
    }
    clicked_cmd
}

/// Renders extension-contributed virtual `TreeView` sections inside the Extensions sidebar.
///
/// Returns `Some(command_id)` if the user clicked a row with an associated command.
pub fn render_extension_tree_views(
    state: &mut ExtensionUiState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> Option<String> {
    if state.tree_views.is_empty() {
        return None;
    }
    let fg = to_cpui_color(theme.colors.side_bar_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let mut triggered_command = None;

    for view in &mut state.tree_views {
        let chevron = if view.collapsed {
            "chevron-right"
        } else {
            "chevron-down"
        };
        let (_, hdr_resp) = ui
            .container(Style::row().w_fill().h(22).px(4).gap(4).items_center())
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                render_codicon(ui, icons, font_kinds, chevron, "▸", 12.0, muted);
                ui.text(view.header.as_str())
                    .text_size(11)
                    .font_semibold()
                    .text_color(muted);
            });
        if hdr_resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if hdr_resp.clicked() {
            view.collapsed = !view.collapsed;
        }
        if view.collapsed {
            continue;
        }
        for row in &view.rows {
            let indent = (row.depth as f32) * 12.0 + 8.0;
            let (_, row_resp) = ui
                .container(
                    Style::row()
                        .w_fill()
                        .h(22)
                        .pl(indent)
                        .pr(6)
                        .gap(6)
                        .items_center(),
                )
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    if row.expandable {
                        let ic = if row.expanded {
                            "chevron-down"
                        } else {
                            "chevron-right"
                        };
                        render_codicon(ui, icons, font_kinds, ic, "▸", 11.0, muted);
                    }
                    ui.text(row.label.as_str())
                        .text_size(12)
                        .truncate()
                        .text_color(fg);
                    if let Some(desc) = &row.description {
                        ui.text(desc.as_str())
                            .text_size(11)
                            .truncate()
                            .text_color(muted);
                    }
                });
            if row_resp.hovered() && row.command.is_some() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if row_resp.clicked()
                && let Some(cmd) = &row.command
            {
                triggered_command = Some(cmd.clone());
            }
        }
    }
    triggered_command
}

/// Renders the native pure-CPU QuickPick overlay emitted by `PureCpuExtensionUiOp::ShowQuickPick`.
pub fn render_extension_quick_pick(
    state: &mut ExtensionUiState,
    ui: &mut Ui<'_>,
    window_size: (f32, f32),
    theme: &ThemePackage,
) {
    let Some(qp) = state.active_quick_pick.as_mut() else {
        return;
    };
    if ui.take_key(Key::Escape) {
        state.resolve_quick_pick(None);
        return;
    }
    if ui.take_key(Key::Down) && !qp.items.is_empty() {
        qp.selected = (qp.selected + 1) % qp.items.len();
    }
    if ui.take_key(Key::Up) && !qp.items.is_empty() {
        let len = qp.items.len();
        qp.selected = (qp.selected + len - 1) % len;
    }
    let mut picked: Option<Option<usize>> = None;
    if ui.take_key(Key::Enter) && !qp.items.is_empty() {
        picked = Some(Some(qp.selected));
    }

    let bg = to_cpui_color(theme.colors.quick_input_bg);
    let fg = to_cpui_color(theme.colors.quick_input_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.side_bar_border);
    let sel_bg = to_cpui_color(theme.colors.list_active_selection_bg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);

    let panel_w = 520.0_f32.min((window_size.0 - 40.0).max(260.0));
    let x = ((window_size.0 - panel_w) * 0.5).max(16.0);
    let y = 52.0_f32;
    let selected = qp.selected;

    ui.overlay(Place::At(x, y))
        .w(panel_w)
        .bg(bg)
        .border(1, border)
        .rounded(6)
        .shadow(crate::vsc_ui::SHADOW_MD_BLUR, crate::vsc_ui::SHADOW_MD_OFFSET, crate::vsc_ui::vsc_widget_shadow())
        .overflow_hidden()
        .children(|ui| {
            ui.container(Style::row().w_fill().h(30).px(10).items_center())
                .children(|ui| {
                    ui.text(qp.placeholder.as_str())
                        .text_size(12)
                        .font_semibold()
                        .text_color(muted);
                });
            ui.container(Style::row().w_fill().h(1).bg(border))
                .children(|_| {});
            for (idx, item) in qp.items.iter().enumerate() {
                let row_bg = if idx == selected {
                    sel_bg
                } else {
                    cpui::Color::hex(0x000000).alpha(0.0)
                };
                let (_, resp) = ui
                    .container(
                        Style::row()
                            .w_fill()
                            .h(24)
                            .px(10)
                            .items_center()
                            .bg(row_bg),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.text(item.as_str()).text_size(12).text_color(fg);
                    });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    picked = Some(Some(idx));
                }
            }
        });

    if let Some(choice) = picked {
        state.resolve_quick_pick(choice);
    }
}

/// Renders active pure-CPU Markdown info cards emitted by extensions (zero WebView).
pub fn render_extension_markdown_cards(
    state: &mut ExtensionUiState,
    ui: &mut Ui<'_>,
    window_size: (f32, f32),
    theme: &ThemePackage,
) {
    if state.markdown_cards.is_empty() {
        return;
    }
    let bg = to_cpui_color(theme.colors.quick_input_bg);
    let fg = to_cpui_color(theme.colors.quick_input_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.side_bar_border);
    let card_w = 380.0_f32.min((window_size.0 - 48.0).max(220.0));
    let card_h = 220.0_f32.min((window_size.1 - 120.0).max(120.0));
    let x = (window_size.0 - card_w - 20.0).max(16.0);
    let y = (window_size.1 - card_h - 40.0).max(44.0);
    let mut dismiss_id: Option<String> = None;

    if let Some(card) = state.markdown_cards.last() {
        ui.overlay(Place::At(x, y))
            .size(card_w, card_h)
            .bg(bg)
            .border(1, border)
            .rounded(6)
            .shadow(crate::vsc_ui::SHADOW_MD_BLUR, crate::vsc_ui::SHADOW_MD_OFFSET, crate::vsc_ui::vsc_widget_shadow())
            .overflow_hidden()
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(26)
                        .px(10)
                        .items_center()
                        .justify_between(),
                )
                .children(|ui| {
                    ui.text(card.title.as_str())
                        .text_size(12)
                        .font_semibold()
                        .truncate()
                        .text_color(fg);
                    let (_, close_resp) = ui
                        .container(Style::row().px(4).h(18).center().rounded(3))
                        .children_with_response(|ui| {
                            ui.text("×").text_size(12).text_color(muted);
                        });
                    if close_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if close_resp.clicked() {
                        dismiss_id = Some(card.card_id.clone());
                    }
                });
                ui.container(Style::row().w_fill().h(1).bg(border))
                    .children(|_| {});
                crate::vsc_ui::VscScrollArea::new().fill().px(8.0).py(6.0).children(ui, |ui| {
                    let empty_images = HashMap::new();
                    let _ = render_markdown_preview(ui, &card.cached_doc, &empty_images, None, theme);
                });
            });
    }

    if let Some(id) = dismiss_id {
        state.dismiss_markdown_card(&id);
    }
}

/// Paints semi-transparent inline virtual annotations emitted by extensions via
/// `Frame::cell_text` with zero heap allocations on settled frames.
#[allow(clippy::too_many_arguments)]
pub fn paint_inline_annotations_viewport(
    frame: &mut Frame<'_>,
    rect: cpui::Rect,
    buf: &TextBuffer,
    annotations: &[(u32, String)],
    visible_lines: &[(u32, u32)],
    scroll_x: f32,
    scroll_y: f32,
    cell_w: f32,
    theme: &ThemePackage,
) {
    if annotations.is_empty() || visible_lines.is_empty() {
        return;
    }
    let font = Font::mono(EDITOR_FONT_SIZE);
    let metrics = frame.metrics(font);
    let layout = EditorLayout::compute(buf.line_count().max(1), cell_w);
    let baseline_offset = ((layout.line_h + metrics.ascent - metrics.descent) * 0.5).round();
    let code_x = rect.x + layout.gutter_w;
    let code_clip = cpui::Rect::new(code_x, rect.y, (rect.w - layout.gutter_w).max(0.0), rect.h);
    let code_origin_x = rect.x + layout.code_origin_x - scroll_x;
    let anno_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgba(0x9CDCFE88)
    } else {
        Rgba8::rgba(0x3B6E8C99)
    });

    frame.within(rect, |frame| {
        for &(display_row, line) in visible_lines {
            let start = annotations.partition_point(|(l, _)| *l < line);
            if start >= annotations.len() || annotations[start].0 != line {
                continue;
            }
            let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
            if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
                continue;
            }
            let baseline = row_y + baseline_offset;
            let line_cow = buf.line_cow_without_newline(line);
            let mut col = string_cell_width(line_cow.as_ref(), 0, EDITOR_TAB_WIDTH) + 2;
            for (l, text) in &annotations[start..] {
                if *l != line {
                    break;
                }
                let x = code_origin_x + col as f32 * cell_w;
                let cells = string_cell_width(text.as_str(), col, EDITOR_TAB_WIDTH) as usize;
                frame.cell_text(
                    font,
                    (x, baseline),
                    cell_w,
                    cells.max(1),
                    text.as_str(),
                    anno_fg,
                    code_clip,
                );
                col += cells as u32 + 2;
            }
        }
    });
}
