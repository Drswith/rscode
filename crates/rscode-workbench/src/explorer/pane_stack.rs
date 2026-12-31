//! Explorer default `PaneView` vertical accordion stack (`ADR-0005` Decision F, `DRS-328`):
//! `Open Editors` (optional, hidden by default) + `Folders` + `Outline` + `Timeline`.

use cpui::{Style, Ui};
use rscode_workspace::WorkspaceIndex;

pub use super::pane_state::{ExplorerPaneId, ExplorerPaneState, render_explorer_header_more_menu};
use super::multi_root::render_multi_root_explorer_tree;
use super::open_editors::render_open_editors_pane;
use super::toolbar::{ExplorerHeaderToolbarAction, render_explorer_header_toolbar};
use super::tree::{ExplorerAction, render_explorer_tree, render_with_resources};
use crate::editor_groups::EditorGroup;
use crate::outline_view::{self, render_outline_toolbar};
use crate::timeline_view::{self, render_timeline_toolbar};
use crate::view_containers::{
    ViewContainerId, ViewRelocationAction, relocation_entries,
};
use crate::vsc_ui::{PaneDescriptor, PaneStackColors, PaneStackEvent, VscPaneStack};
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

/// Renders Explorer's vertical `PaneView` accordion stack with zero steady-frame allocations.
pub(crate) fn render_explorer_pane_stack(app: &mut WorkbenchApp, ui: &mut Ui<'_>) {
    let outline_in_primary =
        app.view_containers.container_of(&ViewContainerId::Outline) == &ViewContainerId::Explorer;
    let timeline_in_primary =
        app.view_containers.container_of(&ViewContainerId::Timeline) == &ViewContainerId::Explorer;

    let slot = app.view_containers.slot_of(&ViewContainerId::Explorer);
    let mut docked = [ExplorerPaneId::Folders; 4];
    let count = app
        .explorer_panes
        .docked_panes(outline_in_primary, timeline_in_primary, &mut docked);

    if count == 0 {
        let muted = to_cpui_color(app.colors.tab_inactive_fg);
        ui.container(Style::column().fill().p(12)).children(|ui| {
            ui.text("No Explorer panes visible. Use ... to show panes.")
                .text_sm()
                .text_color(muted);
        });
        return;
    }

    // Copy workspace / folder title onto a stack buffer (zero steady-frame heap allocations).
    let mut title_buf = [0u8; 64];
    let raw_folders_title = app.write_explorer_workspace_header(&mut title_buf);
    let mut upper_buf = [0u8; 64];
    let is_modern = app.shell_metrics.is_modern();
    let folders_title = if !is_modern {
        let len = raw_folders_title.len().min(upper_buf.len());
        upper_buf[..len].copy_from_slice(&raw_folders_title.as_bytes()[..len]);
        upper_buf[..len].make_ascii_uppercase();
        std::str::from_utf8(&upper_buf[..len]).unwrap_or(raw_folders_title)
    } else {
        raw_folders_title
    };

    let mut descriptors = [PaneDescriptor {
        key: "",
        title: "",
        expanded: false,
        ratio: 0.25,
        min_body_h: 44.0,
    }; 4];
    let nls = std::sync::Arc::clone(&app.nls_catalog);
    for (i, &pane) in docked[..count].iter().enumerate() {
        let title = if pane == ExplorerPaneId::Folders {
            folders_title
        } else if !nls.is_empty()
            && let Some(key) = pane.nls_key()
        {
            nls.lookup_plain(key)
        } else if is_modern {
            pane.menu_label()
        } else {
            pane.header_label()
        };
        descriptors[i] = PaneDescriptor {
            key: pane.key(),
            title,
            expanded: app.explorer_panes.is_expanded(pane),
            ratio: app.explorer_panes.ratio(pane),
            min_body_h: pane.min_body_height(),
        };
    }
    if docked[0] == ExplorerPaneId::OpenEditors && count > 1 {
        super::open_editors::size_pane(app, ui, &mut descriptors[..count]);
    }

    let colors = PaneStackColors {
        header_bg: to_cpui_color(app.colors.side_bar_bg),
        header_fg: to_cpui_color(app.colors.side_bar_fg),
        header_border: to_cpui_color(app.colors.side_bar_border),
        // `paneview.css` defines no background tint on `.pane-header:hover`.
        header_hover_bg: to_cpui_color(app.colors.side_bar_bg),
        // Live Electron 1.151.1 DOM probe (`05_01`): modern dark `#8C8C8C`, modern light `#6C6C6C`, classic `#CCCCCC`.
        chevron_fg: if is_modern {
            if app.is_dark_theme {
                cpui::Color::hex(0x8C8C8C)
            } else {
                cpui::Color::hex(0x636363)
            }
        } else {
            to_cpui_color(app.colors.side_bar_fg)
        },
        sash_hover_border: to_cpui_color(app.colors.widget_surface.sash_hover_border),
        show_header_border: true,
    };

    let mut stack_state = app.explorer_panes.stack;
    let mut pending_reloc: Option<(ViewContainerId, ViewRelocationAction)> = None;
    let mut pending_toggle = None;
    let mut pending_outline_jump: Option<u32> = None;
    let mut pending_explorer_act = ExplorerAction::None;
    let mut pending_toolbar_act = ExplorerHeaderToolbarAction::None;
    let mut pending_timeline_refresh = false;
    let when_ctx = app.when_context();

    let event = VscPaneStack::show(
        ui,
        app,
        &mut stack_state,
        &descriptors[..count],
        colors,
        |app, ui, idx, _, color| {
            let expanded = app.explorer_panes.is_expanded(docked[idx]);
            let icons = if app.is_dark_theme {
                &app.icon_theme_dark
            } else {
                &app.icon_theme_light
            };
            let chev = if expanded {
                "chevron-down"
            } else {
                "chevron-right"
            };
            let fallback = if expanded { "▾" } else { "▸" };
            let modern = app.shell_metrics.is_modern();
            let is_light_modern = modern && !app.is_dark_theme;
            ui.container(
                Style::row()
                    .w(if modern {
                        if is_light_modern { 16.0 } else { 18.0 }
                    } else {
                        14.0
                    })
                    .pl(if modern {
                        if is_light_modern { 2.0 } else { 5.0 }
                    } else {
                        0.0
                    })
                    .pr(0.0)
                    .pt(if modern {
                        3.0
                    } else {
                        1.0
                    })
                    .items_center()
                    .justify_center(),
            )
            .children(|ui| {
                render_codicon(
                    ui,
                    icons,
                    app.font_kinds,
                    chev,
                    fallback,
                    if is_light_modern || !modern { 16.0 } else { 14.0 },
                    color,
                );
            });
        },
        |app, ui, idx, hovered| {
            let icons = if app.is_dark_theme {
                &app.icon_theme_dark
            } else {
                &app.icon_theme_light
            };
            // paneview.css: hovering the body also reveals the expanded pane's actions.
            let pointer_in_pane = ui.pointer().is_some_and(|(px, py)| {
                app.explorer_panes.stack.header_rects[idx].contains(px, py)
                    || app.explorer_panes.stack.body_rects[idx].contains(px, py)
            });
            match docked[idx] {
                ExplorerPaneId::OpenEditors => {
                    let count = app.unsaved_file_count();
                    if count > 0 {
                        ui.container(Style::row().px(4.0).py(2.0).rounded(10.0)
                            .bg(to_cpui_color(app.colors.badge_bg))).children(|ui| {
                            ui.text(format_args!("{count} unsaved")).text_size(11)
                                .text_color(to_cpui_color(app.colors.badge_fg));
                        });
                    }
                }
                ExplorerPaneId::Folders => {
                    let explorer_focused = crate::focus_zone::current_focus_zone()
                        == crate::focus_zone::FocusZone::Explorer;
                    if hovered || pointer_in_pane || explorer_focused {
                        let act = render_explorer_header_toolbar(
                            ui,
                            &app.colors,
                            icons,
                            app.font_kinds,
                            &app.keymap,
                            when_ctx,
                        );
                        if act != ExplorerHeaderToolbarAction::None {
                            pending_toolbar_act = act;
                        }
                    }
                }
                ExplorerPaneId::Outline
                    if hovered
                        || app.explorer_panes.is_expanded(ExplorerPaneId::Outline)
                        || app.outline_state.filter_visible =>
                {
                    render_outline_toolbar(
                        ui,
                        &mut app.outline_state,
                        &app.colors,
                        icons,
                        app.font_kinds,
                        &app.keymap,
                        when_ctx,
                    );
                }
                ExplorerPaneId::Timeline
                    if (hovered || pointer_in_pane)
                        && app.explorer_panes.is_expanded(ExplorerPaneId::Timeline)
                        && render_timeline_toolbar(ui, &app.colors, icons, app.font_kinds) =>
                {
                    pending_timeline_refresh = true;
                }
                _ => {}
            }
        },
        |app, ui, idx, hdr_resp| {
            let pane = docked[idx];
            if let Some(vc_id) = pane.view_container_id()
                && let Some(target) = crate::view_host::track_view_drag_free(
                    &mut app.view_drag,
                    &app.last_layout,
                    ui,
                    &vc_id,
                    hdr_resp,
                    slot,
                )
            {
                pending_reloc = Some((vc_id, ViewRelocationAction::MoveTo(target)));
            }
            let mut toggles = Vec::new();
            let mut moves = Vec::new();
            let chosen = crate::vsc_ui::vsc_context_menu(ui, hdr_resp, |menu| {
                toggles = app.explorer_panes.visibility_entries(
                    menu, &app.view_containers, app.explorer_has_folders(), Some(pane),
                );
                if pane.view_container_id().is_some() {
                    menu.submenu("Move To", |sub| {
                        relocation_entries(sub, slot, &mut moves);
                    });
                }
            });
            if let Some(id) = chosen {
                if let Some((_, target)) = toggles.into_iter().find(|(i, _)| *i == id) {
                    pending_toggle = Some(target);
                } else if let Some(view) = pane.view_container_id()
                    && let Some((_, act)) = moves.into_iter().find(|(i, _)| *i == id)
                {
                    pending_reloc = Some((view, act));
                }
            }
        },
        |app, ui, idx, _body_h| match docked[idx] {
            ExplorerPaneId::OpenEditors => {
                render_open_editors_pane(app, ui);
            }
            ExplorerPaneId::Folders => {
                crate::vsc_ui::tooltip::with_hover_group(
                    crate::vsc_ui::HoverGroup::ExplorerTree,
                    || {
                        if app.multi_root.workspace.roots().len() >= 2 {
                            render_multi_root_explorer_tree(app, ui);
                        } else {
                            // The tree filter shadow clips at the inner edge of the pane (tree.css).
                            let stroke = app.shell_metrics.is_modern() && app.explorer_panes.ux.filter.open;
                            ui.column().fill().pt(if stroke { 1 } else { 0 }).children(|ui| {
                                ui.column().fill().overflow_hidden().children(|ui| {
                                    pending_explorer_act = render_single_root_folders_pane(app, ui, when_ctx, nls.as_ref());
                                });
                            });
                        }
                    },
                );
            }
            ExplorerPaneId::Outline => {
                if let Some(line_1) = outline_view::render_outline_pane(app, ui) {
                    pending_outline_jump = Some(line_1);
                }
            }
            ExplorerPaneId::Timeline => {
                timeline_view::render_timeline_pane(app, ui);
            }
        },
    );

    app.explorer_panes.stack = stack_state;

    match event {
        PaneStackEvent::None => {}
        PaneStackEvent::ToggleExpanded(idx) => {
            if !pending_timeline_refresh && pending_toolbar_act == ExplorerHeaderToolbarAction::None && idx < count {
                app.explorer_panes.toggle_expanded(docked[idx]);
            }
        }
        PaneStackEvent::ResizedPair {
            upper,
            lower,
            upper_ratio,
            lower_ratio,
        } => {
            if upper < count && lower < count {
                app.explorer_panes.set_ratio(docked[upper], upper_ratio);
                app.explorer_panes.set_ratio(docked[lower], lower_ratio);
            }
        }
    }

    if pending_toolbar_act != ExplorerHeaderToolbarAction::None {
        app.apply_explorer_header_toolbar_action(pending_toolbar_act);
    }
    if pending_explorer_act != ExplorerAction::None {
        app.apply_explorer_action(pending_explorer_act, ui);
    }
    if let Some(line_1) = pending_outline_jump {
        app.goto_line_in_active_tab(line_1, Some(1));
    }
    if pending_timeline_refresh {
        app.refresh_timeline_history();
    }
    if let Some(pane) = pending_toggle {
        app.explorer_panes.toggle_visible(pane);
    }
    if let Some((vc_id, reloc)) = pending_reloc {
        app.apply_view_relocation_action(&vc_id, reloc);
    }
}

