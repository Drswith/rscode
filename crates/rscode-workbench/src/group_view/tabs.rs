//! Editor group tab bar header (`connected` / `pill` / `classic`) (`ADR-0005`, `ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/workbench/browser/parts/editor/media/multieditortabscontrol.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/tabs.css`
//! - `src/vs/workbench/contrib/modernUI/browser/media/connectedEditorTabs.css`
//!
//! Modern UI invariant: ONLY the active connected tab uses `.rounded_t(6.0)` + concave shoulders.
//! Inactive tab hover renders a `25px` high (`3.5px` top/bottom margin) uniform 4-corner
//! [`VscInsetTabPill`] (`#2A2A2B` Dark 2026 / `#E4E4E6` Light 2026, zero shoulders).
//! Both Modern and Classic ALWAYS reserve the fixed `×` slot width so hover causes `0.0px` shift.

use cpui::{Color, CursorIcon, Rect, Side, Style, Ui};
use rscode_theme::Rgba8;
use rscode_workspace::{CommandId, GitFileStatus};

use super::tab_actions::render_group_actions;
use super::tab_geometry::{SHOULDER_RADIUS, render_concave_shoulder, render_convex_top_corner};
use super::{GroupEvents, GroupRenderCtx};
use crate::editor_groups::{EditorGroup, EditorTab};
use crate::menus::TabContextAction;
use crate::menus::builders::render_tab_context_menu;
use crate::settings_editor::SettingsScopeTab;
use crate::shell_metrics::{EditorTabStyle, ShellMode};
use crate::tooltip::{workbench_tooltip, workbench_tooltip_owned};
use crate::vsc_ui::{CORNER_RADIUS_SMALL, VscInsetTabPill, VscInsetTabPillStyle, VscPalette};
use crate::{file_icon_for_path, render_codicon, render_resolved_icon, to_cpui_color, transparent};

const CLOSE_SLOT_SIZE: f32 = 20.0;
/// Upstream Classic `.tab > .tab-actions { width: 28px; }` (`multieditortabscontrol.css`).
const CLASSIC_CLOSE_SLOT_SIZE: f32 = 28.0;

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
    pub(super) is_dark: bool,
}

