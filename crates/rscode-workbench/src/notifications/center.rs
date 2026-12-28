//! Scrollable `NOTIFICATIONS` Center popover (`DRS-327`, `ADR-0005` Decision E).
//!
//! Bottom-right `420px` popover with explicit `.max_h(...)` `VscScrollArea`,
//! Clear All / DND toggle / Collapse chevron header, single-line `35px`
//! `"NO NEW NOTIFICATIONS"` empty state, and newest-first notification rows.

use cpui::{Color, CursorIcon, Place, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};

use super::store::NotificationsStore;
use super::toasts::{
    NotificationUiActions, TOAST_INSET_PX, estimate_card_height, notification_bg,
    notification_border, render_notification_card_body,
};
use crate::vsc_ui::{
    CORNER_RADIUS_LARGE, CORNER_RADIUS_SMALL, NOTIFICATIONS_CENTER_WIDTH, STATUS_BAR_HEIGHT,
    STATUS_BAR_MODERN_HEIGHT, STROKE_THICKNESS,
};
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

const CENTER_HEADER_HEIGHT: f32 = 35.0;

/// Renders the bottom-right scrollable `NOTIFICATIONS` Center popover when open.
#[allow(clippy::too_many_arguments)]
pub fn render_notifications_center(
    ui: &mut Ui<'_>,
    store: &mut NotificationsStore,
    nls: &rscode_workspace::nls::NlsCatalog,
    win_w: f32,
    win_h: f32,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    actions: &mut NotificationUiActions,
) {
    if !store.center_open {
        return;
    }

    let modern_ui = crate::vsc_ui::VscPalette::current().modern_ui;
    let status_h = if modern_ui {
        STATUS_BAR_MODERN_HEIGHT
    } else {
        STATUS_BAR_HEIGHT
    };
    let inset_x = if modern_ui { TOAST_INSET_PX } else { 7.0 };
    let inset_bottom = if modern_ui { TOAST_INSET_PX } else { 7.0 };
    let width = NOTIFICATIONS_CENTER_WIDTH
        .clamp(320.0, 452.0)
        .min((win_w - 16.0).max(280.0));
    let max_total_h = (win_h - status_h - 48.0).max(120.0);
    let max_list_h = (max_total_h - CENTER_HEADER_HEIGHT - 2.0 * STROKE_THICKNESS).max(42.0);
    let content_h = if store.items.is_empty() {
        0.0
    } else {
        let sum: f32 = store
            .items
            .iter()
            .map(|item| estimate_card_height(item, width, ui.font_system(), font_kinds) + 1.0)
            .sum();
        sum.min(max_list_h)
    };
    let total_h = (CENTER_HEADER_HEIGHT + 2.0 * STROKE_THICKNESS + content_h).min(max_total_h);
    let x = (win_w - width - inset_x).max(inset_x);
    let y = (win_h - status_h - inset_bottom - total_h).max(8.0);

    let bg = notification_bg(theme);
    let border = notification_border(theme);
    let header_bg = to_cpui_color(theme.colors.notification_header_bg(theme.is_dark));
    let fg = to_cpui_color(theme.colors.notifications.header_fg.unwrap_or_else(|| theme.colors.notification_fg()));
    let outline = to_cpui_color(theme.colors.notifications.center_border.unwrap_or(theme.colors.widget_border));
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let shadow = crate::vsc_ui::vsc_widget_shadow().alpha(0.14);
    let radius = if modern_ui { CORNER_RADIUS_LARGE } else { CORNER_RADIUS_SMALL };
    let tick = store.indeterminate_tick;
    let is_dnd = store.do_not_disturb;
    let is_empty = store.items.is_empty();

    let (_, center_resp) = ui
        .overlay(Place::At(x, y))
        .size(width, total_h)
        .bg(bg)
        .border(STROKE_THICKNESS, outline)
        .rounded(radius)
        .shadow(12, 0, shadow)
        .children_with_response(|ui| {
            ui.container(
                Style::column()
                    .w_fill()
                    .h_fill()
                    .rounded(radius)
                    .overflow_hidden(),
            )
            .children(|ui| {
            // Header row: title + Clear All + DND toggle + Collapse chevron.
            ui.container(
                Style::row()
                    .w_fill()
                    .h(CENTER_HEADER_HEIGHT)
                    .pl(8.0)
                    .pr(if modern_ui { 2 } else { 5 })
                    .bg(header_bg)
                    .items_center()
                    .justify_between(),
            )
            .children(|ui| {
                let title = ui.text(if is_empty {
                    if modern_ui {
                        "No New Notifications"
                    } else if nls.is_empty() {
                        "NO NEW NOTIFICATIONS"
                    } else {
                        nls.lookup_plain(crate::nls::keys::NOTIF_EMPTY)
                    }
                } else if modern_ui {
                    "Notifications"
                } else if nls.is_empty() {
                    "NOTIFICATIONS"
                } else {
                    nls.lookup_plain(crate::nls::keys::NOTIF_TITLE)
                })
                .text_size(if modern_ui { 12 } else { 11 })
                .text_color(fg);
                if modern_ui {
                    title.font_semibold();
                } else {
                    title.font_normal();
                }

                ui.container(Style::row().gap(4.0).items_center())
                    .children(|ui| {
                        if !is_empty {
                            let (_, clear_r) = header_icon_btn(ui, hover_bg, |ui| {
                                render_codicon(
                                    ui,
                                    icons,
                                    font_kinds,
                                    "clear-all",
                                    "⌫",
                                    14.0,
                                    muted,
                                );
                            });
                            store.rects.clear_all_rect = Some(clear_r.rect());
                            let clear_tip = nls.lookup_plain(crate::nls::keys::NOTIF_CLEAR_ALL);
                            let _ = crate::vsc_ui::VscHoverTooltip::show_attached(
                                ui,
                                &clear_r,
                                clear_tip,
                                None::<&str>,
                                cpui::Side::Bottom,
                            );
                            if clear_r.clicked() {
                                actions.clear_all = true;
                            }
                        }

                        let dnd_icon = if is_dnd { "bell-slash" } else { "bell" };
                        let dnd_fallback = if is_dnd { "🔕" } else { "🔔" };
                        let dnd_fg = if is_dnd {
                            to_cpui_color(theme.colors.activity_bar_active_border)
                        } else {
                            muted
                        };
                        let (_, dnd_r) = header_icon_btn(ui, hover_bg, |ui| {
                            render_codicon(
                                ui,
                                icons,
                                font_kinds,
                                dnd_icon,
                                dnd_fallback,
                                14.0,
                                dnd_fg,
                            );
                        });
                        store.rects.center_dnd_rect = Some(dnd_r.rect());
                        let dnd_tip = if is_dnd {
                            nls.lookup_plain(crate::nls::keys::NOTIF_DND_OFF)
                        } else {
                            nls.lookup_plain(crate::nls::keys::NOTIF_DND_ON)
                        };
                        let _ = crate::vsc_ui::VscHoverTooltip::show_attached(
                            ui,
                            &dnd_r,
                            dnd_tip,
                            None::<&str>,
                            cpui::Side::Bottom,
                        );
                        if dnd_r.clicked() {
                            actions.toggle_dnd = true;
                        }

                        let (_, col_r) = header_icon_btn(ui, hover_bg, |ui| {
                            render_codicon(
                                ui,
                                icons,
                                font_kinds,
                                "chevron-down",
                                "∨",
                                14.0,
                                muted,
                            );
                        });
                        store.rects.center_collapse_rect = Some(col_r.rect());
                        if col_r.clicked() {
                            actions.close_center = true;
                        }
                    });
            });

            // Empty state renders ONLY the single-line 35px header (no divider, no placeholder row).
            if !is_empty {
                ui.container(Style::row().w_fill().h(1.0).bg(border))
                    .children(|_| {});

                crate::vsc_ui::VscScrollArea::new()
                    .w_fill()
                    .max_h(max_list_h)
                    .h(content_h)
                    .overflow_hidden()
                    .children(ui, |ui| {
                        ui.container(Style::column().w_fill()).children(|ui| {
                            for (pos, item) in store.items.iter().rev().enumerate() {
                                if pos > 0 {
                                    ui.container(Style::row().w_fill().h(1.0).bg(border))
                                        .children(|_| {});
                                }
                                render_notification_card_body(
                                    ui,
                                    item,
                                    width,
                                    tick,
                                    false,
                                    theme,
                                    icons,
                                    font_kinds,
                                    &mut store.rects,
                                    actions,
                                );
                            }
                        });
                    });
            }
            });
        });
    store.rects.center_rect = Some(center_resp.rect());
}

fn header_icon_btn(
    ui: &mut Ui<'_>,
    hover_bg: Color,
    content: impl FnOnce(&mut Ui<'_>),
) -> ((), cpui::Response) {
    let (_, resp) = ui
        .container(
            Style::row()
                .size(22.0, 22.0)
                .rounded(CORNER_RADIUS_SMALL)
                .center(),
        )
        .hover(|s| s.bg(hover_bg))
        .children_with_response(content);
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ((), resp)
}