fn render_single_root_folders_pane(
    app: &mut WorkbenchApp,
    ui: &mut Ui<'_>,
    when_ctx: rscode_workspace::WhenContext,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> ExplorerAction {
    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    if when_ctx.contains(rscode_workspace::WhenContext::EXPLORER_FOCUS)
        && app.explorer_inline.is_none() && super::filter::filter_shortcut_pressed(ui)
    {
        let expanded = app
            .workspace_index
            .as_ref()
            .map(WorkspaceIndex::expanded_paths)
            .unwrap_or_default();
        app.explorer_panes
            .ux
            .filter
            .open_overlay(expanded, app.explorer_panes.ux.scroll_y);
    }
    let mut overlay_act = super::filter::render_tree_filter_overlay(
        ui,
        &mut app.explorer_panes.ux.filter,
        &app.colors,
        icons,
        app.font_kinds,
    );
    if overlay_act == super::filter::FilterOverlayAction::None
        && app.explorer_panes.ux.filter.open
        && crate::vsc_ui::floating_menu::active_menu_rect().is_none()
        && ui.take_key(cpui::Key::Escape)
    {
        overlay_act = super::filter::FilterOverlayAction::CloseAndRestore;
    }
    match overlay_act {
        super::filter::FilterOverlayAction::None => {}
        super::filter::FilterOverlayAction::ToggleMode => {
            app.explorer_panes.ux.filter.mode = app.explorer_panes.ux.filter.mode.toggle();
        }
        super::filter::FilterOverlayAction::ToggleFuzzy => {
            app.explorer_panes.ux.filter.toggle_fuzzy();
            ui.request_repaint();
        }
        super::filter::FilterOverlayAction::CloseAndRestore => {
            let (saved_exp, saved_scroll) = app.explorer_panes.ux.filter.close_and_restore();
            app.explorer_panes.ux.invalidate_filter_cache();
            if let (Some(paths), Some(index)) = (saved_exp, app.workspace_index.as_mut()) {
                index.set_expanded_paths(paths);
            }
            if let Some(sy) = saved_scroll {
                app.explorer_panes.ux.scroll_y = sy;
            }
        }
    }

    let editor = app.editor_groups.active_group().and_then(EditorGroup::active_tab_ref);
    let active_path = editor.map(|t| t.rel_path.as_path());
    let diag_map = if app.problems_decorations_enabled {
        app.diagnostics.explorer_severities()
    } else {
        &app.empty_diagnostics_map
    };

    if let Some(index) = app.workspace_index.as_ref() {
        app.explorer_panes.ux.sync_filter_cache(index);
        let use_filtered = app.explorer_panes.ux.filter.open
            && app.explorer_panes.ux.filter.mode == super::filter::TreeFilterMode::Filter
            && !app.explorer_panes.ux.filter.query.trim().is_empty();
        if !app.explorer_panes.ux.compact_folders && !use_filtered {
            app.explorer_panes
                .ux
                .ensure_uncollapsed_cache(index.visible_tree_rows());
        }
        let mut owned_cached = Vec::new();
        let using_filtered_buf = use_filtered;
        let using_uncollapsed_buf = !use_filtered && !app.explorer_panes.ux.compact_folders;
        if using_filtered_buf {
            owned_cached = std::mem::take(&mut app.explorer_panes.ux.cached_filtered_rows);
        } else if using_uncollapsed_buf {
            owned_cached = std::mem::take(&mut app.explorer_panes.ux.cached_flat_uncollapsed);
        }
        let rows: &[rscode_workspace::CompactTreeRow] = if using_filtered_buf || using_uncollapsed_buf {
            &owned_cached
        } else {
            index.compact_tree_rows()
        };
        if using_filtered_buf && rows.is_empty() {
            crate::vsc_ui::VscHoverTooltip::dismiss_empty_tree(ui);
        }
        // listWidget.ts TypeNavigationController listens only on the list, outside editables.
        let tree_focused = crate::focus_zone::file_tree_focused()
            && !app.text_input_owns_focus()
            && !app.editor_focused && !app.terminal_focused && !app.diff_focused
            && crate::vsc_ui::action::keyboard_focus().is_none()
            && app.explorer_inline.is_none()
            && crate::vsc_ui::floating_menu::active_menu_rect().is_none();
        let ux = &mut app.explorer_panes.ux;
        if !ux.filter.open {
            ux.sync_editor_focus(rows, editor.map(|t| (t.id, t.rel_path.as_path())));
        }
        let mut rename = None;
        if tree_focused && !ux.filter.open {
            rename = ux.take_rename(ui, rows, app.keymap.platform());
            ux.poll_segment_keys(ui, rows);
            if ux.focused_row_idx.is_some()
                && let Some(prefix) = ux.type_nav.poll_ui(ui, std::time::Instant::now())
                && let Some(hit) = super::filter::find_type_nav_match(
                    rows.iter().map(|r| r.name.as_str()),
                    &prefix,
                )
            {
                ux.focused_row_idx = Some(hit);
                ux.focused_node_id = Some(rows[hit].node_id);
                ux.focused_segment_idx = rows[hit].segments.len().saturating_sub(1);
                crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Explorer);
            }
        }
        let act = render_with_resources(
            ui,
            rows,
            &mut app.explorer_panes.ux,
            active_path,
            diag_map,
            &mut app.explorer_inline,
            &app.active_theme,
            icons,
            &app.icon_bitmaps,
            app.font_kinds,
            &app.keymap,
            when_ctx,
            Some(&app.extensions),
            nls,
            Some(index),
            app.problems_decorations_enabled.then_some(&app.diagnostics),
        );
        if using_filtered_buf {
            app.explorer_panes.ux.cached_filtered_rows = owned_cached;
        } else if using_uncollapsed_buf {
            app.explorer_panes.ux.cached_flat_uncollapsed = owned_cached;
        }
        return rename.unwrap_or(act);
    }

    render_explorer_tree(
        ui,
        None,
        &app.explorer_nodes,
        active_path,
        diag_map,
        &mut app.explorer_inline,
        &app.active_theme,
        icons,
        &app.icon_bitmaps,
        app.font_kinds,
        &app.keymap,
        when_ctx,
        Some(&app.extensions),
        nls,
    )
}

