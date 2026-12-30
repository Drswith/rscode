//! Editor group tab bar header (`connected` / `pill` / `classic`) (`ADR-0005`, `ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/editor/media/multieditortabscontrol.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/tabs.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/connectedEditorTabs.css`
//!
//! Modern UI invariant: ONLY the active connected tab uses `.rounded_t(6.0)` + concave shoulders.
//! Connected inactive fills grow from 25px to 31px on hover without moving the content.
//! Both Modern and Classic ALWAYS reserve the fixed `×` slot width so hover causes `0.0px` shift.

mod icon;
mod scroll;

use cpui::{Color, CursorIcon, Rect, Side, Sizing, Style, Ui};
use rscode_workspace::{CommandId, GitFileStatus};

use super::tab_actions::render_group_actions;
use super::tab_geometry::{SHOULDER_RADIUS, render_concave_shoulder, render_convex_top_corner};
use super::{GroupEvents, GroupRenderCtx};
use crate::editor_groups::{EditorGroup, EditorTab, TabKind};
use crate::menus::TabContextAction;
use crate::menus::builders::tab_menu;
use crate::settings_editor::SettingsScopeTab;
use crate::shell_metrics::{EditorTabStyle, ShellMode};
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{CORNER_RADIUS_SMALL, VscInsetTabPill, VscInsetTabPillStyle, VscPalette};
use crate::{render_codicon, to_cpui_color, transparent};

const CLOSE_SLOT_SIZE: f32 = 20.0;
/// Classic action slot after the 10px tab inset (multieditortabscontrol.css).
const CLASSIC_ACTION_PAD: f32 = 2.0;
const CLASSIC_CLOSE_SLOT_SIZE: f32 = 28.0 - CLASSIC_ACTION_PAD;

