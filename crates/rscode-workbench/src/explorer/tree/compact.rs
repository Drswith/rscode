use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cpui::{CursorIcon, Side, Style, Ui};
use lsp_types::DiagnosticSeverity;
use rscode_syntax::LanguageId;
use rscode_theme::{IconThemeProvider, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CompactTreeRow, KeychordMachine, WhenContext};

use crate::extensions::ExtensionsState;
use crate::menus::builders::{
    render_explorer_blank_menu, render_explorer_row_menu,
};
use crate::menus::ExplorerBlankAction;
use crate::tooltip::workbench_tooltip_owned;
use crate::{
    WorkbenchFontKinds, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

use super::{
    ExplorerAction, ExplorerInlineEdit, InlineEditKind, git_status_badge, map_explorer_menu_command,
    render_git_status_decorator, render_inline_input, render_tree_indent_guides,
};

const ROW_HEIGHT: f32 = 22.0;
const MAX_STICKY: usize = 7;

// abstractTree.ts: keep expanded ancestors above the first unobscured row, up to 40% of the view.
fn sticky_ancestors(rows: &[CompactTreeRow], offset: f32, height: f32) -> [Option<usize>; MAX_STICKY] {
    let mut pinned = [None; MAX_STICKY];
    if offset <= 0.0 {
        return pinned;
    }
    let first = (offset / ROW_HEIGHT).floor() as usize;
    for (level, slot) in pinned.iter_mut().enumerate() {
        if (level + 1) as f32 * ROW_HEIGHT > height * 0.4 {
            break;
        }
        let Some(prefix) = rows.get(..=first + level) else { break };
        let Some(index) = prefix.iter().rposition(|r| usize::from(r.depth) <= level) else { break };
        let row = &rows[index];
        if usize::from(row.depth) != level || !row.is_expanded || !row.is_dir
            || rows.get(index + 1).is_none_or(|next| next.depth <= row.depth)
            || index as f32 * ROW_HEIGHT >= offset + level as f32 * ROW_HEIGHT
        {
            break;
        }
        *slot = Some(index);
    }
    pinned
}

// abstractTree.ts:1653-1662. With uniform rows, only the descendant intersecting
// the last sticky slot can push it up. A deeper next row keeps the slot full.
fn sticky_position(rows: &[CompactTreeRow], offset: f32, level: usize) -> f32 {
    let top = level as f32 * ROW_HEIGHT;
    let next = (offset / ROW_HEIGHT).floor() as usize + level + 1;
    if rows.get(next).is_some_and(|row| usize::from(row.depth) > level) {
        return top;
    }
    let bottom_of_last_child = next as f32 * ROW_HEIGHT - offset;
    (bottom_of_last_child - ROW_HEIGHT).min(top)
}

/// Compact/UX-aware Explorer tree renderer supporting `explorer.compactFolders` segments,
/// per-segment hover underline, `Left`/`Right`/`Home`/`End` focus ring, segment-scoped context
/// menus, `list.filterMatchBackground` span highlights, and collapsed-folder match count badges.
#[allow(clippy::too_many_arguments)]
pub fn render_explorer_tree_compact(
    ui: &mut Ui<'_>,
    rows: &[CompactTreeRow],
    ux: &mut crate::explorer::compact::ExplorerUxState,
    active_path: Option<&Path>,
    file_diagnostics: &HashMap<PathBuf, DiagnosticSeverity>,
    inline_edit: &mut Option<ExplorerInlineEdit>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: WorkbenchFontKinds,
    keymap: &KeychordMachine,
    when_ctx: WhenContext,
    extensions: Option<&ExtensionsState>,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    let colors = &theme.colors;
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(theme);
    let focus_border = list_colors.focus_border;
    let error_fg = to_cpui_color(colors.editor_error_fg);
    let warning_fg = to_cpui_color(colors.editor_warning_fg);
    let match_bg = to_cpui_color(colors.editor_find_match_highlight_bg);
    let mut action = ExplorerAction::None;
    let mut next_hovered_seg: Option<(u64, usize)> = None;

    // listColors.ts: tree.indentGuidesStroke remains visible for the active branch.
    let guide_color = to_cpui_color(colors.tree_indent_guides_stroke);
    let show_indent_guides = ui.pointer().is_some_and(|(x, y)| ux.viewport.contains(x, y));
    let active_path = active_path.filter(|_| !ux.selection_cleared);
    // listWidget.ts: selection stays inactive while a blank-area menu owns focus.
    let menu_open = crate::vsc_ui::floating_menu::active_menu_rect().is_some();
    // listWidget.ts: inactive focus alone does not paint a selection.
    let paint_focus = !ux.selection_cleared
        || crate::focus_zone::current_focus_zone() == crate::focus_zone::FocusZone::Explorer;
    // abstractTree.ts activates an expanded directory's own guide or the parent of a leaf.
    let active_guide = ux.focused_row_idx.and_then(|i| rows.get(i))
        .or_else(|| active_path.and_then(|path| rows.iter().find(|r| r.rel_path == path)))
        .and_then(|r| {
            if r.is_dir && r.is_expanded {
                Some((r.rel_path.as_path(), r.depth))
            } else {
                Some((r.rel_path.parent()?, r.depth.checked_sub(1)?))
            }
        });
    let offset = ux.scroll_y;
    let pinned = if inline_edit.is_none() {
        sticky_ancestors(rows, offset, ux.viewport.h)
    } else {
        [None; MAX_STICKY]
    };
    let (_, blank_resp) = ui
        .container(Style::column().fill())
        .children_with_response(|ui| {
            let modern = crate::vsc_ui::VscPalette::current().modern_ui;
            let stroke = if modern { 1.0 } else { 0.0 };
            let inset = if modern { 5.0 } else { 0.0 };
            let bar = if modern { 8.0 } else { crate::vsc_ui::scrollbar_geometry(false).0 };
            let mut render_row = |ui: &mut Ui<'_>, row_idx: usize, sticky: Option<f32>,
                                  inline_edit: &mut Option<ExplorerInlineEdit>, action: &mut ExplorerAction| {
                let row = &rows[row_idx];
                let is_renaming = inline_edit.as_ref().is_some_and(|e| {
                    e.kind == InlineEditKind::Rename
                        && (e.target_rel == row.rel_path
                            || row.segments.iter().any(|s| s.rel_path == e.target_rel))
                });
                if is_renaming && let Some(edit) = inline_edit.as_mut() {
                    let sub = render_inline_input(ui, edit, row.depth);
                    if sub != ExplorerAction::None {
                        *action = sub;
                    }
                    return;
                }
                let is_row_focused = ux.focused_node_id
                    .map_or(ux.focused_row_idx == Some(row_idx), |id| id == row.node_id);
                let has_other_focus =
                    ux.focused_node_id.is_some_and(|fid| fid != row.node_id);
                let is_selected = !row.is_dir
                    && !has_other_focus
                    && active_path == Some(row.rel_path.as_path());
                // tree.css gives sticky copies an opaque surface and their own hover state.
                let row_paint = if sticky.is_some() {
                    crate::focus_zone::RowPaintStyle::None
                } else if (ux.filter.open || (menu_open && !is_row_focused))
                    && (is_row_focused || is_selected)
                    && crate::focus_zone::context_menu_target().is_none()
                {
                    crate::focus_zone::RowPaintStyle::InactiveSelected
                } else {
                    crate::focus_zone::row_paint_style(
                        crate::focus_zone::FocusZone::Explorer,
                        is_selected,
                        is_row_focused && paint_focus,
                        crate::focus_zone::ContextMenuTarget::ExplorerRow(row.node_id),
                    )
                };
                let (row_bg, row_border) = match row_paint {
                    crate::focus_zone::RowPaintStyle::ActiveSelected => (
                        list_colors.active_selection_bg,
                        if is_row_focused {
                            to_cpui_color(colors.list_focus_and_selection_outline)
                        } else {
                            transparent()
                        },
                    ),
                    crate::focus_zone::RowPaintStyle::InactiveSelected => {
                        (list_colors.inactive_selection_bg, transparent())
                    }
                    crate::focus_zone::RowPaintStyle::ContextMenuOutlineOnly => {
                        (list_colors.inactive_selection_bg, list_colors.focus_border)
                    }
                    crate::focus_zone::RowPaintStyle::None => (transparent(), transparent()),
                };
                let badge = git_status_badge(row.git_status, theme);
                let row_fg = match row_paint {
                    crate::focus_zone::RowPaintStyle::ActiveSelected => to_cpui_color(colors.list_active_selection_fg),
                    crate::focus_zone::RowPaintStyle::InactiveSelected
                    | crate::focus_zone::RowPaintStyle::ContextMenuOutlineOnly => to_cpui_color(colors.list_inactive_selection_fg),
                    _ => fg,
                };
                let label_fg = match file_diagnostics.get(&row.rel_path).copied() {
                    Some(DiagnosticSeverity::ERROR) => error_fg,
                    Some(DiagnosticSeverity::WARNING) => warning_fg,
                    _ => badge.map_or(row_fg, |(_, c)| c),
                };
                let filter_q = if ux.filter.open {
                    ux.filter.query.trim()
                } else {
                    ""
                };
                let match_badge = if row.is_dir && !row.is_expanded && !filter_q.is_empty() {
                    ux.cached_match_badges.get(&row.rel_path).copied()
                } else {
                    None
                };
                let mut seg_outcome = crate::explorer::compact::CompactLabelOutcome {
                    clicked_segment: None,
                    hovered_segment: None,
                };
                let trailing = if row.is_dir && badge.is_some() {
                    super::bubble_metrics().1
                } else {
                    12.0
                };
                let (_, row_resp) = ui.key(row.node_id, |ui| {
                    let style = if let Some(top) = sticky {
                        Style::row().absolute().left(inset).right(0)
                            .top(top)
                    } else {
                        Style::row().w_fill()
                    };
                    ui.container(
                        style.h(ROW_HEIGHT)
                            .pl(10.0)
                            .pr(if sticky.is_some() { trailing + inset - bar - stroke } else { trailing })
                            .gap(5)
                            .rounded(list_colors.row_radius)
                            .border(if row_border.a == 0.0 { 0 } else { 1 }, row_border)
                            .items_center()
                            .justify_between()
                            .overflow_hidden()
                            .bg(if sticky.is_some() {
                                to_cpui_color(colors.side_bar_bg)
                            } else { row_bg }),
                    )
                    .hover(|s| {
                        if row_paint == crate::focus_zone::RowPaintStyle::None {
                            s.bg(if sticky.is_some() {
                                to_cpui_color(colors.list_hover_bg.composite_over(colors.side_bar_bg))
                            } else { hover_bg })
                        } else {
                            s
                        }
                    })
                    .children_with_response(|ui| {
                        ui.container(
                            Style::row().w_fill().gap(0).items_center().overflow_hidden(),
                        )
                        .children(|ui| {
                            let active_depth = active_guide.and_then(|(path, depth)| {
                                (row.depth > depth && row.rel_path.starts_with(path)).then_some(depth)
                            });
                            render_tree_indent_guides(ui, row.depth, guide_color, show_indent_guides, active_depth);
                            if row.is_dir {
                                if !icons.hides_explorer_arrows() {
                                    if !modern { ui.container(Style::row().w(1)); }
                                    // codicons.ts:26 and tree.css:66-68: expanded uses chevron-down.
                                    let ink = to_cpui_color(colors.icon_fg);
                                    render_codicon(
                                        ui,
                                        icons,
                                        font_kinds,
                                        if row.is_expanded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        if row.is_expanded { "▾" } else { "▸" },
                                        16.0,
                                        if row.is_expanded { crate::vsc_ui::diagonal_ink(ink) } else { ink },
                                    );
                                }
                                ui.container(Style::row().w(if modern { 4 } else { 3 }));
                                let folder_name = row
                                    .segments
                                    .last()
                                    .map_or(row.name.as_str(), |s| s.name.as_str());
                                if let Some(fi) =
                                    icons.resolve_folder_icon(folder_name, row.is_expanded)
                                {
                                    render_resolved_icon(
                                        ui,
                                        fi,
                                        font_kinds,
                                        icon_bitmaps,
                                        14.0,
                                    );
                                }
                            } else {
                                let lang = LanguageId::from_path(&row.rel_path);
                                let fi = file_icon_for_path(icons, &row.rel_path, lang);
                                render_resolved_icon(ui, fi, font_kinds, icon_bitmaps, 18.0);
                            }

                            if row.is_dir && row.segments.len() > 1 {
                                let focused_seg = is_row_focused
                                    .then_some(ux.focused_segment_idx.min(row.segments.len() - 1));
                                let hovered_seg = ux
                                    .hovered_segment
                                    .and_then(|(nid, idx)| (nid == row.node_id).then_some(idx));
                                seg_outcome =
                                    crate::explorer::compact::render_compact_dir_segments(
                                        ui,
                                        row,
                                        focused_seg,
                                        hovered_seg,
                                        &ux.filter,
                                        label_fg,
                                        muted,
                                        focus_border,
                                        match_bg,
                                    );
                            } else if !filter_q.is_empty() {
                                crate::explorer::compact::render_highlighted_label(
                                    ui, &row.name, &ux.filter, label_fg, match_bg, false,
                                );
                            } else {
                                super::render_name(ui, &row.name, label_fg);
                            }
                            if let Some(cnt) = match_badge {
                                // explorerViewer.ts uses list.filterMatchBackground (listColors.ts).
                                ui.container(Style::row().w(4));
                                ui.container(
                                    Style::row()
                                        .min_w(if modern { 19 } else { 18 })
                                        .h(if modern { 19 } else { 18 })
                                        .px(if modern { 6 } else { 5 })
                                        .rounded(11)
                                        .bg(to_cpui_color(
                                            colors.editor_find_match_highlight_bg,
                                        ))
                                        .center(),
                                )
                                .children(|ui| {
                                    ui.text(cnt)
                                        .text_size(if modern { 10 } else { 11 })
                                        .font_normal()
                                        .text_color(to_cpui_color(
                                            colors.widget_surface.badge_foreground,
                                        ));
                                });
                            }
                        });
                        if match_badge.is_none() {
                            render_git_status_decorator(
                                ui,
                                row.is_dir,
                                badge,
                                icons,
                                font_kinds,
                            );
                        }
                    })
                });

                if let Some(seg_idx) = seg_outcome.hovered_segment {
                    next_hovered_seg = Some((row.node_id, seg_idx));
                }
                if row_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                let target_seg = if row.is_dir && row.segments.len() > 1 {
                    seg_outcome
                        .clicked_segment
                        .or(seg_outcome.hovered_segment)
                        .and_then(|i| row.segments.get(i))
                        .or_else(|| ux.target_segment(row))
                } else {
                    None
                };
                let menu_rel = target_seg.map_or(row.rel_path.as_path(), |s| s.rel_path.as_path());
                let menu_name = target_seg.map_or(row.name.as_str(), |s| s.name.as_str());
                workbench_tooltip_owned(
                    ui,
                    &row_resp,
                    menu_rel.display(),
                    None,
                    Side::Right,
                    keymap,
                    when_ctx,
                );

                if row_resp.secondary_clicked() {
                    // explorerView.ts:716 selects the menu target without opening it.
                    if !is_selected {
                        ux.clear_selection();
                    }
                    crate::focus_zone::lock_context_menu_target(
                        crate::focus_zone::FocusZone::Explorer,
                        crate::focus_zone::ContextMenuTarget::ExplorerRow(row.node_id),
                    );
                }
                if row_resp.clicked() || row_resp.double_clicked() || seg_outcome.clicked_segment.is_some() {
                    ux.selection_cleared = false;
                }
                if row_resp.double_clicked() && !row.is_dir {
                    ux.focused_row_idx = Some(row_idx);
                    ux.focused_node_id = Some(row.node_id);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                    *action = ExplorerAction::OpenFile {
                        rel_path: row.rel_path.clone(),
                        preview: false,
                    };
                } else if let Some(seg_idx) = seg_outcome.clicked_segment {
                    ux.focused_row_idx = Some(row_idx);
                    ux.focused_node_id = Some(row.node_id);
                    ux.focused_segment_idx = seg_idx;
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                    *action = ExplorerAction::ToggleDir {
                        node_id: row.segments[seg_idx].node_id,
                    };
                } else if row_resp.clicked() {
                    ux.focused_row_idx = Some(row_idx);
                    ux.focused_node_id = Some(row.node_id);
                    ux.focused_segment_idx = row.segments.len().saturating_sub(1);
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                    if row.is_dir {
                        *action = ExplorerAction::ToggleDir {
                            node_id: row.node_id,
                        };
                    } else {
                        *action = ExplorerAction::OpenFile {
                            rel_path: row.rel_path.clone(),
                            preview: true,
                        };
                    }
                }

                let cmd = render_explorer_row_menu(
                    ui,
                    &row_resp,
                    row.is_dir,
                    false,
                    false,
                    keymap,
                    when_ctx,
                    extensions,
                );
                if let Some(mapped) = map_explorer_menu_command(cmd, menu_rel, menu_name, row.is_dir) {
                    *action = mapped;
                }

                if row.is_dir
                    && let Some(edit) = inline_edit.as_mut()
                    && edit.kind != InlineEditKind::Rename
                    && (edit.base_dir == row.rel_path
                        || row.segments.iter().any(|s| s.rel_path == edit.base_dir))
                {
                    let sub = render_inline_input(ui, edit, row.depth + 1);
                    if sub != ExplorerAction::None {
                        *action = sub;
                    }
                }
            };
            // modernUI.contribution.ts applies the workbench scrollbar inside the card stroke.
            let (_, scroll) = ui.column().fill().pr(stroke).children(|ui| {
                crate::vsc_ui::VscScrollArea::new().settings_tree(false)
                    .sticky_header(pinned[0].is_some()).fill().children_with_response(ui, |ui| {
                    ui.column()
                        .w_fill()
                        .pl(inset).pr(inset - stroke)
                        .pt(stroke).pb(ROW_HEIGHT) // explorerView.ts:587
                        .children(|ui| {
                            if let Some(edit) = inline_edit.as_mut()
                                && edit.kind != InlineEditKind::Rename
                                && edit.base_dir.as_os_str().is_empty()
                            {
                                let sub = render_inline_input(ui, edit, 0);
                                if sub != ExplorerAction::None {
                                    action = sub;
                                }
                            }

                            for row_idx in 0..rows.len() {
                                if pinned.contains(&Some(row_idx)) {
                                    ui.container(Style::row().h(ROW_HEIGHT));
                                } else {
                                    render_row(ui, row_idx, None, inline_edit, &mut action);
                                }
                            }
                        });
                })
            });
            // tree.css: the sticky container sits above the scroll decoration, below the thumb.
            if pinned[0].is_some() {
                let last = pinned.iter().flatten().count() - 1;
                let position = sticky_position(rows, offset, last);
                let height = position + ROW_HEIGHT;
                let surface = Style::column().absolute().left(0).right(bar + stroke)
                    .top(0).h(height + stroke).bg(to_cpui_color(colors.side_bar_bg));
                if !modern {
                    // abstractTree.ts:3148 clips the 6px inset shadow to the first 3px.
                    // shortcut: approximate with a linear fade until cpui supports inset shadows.
                    let shadow = to_cpui_color(colors.widget_surface.widget_shadow);
                    let clip = crate::vsc_ui::SCROLLBAR_SHADOW_HEIGHT;
                    ui.container(Style::row().absolute().left(0).right(bar).top(height).h(clip)
                        .bg_gradient(cpui::Gradient::linear(
                            180.0, shadow, shadow.alpha(shadow.a * (1.0 - clip / 6.0)),
                        )));
                }
                ui.container(surface)
                    .children(|ui| {
                        for (level, &i) in pinned.iter().flatten().enumerate() {
                            let top = level as f32 * ROW_HEIGHT;
                            if level == last && position < top {
                                // Clip both paint and hit testing below the preceding ancestor.
                                ui.container(Style::column().absolute().left(0).right(0)
                                    .top(stroke + top).h(height - top).overflow_hidden())
                                    .children(|ui| {
                                        render_row(ui, i, Some(position - top), inline_edit, &mut action);
                                    });
                            } else {
                                render_row(ui, i, Some(stroke + top), inline_edit, &mut action);
                            }
                        }
                    });
            }
            ux.viewport = scroll.rect();
            let offset = ui.scroll_offset(&scroll);
            // explorerView.ts:974 and listWidget.ts:1995 center an offscreen active file once.
            if ux.viewport.h > 0.0 && std::mem::take(&mut ux.reveal_editor)
                && let Some(index) = ux.focused_row_idx
            {
                let top = index as f32 * ROW_HEIGHT + stroke;
                if top < offset || top + ROW_HEIGHT > offset + ux.viewport.h {
                    ui.set_scroll_offset(&scroll, (top + (ROW_HEIGHT - ux.viewport.h) * 0.5).max(0.0));
                }
            }
            if offset != ux.scroll_y {
                ux.scroll_y = offset;
                ui.request_repaint();
            }
        });

    if (blank_resp.clicked() || blank_resp.secondary_clicked())
        && ui.pointer().is_some_and(|(_, y)| {
            y >= ux.viewport.y + rows.len() as f32 * ROW_HEIGHT - ux.scroll_y
        })
    {
        // listWidget.ts onContextMenu clears only focus on empty space.
        if blank_resp.secondary_clicked() {
            ux.clear_focus();
        } else {
            ux.clear_selection();
        }
        ui.request_repaint();
    }
    ux.hovered_segment = next_hovered_seg;
    match render_explorer_blank_menu(ui, &blank_resp, keymap, when_ctx, nls) {
        ExplorerBlankAction::None => {}
        ExplorerBlankAction::NewFile => {
            action = ExplorerAction::BeginCreateFile { parent_dir: PathBuf::new() };
        }
        ExplorerBlankAction::NewFolder => {
            action = ExplorerAction::BeginCreateFolder { parent_dir: PathBuf::new() };
        }
        ExplorerBlankAction::RevealInFileManager => {
            action = ExplorerAction::RevealInFileManager { rel_path: PathBuf::new() };
        }
        ExplorerBlankAction::OpenInTerminal => {
            action = ExplorerAction::OpenInTerminal { rel_path: PathBuf::new() };
        }
    }
    action
}


#[cfg(test)]
mod tests {
    use super::{CompactTreeRow, ROW_HEIGHT, sticky_ancestors, sticky_position};

    fn branch() -> [CompactTreeRow; 5] {
        [(0, true), (1, true), (2, false), (2, false), (0, false)].map(|(depth, dir)| CompactTreeRow {
            node_id: 0, depth, is_dir: dir, is_expanded: dir, rel_path: Default::default(),
            name: String::new(), git_status: rscode_workspace::GitFileStatus::Clean, segments: Vec::new(),
        })
    }

    #[test]
    fn sticky_child_slides_under_parent_until_next_branch_reaches_the_slot() {
        let rows = branch();
        assert_eq!(sticky_position(&rows, 1.5 * ROW_HEIGHT, 1), ROW_HEIGHT);
        let offset = 2.5 * ROW_HEIGHT;
        assert_eq!(sticky_ancestors(&rows, offset, 200.0)[1], Some(1));
        assert_eq!(sticky_position(&rows, offset, 1), ROW_HEIGHT / 2.0);
        assert_eq!(sticky_position(&rows, offset, 0), 0.0);
        assert_eq!(sticky_ancestors(&rows, 3.0 * ROW_HEIGHT, 200.0)[1], None);
        assert_eq!(sticky_position(&rows, 3.5 * ROW_HEIGHT, 0), -ROW_HEIGHT / 2.0);
    }

    #[test]
    fn sticky_rows_track_the_visible_branch_and_respect_the_height_limit() {
        let rows = branch();
        assert_eq!(&sticky_ancestors(&rows, ROW_HEIGHT, 200.0)[..2], &[Some(0), Some(1)]);
        assert_eq!(&sticky_ancestors(&rows, ROW_HEIGHT, 100.0)[..2], &[Some(0), None]);
        assert_eq!(sticky_ancestors(&rows, ROW_HEIGHT * 4.0, 200.0)[0], None);
    }
}
