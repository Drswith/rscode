//! Editor group split tree rendering, tab bar header controls, and empty-split watermark (`M10`).

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui::{Bitmap, CursorIcon, Rect, Side, Sizing, Style, Ui};
use rscode_core::BufferId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::diff_editor::{self, DiffHeaderAction, DiffTabState};
use crate::editor_groups::{EditorGroup, EditorGroupNode, SplitAxis, TabKind};
use crate::extensions::{ExtensionsAction, ExtensionsState, detail as ext_detail};
use crate::group_modal::render_group_more_menu;
pub use crate::group_modal::{DirtyGroupCloseAction, PendingGroupClose};
use crate::menus::TabContextAction;
use crate::menus::builders::render_tab_context_menu;
use crate::preview::PreviewState;
use crate::keybindings_editor::{
    KeybindingsEditorAction, KeybindingsEditorState, render as keybindings_render,
};
use crate::settings_editor::{SettingsEditorAction, SettingsEditorState, render as settings_render};
use crate::shell_metrics::{EditorTabStyle, ShellMetrics};
use crate::tooltip::{workbench_tooltip, workbench_tooltip_owned};
use crate::{
    BufferEntry, ConflictBannerAction, DIFF_CANVAS_TAG_BASE, TabViewState, WorkbenchFontKinds,
    file_icon_for_path, hash_editor_revision, render_codicon, render_resolved_icon, to_cpui_color,
    transparent,
};

/// Per-frame interaction events collected while rendering the editor group tree.
pub(crate) struct GroupEvents {
    pub(crate) focus_group: Option<u64>,
    pub(crate) select_tab: Option<(u64, usize)>,
    pub(crate) pin_tab: Option<(u64, usize)>,
    pub(crate) close_tab: Option<(u64, usize)>,
    pub(crate) split_group: Option<u64>,
    pub(crate) close_group: Option<u64>,
    pub(crate) toggle_more_menu: Option<u64>,
    pub(crate) more_menu_command: Option<(u64, CommandId)>,
    pub(crate) tab_context_action: Option<(u64, usize, TabContextAction)>,
    pub(crate) settings_editor_action: SettingsEditorAction,
    pub(crate) keybindings_editor_action: KeybindingsEditorAction,
    pub(crate) extension_detail_action: ExtensionsAction,
    pub(crate) hovered_tab: Option<u64>,
}

impl GroupEvents {
    pub(crate) fn new() -> Self {
        Self {
            focus_group: None,
            select_tab: None,
            pin_tab: None,
            close_tab: None,
            split_group: None,
            close_group: None,
            toggle_more_menu: None,
            more_menu_command: None,
            tab_context_action: None,
            settings_editor_action: SettingsEditorAction::None,
            keybindings_editor_action: KeybindingsEditorAction::None,
            extension_detail_action: ExtensionsAction::None,
            hovered_tab: None,
        }
    }
}

/// Immutable per-frame context passed through `render_group_node` recursion.
pub(crate) struct GroupRenderCtx<'a> {
    pub(crate) active_group_id: u64,
    pub(crate) leaf_count: usize,
    pub(crate) theme: &'a ThemePackage,
    pub(crate) icons: &'a VsCodeIconTheme,
    pub(crate) icon_bitmaps: &'a HashMap<u32, Bitmap>,
    pub(crate) font_kinds: WorkbenchFontKinds,
    pub(crate) buffers: &'a HashMap<BufferId, BufferEntry>,
    pub(crate) path_to_buffer: &'a HashMap<PathBuf, BufferId>,
    pub(crate) tab_views: &'a HashMap<u64, TabViewState>,
    pub(crate) diff_tabs: &'a HashMap<u64, DiffTabState>,
    pub(crate) empty_folds: &'a BTreeSet<u32>,
    pub(crate) diagnostics_revision: u64,
    pub(crate) inlay_hints_revision: u64,
    pub(crate) debug_gutter_revision: u64,
    pub(crate) settings_revision: u64,
    pub(crate) workspace_root: Option<&'a Path>,
    pub(crate) find_matches: Option<&'a Arc<Vec<Range<usize>>>>,
    pub(crate) active_find_match: usize,
    pub(crate) focus_editor_pending: bool,
    pub(crate) editor_focused: bool,
    pub(crate) focus_diff_pending: bool,
    pub(crate) diff_focused: bool,
    pub(crate) blink_visible: bool,
    pub(crate) group_more_menu_open: Option<u64>,
    pub(crate) win_size: (f32, f32),
    pub(crate) keymap: &'a KeychordMachine,
    pub(crate) when_ctx: WhenContext,
    pub(crate) extensions: Option<&'a ExtensionsState>,
    pub(crate) commands: &'a rscode_workspace::CommandRegistry,
    pub(crate) shell_metrics: ShellMetrics,
    pub(crate) hovered_tab: Option<u64>,
}

