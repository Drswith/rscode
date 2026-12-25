//! Editor group tab bar header (`connected` / `pill` / `classic`) and group actions
//! (`ADR-0005` Decision B, `DRS-323`).

use cpui::{Color, CursorIcon, Rect, Side, Style, Ui};
use rscode_workspace::CommandId;

use super::{GroupEvents, GroupRenderCtx};
use crate::editor_groups::{EditorGroup, EditorTab};
use crate::group_modal::render_group_more_menu;
use crate::menus::TabContextAction;
use crate::menus::builders::render_tab_context_menu;
use crate::shell_metrics::{EditorTabStyle, ShellMode};
use crate::tooltip::{workbench_tooltip, workbench_tooltip_owned};
use crate::vsc_ui::CORNER_RADIUS_SMALL;
use crate::{file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color, transparent};

struct TabPalette {
    active_bg: Color,
    active_fg: Color,
    inactive_bg: Color,
    inactive_fg: Color,
    border_top: Color,
    border: Color,
    tab_divider: Color,
    card_border: Color,
    hover_bg: Color,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_group_tab_bar(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    is_group_active: bool,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    let colors = &ctx.theme.colors;
    let metrics = ctx.shell_metrics;
    let is_modern = metrics.is_modern();
    let is_compact = matches!(metrics.mode, ShellMode::ModernCompact);
    let is_pill = is_modern && metrics.tab_style == EditorTabStyle::Pill;
    let tab_bar_bg = to_cpui_color(if is_modern {
        colors.connected_tabs_bg
    } else {
        colors.tab_bar_bg
    });
    let pal = TabPalette {
        active_bg: to_cpui_color(if is_modern {
            colors.editor_bg
        } else {
            colors.tab_active_bg
        }),
        active_fg: to_cpui_color(colors.tab_active_fg),
        inactive_bg: to_cpui_color(if is_modern {
            colors.connected_tabs_bg
        } else {
            colors.tab_inactive_bg
        }),
        inactive_fg: to_cpui_color(colors.tab_inactive_fg),
        border_top: to_cpui_color(colors.tab_active_border_top),
        border: to_cpui_color(colors.tab_border),
        tab_divider: to_cpui_color(colors.tab_divider),
        card_border: to_cpui_color(colors.card_border),
        hover_bg: to_cpui_color(colors.list_hover_bg),
    };
    let active_idx = group.active_tab;
    let row_h = if is_modern {
        if is_compact { 24 } else { 28 }
    } else {
        34
    };
    let total_h = if is_modern { row_h } else { 35 };

    ui.container(Style::column().w_fill().h(total_h).bg(tab_bar_bg).overflow_hidden())
        .children(|ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .h(row_h)
                    .items_center()
                    .justify_between()
                    .overflow_hidden(),
            )
            .children(|ui| {
                let strip_style = if is_modern {
                    Style::row()
                        .w_fill()
                        .h(row_h)
                        .pl(if is_pill { 6 } else { 0 })
                        .gap(if is_pill { 4 } else { 0 })
                        .items_center()
                        .overflow_hidden()
                } else {
                    Style::row().w_fill().h(34).items_center().overflow_hidden()
                };
                ui.container(strip_style).children(|ui| {
                    for (idx, tab) in group.tabs.iter().enumerate() {
                        let is_active = idx == active_idx;
                        let is_hovered = ctx.hovered_tab == Some(tab.id);
                        let show_close_glyph = tab.is_dirty || is_active || is_hovered;
                        let reserve_close_slot =
                            !is_modern || metrics.tab_action_reserve_space || show_close_glyph;
                        let next_is_active = idx + 1 == active_idx;
                        let mut close_hovered = false;

                        let tab_resp = ui.key(tab.id, |ui| {
                            if is_modern && is_pill {
                                render_pill_tab(
                                    ui, group.id, idx, tab, is_active, is_group_active,
                                    is_compact, show_close_glyph, reserve_close_slot,
                                    ctx, &pal, events, &mut close_hovered,
                                )
                            } else if is_modern {
                                render_connected_tab(
                                    ui, group.id, idx, tab, is_active, is_compact,
                                    show_close_glyph, reserve_close_slot,
                                    ctx, &pal, events, &mut close_hovered,
                                )
                            } else {
                                render_classic_tab(
                                    ui, group.id, idx, tab, is_active, is_group_active,
                                    ctx, &pal, events,
                                )
                            }
                        });

                        if tab_resp.hovered() || close_hovered {
                            ui.set_cursor(CursorIcon::Pointer);
                            events.hovered_tab = Some(tab.id);
                        }
                        workbench_tooltip_owned(
                            ui, &tab_resp, tab.rel_path.display(), None, Side::Bottom,
                            ctx.keymap, ctx.when_ctx,
                        );
                        let tab_ctx_act = render_tab_context_menu(
                            ui, &tab_resp, tab.is_preview, ctx.leaf_count,
                            ctx.keymap, ctx.when_ctx, ctx.extensions, ctx.nls,
                        );
                        if tab_ctx_act != TabContextAction::None {
                            events.tab_context_action = Some((group.id, idx, tab_ctx_act));
                        }
                        if tab_resp.double_clicked() {
                            events.pin_tab = Some((group.id, idx));
                        } else if tab_resp.clicked() {
                            events.select_tab = Some((group.id, idx));
                        }
                        if is_modern {
                            if !is_active && !next_is_active && idx + 1 < group.tabs.len() {
                                ui.container(Style::row().w(1).h(14).bg(pal.tab_divider))
                                    .children(|_| {});
                            }
                        } else {
                            ui.container(Style::row().w(1).h(34).bg(pal.border)).children(|_| {});
                        }
                    }
                });

                render_group_actions(ui, group.id, &pal, ctx, events, group_close_rects, group_more_rects);
            });
            if !is_modern {
                ui.container(Style::row().w_fill().h(1).bg(pal.border)).children(|_| {});
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_pill_tab(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    is_group_active: bool,
    is_compact: bool,
    show_close_glyph: bool,
    reserve_close_slot: bool,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) -> cpui::Response {
    let tab_h = if is_compact { 20 } else { 24 };
    let slot_h = if is_compact { 24 } else { 28 };
    let mut style = Style::row()
        .h(tab_h)
        .px(10)
        .gap(6)
        .items_center()
        .rounded(CORNER_RADIUS_SMALL);
    if is_active {
        style = style.bg(pal.active_bg).border(
            1,
            if is_group_active {
                pal.card_border
            } else {
                pal.border
            },
        );
    } else {
        style = style.bg(transparent());
    }
    let (_, resp) = ui
        .container(Style::row().h(slot_h).items_center())
        .children_with_response(|ui| {
            ui.container(style)
                .hover(|s| if is_active { s } else { s.bg(pal.hover_bg) })
                .children(|ui| {
                    render_tab_inner(
                        ui, group_id, idx, tab, is_active, show_close_glyph,
                        reserve_close_slot, ctx, pal, events, close_hovered,
                    );
                });
        });
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_connected_tab(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    is_compact: bool,
    show_close_glyph: bool,
    reserve_close_slot: bool,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) -> cpui::Response {
    // Modern UI connected tabs: NO 2px top blue accent bar!
    // Active tab has 24px (20px compact) visual height, 4px top radius, 1px card_border
    // outline, omitting the left edge when flush-left (idx == 0), seamlessly merging down
    // into `editor.background`.
    let tab_h = if is_compact { 20 } else { 24 };
    let slot_h = if is_compact { 24 } else { 28 };
    let is_first = idx == 0;

    let (_, resp) = ui
        .container(Style::column().h(slot_h).justify_end())
        .children_with_response(|ui| {
            if is_active {
                ui.container(
                    Style::column()
                        .h(tab_h)
                        .bg(pal.active_bg)
                        .rounded_t(CORNER_RADIUS_SMALL)
                        .overflow_hidden(),
                )
                .children(|ui| {
                    // Top 1px connected outline.
                    ui.container(Style::row().w_fill().h(1).bg(pal.card_border));
                    ui.container(Style::row().h(tab_h - 1).items_center()).children(|ui| {
                        // Omit left vertical stroke when flush against the left edge.
                        if !is_first {
                            ui.container(Style::row().w(1).h_fill().bg(pal.card_border));
                        }
                        ui.container(Style::row().h_fill().px(10).gap(6).items_center())
                            .children(|ui| {
                                render_tab_inner(
                                    ui, group_id, idx, tab, true, show_close_glyph,
                                    reserve_close_slot, ctx, pal, events, close_hovered,
                                );
                            });
                        ui.container(Style::row().w(1).h_fill().bg(pal.card_border));
                    });
                });
            } else {
                ui.container(
                    Style::row()
                        .h(tab_h)
                        .px(10)
                        .gap(6)
                        .bg(pal.inactive_bg)
                        .rounded_t(CORNER_RADIUS_SMALL)
                        .items_center(),
                )
                .hover(|s| s.bg(pal.hover_bg))
                .children(|ui| {
                    render_tab_inner(
                        ui, group_id, idx, tab, false, show_close_glyph,
                        reserve_close_slot, ctx, pal, events, close_hovered,
                    );
                });
            }
        });
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_classic_tab(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    is_group_active: bool,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
) -> cpui::Response {
    let mut ignored_hover = false;
    let (_, resp) = ui
        .container(Style::column().h(34).bg(if is_active {
            pal.active_bg
        } else {
            pal.inactive_bg
        }))
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill().h(2).bg(if is_active && is_group_active {
                pal.border_top
            } else {
                transparent()
            }));
            ui.container(Style::row().h(32).px(10).gap(6).items_center())
                .children(|ui| {
                    render_tab_inner(
                        ui, group_id, idx, tab, is_active, true, true, ctx, pal, events,
                        &mut ignored_hover,
                    );
                });
        });
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_tab_inner(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    show_close_glyph: bool,
    reserve_close_slot: bool,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) {
    let icon = file_icon_for_path(ctx.icons, &tab.rel_path, tab.language);
    render_resolved_icon(ui, icon, ctx.font_kinds, ctx.icon_bitmaps, 14.0);
    let title_el = ui.text(&tab.title).text_sm().text_color(if is_active {
        pal.active_fg
    } else {
        pal.inactive_fg
    });
    if tab.is_preview {
        let _ = title_el.italic();
    } else {
        let _ = title_el.not_italic();
    }
    if reserve_close_slot {
        let (_, close_r) = ui
            .container(Style::row().size(18, 18).rounded(4).center())
            .hover(|s| s.bg(pal.hover_bg))
            .children_with_response(|ui| {
                if tab.is_dirty {
                    render_codicon(
                        ui, ctx.icons, ctx.font_kinds, "circle-filled", "●", 10.0,
                        if is_active { pal.active_fg } else { pal.inactive_fg },
                    );
                } else if show_close_glyph {
                    render_codicon(
                        ui, ctx.icons, ctx.font_kinds, "close", "×", 13.0, pal.inactive_fg,
                    );
                }
            });
        if close_r.hovered() {
            *close_hovered = true;
            ui.set_cursor(CursorIcon::Pointer);
        }
        if close_r.clicked() {
            events.close_tab = Some((group_id, idx));
        }
        workbench_tooltip(
            ui, &close_r, "Close", Some(CommandId::CLOSE_ACTIVE_EDITOR),
            Side::Bottom, ctx.keymap, ctx.when_ctx,
        );
    }
}

fn render_group_actions(
    ui: &mut Ui<'_>,
    group_id: u64,
    pal: &TabPalette,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    ui.row().pr(6).gap(2).items_center().children(|ui| {
        let (_, split_r) = ui
            .container(Style::row().size(22, 22).rounded(4).center())
            .hover(|s| s.bg(pal.hover_bg))
            .children_with_response(|ui| {
                render_codicon(
                    ui, ctx.icons, ctx.font_kinds, "split-horizontal", "◫", 14.0, pal.inactive_fg,
                );
            });
        if split_r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        workbench_tooltip(
            ui, &split_r, "Split Editor Right", Some(CommandId::SPLIT_EDITOR),
            Side::Bottom, ctx.keymap, ctx.when_ctx,
        );
        if split_r.clicked() {
            events.split_group = Some(group_id);
        }

        if ctx.leaf_count > 1 {
            let (_, close_g_r) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(pal.hover_bg))
                .children_with_response(|ui| {
                    render_codicon(
                        ui, ctx.icons, ctx.font_kinds, "close", "×", 14.0, pal.inactive_fg,
                    );
                });
            group_close_rects.push((group_id, close_g_r.rect()));
            if close_g_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui, &close_g_r, "Close Group", Some(CommandId::CLOSE_EDITOR_GROUP),
                Side::Bottom, ctx.keymap, ctx.when_ctx,
            );
            if close_g_r.clicked() {
                events.close_group = Some(group_id);
            }

            let (_, more_r) = ui
                .container(Style::row().size(22, 22).rounded(4).center())
                .hover(|s| s.bg(pal.hover_bg))
                .children_with_response(|ui| {
                    render_codicon(
                        ui, ctx.icons, ctx.font_kinds, "ellipsis", "…", 14.0, pal.inactive_fg,
                    );
                });
            let more_rect = more_r.rect();
            group_more_rects.push((group_id, more_rect));
            if more_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            workbench_tooltip(
                ui, &more_r, "More Actions...", None, Side::Bottom, ctx.keymap, ctx.when_ctx,
            );
            if more_r.clicked() {
                events.toggle_more_menu = Some(group_id);
            }
            if ctx.group_more_menu_open == Some(group_id) {
                render_group_more_menu(ui, group_id, more_rect, ctx, events);
            }
        }
    });
}