pub(super) struct TabPalette {
    pub(super) active_bg: Color,
    pub(super) active_fg: Color,
    pub(super) inactive_bg: Color,
    pub(super) inactive_fg: Color,
    pub(super) border_top: Color,
    pub(super) border: Color,
    pub(super) tab_divider: Color,
    pub(super) card_border: Color,
    pub(super) hover_bg: Color,
    pub(super) hover_fg: Color,
    pub(super) toolbar_hover_bg: Color,
    pub(super) toolbar_active_bg: Color,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_group_tab_bar(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    is_group_active: bool,
    settings_scope_tab: SettingsScopeTab,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    let colors = &ctx.theme.colors;
    let vsc_pal = VscPalette::current();
    let metrics = ctx.shell_metrics;
    let is_modern = metrics.is_modern();
    let is_compact = matches!(metrics.mode, ShellMode::ModernCompact);
    let is_pill = is_modern && metrics.tab_style == EditorTabStyle::Pill;
    let is_connected = is_modern && !is_pill;
    let tab_bar_bg = to_cpui_color(if is_modern {
        colors.connected_tabs_bg
    } else {
        colors.tab_bar_bg
    });
    let pal = TabPalette {
        active_bg: to_cpui_color(if is_pill {
            colors.modern_editor_tab_active_bg
        } else if is_connected {
            colors.connected_tab_active_bg
        } else {
            colors.tab_active_bg
        }),
        active_fg: to_cpui_color(if is_modern { colors.modern_editor_tab_active_fg } else { colors.tab_active_fg }),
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
        hover_bg: if is_connected {
            to_cpui_color(colors.connected_tab_hover_bg)
        } else if is_pill {
            to_cpui_color(colors.modern_editor_tab_hover_bg)
        } else {
            vsc_pal.tab_hover_bg
        },
        hover_fg: if is_modern { to_cpui_color(colors.modern_editor_tab_hover_fg) } else { vsc_pal.tab_hover_fg },
        toolbar_hover_bg: vsc_pal.toolbar_hover_bg,
        toolbar_active_bg: to_cpui_color(colors.button.toolbar_active_background),
    };
    let active_idx = group.active_tab;
    let row_h = if is_modern {
        if is_compact { 24 } else { 33 }
    } else {
        34
    };
    let total_h = if is_modern { row_h } else { 35 };

    ui.container(Style::column().w_fill().h(total_h).bg(tab_bar_bg).overflow_hidden())
        .children(|ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .h(if is_modern { row_h } else { 35 })
                    .items_center()
                    .justify_between()
                    .overflow_hidden(),
            )
            .children(|ui| {
                let classic_min = if is_modern { 0. } else { ui.available_width().min(scroll::FIT) };
                let strip = scroll::render(
                    ui, group, metrics, total_h, |ui, idx, tab, slot| {
                        let is_active = idx == active_idx;
                        let is_hovered = ctx.hovered_tab == Some(tab.id);
                        let show_close_glyph = tab.is_sticky || tab.is_dirty || is_active || is_hovered;
                        let next_is_active = idx + 1 == active_idx;
                        let git_status = icon::git_status(ctx, tab);
                        let mut close_hovered = false;

                        let tab_resp = ui.key(tab.id, |ui| {
                            if is_modern && is_pill {
                                render_pill_tab(
                                    ui, group.id, idx, tab, slot, is_active, is_hovered,
                                    is_compact, show_close_glyph, git_status,
                                    ctx, &pal, events, &mut close_hovered,
                                )
                            } else if is_modern {
                                render_connected_tab(
                                    ui, group.id, idx, tab, slot, is_active, is_hovered,
                                    is_compact, show_close_glyph, git_status,
                                    idx > 0 && idx - 1 != active_idx, ctx, &pal, events, &mut close_hovered,
                                )
                            } else {
                                render_classic_tab(
                                    ui, classic_min, group.id, idx, tab, is_active, is_hovered, is_group_active,
                                    show_close_glyph, git_status, ctx, &pal, events,
                                    &mut close_hovered,
                                )
                            }
                        });

                        if tab_resp.hovered() || close_hovered {
                            ui.set_cursor(CursorIcon::Pointer);
                            events.hovered_tab = Some(tab.id);
                        }
                        if !close_hovered && tab.kind == TabKind::Text {
                            crate::vsc_ui::tabs::resource_hover(
                                ui, &tab_resp,
                                crate::tooltip::ResourceLabel {
                                    index: ctx.workspace_index,
                                    path: &tab.rel_path,
                                    diagnostics: ctx.decorations,
                                    is_dir: false,
                                },
                                ctx.tab_hover_delay, Some(if is_modern { 1.0 } else { 0.0 }), |_, _| None,
                            );
                        } else if !close_hovered {
                            crate::vsc_ui::VscHoverTooltip::show_tab_title(
                                ui, &tab_resp, &tab.title, ctx.tab_hover_delay,
                            );
                        }
                        super::reorder::tab(ui, &tab_resp, group.id, tab.id, idx, pal.active_fg, events);
                        let tab_ctx_act = tab_menu(
                            ui, &tab_resp, close_hovered && ui.input().secondary, tab.is_preview,
                            Some((idx, group.tabs.len(), tab)), ctx.leaf_count,
                            ctx.keymap, || {
                                let mut env = crate::menus::MenuWhenEnv::from_when_context(ctx.when_ctx);
                                // Breadcrumbs belong to the active pane of the group owning the menu.
                                let pane = group.active_tab_ref();
                                let entry = pane.and_then(|t| ctx.path_to_buffer.get(&t.rel_path))
                                    .and_then(|id| ctx.buffers.get(id));
                                env.set_breadcrumbs(pane, entry);
                                env
                            }, ctx.extensions, ctx.nls,
                        );
                        if tab_ctx_act != TabContextAction::None {
                            events.tab_context_action = Some((group.id, idx, tab_ctx_act));
                        }
                        if !close_hovered && tab_resp.double_clicked() {
                            events.pin_tab = Some((group.id, idx));
                        } else if !close_hovered && tab_resp.clicked() {
                            events.select_tab = Some((group.id, idx));
                        }
                        if is_modern {
                            if is_pill && !is_active && !next_is_active && idx + 1 < group.tabs.len() {
                                ui.container(Style::row().w(1).h(row_h).bg(pal.inactive_bg).center())
                                    .children(|ui| {
                                        ui.container(
                                            Style::row()
                                                .absolute()
                                                .left(0.0)
                                                .right(0.0)
                                                .bottom(0.0)
                                                .h(1.0)
                                                .bg(pal.card_border),
                                        );
                                        ui.container(Style::row().w(1).h(14).bg(pal.tab_divider))
                                            .children(|_| {});
                                    });
                            }
                        } else {
                            ui.container(Style::row().w(1).h(35).bg(pal.border)).children(|_| {});
                        }
                        tab_resp.rect()
                    }, |ui| {
                    // Trailing empty rail carrying the bottom 1px border (and concave shoulder
                    // when the rightmost tab is active).
                    if is_connected {
                        let last_is_active =
                            !group.tabs.is_empty() && active_idx + 1 == group.tabs.len();
                        ui.container(Style::row().w_fill().h(row_h).bg(pal.inactive_bg))
                            .children(|ui| {
                                ui.container(
                                    Style::row()
                                        .absolute()
                                        .left(0.0)
                                        .right(0.0)
                                        .bottom(0.0)
                                        .h(1.0)
                                        .bg(pal.card_border),
                                );
                                if last_is_active {
                                    render_concave_shoulder(ui, true, &pal);
                                }
                            });
                    } else if !is_modern {
                        ui.container(Style::row().w_fill().h(35)).children(|ui| {
                            ui.container(
                                Style::row()
                                    .absolute()
                                    .left(0.0)
                                    .right(0.0)
                                    .bottom(0.0)
                                    .h(1.0)
                                    .bg(pal.border),
                            );
                        });
                    }
                });

                super::reorder::strip(ui, &strip, group.id, group.tabs.len(), events);
                if let Some(action) = crate::menus::builders::render_tab_strip_menu(ui, &strip, ctx.when_ctx) {
                    events.tab_context_action = Some((group.id, group.active_tab, action));
                }
                render_group_actions(
                    ui, group, is_connected, row_h as f32, settings_scope_tab,
                    &pal, ctx, events, group_close_rects, group_more_rects,
                );
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_pill_tab(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    slot: Option<f32>,
    is_active: bool,
    is_hovered: bool,
    is_compact: bool,
    show_close_glyph: bool,
    git_status: GitFileStatus,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) -> cpui::Response {
    let slot_h = if is_compact { 24.0 } else { 32.0 };
    let inset_y = if is_compact { 2.0 } else { 3.5 };
    let style = VscInsetTabPillStyle {
        slot_height: slot_h,
        inset_y,
        pad_x: 8.0,
        radius: CORNER_RADIUS_SMALL,
        bg: if is_active { pal.active_bg } else { transparent() },
        hover_bg: pal.hover_bg,
        fg: if is_active { pal.active_fg } else { pal.inactive_fg },
        hover_fg: pal.hover_fg,
        active: is_active,
    };
    VscInsetTabPill::show(ui, tab.id, style, |ui, fg| {
        render_tab_inner(
            ui, group_id, idx, tab, is_active, is_hovered, show_close_glyph, git_status,
            fg, CLOSE_SLOT_SIZE, 6.0, slot, ctx, pal, events, close_hovered,
        );
    })
}

#[allow(clippy::too_many_arguments)]
fn render_connected_tab(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    slot: Option<f32>,
    is_active: bool,
    is_hovered: bool,
    is_compact: bool,
    show_close_glyph: bool,
    git_status: GitFileStatus,
    divider: bool,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) -> cpui::Response {
    // Active tab fills full tab bar height (`32px` / `24px` compact), rounded top corners (`6px`),
    // `1px` top/left/right `card_border`, bottomless seam into `editor.background`.
    // ADR-0012 §2.2 reserves the bottom seam for the card border.
    let slot_h = if is_compact { 24.0 } else { 33.0 };
    let is_first = idx == 0;
    let r = SHOULDER_RADIUS;
    let shrink = slot.is_some();
    if is_active {
        let style = Style::row().h(slot_h).bg(pal.active_bg).items_center();
        let (_, resp) = ui
            .container(slot.map_or(style, |w| style.w(w)))
            .children_with_response(|ui| {
                if !is_first {
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .top(r)
                            .bottom(r)
                            .w(1.0)
                            .bg(pal.card_border),
                    );
                    render_convex_top_corner(ui, true, pal);
                }
                let row = Style::row().h_fill().pl(if is_first && !shrink { 7 } else { 6 }).pr(6).gap(4).items_center();
                ui.container(if shrink { row.w_fill() } else { row })
                    .children(|ui| {
                        render_tab_inner(
                            ui, group_id, idx, tab, true, is_hovered, show_close_glyph,
                            git_status, pal.active_fg, CLOSE_SLOT_SIZE, 6.0, slot, ctx, pal, events,
                            close_hovered,
                        );
                    });
                ui.container(
                    Style::row()
                        .absolute()
                        .right(0.0)
                        .top(r)
                        .bottom(r)
                        .w(1.0)
                        .bg(pal.card_border),
                );
                render_convex_top_corner(ui, false, pal);
            });
        resp
    } else {
        // connectedEditorTabs.css:240–263. Only the fill changes, never the hit area.
        let leading = if is_first && !shrink { 4.0 + crate::vsc_ui::STROKE_THICKNESS } else { 0.0 };
        let fill_h = inactive_fill_height(is_compact, is_hovered);
        // connectedEditorTabs.css:88–99 places the divider inside the following tab.
        let left = leading + 6.0 + if divider || shrink { 0.0 } else { crate::vsc_ui::STROKE_THICKNESS };
        // tabs.css keeps the 8px trailing inset. Reserve the full action before hover.
        let style = Style::row().h(slot_h).pl(left).pr(8).gap(crate::vsc_ui::STROKE_THICKNESS)
            .bg(pal.inactive_bg).items_center();
        let (_, resp) = ui
            .container(slot.map_or(style, |w| style.w(w)))
            .children_with_response(|ui| {
                if divider {
                    ui.container(Style::row().absolute().left(0).top((slot_h - 16.0) / 2.0)
                        .w(1).h(16).bg(pal.tab_divider));
                }
                ui.container(Style::row().absolute().left(0).right(0).bottom(0).h(1).bg(pal.card_border));
                ui.container(
                    Style::row().absolute().left(leading + 2.0).right(2)
                        .top((slot_h - fill_h) / 2.0).h(fill_h).rounded(CORNER_RADIUS_SMALL)
                        .bg(if is_hovered { pal.hover_bg } else { pal.inactive_bg }),
                );
                let fg = if is_hovered { pal.hover_fg } else { pal.inactive_fg };
                render_tab_inner(
                    ui, group_id, idx, tab, false, is_hovered, show_close_glyph,
                    git_status, fg, CLOSE_SLOT_SIZE, 4.0, slot, ctx, pal, events, close_hovered,
                );
            });
        resp
    }
}

#[allow(clippy::too_many_arguments)]
fn render_classic_tab(
    ui: &mut Ui<'_>,
    min_width: f32,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    is_hovered: bool,
    is_group_active: bool,
    show_close_glyph: bool,
    git_status: GitFileStatus,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) -> cpui::Response {
    // Classic (`multieditortabscontrol.css`): hover fills `tab.hoverBackground` (`#1F1F1F` Dark Modern).
    // Always reserve close slot width so hovering causes `0.0px` neighbor shift.
    let bg = if is_active {
        pal.active_bg
    } else if is_hovered {
        pal.hover_bg
    } else {
        pal.inactive_bg
    };
    let label_fg = if is_active {
        pal.active_fg
    } else if is_hovered {
        pal.hover_fg
    } else {
        pal.inactive_fg
    };
    let style = Style::column().h(35).bg(bg);
    let (_, resp) = ui
        .container(scroll::classic_slot(style, min_width, ctx.shell_metrics, tab.is_sticky))
        .hover(|s| if is_active { s } else { s.bg(pal.hover_bg) })
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill().h(1).bg(if is_active && is_group_active {
                pal.border_top
            } else {
                transparent()
            }));
            ui.container(Style::row().h(33).w_fill().pl(10).pr(0).pt(0).gap(0).items_center().justify_between())
                .children(|ui| {
                    render_tab_inner(
                        ui, group_id, idx, tab, is_active, is_hovered, show_close_glyph,
                        git_status, label_fg, CLASSIC_CLOSE_SLOT_SIZE, 4.0, None, ctx, pal, events,
                        close_hovered,
                    );
                });
            // Classic active tab merges bottom border into `editor.background`; inactive tabs keep `tab.border`.
            let hover_border = VscPalette::current().tab_hover_border;
            ui.container(Style::row().w_fill().h(1).bg(if is_hovered && hover_border.a > 0.0 {
                hover_border
            } else if is_active {
                pal.active_bg
            } else {
                pal.border
            }));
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
    is_hovered: bool,
    show_close_glyph: bool,
    git_status: GitFileStatus,
    base_fg: Color,
    close_slot_size: f32,
    icon_gap: f32,
    slot_width: Option<f32>,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) {
    let git_dec = match git_status {
        GitFileStatus::Modified | GitFileStatus::Untracked | GitFileStatus::Added => {
            crate::explorer::tree::git_status_badge(git_status, ctx.theme)
        }
        _ => None,
    };
    let text_color = if is_active {
        pal.active_fg
    } else if let Some((_, c)) = git_dec {
        c
    } else {
        base_fg
    };
    let shrink = slot_width.is_some() || (tab.is_sticky && ctx.shell_metrics.shrink_pinned_tabs);
    let label = Style::row().gap(icon_gap).items_center();
    let label = if let Some(w) = slot_width && ctx.shell_metrics.tab_style == EditorTabStyle::Pill {
        label.w((w - 16. - 6. - close_slot_size).max(0.))
    } else if shrink { label.w_fill() } else { label };
    ui.container(label).children(|ui| {
        icon::render(ui, ctx, tab, text_color, 20.0 - icon_gap);
        let (slot, width) = if shrink {
            (Sizing::FILL, Sizing::Fit)
        } else if ctx.shell_metrics.is_modern() {
            // editortabscontrol.css:14. Keep the tab advance, but fit one line of actual glyphs.
            let advance = crate::vsc_ui::floating_menu::text_width(ui, &tab.title).ceil();
            let font = if tab.is_preview { cpui::Font::ui(13.).italic() } else { cpui::Font::ui(13.) };
            let natural = ui.font_system().measure(font, &tab.title).ceil();
            (Sizing::Fixed(advance), Sizing::Fixed(natural.min(advance + icon_gap)))
        } else {
            (Sizing::Fit, Sizing::Fit)
        };
        ui.container(Style::row().w(slot)).children(|ui| {
            let title = ui.text(&tab.title).w(width).text_size(13).text_color(text_color).truncate();
            if tab.is_preview { title.italic(); } else { title.not_italic(); }
        });
        // Live Electron `08_05`: git status badge (`M`/`U`/`A`) sits immediately to the right
        // of the filename (Modern) or left of the reserved close slot (Classic).
        // tabs.css:530 reserves the decoration independently of the close action.
        if ctx.shell_metrics.is_modern() && let Some((badge, badge_color)) = git_dec {
            ui.text(badge).text_size(11).font_medium().text_color(badge_color);
        }
    });
    if !is_active && !ctx.shell_metrics.is_modern()
        && let Some((badge, badge_color)) = git_dec
    {
        ui.container(Style::row().pl(17.0).pr(0.0).items_center()).children(|ui| {
            ui.text(badge).text_size(11).font_medium().text_color(if show_close_glyph { transparent() } else { badge_color });
        });
    }
    // tabs.css:86–87 reserves the 16px Codicon plus 2px on both sides for hit testing.
    let dirty_pin = tab.is_sticky && tab.is_dirty;
    let unpin_hover = dirty_pin && crate::vsc_ui::hit::ink_hover(ui, "unpin", None);
    let (_, close_r) = ui
        .container(Style::row().size(close_slot_size, CLOSE_SLOT_SIZE)
            .pr(if ctx.shell_metrics.is_modern() { 0.0 } else { CLASSIC_ACTION_PAD })
            .rounded(4).center())
        .hover(|s| {
            if show_close_glyph {
                s.bg(pal.toolbar_hover_bg)
            } else {
                s
            }
        })
        .active(|s| s.bg(pal.toolbar_active_bg))
        .children_with_response(|ui| {
            if tab.is_sticky {
                let icon = if dirty_pin && !unpin_hover { "pinned-dirty" } else { "pinned" };
                render_codicon(ui, ctx.icons, ctx.font_kinds, icon, "⚑", 16.0, base_fg);
            } else if tab.is_dirty && !(ctx.shell_metrics.is_modern() && is_hovered) {
                render_codicon(
                    ui, ctx.icons, ctx.font_kinds, "circle-filled", "●", 10.0, text_color,
                );
            } else if show_close_glyph {
                // editorActions.ts:461 uses closeSmall (codiconsLibrary.ts, absent in the name map).
                let glyph = if ctx.font_kinds.codicon == cpui::FontKind::Ui { '×' } else { '\u{ecee}' };
                ui.text(glyph).font(ctx.font_kinds.codicon).text_size(16)
                    .text_color(crate::vsc_ui::diagonal_ink(base_fg));
            }
        });
    if dirty_pin {
        crate::vsc_ui::hit::record_ink(ui, "unpin", &close_r);
    }
    if close_r.hovered() || close_r.secondary_clicked() {
        *close_hovered = true;
        ui.set_cursor(CursorIcon::Pointer);
    }
    if crate::vsc_ui::VscButton::clicked_inside(ui, &close_r, true) {
        if tab.is_sticky {
            events.tab_context_action = Some((group_id, idx, TabContextAction::TogglePin));
        } else {
            events.close_tab = Some((group_id, idx));
        }
    }
    let (label, command) = if tab.is_sticky {
        ("Unpin Editor", CommandId::UNPIN_EDITOR)
    } else {
        ("Close", CommandId::CLOSE_ACTIVE_EDITOR)
    };
    workbench_tooltip(
        ui, &close_r, label, Some(command),
        Side::Bottom, ctx.keymap, ctx.when_ctx,
    );
}

fn inactive_fill_height(compact: bool, hovered: bool) -> f32 {
    match (compact, hovered) {
        (false, false) => 25.0,
        (false, true) => crate::vsc_ui::EDITOR_TAB_CONNECTED_HEIGHT,
        (true, false) => 20.0,
        (true, true) => 24.0 - crate::vsc_ui::STROKE_THICKNESS,
    }
}

#[test]
fn connected_hover_grows_only_the_inactive_fill() {
    assert_eq!(inactive_fill_height(false, false), 25.0);
    assert_eq!(inactive_fill_height(false, true), 31.0);
    assert_eq!(inactive_fill_height(true, false), 20.0);
    assert_eq!(inactive_fill_height(true, true), 23.0);
}
