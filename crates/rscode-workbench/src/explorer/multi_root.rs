//! Multi-root Explorer tree renderer: collapsible and drag-reorderable top-level root nodes
//! with `Remove Folder from Workspace` context menu (`ADR-0005` Decision G, `DRS-330`).
//!
//! Zero heap allocations on settled frames: borrows root slices and active tab path in place.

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
    let selected_bg = to_cpui_color(app.colors.list_active_selection_bg);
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
        ui.column().w_fill().children(|ui| {
            for (r_idx, root) in roots.iter().enumerate() {
                let rid = root.id;
                let expanded = app.multi_root.is_root_expanded(rid);
                let active_rel_in_root = active_abs
                    .and_then(|p| p.strip_prefix(&root.root_path).ok());

                let (_, hdr_resp) = ui.key(700_000 + rid.0, |ui| {
                    ui.container(Style::row().w_fill().h(22).pl(6).pr(8).gap(4).items_center())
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
                        let indent = 16.0 + f32::from(row.depth) * 12.0;
                        let (_, row_r) = ui.key((rid.0 << 20) + row.node_id, |ui| {
                            ui.container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .pl(indent)
                                    .pr(8)
                                    .gap(4)
                                    .items_center()
                                    .bg(if is_sel { selected_bg } else { transparent() }),
                            )
                            .hover(|s| if is_sel { s } else { s.bg(hover_bg) })
                            .children_with_response(|ui| {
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
                                ui.text(row.name.as_str()).text_sm().truncate().text_color(fg);
                            })
                        });
                        if row_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if row_r.double_clicked() && !row.is_dir {
                            open_file = Some((rid, row.rel_path.clone(), false));
                        } else if row_r.clicked() {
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