#[test]
fn timeline_opens_at_its_minimum_and_keeps_actions_on_body_hover() {
    use cpui_test::{Harness, Role, Setup};
    use rscode_theme::IconThemeProvider;

    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::default();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let refresh = app.icon_theme_dark.codicon_char("refresh").unwrap().to_string();
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts), app);
    h.settle();
    let header = h.app.explorer_panes.stack.header_rects[2];
    let point = (header.x + 40., header.y + header.h / 2.);
    h.click_at(point);
    h.settle();
    let stack = h.app.explorer_panes.stack;
    assert_eq!(stack.body_rects[2].h, 120.);
    assert!(stack.body_rects[2].contains(point.0, point.1));
    let action = h.all(Role::Label).into_iter().find(|e| {
        e.name() == Some(refresh.as_str()) && stack.header_rects[2].contains(e.center().0, e.center().1)
    }).expect("Timeline refresh on body hover");
    h.click_at(action.center());
    h.settle();
    assert!(h.app.explorer_panes.is_expanded(ExplorerPaneId::Timeline));

    let sash = stack.sash_rects[0].unwrap();
    let start = (sash.x + 40., sash.y + sash.h / 2.);
    h.drag_at(start, (start.0, start.1 - 60.));
    h.settle();
    let resized = h.app.explorer_panes.stack.body_rects[2].h;
    assert!((resized - 180.).abs() < 1.);
    for _ in 0..2 {
        let header = h.app.explorer_panes.stack.header_rects[2];
        h.click_at((header.x + 40., header.y + header.h / 2.));
        h.settle();
    }
    assert_eq!(h.app.explorer_panes.stack.body_rects[2].h, resized);
}