fn modern_tab_hover_bg(colors: &rscode_theme::WorkbenchColors, is_dark: bool) -> Color {
    // `connectedEditorTabs.css:125`:
    // `color-mix(in srgb, var(--vscode-foreground) 6%, var(--modern-ui-connected-tab-strip-background))`
    let strip = colors.connected_tabs_bg.opaque();
    let fg = if is_dark {
        colors.tab_active_fg.opaque()
    } else {
        colors.editor_fg.opaque()
    };
    to_cpui_color(strip.mix(fg, 0.06).opaque())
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
        active_bg: to_cpui_color(if is_modern {
            colors.editor_bg
        } else {
            colors.tab_active_bg
        }),
        active_fg: if is_modern && ctx.theme.is_dark {
            // Live Electron `1.151.1` `dark_2026_modern` active connected tab peak (`#EDEDED`, `02_01`/`08_05`).
            Color::hex(0xEDEDED)
        } else {
            to_cpui_color(colors.tab_active_fg)
        },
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
        hover_bg: if is_modern {
            modern_tab_hover_bg(colors, ctx.theme.is_dark)
        } else {
            vsc_pal.tab_hover_bg
        },
        hover_fg: if is_modern {
            vsc_pal.tab_hover_fg
        } else {
            to_cpui_color(colors.tab_inactive_fg)
        },
        toolbar_hover_bg: to_cpui_color(colors.list_hover_bg),
        toolbar_active_bg: to_cpui_color(colors.button.toolbar_active_background),
        is_dark: ctx.theme.is_dark,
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
                let strip_style = if is_modern {
                    Style::row()
                        .w_fill()
                        .h(row_h)
                        .pl(if is_pill { 6 } else { 0 })
                        .gap(if is_pill { 4 } else { 0 })
                        .items_center()
                        .overflow_hidden()
                } else {
                    Style::row().w_fill().h(35).items_center().overflow_hidden()
                };
                ui.container(strip_style).children(|ui| {
                    for (idx, tab) in group.tabs.iter().enumerate() {
                        let is_active = idx == active_idx;
                        let is_hovered = ctx.hovered_tab == Some(tab.id);
                        let show_close_glyph = tab.is_dirty || is_active || is_hovered;
                        let prev_is_active = idx > 0 && idx - 1 == active_idx;
                        let next_is_active = idx + 1 == active_idx;
                        let git_status = ctx
                            .workspace_index
                            .map_or(GitFileStatus::Clean, |ix| ix.git_status_for(&tab.rel_path));
                        let mut close_hovered = false;

                        let tab_resp = ui.key(tab.id, |ui| {
                            if is_modern && is_pill {
                                render_pill_tab(
                                    ui, group.id, idx, tab, is_active, is_hovered, is_group_active,
                                    is_compact, show_close_glyph, git_status,
                                    ctx, &pal, events, &mut close_hovered,
                                )
                            } else if is_modern {
                                render_connected_tab(
                                    ui, group.id, idx, tab, is_active, is_hovered, prev_is_active,
                                    next_is_active, is_compact, show_close_glyph, git_status,
                                    ctx, &pal, events, &mut close_hovered,
                                )
                            } else {
                                render_classic_tab(
                                    ui, group.id, idx, tab, is_active, is_hovered, is_group_active,
                                    show_close_glyph, git_status, ctx, &pal, events,
                                    &mut close_hovered,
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
                    }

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

                render_group_actions(
                    ui,
                    group,
                    is_connected,
                    row_h as f32,
                    settings_scope_tab,
                    &pal,
                    ctx,
                    events,
                    group_close_rects,
                    group_more_rects,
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
    is_active: bool,
    is_hovered: bool,
    is_group_active: bool,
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
    let _ = is_group_active;
    VscInsetTabPill::show(ui, tab.id, style, |ui, fg| {
        render_tab_inner(
            ui, group_id, idx, tab, is_active, is_hovered, show_close_glyph, git_status,
            fg, CLOSE_SLOT_SIZE, 6.0, ctx, pal, events, close_hovered,
        );
    })
}

#[allow(clippy::too_many_arguments)]
fn render_connected_tab(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    is_hovered: bool,
    prev_is_active: bool,
    next_is_active: bool,
    is_compact: bool,
    show_close_glyph: bool,
    git_status: GitFileStatus,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) -> cpui::Response {
    // Active tab fills full tab bar height (`32px` / `24px` compact), rounded top corners (`6px`),
    // `1px` top/left/right `card_border`, bottomless seam into `editor.background`.
    // Inactive tab hover uses a uniform 4-corner `25px` `VscInsetTabPill` (`3.5px` top/bottom margin,
    // `#2A2A2B` Dark 2026 / `#E4E4E6` Light 2026, ZERO `.rounded_t`, ZERO concave shoulders).
    let slot_h = if is_compact { 24.0 } else { 33.0 };
    let is_first = idx == 0;
    let r = SHOULDER_RADIUS;

    if is_active {
        let (_, resp) = ui
            .container(Style::row().h(slot_h).bg(pal.active_bg).items_center())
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
                ui.container(Style::row().h_fill().pl(7).pr(6).gap(4).items_center())
                    .children(|ui| {
                        render_tab_inner(
                            ui, group_id, idx, tab, true, is_hovered, show_close_glyph,
                            git_status, pal.active_fg, CLOSE_SLOT_SIZE, 6.0, ctx, pal, events,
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
        let mut inner_resp = None;
        let (_, outer_resp) = ui
            .container(Style::row().h(slot_h).bg(pal.inactive_bg).items_center())
            .children_with_response(|ui| {
                // `connectedEditorTabs.css:213`: non-wrapping hovered inactive tab fills full row
                // height (`inset-block: 0 calc(-1 * strokeThickness)`) with rounded top corners
                // sitting flush on the bottom `card_border` line (`02_02`, `08_05`).
                // Always emit both layers so positional child IDs stay stable on hover enter/leave.
                let hover_fill = if is_hovered { pal.hover_bg } else { transparent() };
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .top(0.0)
                        .bottom(1.0)
                        .rounded(r)
                        .bg(hover_fill),
                );
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .bottom(1.0)
                        .h(r)
                        .bg(hover_fill),
                );
                ui.container(
                    Style::row()
                        .absolute()
                        .left(0.0)
                        .right(0.0)
                        .bottom(0.0)
                        .h(1.0)
                        .bg(pal.card_border),
                );
                if prev_is_active {
                    render_concave_shoulder(ui, true, pal);
                }
                if next_is_active {
                    render_concave_shoulder(ui, false, pal);
                }
                let pill_style = VscInsetTabPillStyle {
                    slot_height: slot_h,
                    inset_y: if is_compact { 2.0 } else { 4.0 },
                    pad_x: 5.0,
                    radius: 5.0,
                    bg: transparent(),
                    hover_bg: transparent(),
                    fg: if is_hovered { pal.hover_fg } else { pal.inactive_fg },
                    hover_fg: pal.hover_fg,
                    active: false,
                };
                inner_resp = Some(VscInsetTabPill::show(ui, tab.id, pill_style, |ui, fg| {
                    render_tab_inner(
                        ui, group_id, idx, tab, false, is_hovered, show_close_glyph,
                        git_status, fg, CLOSE_SLOT_SIZE, 6.0, ctx, pal, events, close_hovered,
                    );
                }));
            });
        // `VscInsetTabPill` is a nested interactive container, so forward its events
        // (and handle clicks directly if the user clicked the inner pill or text).
        if let Some(ref pr) = inner_resp {
            if pr.hovered() {
                events.hovered_tab = Some(tab.id);
            }
            if pr.double_clicked() {
                events.pin_tab = Some((group_id, idx));
            } else if pr.clicked() {
                events.select_tab = Some((group_id, idx));
            }
        }
        inner_resp.unwrap_or(outer_resp)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_classic_tab(
    ui: &mut Ui<'_>,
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
    let (_, resp) = ui
        .container(Style::column().h(35).min_w(119.0).bg(bg))
        .hover(|s| if is_active { s } else { s.bg(pal.hover_bg) })
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill().h(1).bg(if is_active && is_group_active {
                pal.border_top
            } else {
                transparent()
            }));
            ui.container(Style::row().h(33).w_fill().pl(8).pr(0).pt(0).gap(0).items_center().justify_between())
                .children(|ui| {
                    render_tab_inner(
                        ui, group_id, idx, tab, is_active, is_hovered, show_close_glyph,
                        git_status, label_fg, CLASSIC_CLOSE_SLOT_SIZE, 6.0, ctx, pal, events,
                        close_hovered,
                    );
                });
            // Classic active tab merges bottom border into `editor.background`; inactive tabs keep `tab.border`.
            ui.container(Style::row().w_fill().h(1).bg(if is_active {
                pal.active_bg
            } else {
                pal.border
            }));
        });
    resp
}

fn git_tab_decoration(
    status: GitFileStatus,
    is_dark: bool,
    is_modern: bool,
) -> Option<(&'static str, Color)> {
    match status {
        GitFileStatus::Modified => Some((
            "M",
            to_cpui_color(if is_dark {
                if is_modern {
                    Rgba8::rgb(0xE5BA7D)
                } else {
                    Rgba8::rgb(0xE2C08D)
                }
            } else {
                Rgba8::rgb(0x667309)
            }),
        )),
        GitFileStatus::Untracked => Some((
            "U",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x73C991)
            } else {
                Rgba8::rgb(0x007100)
            }),
        )),
        GitFileStatus::Added => Some((
            "A",
            to_cpui_color(if is_dark {
                Rgba8::rgb(0x81B88B)
            } else {
                Rgba8::rgb(0x587C0C)
            }),
        )),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tab_inner(
    ui: &mut Ui<'_>,
    group_id: u64,
    idx: usize,
    tab: &EditorTab,
    is_active: bool,
    _is_hovered: bool,
    show_close_glyph: bool,
    git_status: GitFileStatus,
    base_fg: Color,
    close_slot_size: f32,
    icon_gap: f32,
    ctx: &GroupRenderCtx<'_>,
    pal: &TabPalette,
    events: &mut GroupEvents,
    close_hovered: &mut bool,
) {
    let icon = file_icon_for_path(ctx.icons, &tab.rel_path, tab.language);
    let git_dec = git_tab_decoration(git_status, pal.is_dark, ctx.shell_metrics.is_modern());
    let text_color = if is_active {
        pal.active_fg
    } else if let Some((_, c)) = git_dec {
        c
    } else {
        base_fg
    };
    ui.row().gap(icon_gap).items_center().children(|ui| {
        render_resolved_icon(ui, icon, ctx.font_kinds, ctx.icon_bitmaps, 14.0);
        let title_el = ui.text(&tab.title).text_size(13).text_color(text_color);
        if tab.is_preview {
            let _ = title_el.italic();
        } else {
            let _ = title_el.not_italic();
        }
        // Live Electron `08_05`: git status badge (`M`/`U`/`A`) sits immediately to the right
        // of the filename (Modern) or left of the reserved close slot (Classic).
        if !is_active && !show_close_glyph && ctx.shell_metrics.is_modern()
            && let Some((badge, badge_color)) = git_dec
        {
            ui.text(badge).text_size(11).font_medium().text_color(badge_color);
        }
    });
    let close_slot_actual = if !is_active && !show_close_glyph && git_dec.is_some() && ctx.shell_metrics.is_modern() {
        close_slot_size - 2.0
    } else {
        close_slot_size
    };
    if !is_active && !show_close_glyph && !ctx.shell_metrics.is_modern()
        && let Some((badge, badge_color)) = git_dec
    {
        ui.container(Style::row().pl(17.0).pr(0.0).items_center()).children(|ui| {
            ui.text(badge).text_size(11).font_medium().text_color(badge_color);
        });
    }
    // Always reserve the fixed close/status slot width so hovering causes `0.0px` neighbor shift.
    let (_, close_r) = ui
        .container(Style::row().size(close_slot_actual, CLOSE_SLOT_SIZE).rounded(4).center())
        .hover(|s| {
            if show_close_glyph {
                s.bg(pal.toolbar_hover_bg)
            } else {
                s
            }
        })
        .active(|s| s.bg(pal.toolbar_active_bg))
        .children_with_response(|ui| {
            if tab.is_dirty {
                render_codicon(
                    ui, ctx.icons, ctx.font_kinds, "circle-filled", "●", 10.0, text_color,
                );
            } else if show_close_glyph {
                let close_fg = if is_active && pal.is_dark {
                    if ctx.shell_metrics.is_modern() {
                        Color::hex(0xEDEDED)
                    } else {
                        Color::hex(0xFFFFFF)
                    }
                } else if !pal.is_dark && ctx.shell_metrics.is_modern() {
                    Color::hex(0x202020)
                } else {
                    base_fg
                };
                let close_sz = if !is_active && !pal.is_dark && ctx.shell_metrics.is_modern() {
                    15.0
                } else {
                    14.0
                };
                render_codicon(
                    ui, ctx.icons, ctx.font_kinds, "close", "×", close_sz, close_fg,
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
