//! Open Editors list. See openEditorsView.ts and views/media/openeditors.css.

use super::row::{ROW_HEIGHT, RowInteraction};
use crate::editor_groups::{EditorGroupNode, EditorTab, TabKind};
use crate::focus_zone::{self, ContextMenuTarget, FocusZone};
use crate::menus::{MenuId, MenuWhenEnv, TabContextAction, builders};
use crate::vsc_ui::{PaneDescriptor, VscScrollArea, vsc_context_menu};
use crate::{
    WorkbenchApp, file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};
use cpui::{CursorIcon, Response, Style, Ui};
use rscode_workspace::CommandId;

fn tab_count(node: &EditorGroupNode) -> usize {
    match node {
        EditorGroupNode::Split { first, second, .. } => tab_count(first) + tab_count(second),
        EditorGroupNode::Leaf(group) => group.tabs.len(),
    }
}

pub(super) fn size_pane(app: &WorkbenchApp, ui: &mut Ui<'_>, panes: &mut [PaneDescriptor<'_>]) {
    let groups = app.editor_groups.leaf_count();
    let rows = tab_count(&app.editor_groups.root) + if groups > 1 { groups } else { 0 };
    let setting = |key, default| {
        app.resolved_settings()
            .effective_value(key, None)
            .and_then(|v| v.as_u64())
            .unwrap_or(default) as usize
    };
    let min = rows.min(setting("explorer.openEditors.visible", 9).max(1));
    let max = rows.max(setting("explorer.openEditors.minVisible", 0));
    // Empty views still toggle their expanded chevron, without reserving a body.
    panes[0].expanded &= max > 0;
    panes[0].min_body_h = min as f32 * ROW_HEIGHT;
    let header = if app.shell_metrics.is_modern() {
        crate::vsc_ui::PANE_HEADER_MODERN_HEIGHT
    } else {
        crate::vsc_ui::PANE_HEADER_HEIGHT
    };
    let mut heights = [0.; 4];
    let stack = &app.explorer_panes.stack;
    crate::vsc_ui::compute_pane_heights(stack.last_total_height, header, panes, &mut heights);
    let ceiling = max as f32 * ROW_HEIGHT;
    if min == max || heights[0] > ceiling {
        // Let the stack redistribute any space above the content ceiling to the other views.
        panes[0].min_body_h = ceiling;
        panes[0].ratio = 0.;
        // A content ceiling stays fixed even if all other views start at their minimum.
        if !panes[1..].iter().any(|p| p.expanded && p.ratio > 0.) {
            for pane in &mut panes[1..] {
                pane.ratio = 1.;
            }
        }
    }
    // Input uses the previous frame's body rectangle.
    let extent = if panes[0].expanded {
        heights[0].min(ceiling)
    } else {
        0.
    };
    if ui.local_mut(
        "open-editors-extent",
        || 0.,
        |old| std::mem::replace(old, extent),
    ) != extent
    {
        ui.request_repaint();
    }
}

enum Action {
    Focus,
    Tab(TabContextAction),
    Resource(super::tree::ExplorerAction),
    CompareSaved,
}

fn context_menu(
    app: &WorkbenchApp,
    ui: &mut Ui<'_>,
    row: &Response,
    tab: &EditorTab,
    dirty: bool,
) -> Option<Action> {
    let mut routes = Vec::new();
    let chosen = vsc_context_menu(ui, row, |menu| {
        let file = tab.kind == TabKind::Text
            && app.tab_buffer_entry(tab).is_some()
            && app.workspace_index.is_some();
        let mut env = MenuWhenEnv::for_context_menu().for_explorer(
            false,
            !file,
            app.comparison_path().is_some(),
        );
        env.editor_has_available_ids = file;
        let platform = app.keymap.platform();
        builders::for_each_grouped(
            menu,
            MenuId::OpenEditorsContext,
            &env,
            |menu, id, title, _| {
                let action = match id {
                    "workbench.action.closeActiveEditor" => {
                        Some(Action::Tab(TabContextAction::Close))
                    }
                    "workbench.action.closeOtherEditors" => {
                        Some(Action::Tab(TabContextAction::CloseOthers))
                    }
                    "workbench.action.closeUnmodifiedEditors" => {
                        Some(Action::Tab(TabContextAction::CloseSaved))
                    }
                    "workbench.action.closeEditorsInGroup" => {
                        Some(Action::Tab(TabContextAction::CloseAll))
                    }
                    "workbench.files.action.compareWithSaved" if dirty && file => {
                        Some(Action::CompareSaved)
                    }
                    _ if file => {
                        let resource = if id == "workbench.action.reopenWithEditor" {
                            "explorer.openWith"
                        } else {
                            id
                        };
                        super::tree::row_command(resource)
                            .map(|make| Action::Resource(make(&tab.rel_path, &tab.title, false)))
                    }
                    _ => None,
                };
                let mut item = menu.item(title).disabled(action.is_none());
                if id == CommandId::SAVE.0 {
                    if let Some(keys) = crate::tooltip::format_command_shortcut(
                        &app.keymap,
                        CommandId::SAVE,
                        app.when_context(),
                    ) {
                        item = item.shortcut(keys);
                    }
                } else if let Some(keys) = builders::explorer::shortcut(id, platform)
                    .or_else(|| builders::tab_context_shortcut(id, platform))
                {
                    item = item.shortcut(keys);
                }
                if let Some(action) = action {
                    routes.push((item.id(), action));
                }
            },
        );
    })?;
    routes
        .into_iter()
        .find_map(|(id, action)| (id == chosen).then_some(action))
}