#[test]
fn timeline_fills_below_capped_open_editors_and_drag_preserves_folders_height() {
    use cpui_test::{Harness, Setup};
    use ExplorerPaneId::{Folders, OpenEditors, Outline, Timeline};

    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::default();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let rows = app.editor_groups.active_group().unwrap().tabs.len();
    assert!(rows >= 2);
    app.explorer_panes.set_visible(OpenEditors, true);
    app.explorer_panes.set_expanded(Folders, false);
    app.explorer_panes.set_expanded(Timeline, true);
    let mut h = Harness::with(Setup::new().size(1024, 768).fonts(fonts), app);
    h.settle();
    let stack = h.app.explorer_panes.stack;
    let ceiling = rows as f32 * super::row::ROW_HEIGHT;
    assert_eq!(stack.body_rects[0].h, ceiling);
    let remaining = stack.last_total_height - 4. * stack.header_rects[0].h - ceiling;
    assert!((stack.body_rects[3].h - remaining).abs() < 1.);
    assert_eq!(h.app.explorer_panes.ratio(Timeline), 0.);

    h.app.explorer_panes.set_visible(OpenEditors, false);
    h.app.explorer_panes.set_expanded(Folders, true);
    h.app.explorer_panes.set_expanded(Outline, true);
    h.frame();
    h.frame();
    h.settle();
    let stack = h.app.explorer_panes.stack;
    assert_eq!(stack.body_rects[1].h, 120.);
    let sash = stack.sash_rects[0].unwrap();
    let start = (sash.x + 40., sash.y + sash.h / 2.);
    h.drag_at(start, (start.0, start.1 - 80.));
    h.settle();
    let before = h.app.explorer_panes.stack;
    assert!((before.body_rects[1].h - 200.).abs() < 1.);
    assert_eq!(before.body_rects[2].h, 120.);
    let sash = before.sash_rects[1].unwrap();
    let start = (sash.x + 40., sash.y + sash.h / 2.);
    h.drag_at(start, (start.0, start.1 - 40.));
    h.settle();
    let after = h.app.explorer_panes.stack;
    for (i, delta) in [0., -40., 40.].into_iter().enumerate() {
        assert!((after.body_rects[i].h - before.body_rects[i].h - delta).abs() < 1.);
    }
}