/// Recursively renders the binary split tree of editor groups using pure-CPU `cpui` widgets.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_group_node(
    ui: &mut Ui<'_>,
    node: &mut EditorGroupNode,
    ctx: &GroupRenderCtx<'_>,
    preview: &mut PreviewState,
    settings_editor: &mut SettingsEditorState,
    keybindings_editor: &mut KeybindingsEditorState,
    ext_detail_tabs: &mut HashMap<u64, ext_detail::ExtensionDetailState>,
    ext_empty_images: &HashMap<PathBuf, crate::preview::markdown::PreviewImageEntry>,
    avail_w: f32,
    avail_h: f32,
    events: &mut GroupEvents,
    canvas_responses: &mut Vec<(u64, u64, cpui::Response)>,
    diff_canvas_responses: &mut Vec<(u64, u64, u64, cpui::Response)>,
    diff_header_actions: &mut Vec<(u64, DiffHeaderAction)>,
    conflict_banner_actions: &mut Vec<(BufferId, ConflictBannerAction)>,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    match node {
        EditorGroupNode::Leaf(group) => render_leaf_group(
            ui, group, ctx, preview, settings_editor, keybindings_editor, ext_detail_tabs, ext_empty_images, events,
            canvas_responses, diff_canvas_responses, diff_header_actions,
            conflict_banner_actions, group_close_rects, group_more_rects,
        ),
        EditorGroupNode::Split { axis, ratio, first, second } => {
            let total = match axis {
                SplitAxis::Horizontal => avail_w.max(200.0),
                SplitAxis::Vertical => avail_h.max(160.0),
            };
            let first_leaves = first.leaf_count().max(1) as f32;
            let second_leaves = second.leaf_count().max(1) as f32;
            let min_per_leaf = match axis {
                SplitAxis::Horizontal => 80.0_f32,
                SplitAxis::Vertical => 60.0_f32,
            };
            let unit_min = min_per_leaf.min(total / (first_leaves + second_leaves));
            let min_px = first_leaves * unit_min;
            let max_px = (total - second_leaves * unit_min).max(min_px);
            let mut first_px = (*ratio * total).clamp(min_px, max_px);
            let second_px = (total - first_px).max(second_leaves * unit_min);
            let (first_w, first_h, second_w, second_h) = match axis {
                SplitAxis::Horizontal => (first_px, avail_h, second_px, avail_h),
                SplitAxis::Vertical => (avail_w, first_px, avail_w, second_px),
            };
            let mut split = ui.resizable(&mut first_px).min(min_px).max(max_px);
            if *axis == SplitAxis::Vertical {
                split = split.vertical();
            }
            split
                .first(|ui| {
                    render_group_node(
                        ui, first, ctx, preview, settings_editor, keybindings_editor,
                        ext_detail_tabs, ext_empty_images,
                        first_w, first_h, events, canvas_responses, diff_canvas_responses,
                        diff_header_actions, conflict_banner_actions, group_close_rects,
                        group_more_rects,
                    );
                })
                .second(|ui| {
                    render_group_node(
                        ui, second, ctx, preview, settings_editor, keybindings_editor,
                        ext_detail_tabs, ext_empty_images,
                        second_w, second_h, events, canvas_responses, diff_canvas_responses,
                        diff_header_actions, conflict_banner_actions, group_close_rects,
                        group_more_rects,
                    );
                });
            let lo = (min_px / total).clamp(0.05, 0.95);
            let hi = (max_px / total).clamp(lo, 0.95);
            *ratio = (first_px / total).clamp(lo, hi);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_leaf_group(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    ctx: &GroupRenderCtx<'_>,
    preview: &mut PreviewState,
    settings_editor: &mut SettingsEditorState,
    keybindings_editor: &mut KeybindingsEditorState,
    ext_detail_tabs: &mut HashMap<u64, ext_detail::ExtensionDetailState>,
    ext_empty_images: &HashMap<PathBuf, crate::preview::markdown::PreviewImageEntry>,
    events: &mut GroupEvents,
    canvas_responses: &mut Vec<(u64, u64, cpui::Response)>,
    diff_canvas_responses: &mut Vec<(u64, u64, u64, cpui::Response)>,
    diff_header_actions: &mut Vec<(u64, DiffHeaderAction)>,
    conflict_banner_actions: &mut Vec<(BufferId, ConflictBannerAction)>,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    let colors = &ctx.theme.colors;
    let is_group_active = group.id == ctx.active_group_id;
    let metrics = ctx.shell_metrics;
    let is_modern = metrics.is_modern();
    let is_pill = is_modern && metrics.tab_style == EditorTabStyle::Pill;
    let tab_bar_bg = to_cpui_color(if is_modern {
        colors.connected_tabs_bg
    } else {
        colors.tab_bar_bg
    });
    let tab_active_bg = to_cpui_color(if is_modern {
        colors.editor_bg
    } else {
        colors.tab_active_bg
    });
    let tab_active_fg = to_cpui_color(colors.tab_active_fg);
    let tab_inactive_bg = to_cpui_color(if is_modern {
        colors.connected_tabs_bg
    } else {
        colors.tab_inactive_bg
    });
    let tab_inactive_fg = to_cpui_color(colors.tab_inactive_fg);
    let border_top = to_cpui_color(colors.tab_active_border_top);
    let border = to_cpui_color(colors.tab_border);
    let tab_divider = to_cpui_color(colors.tab_divider);
    let card_border = to_cpui_color(colors.card_border);
    let editor_bg = to_cpui_color(colors.editor_bg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let active_idx = group.active_tab;

    ui.key(group.id, |ui| {
        let (_, group_resp) = ui
            .container(Style::column().fill().bg(editor_bg).overflow_hidden())
            .children_with_response(|ui| {
                // 35px Tab Bar
                ui.container(Style::column().w_fill().h(35).bg(tab_bar_bg).overflow_hidden())
                    .children(|ui| {
                    let row_h = if is_modern { 35 } else { 34 };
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
                                .items_center()
                                .overflow_hidden()
                        } else {
                            Style::row().w_fill().h(34).items_center().overflow_hidden()
                        };
                        ui.container(strip_style).children(|ui| {
                            for (idx, tab) in group.tabs.iter().enumerate() {
                                let is_active = idx == active_idx;
                                let is_hovered = ctx.hovered_tab == Some(tab.id);
                                let show_close_glyph =
                                    tab.is_dirty || is_active || is_hovered;
                                let reserve_close_slot =
                                    !is_modern || metrics.tab_action_reserve_space || show_close_glyph;
                                let next_is_active = idx + 1 == active_idx;
                                let mut close_hovered = false;
                                let (_, tab_resp) = ui.key(tab.id, |ui| {
                                    if is_modern && is_pill {
                                        let pill_style = if is_active {
                                            Style::row()
                                                .h(26)
                                                .px(10)
                                                .gap(6)
                                                .items_center()
                                                .bg(tab_active_bg)
                                                .rounded(13)
                                                .border(
                                                    1,
                                                    if is_group_active {
                                                        border_top
                                                    } else {
                                                        card_border
                                                    },
                                                )
                                        } else {
                                            Style::row()
                                                .h(26)
                                                .px(10)
                                                .gap(6)
                                                .items_center()
                                                .bg(transparent())
                                                .rounded(13)
                                        };
                                        ui.container(Style::row().h(35).px(2).items_center())
                                            .children_with_response(|ui| {
                                                ui.container(pill_style)
                                                    .hover(|s| {
                                                        if is_active { s } else { s.bg(hover_bg) }
                                                    })
                                                    .children(|ui| {
                                                        let icon = file_icon_for_path(
                                                            ctx.icons, &tab.rel_path, tab.language,
                                                        );
                                                        render_resolved_icon(
                                                            ui, icon, ctx.font_kinds, ctx.icon_bitmaps, 15.0,
                                                        );
                                                        let title_el = ui
                                                            .text(&tab.title)
                                                            .text_sm()
                                                            .text_color(if is_active {
                                                                tab_active_fg
                                                            } else {
                                                                tab_inactive_fg
                                                            });
                                                        if tab.is_preview {
                                                            let _ = title_el.italic();
                                                        } else {
                                                            let _ = title_el.not_italic();
                                                        }
                                                        if reserve_close_slot {
                                                            let (_, close_r) = ui
                                                                .container(Style::row().size(18, 18).rounded(4).center())
                                                                .hover(|s| s.bg(hover_bg))
                                                                .children_with_response(|ui| {
                                                                    if tab.is_dirty {
                                                                        render_codicon(
                                                                            ui, ctx.icons, ctx.font_kinds,
                                                                            "circle-filled", "●", 10.0,
                                                                            if is_active { tab_active_fg } else { tab_inactive_fg },
                                                                        );
                                                                    } else if show_close_glyph {
                                                                        render_codicon(
                                                                            ui, ctx.icons, ctx.font_kinds,
                                                                            "close", "×", 13.0, tab_inactive_fg,
                                                                        );
                                                                    }
                                                                });
                                                            if close_r.hovered() {
                                                                close_hovered = true;
                                                                ui.set_cursor(CursorIcon::Pointer);
                                                            }
                                                            if close_r.clicked() {
                                                                events.close_tab = Some((group.id, idx));
                                                            }
                                                            workbench_tooltip(
                                                                ui, &close_r, "Close",
                                                                Some(CommandId::CLOSE_ACTIVE_EDITOR),
                                                                Side::Bottom, ctx.keymap, ctx.when_ctx,
                                                            );
                                                        }
                                                    });
                                            })
                                    } else if is_modern {
                                        // Connected tabs: active tab merges seamlessly with editor.background.
                                        let tab_shell = if is_active {
                                            Style::column()
                                                .h(35)
                                                .bg(tab_active_bg)
                                                .rounded_t(6)
                                                .overflow_hidden()
                                        } else {
                                            Style::column()
                                                .h(35)
                                                .bg(tab_inactive_bg)
                                        };
                                        ui.container(tab_shell)
                                            .hover(|s| {
                                                if is_active { s } else { s.bg(hover_bg) }
                                            })
                                            .children_with_response(|ui| {
                                                ui.container(Style::row().w_fill().h(2).bg(
                                                    if is_active && is_group_active {
                                                        border_top
                                                    } else {
                                                        transparent()
                                                    },
                                                ))
                                                .children(|_| {});
                                                ui.container(Style::row().h(33).px(12).gap(6).items_center())
                                                    .children(|ui| {
                                                        let icon = file_icon_for_path(
                                                            ctx.icons, &tab.rel_path, tab.language,
                                                        );
                                                        render_resolved_icon(
                                                            ui, icon, ctx.font_kinds, ctx.icon_bitmaps, 15.0,
                                                        );
                                                        let title_el = ui
                                                            .text(&tab.title)
                                                            .text_sm()
                                                            .text_color(if is_active {
                                                                tab_active_fg
                                                            } else {
                                                                tab_inactive_fg
                                                            });
                                                        if tab.is_preview {
                                                            let _ = title_el.italic();
                                                        } else {
                                                            let _ = title_el.not_italic();
                                                        }
                                                        if reserve_close_slot {
                                                            let (_, close_r) = ui
                                                                .container(Style::row().size(18, 18).rounded(4).center())
                                                                .hover(|s| s.bg(hover_bg))
                                                                .children_with_response(|ui| {
                                                                    if tab.is_dirty {
                                                                        render_codicon(
                                                                            ui, ctx.icons, ctx.font_kinds,
                                                                            "circle-filled", "●", 10.0,
                                                                            if is_active { tab_active_fg } else { tab_inactive_fg },
                                                                        );
                                                                    } else if show_close_glyph {
                                                                        render_codicon(
                                                                            ui, ctx.icons, ctx.font_kinds,
                                                                            "close", "×", 13.0, tab_inactive_fg,
                                                                        );
                                                                    }
                                                                });
                                                            if close_r.hovered() {
                                                                close_hovered = true;
                                                                ui.set_cursor(CursorIcon::Pointer);
                                                            }
                                                            if close_r.clicked() {
                                                                events.close_tab = Some((group.id, idx));
                                                            }
                                                            workbench_tooltip(
                                                                ui, &close_r, "Close",
                                                                Some(CommandId::CLOSE_ACTIVE_EDITOR),
                                                                Side::Bottom, ctx.keymap, ctx.when_ctx,
                                                            );
                                                        }
                                                    });
                                            })
                                    } else {
                                        // Classic 2023 tabs (100% unchanged for legacy M1–M5 baselines).
                                        ui.container(Style::column().h(34).bg(if is_active {
                                            tab_active_bg
                                        } else {
                                            tab_inactive_bg
                                        }))
                                        .children_with_response(|ui| {
                                            ui.container(Style::row().w_fill().h(2).bg(
                                                if is_active && is_group_active {
                                                    border_top
                                                } else {
                                                    transparent()
                                                },
                                            ))
                                            .children(|_| {});

                                            ui.container(Style::row().h(32).px(10).gap(6).items_center())
                                                .children(|ui| {
                                                    let icon = file_icon_for_path(
                                                        ctx.icons, &tab.rel_path, tab.language,
                                                    );
                                                    render_resolved_icon(
                                                        ui, icon, ctx.font_kinds, ctx.icon_bitmaps, 15.0,
                                                    );
                                                    let title_el = ui
                                                        .text(&tab.title)
                                                        .text_sm()
                                                        .text_color(if is_active {
                                                            tab_active_fg
                                                        } else {
                                                            tab_inactive_fg
                                                        });
                                                    if tab.is_preview {
                                                        let _ = title_el.italic();
                                                    } else {
                                                        let _ = title_el.not_italic();
                                                    }
                                                    let (_, close_r) = ui
                                                        .container(Style::row().size(18, 18).rounded(4).center())
                                                        .hover(|s| s.bg(hover_bg))
                                                        .children_with_response(|ui| {
                                                            if tab.is_dirty {
                                                                render_codicon(
                                                                    ui, ctx.icons, ctx.font_kinds,
                                                                    "circle-filled", "●", 10.0,
                                                                    if is_active { tab_active_fg } else { tab_inactive_fg },
                                                                );
                                                            } else {
                                                                render_codicon(
                                                                    ui, ctx.icons, ctx.font_kinds,
                                                                    "close", "×", 13.0, tab_inactive_fg,
                                                                );
                                                            }
                                                        });
                                                    if close_r.clicked() {
                                                        events.close_tab = Some((group.id, idx));
                                                    }
                                                    workbench_tooltip(
                                                        ui,
                                                        &close_r,
                                                        "Close",
                                                        Some(CommandId::CLOSE_ACTIVE_EDITOR),
                                                        Side::Bottom,
                                                        ctx.keymap,
                                                        ctx.when_ctx,
                                                    );
                                                });
                                        })
                                    }
                                });
                                if tab_resp.hovered() || close_hovered {
                                    ui.set_cursor(CursorIcon::Pointer);
                                    events.hovered_tab = Some(tab.id);
                                }
                                workbench_tooltip_owned(
                                    ui,
                                    &tab_resp,
                                    tab.rel_path.display(),
                                    None,
                                    Side::Bottom,
                                    ctx.keymap,
                                    ctx.when_ctx,
                                );
                                let tab_ctx_act = render_tab_context_menu(
                                    ui,
                                    &tab_resp,
                                    tab.is_preview,
                                    ctx.leaf_count,
                                    ctx.keymap,
                                    ctx.when_ctx,
                                    ctx.extensions,
                                );
                                if tab_ctx_act != TabContextAction::None {
                                    events.tab_context_action =
                                        Some((group.id, idx, tab_ctx_act));
                                }
                                if tab_resp.double_clicked() {
                                    events.pin_tab = Some((group.id, idx));
                                } else if tab_resp.clicked() {
                                    events.select_tab = Some((group.id, idx));
                                }
                                if is_modern {
                                    if !is_active && !next_is_active && idx + 1 < group.tabs.len() {
                                        ui.container(Style::row().w(1).h(16).bg(tab_divider))
                                            .children(|_| {});
                                    }
                                } else {
                                    ui.container(Style::row().w(1).h(34).bg(border)).children(|_| {});
                                }
                            }
                        });

                            ui.row().pr(6).gap(2).items_center().children(|ui| {
                                let (_, split_r) = ui
                                    .container(Style::row().size(24, 22).rounded(4).center())
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        render_codicon(
                                            ui, ctx.icons, ctx.font_kinds, "split-horizontal", "◫", 15.0, tab_inactive_fg,
                                        );
                                    });
                                if split_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                workbench_tooltip(
                                    ui,
                                    &split_r,
                                    "Split Editor Right",
                                    Some(CommandId::SPLIT_EDITOR),
                                    Side::Bottom,
                                    ctx.keymap,
                                    ctx.when_ctx,
                                );
                                if split_r.clicked() {
                                    events.split_group = Some(group.id);
                                }

                                if ctx.leaf_count > 1 {
                                    let (_, close_g_r) = ui
                                        .container(Style::row().size(24, 22).rounded(4).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui, ctx.icons, ctx.font_kinds, "close", "×", 14.0, tab_inactive_fg,
                                            );
                                        });
                                    group_close_rects.push((group.id, close_g_r.rect()));
                                    if close_g_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    workbench_tooltip(
                                        ui,
                                        &close_g_r,
                                        "Close Group",
                                        Some(CommandId::CLOSE_EDITOR_GROUP),
                                        Side::Bottom,
                                        ctx.keymap,
                                        ctx.when_ctx,
                                    );
                                    if close_g_r.clicked() {
                                        events.close_group = Some(group.id);
                                    }

                                    let (_, more_r) = ui
                                        .container(Style::row().size(24, 22).rounded(4).center())
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(
                                                ui, ctx.icons, ctx.font_kinds, "ellipsis", "…", 14.0, tab_inactive_fg,
                                            );
                                        });
                                    let more_rect = more_r.rect();
                                    group_more_rects.push((group.id, more_rect));
                                    if more_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    workbench_tooltip(
                                        ui,
                                        &more_r,
                                        "More Actions...",
                                        None,
                                        Side::Bottom,
                                        ctx.keymap,
                                        ctx.when_ctx,
                                    );
                                    if more_r.clicked() {
                                        events.toggle_more_menu = Some(group.id);
                                    }
                                    if ctx.group_more_menu_open == Some(group.id) {
                                        render_group_more_menu(ui, group.id, more_rect, ctx, events);
                                    }
                                }
                            });
                        });
                        if !is_modern {
                            ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
                        }
                    });

                // 22px Breadcrumbs Bar
                ui.container(Style::column().w_fill().h(22).bg(editor_bg).overflow_hidden())
                    .children(|ui| {
                        ui.container(Style::row().w_fill().h(if is_modern { 22 } else { 21 }).px(12).items_center().overflow_hidden())
                            .children(|ui| {
                                if let Some(tab) = group.active_tab_ref() {
                                    let len = tab.breadcrumbs.len();
                                    ui.breadcrumb().children(|path| {
                                        for (i, seg) in tab.breadcrumbs.iter().enumerate() {
                                            if i + 1 == len {
                                                path.current(seg);
                                            } else {
                                                path.item(seg);
                                            }
                                        }
                                    });
                                } else {
                                    ui.text("No open editor").text_size(11).truncate().w_fill().text_color(tab_inactive_fg);
                                }
                            });
                        if !is_modern {
                            ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
                        }
                    });

                // Pure-CPU Settings Editor, Preview, Diff Viewport, OR Frame::cell_* Editor Viewport
                if let Some(tab) = group.active_tab_ref()
                    && tab.kind == TabKind::SettingsEditor
                {
                    let act = settings_render::render_settings_editor(
                        ui,
                        settings_editor,
                        ctx.theme,
                        ctx.icons,
                        ctx.font_kinds,
                        ctx.keymap,
                        ctx.when_ctx,
                    );
                    if act != SettingsEditorAction::None {
                        events.settings_editor_action = act;
                    }
                } else if let Some(tab) = group.active_tab_ref()
                    && tab.kind == TabKind::KeybindingsEditor
                {
                    let act = keybindings_render::render_keybindings_editor(
                        ui,
                        keybindings_editor,
                        ctx.keymap,
                        ctx.commands,
                        ctx.theme,
                        ctx.icons,
                        ctx.font_kinds,
                    );
                    if act != KeybindingsEditorAction::None {
                        events.keybindings_editor_action = act;
                    }
                } else if let Some(tab) = group.active_tab_ref()
                    && let TabKind::ExtensionDetail { detail_id } = tab.kind
                    && let Some(detail_state) = ext_detail_tabs.get_mut(&detail_id)
                {
                    let act = ext_detail::render_extension_detail_tab(
                        ui,
                        detail_state,
                        ext_empty_images,
                        ctx.theme,
                        ctx.icons,
                        ctx.font_kinds,
                    );
                    if act != ExtensionsAction::None {
                        events.extension_detail_action = act;
                    }
                } else if let Some(tab) = group.active_tab_ref()
                    && matches!(tab.kind, TabKind::MarkdownPreview | TabKind::SvgPreview)
                {
                    preview.render_tab(ui, &tab.rel_path, tab.kind, ctx.workspace_root, ctx.theme);
                } else if let Some(tab) = group.active_tab_ref()
                    && let TabKind::Diff { diff_id } = tab.kind
                    && let Some(diff_state) = ctx.diff_tabs.get(&diff_id)
                {
                    let h_act = diff_editor::render_diff_header(ui, diff_state, ctx.theme, ctx.icons, ctx.font_kinds);
                    if h_act != DiffHeaderAction::None {
                        diff_header_actions.push((diff_id, h_act));
                    }
                    let (right_ver, right_caret_head) = ctx
                        .path_to_buffer
                        .get(&diff_state.rel_path)
                        .and_then(|id| ctx.buffers.get(id))
                        .map_or((0, 0), |e| (e.buffer.version(), e.buffer.selections().primary().head));
                    let mut h = DefaultHasher::new();
                    diff_state.id.hash(&mut h);
                    diff_state.left_version.hash(&mut h);
                    diff_state.right_override_version.hash(&mut h);
                    right_ver.hash(&mut h);
                    right_caret_head.hash(&mut h);
                    diff_state.inline_mode.hash(&mut h);
                    diff_state.active_hunk.hash(&mut h);
                    diff_state.aligned.rows.len().hash(&mut h);
                    diff_state.scroll_x.to_bits().hash(&mut h);
                    diff_state.scroll_y.to_bits().hash(&mut h);
                    (ctx.diff_focused || ctx.focus_diff_pending).hash(&mut h);
                    ctx.theme.id.hash(&mut h);
                    diff_state.last_rect.w.to_bits().hash(&mut h);
                    diff_state.last_rect.h.to_bits().hash(&mut h);
                    ctx.settings_revision.hash(&mut h);
                    if ctx.diff_focused {
                        ctx.blink_visible.hash(&mut h);
                    }
                    let resp = ui
                        .custom_area(DIFF_CANVAS_TAG_BASE + group.id as u32, Sizing::FILL, Sizing::FILL)
                        .opaque()
                        .revision(h.finish())
                        .track_pointer()
                        .response();
                    diff_canvas_responses.push((group.id, tab.id, diff_id, resp));
                } else if let Some(tab) = group.active_tab_ref()
                    && let Some(&buf_id) = ctx.path_to_buffer.get(&tab.rel_path)
                    && let Some(entry) = ctx.buffers.get(&buf_id)
                {
                    if entry.external_conflict.is_some() {
                        render_external_conflict_banner(ui, buf_id, ctx, conflict_banner_actions);
                    }
                    let view = ctx.tab_views.get(&tab.id);
                    let (scroll_x, scroll_y, last_rect) =
                        view.map_or((0.0, 0.0, Rect::default()), |v| (v.scroll_x, v.scroll_y, v.last_rect));
                    let folded = view.map_or(ctx.empty_folds, |v| &v.folded_lines);
                    let input_preedit = ui.input().preedit.as_str();
                    let input_preedit_cursor = ui.input().preedit_cursor.filter(|&(s, e)| {
                        s <= e && input_preedit.is_char_boundary(s) && input_preedit.is_char_boundary(e)
                    });
                    let rev = hash_editor_revision(
                        entry,
                        is_group_active,
                        ctx.editor_focused || ctx.focus_editor_pending,
                        if is_group_active { ctx.blink_visible } else { true },
                        scroll_x,
                        scroll_y,
                        input_preedit,
                        input_preedit_cursor,
                        ctx.find_matches.map(|m| m.len()),
                        ctx.active_find_match,
                        folded,
                        ctx.diagnostics_revision,
                        ctx.inlay_hints_revision,
                        ctx.debug_gutter_revision,
                        ctx.settings_revision,
                        &ctx.theme.id,
                        last_rect.w,
                        last_rect.h,
                    );
                    let resp = ui
                        .custom_area(group.id as u32, Sizing::FILL, Sizing::FILL)
                        .opaque()
                        .revision(rev)
                        .ime()
                        .track_pointer()
                        .response();
                    canvas_responses.push((group.id, tab.id, resp));
                } else {
                    ui.container(Style::column().fill().center().gap(8).overflow_hidden())
                        .children(|ui| {
                            ui.text("rscode").text_size(24).font_semibold().truncate().text_color(tab_inactive_fg);
                            ui.text("Press Cmd+P to open a file").text_sm().truncate().text_color(tab_inactive_fg);
                            if ctx.leaf_count > 1 && ui.button("Close Group").ghost().small().clicked() {
                                events.close_group = Some(group.id);
                            }
                        });
                }
            });

        if group_resp.clicked() {
            events.focus_group = Some(group.id);
        }
    });
}

