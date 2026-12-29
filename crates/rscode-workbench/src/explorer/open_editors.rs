//! Optional `OPEN EDITORS` pane inside the Explorer accordion stack (`ADR-0005` Decision F).

use crate::explorer::row::ROW_HEIGHT;
use cpui::{CursorIcon, Style, Ui};
use rscode_theme::VsCodeIconTheme;

use crate::editor_groups::EditorGroupNode;
use crate::{WorkbenchApp, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color, transparent};

enum OpenEditorAction {
    None,
    Focus { group_id: u64, tab_id: u64 },
    Close { group_id: u64, tab_id: u64 },
}

/// Renders all currently open tabs across editor groups inside the Explorer `Open Editors` pane.
///
/// Zero heap allocations on steady frames.
pub fn render_open_editors_pane(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let fg = to_cpui_color(app.colors.side_bar_fg);
    let muted = to_cpui_color(app.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(app.colors.list_hover_bg);
    let sel_bg = to_cpui_color(app.colors.list_active_selection_bg);
    let active_group_id = app.editor_groups.active_group_id;
    let icons: &VsCodeIconTheme = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    let icon_bitmaps = &app.icon_bitmaps;
    let font_kinds = app.font_kinds;

    let mut action = OpenEditorAction::None;
    let mut rendered_any = false;

    let row_radius = if crate::vsc_ui::VscPalette::current().modern_ui {
        4.0
    } else {
        0.0
    };

    crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
        ui.container(Style::column().w_fill().px(4).py(2)).children(|ui| {
            render_group_node(
                ui,
                &app.editor_groups.root,
                active_group_id,
                fg,
                muted,
                hover_bg,
                sel_bg,
                row_radius,
                icons,
                icon_bitmaps,
                font_kinds,
                &mut rendered_any,
                &mut action,
            );
            if !rendered_any {
                ui.container(Style::row().w_fill().h(ROW_HEIGHT).px(8).items_center())
                    .children(|ui| {
                        ui.text("No open editors").text_size(12).text_color(muted);
                    });
            }
        });
    });

    match action {
        OpenEditorAction::None => {}
        OpenEditorAction::Focus { group_id, tab_id } => {
            app.editor_groups.active_group_id = group_id;
            if let Some(group) = app.editor_groups.root.find_group_mut(group_id)
                && let Some(idx) = group.tabs.iter().position(|t| t.id == tab_id)
            {
                group.active_tab = idx;
            }
            app.sync_active_metadata();
        }
        OpenEditorAction::Close { group_id, tab_id } => {
            if let Some(idx) = app
                .editor_groups
                .root
                .find_group(group_id)
                .and_then(|g| g.tabs.iter().position(|t| t.id == tab_id))
            {
                if let Some(group) = app.editor_groups.root.find_group_mut(group_id)
                    && group.tabs[idx].is_sticky
                {
                    group.set_sticky(idx, false);
                } else {
                    app.request_close(&[group_id], crate::group_modal::CloseTarget::Tab(idx));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_group_node(
    ui: &mut Ui<'_>,
    node: &EditorGroupNode,
    active_group_id: u64,
    fg: cpui::Color,
    muted: cpui::Color,
    hover_bg: cpui::Color,
    sel_bg: cpui::Color,
    row_radius: f32,
    icons: &VsCodeIconTheme,
    icon_bitmaps: &std::collections::HashMap<u32, cpui::Bitmap>,
    font_kinds: crate::WorkbenchFontKinds,
    rendered_any: &mut bool,
    action: &mut OpenEditorAction,
) {
    match node {
        EditorGroupNode::Split { first, second, .. } => {
            render_group_node(
                ui,
                first,
                active_group_id,
                fg,
                muted,
                hover_bg,
                sel_bg,
                row_radius,
                icons,
                icon_bitmaps,
                font_kinds,
                rendered_any,
                action,
            );
            render_group_node(
                ui,
                second,
                active_group_id,
                fg,
                muted,
                hover_bg,
                sel_bg,
                row_radius,
                icons,
                icon_bitmaps,
                font_kinds,
                rendered_any,
                action,
            );
        }
        EditorGroupNode::Leaf(group) => {
            let group_id = group.id;
            let active_tab_id = group.active_tab_ref().map(|t| t.id);
            for tab in &group.tabs {
                *rendered_any = true;
                let is_active = group_id == active_group_id && active_tab_id == Some(tab.id);
                let mut close_clicked = false;
                let (_, resp) = ui.key(tab.id.wrapping_add(50_000), |ui| {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(ROW_HEIGHT)
                            .px(6)
                            .gap(5)
                            .rounded(row_radius)
                            .items_center()
                            .justify_between()
                            .overflow_hidden()
                            .bg(if is_active { sel_bg } else { transparent() }),
                    )
                    .hover(|s| if is_active { s } else { s.bg(hover_bg) })
                    .children_with_response(|ui| {
                        ui.row()
                            .gap(5)
                            .items_center()
                            .overflow_hidden()
                            .children(|ui| {
                                let (_, close_r) = ui
                                    .container(Style::row().size(14, 14).rounded(3).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        if tab.is_sticky {
                                            let icon = if tab.is_dirty { "pinned-dirty" } else { "pinned" };
                                            render_codicon(ui, icons, font_kinds, icon, "•", 11.0, muted);
                                        } else if tab.is_dirty {
                                            render_codicon(ui, icons, font_kinds, "circle-filled", "●", 9.0, fg);
                                        } else {
                                            render_codicon(ui, icons, font_kinds, "close", "×", 11.0, muted);
                                        }
                                    });
                                if close_r.clicked() {
                                    close_clicked = true;
                                }
                                let file_icon =
                                    file_icon_for_path(icons, &tab.rel_path, tab.language);
                                render_resolved_icon(ui, file_icon, font_kinds, icon_bitmaps, 14.0);
                                ui.text(tab.title.as_str())
                                    .text_size(12)
                                    .truncate()
                                    .text_color(if is_active { fg } else { muted });
                            });
                    })
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if close_clicked {
                    *action = OpenEditorAction::Close {
                        group_id,
                        tab_id: tab.id,
                    };
                } else if resp.clicked() {
                    *action = OpenEditorAction::Focus {
                        group_id,
                        tab_id: tab.id,
                    };
                }
            }
        }
    }
}
