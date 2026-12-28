//! Search sidebar grouped results tree and inline replace-preview snippet renderer.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/search/browser/media/searchview.css`
//! - `src/vs/workbench/contrib/search/browser/searchResultsView.ts`

use std::collections::HashMap;

use cpui::{Color, CursorIcon, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

use super::{SearchViewAction, SearchViewState};

/// Renders the grouped file/match result tree inside `VscScrollArea`.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_search_results(
    state: &mut SearchViewState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    match_hl_bg: Color,
) -> SearchViewAction {
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
    let modern = crate::vsc_ui::VscPalette::current().modern_ui;
    let badge_bg = to_cpui_color(theme.colors.widget_surface.badge_background);
    let badge_fg = to_cpui_color(theme.colors.widget_surface.badge_foreground);
    // searchview.css:351-395 uses diffEditor text fills for the inline replacement preview.
    let removed_bg = to_cpui_color(theme.colors.diff_removed_char_bg);
    let inserted_bg = to_cpui_color(theme.colors.diff_inserted_char_bg);
    let inserted_border = to_cpui_color(theme.colors.diff_inserted_line_bg);

    let groups = state.results.groups();
    let prev_hovered = state.hovered_match_id;
    let mut next_hovered: Option<u64> = None;
    let mut focused_row_key = state.focused_row_key;
    let view_as_tree = state.view_as_tree;
    let show_replace_preview = state.replace_expanded && !state.replace_text.is_empty();
    // searchResultsView.ts: .linematch starts after the 38px tree twistie (16px indent).
    let match_indent = 38.0;
    let replace_text = state.replace_text.as_str();
    let mut action = SearchViewAction::None;

    // Scrolled grouped result tree (`VscScrollArea` stays 0px flush; inner list is 4px inset).
    // Sort up to 64 file groups deterministically by `rel_path` on the stack (zero steady-frame alloc)
    // so worker arrival order cannot scramble `.vscode/tasks.json` vs `src/app.ts` (`08_01`).
    let mut order_buf = [0_usize; 64];
    let order_len = groups.len().min(order_buf.len());
    for (i, slot) in order_buf[..order_len].iter_mut().enumerate() {
        *slot = i;
    }
    if groups.len() <= order_buf.len() {
        order_buf[..order_len].sort_by(|&a, &b| groups[a].rel_path.cmp(&groups[b].rel_path));
    }
    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.column().w_fill().px(if modern { 5 } else { 0 }).children(|ui| {
            for idx_pos in 0..groups.len() {
                let g_idx = order_buf.get(idx_pos).copied().unwrap_or(idx_pos);
                let group = &groups[g_idx];
                let file_name = group
                    .rel_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file");
                let parent_dir = group
                    .rel_path
                    .parent()
                    .and_then(|p| p.to_str())
                    .filter(|s| !s.is_empty());
                let tree_indent = if view_as_tree {
                    group.rel_path.components().count().saturating_sub(1) as f32 * 10.0
                } else {
                    0.0
                };
                let lang = LanguageId::from_path(&group.rel_path);
                let icon = file_icon_for_path(icons, &group.rel_path, lang);
                let file_row_key = 500_000_u64 + g_idx as u64;
                let is_file_focused = focused_row_key == Some(file_row_key);
                let file_visual = crate::focus_zone::row_visual_state(
                    crate::focus_zone::FocusZone::Search,
                    is_file_focused,
                    is_file_focused,
                    crate::focus_zone::ContextMenuTarget::SearchRow(file_row_key),
                );
                let (file_bg, file_border) = match file_visual {
                    crate::focus_zone::RowVisualState::ActiveFocused => {
                        (list_colors.active_selection_bg, list_colors.focus_border)
                    }
                    crate::focus_zone::RowVisualState::InactiveBlurred => {
                        (list_colors.inactive_selection_bg, transparent())
                    }
                    crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
                };

                let show_file_actions = prev_hovered == Some(file_row_key);
                let (_, file_resp) = ui.key(file_row_key, |ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(22)
                            .pl(11.0 + tree_indent)
                            // searchview.css:339 measures 12px. Classic already reserves
                            // the sidebarPart.ts divider outside the tree (panels_shell.rs).
                            .pr(if modern { 12.0 } else { 12.0 - crate::vsc_ui::STROKE_THICKNESS })
                            .gap(4)
                            .rounded(list_colors.row_radius)
                            .border(1, file_border)
                            .bg(file_bg)
                            .items_center()
                            .justify_between(),
                    )
                    .hover(|s| {
                        if file_visual == crate::focus_zone::RowVisualState::None {
                            s.bg(hover_bg)
                        } else {
                            s
                        }
                    })
                    .children_with_response(|ui| {
                        ui.container(Style::row().w_fill().gap(4).items_center().overflow_hidden())
                            .children(|ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    if group.collapsed {
                                        "chevron-right"
                                    } else {
                                        "chevron-down"
                                    },
                                    if group.collapsed { "▸" } else { "▾" },
                                    16.0,
                                    to_cpui_color(theme.colors.icon_fg),
                                );
                                render_resolved_icon(ui, icon, font_kinds, icon_bitmaps, 16.0);
                                if let Some(badge) = state.multi_root_labels.get(&group.rel_path) {
                                    ui.text(badge.as_str())
                                        .text_size(13)
                                        .truncate()
                                        .w_fill()
                                        .text_color(fg);
                                } else {
                                    ui.text(file_name).text_size(13).truncate().text_color(fg);
                                    if !view_as_tree
                                        && let Some(dir) = parent_dir
                                    {
                                        // iconlabel.css: .label-description inherits the file color.
                                        ui.text(dir)
                                            .text_size(12)
                                            .truncate()
                                            .w_fill()
                                            .text_color(fg.alpha(if theme.is_dark { 0.7 } else { 0.95 }));
                                    }
                                }
                            });
                        ui.row().gap(3).pt(2).items_center().children(|ui| {
                            if show_file_actions {
                                if state.replace_expanded {
                                    let (_, rep_file_r) = ui
                                        .container(Style::row().size(16, 16).rounded(3).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui,
                                                icons,
                                                font_kinds,
                                                "replace-all",
                                                "⇄",
                                                10.0,
                                                muted,
                                            );
                                        });
                                    if rep_file_r.hovered() {
                                        next_hovered = Some(file_row_key);
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if rep_file_r.clicked() {
                                        action = SearchViewAction::ReplaceFile {
                                            rel_path: group.rel_path.clone(),
                                        };
                                    }
                                }
                                let (_, dismiss_r) = ui
                                    .container(Style::row().size(16, 16).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, "close", "×", 11.0, muted,
                                        );
                                    });
                                if dismiss_r.hovered() {
                                    next_hovered = Some(file_row_key);
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if dismiss_r.clicked() {
                                    action = SearchViewAction::DismissFile {
                                        rel_path: group.rel_path.clone(),
                                    };
                                }
                            }
                            ui.container(
                                Style::row()
                                    .min_w(if modern { 19 } else { 18 })
                                    .h(if modern { 19 } else { 18 })
                                    .px(if modern { 6 } else { 5 })
                                    .rounded(if modern { 9.5 } else { 9.0 })
                                    .bg(badge_bg)
                                    .center(),
                            )
                            .children(|ui| {
                                let count = ui.text(group.matches.len()).line_height(11).text_color(badge_fg);
                                if modern {
                                    count.text_size(10).font_semibold();
                                } else {
                                    count.text_size(11);
                                }
                            });
                        });
                    })
                });
                if file_resp.hovered() {
                    next_hovered = Some(file_row_key);
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if file_resp.clicked() && action == SearchViewAction::None {
                    focused_row_key = Some(file_row_key);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Search);
                    action = SearchViewAction::ToggleFile {
                        rel_path: group.rel_path.clone(),
                    };
                }

                if group.collapsed {
                    continue;
                }

                for m in &group.matches {
                    let match_row_key = 1_000_000_u64 + m.match_id;
                    let is_match_focused = focused_row_key == Some(match_row_key);
                    let match_visual = crate::focus_zone::row_visual_state(
                        crate::focus_zone::FocusZone::Search,
                        is_match_focused,
                        is_match_focused,
                        crate::focus_zone::ContextMenuTarget::SearchRow(match_row_key),
                    );
                    let (match_bg, match_border) = match match_visual {
                        crate::focus_zone::RowVisualState::ActiveFocused => {
                            (list_colors.active_selection_bg, list_colors.focus_border)
                        }
                        crate::focus_zone::RowVisualState::InactiveBlurred => {
                            (list_colors.inactive_selection_bg, transparent())
                        }
                        crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
                    };
                    let (before, hit, after) =
                        split_match_snippet(m.line_text.as_str(), m.byte_col, m.match_len);
                    let show_dismiss = prev_hovered == Some(m.match_id);
                    let (_, m_resp) = ui.key(match_row_key, |ui| {
                        ui.container(
                            Style::row()
                                .w_fill()
                                .h(22)
                                .pl(match_indent + tree_indent)
                                .pr(4)
                                .gap(4)
                                .rounded(list_colors.row_radius)
                                .border(1, match_border)
                                .bg(match_bg)
                                .items_center()
                                .justify_between(),
                        )
                        .hover(|s| {
                            if match_visual == crate::focus_zone::RowVisualState::None {
                                s.bg(hover_bg)
                            } else {
                                s
                            }
                        })
                        .children_with_response(|ui| {
                            ui.container(Style::row().w_fill().items_center().overflow_hidden())
                                .children(|ui| {
                                    let font = crate::vsc_ui::system_font::system_font();
                                    if !before.is_empty() {
                                        // Snap the inline background edge to the device grid.
                                        let scale = ui.scale_factor();
                                        let width = crate::vsc_ui::floating_menu::text_width(ui, before);
                                        let advance = (width * scale).round() / scale;
                                        // Keep the prefix at its shaped width, anchored to the highlight.
                                        ui.container(Style::row().w(advance).h(22)).children(|ui| {
                                            ui.container(Style::row().absolute().right(0).top(0).w(width)).children(|ui| {
                                                ui.text(before)
                                                    .font(font.kind)
                                                    .letter_spacing(font.letter_spacing)
                                                    .w(width)
                                                    .text_size(font.size)
                                                    .line_height(22)
                                                    .text_color(fg);
                                            });
                                        });
                                    }
                                    if !hit.is_empty() {
                                        if show_replace_preview {
                                            ui.container(
                                                Style::stack()
                                                    .h(18)
                                                    .px(crate::vsc_ui::STROKE_THICKNESS)
                                                    .bg(removed_bg)
                                                    .border(1, removed_bg)
                                                    .items_center(),
                                            )
                                            .children(|ui| {
                                                ui.text(hit)
                                                    .font(font.kind)
                                                    .letter_spacing(font.letter_spacing)
                                                    .text_size(font.size)
                                                    .text_color(fg);
                                                ui.container(
                                                    Style::row()
                                                        .w_fill()
                                                        .h_fill()
                                                        .items_center(),
                                                )
                                                .children(|ui| {
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .h(1.0)
                                                            .bg(fg),
                                                    )
                                                    .children(|_| {});
                                                });
                                            });
                                            ui.container(
                                                Style::row()
                                                    .h(18)
                                                    .px(crate::vsc_ui::STROKE_THICKNESS)
                                                    .bg(inserted_bg)
                                                    .border(1, inserted_border)
                                                    .items_center(),
                                            )
                                            .children(|ui| {
                                                ui.text(replace_text)
                                                    .font(font.kind)
                                                    .letter_spacing(font.letter_spacing)
                                                    .text_size(font.size)
                                                    .text_color(fg);
                                            });
                                        } else {
                                            // searchview.css:265-277,368-371: keep the inline highlight
                                            // on the device grid and center the ink within its advance.
                                            let ink = crate::layout::sidebar_font(ui, fg);
                                            let scale = ui.scale_factor();
                                            let width = crate::vsc_ui::floating_menu::text_width(ui, hit);
                                            let drawn = ui.font_system().measure(ink, hit);
                                            let advance = (width * scale)
                                                .round()
                                                .max((drawn * scale).floor()) / scale;
                                            ui.container(Style::row().bg(match_hl_bg).w(advance).items_center())
                                                .translate((advance - drawn) * 0.5, 0)
                                                .children(|ui| {
                                                    ui.text(hit)
                                                        .w(drawn)
                                                        .font_weight(ink.weight)
                                                        .font(font.kind)
                                                        .letter_spacing(font.letter_spacing)
                                                        .text_size(font.size)
                                                        .text_color(fg);
                                                });
                                        }
                                    }
                                    if !after.is_empty() {
                                        ui.text(after)
                                            .font(font.kind)
                                            .letter_spacing(font.letter_spacing)
                                            .text_size(font.size)
                                            .truncate()
                                            .w_fill()
                                            .text_color(fg);
                                    }
                                });
                            if show_dismiss {
                                let (_, dm_r) = ui
                                    .container(Style::row().size(16, 16).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, icons, font_kinds, "close", "×", 10.0, muted,
                                        );
                                    });
                                if dm_r.hovered() {
                                    next_hovered = Some(m.match_id);
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if dm_r.clicked() {
                                    action = SearchViewAction::DismissMatch {
                                        rel_path: m.rel_path.clone(),
                                        match_id: m.match_id,
                                    };
                                }
                            }
                        })
                    });
                    if m_resp.hovered() {
                        next_hovered = Some(m.match_id);
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if m_resp.clicked() && action == SearchViewAction::None {
                        focused_row_key = Some(match_row_key);
                        crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Search);
                        action = SearchViewAction::OpenMatch {
                            rel_path: m.rel_path.clone(),
                            line: m.line,
                            byte_col: m.byte_col,
                            match_len: m.match_len,
                        };
                    }
                }
            }
        });
    });

    state.focused_row_key = focused_row_key;
    if next_hovered != prev_hovered {
        state.hovered_match_id = next_hovered;
        ui.request_repaint();
    }
    action
}

#[test]
fn preview_prefix_keeps_whitespace_and_utf8_match_boundaries() {
    let line = "    let 名 = value();";
    let (before, hit, after) = split_match_snippet(line, line.find("value").unwrap(), 5);
    assert_eq!((before, hit, after), ("let 名 = ", "value", "();"));
}

/// Safely slices a match line into `(before, matched, after)` trimming leading whitespace
/// while preserving UTF-8 char boundaries for `findMatchHighlightBackground` rendering.
fn split_match_snippet(line_text: &str, byte_col: usize, match_len: usize) -> (&str, &str, &str) {
    let trimmed_start = line_text.len() - line_text.trim_start().len();
    let trimmed = line_text[trimmed_start..].trim_end();
    let rel_start = byte_col.saturating_sub(trimmed_start);
    let rel_end = rel_start.saturating_add(match_len).min(trimmed.len());
    if rel_start <= trimmed.len()
        && rel_end <= trimmed.len()
        && trimmed.is_char_boundary(rel_start)
        && trimmed.is_char_boundary(rel_end)
    {
        (
            &trimmed[..rel_start],
            &trimmed[rel_start..rel_end],
            &trimmed[rel_end..],
        )
    } else {
        (trimmed, "", "")
    }
}
