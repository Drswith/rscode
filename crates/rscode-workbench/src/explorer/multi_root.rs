//! Multi-root Explorer tree renderer: collapsible and drag-reorderable top-level root nodes
//! with `Remove Folder from Workspace` context menu (`ADR-0005` Decision G, `DRS-330`).
//!
//! Zero heap allocations on settled frames: borrows root slices and active tab path in place.

use crate::explorer::row::ROW_HEIGHT;
use std::path::PathBuf;

use cpui::{CursorIcon, Style, Ui};
use rscode_workspace::RootId;

use crate::WorkbenchApp;
use crate::editor_groups::EditorGroup;
use crate::vsc_ui::vsc_context_menu;
use crate::{render_codicon, to_cpui_color, transparent};

pub(super) fn render_multi_root_explorer_tree(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let fg = to_cpui_color(app.colors.side_bar_fg);
    let muted = to_cpui_color(app.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(app.colors.list_hover_bg);
    let list_colors = crate::focus_zone::list_focus_colors_for_theme(&app.active_theme);
    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    let active_abs = app
        .editor_groups
        .active_group()
        .and_then(EditorGroup::active_tab_ref)
        .map(|t| t.rel_path.as_path());
    let pointer_released = ui.input().released;

    let mut drag_root_id = app.multi_root.drag_root_id;
    let mut toggle_root = None;
    let mut remove_root = None;
    let mut move_root: Option<(RootId, usize)> = None;
    let mut open_file: Option<(RootId, PathBuf, bool)> = None;
    let mut toggle_dir: Option<(RootId, u64)> = None;
    let roots = app.multi_root.workspace.roots();

    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.column().w_fill().px(4).children(|ui| {
            for (r_idx, root) in roots.iter().enumerate() {
                let rid = root.id;
                let expanded = app.multi_root.is_root_expanded(rid);
                let active_rel_in_root = active_abs
                    .and_then(|p| p.strip_prefix(&root.root_path).ok());

                let (_, hdr_resp) = ui.key(700_000 + rid.0, |ui| {
                    ui.container(Style::row().w_fill().h(ROW_HEIGHT).pl(2).pr(4).gap(4).items_center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(
                                ui,
                                icons,
                                app.font_kinds,
                                if expanded { "chevron-down" } else { "chevron-right" },
                                if expanded { "▾" } else { "▸" },
                                12.0,
                                muted,
                            );
                            ui.text(root.display_name.as_str())
                                .text_size(11)
                                .font_semibold()
                                .truncate()
                                .text_color(fg);
                        })
                });
                if hdr_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                    if let Some(drag_id) = drag_root_id
                        && drag_id != rid
                        && pointer_released
                    {
                        move_root = Some((drag_id, r_idx));
                        drag_root_id = None;
                    }
                }
                if hdr_resp.pressed() && drag_root_id.is_none() {
                    drag_root_id = Some(rid);
                }
                if hdr_resp.clicked() {
                    drag_root_id = None;
                    toggle_root = Some(rid);
                }
                let mut item_id = None;
                let chosen = vsc_context_menu(ui, &hdr_resp, |menu| {
                    item_id = Some(menu.item("Remove Folder from Workspace").id());
                });
                if chosen.is_some() && chosen == item_id {
                    remove_root = Some(rid);
                }

                if expanded
                    && let Some(idx) = root.index.as_ref()
                {
                    for row in idx.visible_tree_rows() {
                        let is_sel = !row.is_dir
                            && active_rel_in_root == Some(row.rel_path.as_path());
                        let row_key = (rid.0 << 20) + row.node_id;
                        let row_visual = crate::focus_zone::row_visual_state(
                            crate::focus_zone::FocusZone::Explorer,
                            is_sel,
                            false,
                            crate::focus_zone::ContextMenuTarget::ExplorerRow(row_key),
                        );
                        let (row_bg, row_border) = match row_visual {
                            crate::focus_zone::RowVisualState::ActiveFocused => {
                                (list_colors.active_selection_bg, list_colors.focus_border)
                            }
                            crate::focus_zone::RowVisualState::InactiveBlurred => {
                                (list_colors.inactive_selection_bg, transparent())
                            }
                            crate::focus_zone::RowVisualState::None => (transparent(), transparent()),
                        };
                        let badge = super::tree::git_status_badge(row.git_status, &app.active_theme);
                        let label_fg = badge.map_or(fg, |(_, c)| c);
                        let (_, row_r) = ui.key(row_key, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(ROW_HEIGHT)
                                    .pl(2.0)
                                    .pr(if badge.is_some() { super::tree::decoration_margin(row.is_dir) } else { 4.0 })
                                    .gap(4)
                                    .rounded(list_colors.row_radius)
                                    .border(1, row_border)
                                    .items_center()
                                    .justify_between()
                                    .overflow_hidden()
                                    .bg(row_bg),
                            )
                            .hover(|s| {
                                if row_visual == crate::focus_zone::RowVisualState::None {
                                    s.bg(hover_bg)
                                } else {
                                    s
                                }
                            })
                            .children_with_response(|ui| {
                                ui.container(
                                    Style::row().w_fill().gap(4).items_center().overflow_hidden(),
                                )
                                .children(|ui| {
                                    for _ in 0..=row.depth {
                                        ui.container(Style::row().w(9).h(ROW_HEIGHT).pl(5).items_center())
                                            .children(|ui| {
                                                ui.container(
                                                    Style::row().w(1).h(ROW_HEIGHT).bg(muted.alpha(0.24)),
                                                )
                                                .children(|_| {});
                                            });
                                    }
                                    if row.is_dir {
                                        render_codicon(
                                            ui,
                                            icons,
                                            app.font_kinds,
                                            if row.is_expanded { "chevron-down" } else { "chevron-right" },
                                            if row.is_expanded { "▾" } else { "▸" },
                                            12.0,
                                            muted,
                                        );
                                    }
                                    ui.text(row.name.as_str())
                                        .text_sm()
                                        .truncate()
                                        .w_fill()
                                        .text_color(label_fg);
                                });
                                super::tree::render_git_status_decorator(
                                    ui,
                                    row.is_dir,
                                    badge,
                                    icons,
                                    app.font_kinds,
                                );
                            })
                        });
                        if row_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if row_r.secondary_clicked() {
                            crate::focus_zone::lock_context_menu_target(
                                crate::focus_zone::FocusZone::Explorer,
                                crate::focus_zone::ContextMenuTarget::ExplorerRow(row_key),
                            );
                        }
                        if row_r.double_clicked() && !row.is_dir {
                            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                            open_file = Some((rid, row.rel_path.clone(), false));
                        } else if row_r.clicked() {
                            crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
                            if row.is_dir {
                                toggle_dir = Some((rid, row.node_id));
                            } else {
                                open_file = Some((rid, row.rel_path.clone(), true));
                            }
                        }
                    }
                }
            }
        });
    });

    app.multi_root.drag_root_id = if pointer_released { None } else { drag_root_id };
    if let Some(rid) = toggle_root {
        app.multi_root.toggle_root_expanded(rid);
    }
    if let Some((rid, node_id)) = toggle_dir
        && let Some(root) = app.multi_root.workspace.root_mut(rid)
        && let Some(idx) = &mut root.index
    {
        idx.toggle_dir(node_id);
    }
    if let Some((rid, rel, preview)) = open_file {
        let _ = app.open_file_in_root(rid, &rel, preview);
    }
    if let Some((drag_id, to_idx)) = move_root {
        let _ = app.move_root_folder(drag_id, to_idx);
    }
    if let Some(rid) = remove_root {
        app.remove_root_folder(rid);
    }
}