// comparers.ts::compareFileNamesDefault compares numeric runs, then disambiguates by length.
// shortcut: use Unicode lowercase and ASCII digits until a locale collator is available.
fn compare_titles(left: &str, right: &str) -> std::cmp::Ordering {
    fn parts(mut name: &str) -> impl Iterator<Item = (char, usize, &str)> {
        std::iter::from_fn(move || {
            let first = name.chars().next()?;
            if first.is_ascii_digit() {
                let end = name.bytes().take_while(u8::is_ascii_digit).count();
                let number = name[..end].trim_start_matches('0');
                name = &name[end..];
                Some(('0', number.len(), number))
            } else {
                name = &name[first.len_utf8()..];
                Some((first.to_lowercase().next().unwrap_or(first), 0, ""))
            }
        })
    }
    parts(left)
        .cmp(parts(right))
        .then_with(|| left.len().cmp(&right.len()))
        .then_with(|| right.cmp(left))
}

#[test]
fn alphabetical_titles_compare_numbers_without_integer_overflow() {
    let mut titles = ["A10", "a002", "a10", "a2", "a18446744073709551616"];
    titles.sort_by(|a, b| compare_titles(a, b));
    assert_eq!(
        titles,
        ["a2", "a002", "a10", "A10", "a18446744073709551616"]
    );
}

/// Render in grid order, preserving tab identity even when two groups share the same buffer.
pub fn render_open_editors_pane(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    const SORT: &str = "explorer.openEditors.sortOrder";
    let alphabetical = ui.local((SORT, app.settings_revision()), || {
        app.resolved_settings()
            .effective_value(SORT, None)
            .is_some_and(|v| v == "alphabetical")
    });
    let mut order = alphabetical.then(|| ui.local_mut(SORT, Vec::new, std::mem::take));
    let mut pending = None;
    let mut ordinal = 0;
    VscScrollArea::new().fill().children(ui, |ui| {
        ui.column().w_fill().px(4).children(|ui| {
            render_group_node(
                ui,
                app,
                &app.editor_groups.root,
                &mut ordinal,
                &mut order,
                &mut pending,
            );
        });
    });

    if let Some(order) = order {
        ui.local_mut(SORT, Vec::new, |slot| *slot = order);
    }
    let Some((group_id, tab_id, action)) = pending else {
        return;
    };
    let Some(group) = app.editor_groups.root.find_group_mut(group_id) else {
        return;
    };
    let Some(index) = group.tabs.iter().position(|t| t.id == tab_id) else {
        return;
    };
    match action {
        Action::Tab(action) => app.apply_tab_context_action(ui, group_id, index, action),
        Action::CompareSaved => {
            let path = group.tabs[index].rel_path.clone();
            app.compare_with_saved(path);
        }
        Action::Resource(resource) => {
            if matches!(
                resource,
                super::tree::ExplorerAction::OpenWith(_)
                    | super::tree::ExplorerAction::OpenToSide { .. }
            ) {
                group.active_tab = index;
                app.editor_groups.focus_group(group_id);
                app.sync_active_metadata();
            }
            app.apply_explorer_action(resource, ui);
        }
        Action::Focus => {
            group.active_tab = index;
            app.editor_groups.focus_group(group_id);
            app.sync_active_metadata();
        }
    }
}