fn render_external_conflict_banner(
    ui: &mut Ui<'_>,
    buf_id: BufferId,
    ctx: &GroupRenderCtx<'_>,
    actions: &mut Vec<(BufferId, ConflictBannerAction)>,
) {
    let warn_fg = to_cpui_color(ctx.theme.colors.editor_warning_fg);
    let fg = to_cpui_color(ctx.theme.colors.editor_fg);
    ui.container(
        Style::row()
            .w_fill()
            .h(30)
            .px(12)
            .gap(8)
            .items_center()
            .justify_between()
            .bg(warn_fg.alpha(0.16))
            .border(1, warn_fg.alpha(0.45)),
    )
    .children(|ui| {
        ui.row().gap(6).items_center().children(|ui| {
            render_codicon(ui, ctx.icons, ctx.font_kinds, "warning", "⚠", 13.0, warn_fg);
            ui.text("File changed on disk.").text_size(11).font_semibold().text_color(fg);
        });
        ui.row().gap(6).items_center().children(|ui| {
            if ui.button("Compare Diff").ghost().small().clicked() {
                actions.push((buf_id, ConflictBannerAction::CompareDiff));
            }
            if ui.button("Overwrite (Save)").ghost().small().clicked() {
                actions.push((buf_id, ConflictBannerAction::OverwriteSave));
            }
            if ui.button("Reload from Disk").ghost().small().clicked() {
                actions.push((buf_id, ConflictBannerAction::ReloadFromDisk));
            }
        });
    });
}