fn render_group_node(
    ui: &mut Ui<'_>,
    app: &WorkbenchApp,
    node: &EditorGroupNode,
    ordinal: &mut usize,
    order: &mut Option<Vec<usize>>,
    pending: &mut Option<(u64, u64, Action)>,
) {
    let group = match node {
        EditorGroupNode::Split { first, second, .. } => {
            render_group_node(ui, app, first, ordinal, order, pending);
            render_group_node(ui, app, second, ordinal, order, pending);
            return;
        }
        EditorGroupNode::Leaf(group) => group,
    };
    let fg = to_cpui_color(app.colors.side_bar_fg);
    if matches!(app.editor_groups.root, EditorGroupNode::Split { .. }) {
        *ordinal += 1;
        ui.row()
            .w_fill()
            .h(ROW_HEIGHT)
            .pl(8)
            .items_center()
            .children(|ui| {
                ui.text(format_args!("GROUP {ordinal}"))
                    .text_size(11)
                    .font_semibold()
                    .text_color(fg);
            });
    }

    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    let colors =
        focus_zone::resolve_list_focus_colors(&app.active_theme, app.shell_metrics.is_modern());
    let hover = to_cpui_color(app.colors.list_hover_bg);
    if let Some(indices) = order {
        indices.clear();
        indices.extend(0..group.tabs.len());
        // The original position breaks ties without allocating a stable-sort buffer.
        indices.sort_unstable_by(|&a, &b| {
            compare_titles(&group.tabs[a].title, &group.tabs[b].title).then(a.cmp(&b))
        });
    }
    for row in 0..group.tabs.len() {
        let index = order.as_ref().map_or(row, |indices| indices[row]);
        let tab = &group.tabs[index];
        let selected = group.id == app.editor_groups.active_group_id && group.active_tab == index;
        let target = ContextMenuTarget::OpenEditorRow(tab.id);
        let locked = focus_zone::context_menu_target() == Some(target);
        let dirty = tab.is_dirty
            || app
                .tab_buffer_entry(tab)
                .is_some_and(|b| b.buffer.is_dirty());
        let mut hit = RowInteraction::default();
        let mut close = false;
        let (_, row) = ui.key(("open-editor", group.id, tab.id), |ui| {
            let show = RowInteraction::reveal(ui, tab.id, selected || tab.is_sticky || dirty);
            let style = Style::row()
                .w_fill()
                .h(ROW_HEIGHT)
                .pl(8)
                .items_center()
                .rounded(colors.row_radius)
                .overflow_hidden()
                .bg(if selected {
                    colors.inactive_selection_bg
                } else {
                    transparent()
                });
            let style = if locked {
                style.border(1, colors.focus_border)
            } else {
                style
            };
            ui.container(style)
                .hover(|s| if selected || locked { s } else { s.bg(hover) })
                .children_with_response(|ui| {
                    let (_, button) = ui
                        .container(Style::row().size(20, 20).rounded(3).center())
                        .hover(|s| s.bg(hover))
                        .children_with_response(|ui| {
                            if show {
                                let icon = match (tab.is_sticky, dirty) {
                                    (true, true) => "pinned-dirty",
                                    (true, false) => "pinned",
                                    (false, true) => "circle-filled",
                                    (false, false) => "close",
                                };
                                render_codicon(ui, icons, app.font_kinds, icon, "×", 16., fg);
                            }
                        });
                    close = button.clicked();
                    hit.inline(ui, &button, if tab.is_sticky { "Unpin" } else { "Close" });
                    let icon = file_icon_for_path(icons, &tab.rel_path, tab.language);
                    render_resolved_icon(ui, icon, app.font_kinds, &app.icon_bitmaps, 16.);
                    ui.text(tab.title.as_str())
                        .ml(6)
                        .text_size(13)
                        .truncate()
                        .text_color(fg);
                })
        });
        hit.track(ui, tab.id, &row);
        let row = hit.target(row);
        if row.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if row.secondary_clicked() {
            focus_zone::lock_context_menu_target(FocusZone::Explorer, target);
        }
        let action = if close {
            Some(Action::Tab(if tab.is_sticky {
                TabContextAction::TogglePin
            } else {
                TabContextAction::Close
            }))
        } else if row.clicked() {
            Some(Action::Focus)
        } else {
            context_menu(app, ui, &row, tab, dirty)
        };
        if let Some(action) = action {
            *pending = Some((group.id, tab.id, action));
        }
    }
}
